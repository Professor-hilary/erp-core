//! Chiefalry Phone factory e2e.
//!
//! Phase 1 — master data: warehouses, categories, partners, expanded catalog.
//! Phase 2 — manufacturing structure: work centres, BOMs, routings, FA classes/assets.
//!
//!   E2E_SEED=<n> cargo test --test e2e_17_phone_factory -- --nocapture

mod common;

use common::phone_seed::{
    self, asset_account_for_cat, expand_boms, expand_items, expand_routings, item_type_api,
    resolve_scale, scaled_equipment_count, scaled_headcount, scaled_monthly_overhead,
};
use common::{E2eResult, TestContext, client::extract_uuid};
use serde_json::{Value, json};
use std::collections::HashMap;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

fn already_exists(status: reqwest::StatusCode, body: &Value) -> bool {
    status.as_u16() == 409
        || body["error"]
            .as_str()
            .map(|e| {
                let e = e.to_lowercase();
                e.contains("exist") || e.contains("duplicate")
            })
            .unwrap_or(false)
}

async fn resolve_item_uuids(ctx: &TestContext) -> E2eResult<HashMap<String, String>> {
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {body}");
    let mut map = HashMap::new();
    if let Some(arr) = body["data"].as_array() {
        for row in arr {
            if let (Some(sku), Some(u)) = (row["sku"].as_str(), row["uuid"].as_str()) {
                map.insert(sku.to_string(), u.to_string());
            }
        }
    }
    Ok(map)
}

