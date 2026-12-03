//! Chiefalry Phone factory — Phase 1 master data from phone_factory.json.
//!
//! Loads the seed, applies SCALE, expands variants, and posts:
//!   warehouses → categories → vendors/customers parties → catalog items
//!
//! Later phases add BOMs, routings, FA, production, landed cost, IMEI, sales.
//!
//! Run after a fresh onboarding company, or standalone via bootstrap_sme.
//!   E2E_SEED=<n> cargo test --test e2e_17_phone_factory -- --nocapture

mod common;

use common::phone_seed::{
    self, asset_account_for_cat, expand_items, item_type_api, resolve_scale, scaled_headcount,
    scaled_monthly_overhead,
};
use common::{E2eResult, TestContext, client::extract_uuid};
use serde_json::json;
use std::collections::HashMap;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

#[tokio::test]
async fn phone_factory_master_data() -> E2eResult<()> {
    let scale = resolve_scale();
    let seed = phone_seed::seed();

    // Prefer continuing the shared tenant when present; else bootstrap manufacturing.
    let mut ctx = match TestContext::from_saved_state().await {
        Ok(c) => c,
        Err(_) => {
            println!("… no saved state — bootstrap_sme(manufacturing)");
            TestContext::bootstrap_sme("manufacturing")
                .await
                .map_err(|e| e.to_string())?
        }
    };
    println!(
        "✓ company {} SCALE={:.4} annual_units={} headcount_floor={}",
        ctx.company_name, scale.scale, scale.annual_units, scale.headcount_total
    );

    // ----- Warehouses -----
    let mut wh_serials: HashMap<String, i64> = HashMap::new();
    for w in &seed.warehouses {
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/warehouse",
                json!({
                    "code": w.code,
                    "name": w.name,
                    "description": format!("Phone factory — {}", w.name),
                    "location": "Kampala"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        // Idempotent-ish: if already exists, try list.
        if ok(s) {
            let serial = body["data"]["serial_id"].as_i64().ok_or("wh serial")?;
            wh_serials.insert(w.code.clone(), serial);
            println!("✓ warehouse {} serial={serial}", w.code);
        } else {
            println!("· warehouse {} create skipped ({s}) — resolving from list", w.code);
        }
    }
    if wh_serials.len() < seed.warehouses.len() {
        let (s, body) = ctx
            .client
            .get("/api/inventory/list/warehouses")
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "list warehouses: {s} {body}");
        if let Some(arr) = body["data"].as_array() {
            for row in arr {
                if let (Some(code), Some(serial)) =
                    (row["code"].as_str(), row["serial_id"].as_i64())
                {
                    wh_serials.entry(code.to_string()).or_insert(serial);
                }
            }
        }
    }
    assert!(
        wh_serials.contains_key("WH-RM") && wh_serials.contains_key("WH-FG"),
        "need WH-RM and WH-FG"
    );
    let wh_rm = *wh_serials.get("WH-RM").unwrap();
    let wh_fg = *wh_serials.get("WH-FG").unwrap();
    let wh_pkg = *wh_serials.get("WH-PKG").unwrap_or(&wh_rm);

    // ----- Categories (unique cat codes from items) -----
    let mut cats: HashMap<String, String> = HashMap::new();
    let mut cat_codes: Vec<String> = seed.items.iter().map(|i| i.cat.clone()).collect();
    cat_codes.sort();
    cat_codes.dedup();
    for code in &cat_codes {
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/category",
                json!({
                    "code": code,
                    "name": code,
                    "description": format!("Phone seed category {code}")
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            let uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
            cats.insert(code.clone(), uuid.to_string());
            println!("✓ category {code}");
        }
    }
    // fill any missing from list
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/categories")
        .await
        .map_err(|e| e.to_string())?;
    if ok(s) {
        if let Some(arr) = body["data"].as_array() {
            for row in arr {
                if let (Some(code), Some(u)) = (row["code"].as_str(), row["uuid"].as_str()) {
                    cats.entry(code.to_string()).or_insert_with(|| u.to_string());
                }
            }
        }
    }

    // ----- Trading partners: vendors + customers as parties -----
    for v in &seed.vendors {
        let (s, body) = ctx
            .client
            .post(
                "/api/capital/create/party",
                json!({
                    "name": v.name,
                    "party_type": "organization",
                    "role": "vendor",
                    "email": format!("{}@vendor.test", v.code.to_lowercase()),
                    "tax_id": format!("TAX-{}", v.code),
                    "country": v.country,
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            println!("✓ vendor party {}", v.code);
        } else {
            println!("· vendor {} skipped ({s})", v.code);
        }
        let _ = body;
    }
    for c in &seed.customers {
        let (s, body) = ctx
            .client
            .post(
                "/api/capital/create/party",
                json!({
                    "name": c.name,
                    "party_type": "organization",
                    "role": "customer",
                    "email": format!("{}@customer.test", c.code.to_lowercase()),
                    "tax_id": format!("TAX-{}", c.code),
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            println!("✓ customer party {}", c.code);
        } else {
            println!("· customer {} skipped ({s})", c.code);
        }
        let _ = body;
    }

    // ----- Expanded catalog -----
    let items = expand_items(seed);
    let mut created = 0usize;
    let mut skipped = 0usize;
    for it in &items {
        let cat_uuid = cats
            .get(&it.cat)
            .cloned()
            .unwrap_or_default();
        let wh = match it.item_type.as_str() {
            "FG" => wh_fg,
            "PKG" => wh_pkg,
            _ => wh_rm,
        };
        let asset = asset_account_for_cat(&it.cat);
        let std = it.std_cost.unwrap_or(0.0);
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": it.sku,
                    "name": it.name,
                    "warehouse_serial": wh,
                    "category_uuid": cat_uuid,
                    "unit": it.uom,
                    "item_type": item_type_api(&it.item_type),
                    "standard_cost": format!("{std:.4}"),
                    "selling_price": "0",
                    "track_quantity": true,
                    "valuation_method": "WAVG",
                    "asset_account": asset,
                    "cogs_account": "560000",
                    "income_account": "410100",
                    "status": "Active"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            created += 1;
        } else {
            skipped += 1;
            if skipped <= 5 {
                println!("· item {} skipped: {s} {body}", it.sku);
            }
        }
    }
    println!(
        "✓ catalog items expanded={} created={created} skipped_or_existing={skipped}",
        items.len()
    );

    // ----- Sanity: list inventory contains FG pattern -----
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {body}");
    let arr = body["data"].as_array().cloned().unwrap_or_default();
    let fg_count = arr
        .iter()
        .filter(|i| {
            i["sku"]
                .as_str()
                .map(|s| s.starts_with("FG-PHN-"))
                .unwrap_or(false)
        })
        .count();
    assert!(
        fg_count >= 12 || created >= 12,
        "expected 12 FG-PHN-* SKUs after expand, got listed_fg={fg_count} created={created}"
    );
    println!("✓ listed FG-PHN SKUs={fg_count}");

    // ----- SCALE side-effects logged (headcount + plant OH) — posted in later phases -----
    let hc = scaled_headcount(seed, scale.scale);
    let hc_sum: u32 = hc.values().sum();
    println!("✓ scaled headcount by dept total={hc_sum} (floor {})", scale.headcount_total);
    for d in &seed.departments {
        let n = hc.get(&d.code).copied().unwrap_or(0);
        println!("    {} {}: {n}", d.code, d.name);
    }
    let mut oh_year = 0.0;
    for oh in seed.plant_overheads.iter().chain(seed.admin_overheads.iter()) {
        let m = scaled_monthly_overhead(oh, scale.scale);
        oh_year += m * 12.0;
        println!(
            "    OH {} monthly={m:.0} (exp {})",
            oh.name, oh.scale_exponent
        );
    }
    println!("✓ scaled overhead annual≈{oh_year:.0}");

    // Revenue plan check (informational)
    let plan_rev = scale.annual_units as f64 * seed.demand_plan.expected_asp_usd;
    println!(
        "✓ demand plan annual_units={} ASP={} → revenue≈{:.0}",
        scale.annual_units, seed.demand_plan.expected_asp_usd, plan_rev
    );

    ctx.save_state().map_err(|e| e.to_string())?;
    println!(
        "✅ phone_factory_master_data OK — {} items expanded, SCALE={:.4}",
        items.len(),
        scale.scale
    );
    Ok(())
}