/// Phase 1: catalog + partners + SCALE plan.
#[tokio::test]
async fn phone_factory_master_data() -> E2eResult<()> {
    let scale = resolve_scale();
    let seed = phone_seed::seed();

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
        if ok(s) {
            let serial = body["data"]["serial_id"].as_i64().ok_or("wh serial")?;
            wh_serials.insert(w.code.clone(), serial);
            println!("✓ warehouse {} serial={serial}", w.code);
        } else {
            println!("· warehouse {} create skipped ({s})", w.code);
        }
    }
    {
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
    {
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
    }

    let mut vendors_ok = 0usize;
    for v in &seed.vendors {
        let (s, body) = ctx
            .client
            .post(
                "/api/procurement/create/vendor",
                json!({
                    "name": v.name,
                    "code": v.code,
                    "email": format!("{}@vendor.test", v.code.to_lowercase()),
                    "phone": null,
                    "credit_limit": "100000000"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) || already_exists(s, &body) {
            vendors_ok += 1;
        } else {
            println!("· vendor {} failed: {s} {body}", v.code);
        }
    }
    let mut customers_ok = 0usize;
    for c in &seed.customers {
        let (s, body) = ctx
            .client
            .post(
                "/api/sales/create/customer",
                json!({
                    "name": c.name,
                    "code": c.code,
                    "email": format!("{}@customer.test", c.code.to_lowercase()),
                    "credit_limit": "50000000"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) || already_exists(s, &body) {
            customers_ok += 1;
        } else {
            println!("· customer {} failed: {s} {body}", c.code);
        }
    }
    println!(
        "✓ phone vendors={vendors_ok}/{} customers={customers_ok}/{}",
        seed.vendors.len(),
        seed.customers.len()
    );

    let items = expand_items(seed);
    let mut created = 0usize;
    let mut skipped = 0usize;
    for it in &items {
        let cat_uuid = cats.get(&it.cat).cloned().unwrap_or_default();
        let wh = match it.item_type.as_str() {
            "FG" => wh_fg,
            "PKG" => wh_pkg,
            _ => wh_rm,
        };
        let asset = asset_account_for_cat(&it.cat);
        let std = it.std_cost.unwrap_or(0.0);
        let (s, _body) = ctx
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
        }
    }
    println!(
        "✓ catalog items expanded={} created={created} skipped_or_existing={skipped}",
        items.len()
    );

    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {body}");
    let arr = body["data"].as_array().cloned().unwrap_or_default();
    let fg_count = arr
        .iter()
        .filter(|i| i["sku"].as_str().map(|s| s.starts_with("FG-PHN-")).unwrap_or(false))
        .count();
    assert!(
        fg_count >= 12 || created >= 12,
        "expected 12 FG-PHN-* SKUs, listed_fg={fg_count} created={created}"
    );
    println!("✓ listed FG-PHN SKUs={fg_count}");

    let hc = scaled_headcount(seed, scale.scale);
    let hc_sum: u32 = hc.values().sum();
    println!(
        "✓ scaled headcount total={hc_sum} (floor {})",
        scale.headcount_total
    );
    let mut oh_year = 0.0;
    for oh in seed.plant_overheads.iter().chain(seed.admin_overheads.iter()) {
        oh_year += scaled_monthly_overhead(oh, scale.scale) * 12.0;
    }
    let plan_rev = scale.annual_units as f64 * seed.demand_plan.expected_asp_usd;
    println!(
        "✓ scaled OH annual≈{oh_year:.0}; demand units={} revenue≈{:.0}",
        scale.annual_units, plan_rev
    );

    ctx.save_state().map_err(|e| e.to_string())?;
    println!(
        "✅ phone_factory_master_data OK — {} items, SCALE={:.4}",
        items.len(),
        scale.scale
    );
    Ok(())
}

/// Phase 2: work centres, multi-level BOMs, routings, fixed-asset shells.
#[tokio::test]
async fn phone_factory_mfg_structure() -> E2eResult<()> {
    let scale = resolve_scale();
    let seed = phone_seed::seed();

    let ctx = TestContext::from_saved_state()
        .await
        .map_err(|e| format!("need Phase 1 state: {e}"))?;
    println!(
        "✓ mfg structure on {} SCALE={:.4}",
        ctx.company_name, scale.scale
    );

    let sku_uuid = resolve_item_uuids(&ctx).await?;
    assert!(
        sku_uuid.keys().any(|k| k.starts_with("FG-PHN-")),
        "no FG-PHN items — run phone_factory_master_data first"
    );

    let mut wc_ok = 0usize;
    for wc in &seed.work_centers {
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/routing/workcenter",
                json!({
                    "code": wc.code,
                    "name": wc.name,
                    "labor_rate": format!("{:.4}", wc.labour_rate_hr),
                    "allocation_base": "DirectLaborHours",
                    "department_code": wc.dept
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) || already_exists(s, &body) {
            wc_ok += 1;
        } else {
            println!("· work centre {} failed: {s} {body}", wc.code);
        }
    }
    println!("✓ work centres {wc_ok}/{}", seed.work_centers.len());
    assert!(wc_ok >= 10, "expected most work centres created, got {wc_ok}");

    let boms = expand_boms(seed);
    let mut bom_uuid_by_output: HashMap<String, String> = HashMap::new();
    let mut bom_ok = 0usize;
    let mut bom_fail = 0usize;

    for bom in &boms {
        let Some(product_uuid) = sku_uuid.get(&bom.output_sku) else {
            println!("· BOM skip {} — product SKU missing", bom.output_sku);
            bom_fail += 1;
            continue;
        };

        let mut lines = Vec::new();
        let mut line_no = 1i32;
        let mut missing_comp = false;
        for (comp_sku, qty, scrap_pct) in &bom.lines {
            let Some(comp_uuid) = sku_uuid.get(comp_sku) else {
                println!("· BOM {} missing component {}", bom.output_sku, comp_sku);
                missing_comp = true;
                break;
            };
            let scrap_factor = 1.0 + scrap_pct / 100.0;
            let mut line = json!({
                "line_number": line_no,
                "component_item_uuid": comp_uuid,
                "quantity_per": format!("{qty}"),
                "uom": "EA",
                "scrap_factor": format!("{scrap_factor:.6}"),
                "is_phantom": false
            });
            if let Some(child) = bom_uuid_by_output.get(comp_sku) {
                line["child_bom_uuid"] = json!(child);
            }
            lines.push(line);
            line_no += 1;
        }
        if missing_comp {
            bom_fail += 1;
            continue;
        }

        let bom_code = format!("BOM-{}", bom.output_sku);
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/bom",
                json!({
                    "header": {
                        "bom_code": bom_code,
                        "product_item_uuid": product_uuid,
                        "description": format!("Phone seed BOM for {}", bom.output_sku),
                        "revision": "1",
                        "is_default": true,
                        "is_active": true
                    },
                    "lines": lines
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            let u = extract_uuid(&body, &["data", "header", "uuid"])
                .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
                .map_err(|e| e.to_string())?;
            bom_uuid_by_output.insert(bom.output_sku.clone(), u.to_string());
            bom_ok += 1;
        } else if already_exists(s, &body) {
            bom_ok += 1;
        } else {
            bom_fail += 1;
            if bom_fail <= 5 {
                println!("· BOM {} failed: {s} {body}", bom.output_sku);
            }
        }
    }
    println!(
        "✓ BOMs expanded={} created_or_existing={bom_ok} failed={bom_fail}",
        boms.len()
    );
    assert!(
        bom_ok >= 20,
        "expected a solid BOM tree, got ok={bom_ok} fail={bom_fail}"
    );

    let routings = expand_routings(seed);
    let mut rt_ok = 0usize;
    let mut rt_fail = 0usize;
    for rt in &routings {
        let Some(product_uuid) = sku_uuid.get(&rt.item_sku) else {
            rt_fail += 1;
            continue;
        };
        let code = format!("RT-{}", rt.item_sku);
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/routing/header",
                json!({
                    "product_item_uuid": product_uuid,
                    "routing_code": code,
                    "notes": format!("Phone seed routing {}", rt.item_sku),
                    "version": "1",
                    "base_quantity": 1,
                    "effective_date": "2026-01-01",
                    "status": "active",
                    "is_default": true
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if !(ok(s) || already_exists(s, &body)) {
            rt_fail += 1;
            if rt_fail <= 3 {
                println!("· routing header {} failed: {s} {body}", rt.item_sku);
            }
            continue;
        }
        let routing_uuid = match extract_uuid(&body, &["data", "uuid"]) {
            Ok(u) => u.to_string(),
            Err(_) => {
                rt_ok += 1;
                continue;
            }
        };

        let mut ops_ok = true;
        for op in &rt.ops {
            let seq = op["seq"].as_i64().unwrap_or(10);
            let wc = op["wc"].as_str().unwrap_or("");
            let min_pu = op["min_per_unit"].as_f64().unwrap_or(1.0);
            let (s, body) = ctx
                .client
                .post(
                    "/api/manufacturing/create/routing/operation",
                    json!({
                        "routing_uuid": routing_uuid,
                        "sequence": seq,
                        "operation_name": format!("{wc} seq{seq}"),
                        "work_center": wc,
                        "description": format!("{} @ {:.3} min/unit", wc, min_pu),
                        "setup_time_minutes": "0",
                        "run_time_minutes": format!("{min_pu}")
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
            if !(ok(s) || already_exists(s, &body)) {
                ops_ok = false;
                if rt_fail < 5 {
                    println!("· op {wc} seq{seq} on {}: {s} {body}", rt.item_sku);
                }
            }
        }
        if ops_ok {
            rt_ok += 1;
        } else {
            rt_fail += 1;
        }
    }
    println!(
        "✓ routings expanded={} ok={rt_ok} failed={rt_fail}",
        routings.len()
    );
    assert!(rt_ok >= 10, "expected multiple routings, got {rt_ok}");

    let mut class_ids: HashMap<String, String> = HashMap::new();
    for class_name in ["Machinery", "Vehicles", "IT equipment"] {
        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/class/create",
                json!({
                    "class_name": class_name,
                    "description": format!("Phone factory {class_name}"),
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            if let Ok(id) = extract_uuid(&body, &["data", "class_id"])
                .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
            {
                class_ids.insert(class_name.to_string(), id.to_string());
                println!("✓ FA class {class_name}");
            }
        } else {
            let (s2, body2) = ctx
                .client
                .get("/api/fixedassets/asset/class/list")
                .await
                .map_err(|e| e.to_string())?;
            if ok(s2) {
                if let Some(arr) = body2["data"].as_array() {
                    for row in arr {
                        let n = row["class_name"].as_str().or_else(|| row["name"].as_str());
                        let id = row["class_id"].as_str().or_else(|| row["uuid"].as_str());
                        if let (Some(n), Some(id)) = (n, id) {
                            class_ids.entry(n.to_string()).or_insert_with(|| id.to_string());
                        }
                    }
                }
            }
            let _ = body;
        }
    }

    let mut fa_created = 0usize;
    for fa in &seed.fixed_assets {
        let count = scaled_equipment_count(fa, scale.scale);
        let class_id = class_ids
            .get(&fa.class)
            .cloned()
            .or_else(|| class_ids.values().next().cloned())
            .unwrap_or_default();
        if class_id.is_empty() {
            println!("· FA {} skipped — no class", fa.code);
            continue;
        }
        let total = count as f64 * fa.cost_each_usd;
        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/create",
                json!({
                    "asset_name": format!("{} ×{count}", fa.name),
                    "asset_code": fa.code,
                    "class_id": class_id,
                    "acquisition_date": "2026-01-15",
                    "acquisition_cost": format!("{total:.2}"),
                    "useful_life_years": fa.life_years,
                    "salvage_value": format!("{:.2}", total * 0.05),
                    "depreciation_method": "straight_line",
                    "location": "Phone factory",
                    "status": "draft"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) || already_exists(s, &body) {
            fa_created += 1;
        } else if fa_created < 3 {
            println!("· FA {} create: {s} {body}", fa.code);
        }
    }
    println!(
        "✓ FA shells created_or_existing={fa_created}/{}",
        seed.fixed_assets.len()
    );

    ctx.save_state().map_err(|e| e.to_string())?;
    println!(
        "✅ phone_factory_mfg_structure OK — WC={wc_ok} BOM={bom_ok} RT={rt_ok} FA={fa_created}"
    );
    Ok(())
}
