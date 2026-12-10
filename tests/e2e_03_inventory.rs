//! e2e_04b_inventory — warehouses, categories, RM / SA / FG items.
//! Procurement buys; manufacturing builds; sales sells. No creates elsewhere.

mod common;

use common::client::extract_uuid;
use common::fixtures::{self};
use common::product_line;
use common::{E2eResult, TestContext};
use serde_json::{Value, json};

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

fn acct(ctx: &TestContext, codes: &[&str]) -> String {
    for c in codes {
        if ctx.account_uuid(c).is_some() {
            return (*c).to_string();
        }
    }
    codes[0].to_string()
}

fn find_by_sku<'a>(inv: &'a Value, sku: &str) -> Result<&'a Value, String> {
    inv["data"]
        .as_array()
        .ok_or_else(|| String::from("inventory data not an array"))?
        .iter()
        .find(|i| i["sku"].as_str() == Some(sku))
        .ok_or_else(|| format!("sku {sku} missing"))
}

#[tokio::test]
async fn inventory_master_data() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;
    /*let line = product_line::engine();
    let rms = product_line::purchasable_rms(&line);
    let primary_fg = product_line::primary_fg(&line);
    let sa_codes = product_line::pilot_sa_codes(&line);
    let sa_a = sa_codes.get(0).map(|s| s.as_str()).unwrap_or("SA-1");
    let sa_b = sa_codes.get(1).map(|s| s.as_str()).unwrap_or("SA-2");
    println!(
        "✓ engine product_line id={} fg={primary_fg} rms={} sas={:?}",
        line.meta.id,
        rms.len(),
        sa_codes
    );

    let inv_rm = acct(&ctx, &["110701"]);
    let inv_fg = acct(&ctx, &["110703"]);
    let cogs = acct(&ctx, &["560000"]);
    let income = acct(&ctx, &["410100"]);

    // =========================================================================
    // 1. Warehouses
    // =========================================================================
    let warehouses = [
        (
            "WH-RM",
            "Raw Materials Store",
            "Electronics & mechanical leaves",
        ),
        ("WH-FG", "Finished Goods Store", "Ship-ready finished goods"),
        ("WH-WIP", "WIP Floor", "Optional bin — not a stock item"),
    ];
    let mut wh_serials = std::collections::HashMap::new();
    let mut wh_uuids = std::collections::HashMap::new();

    for (code, name, desc) in warehouses {
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/warehouse",
                json!({
                    "code": code,
                    "name": name,
                    "description": desc,
                    "location": "Kampala"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "warehouse {code}: {s} {body}");
        let serial = body["data"]["serial_id"].as_i64().ok_or("wh serial")?;
        let uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
        wh_serials.insert(code, serial);
        wh_uuids.insert(code, uuid.clone());
        println!("✓ warehouse {code} serial={serial}");
    }

    let wh_rm = *wh_serials.get("WH-RM").unwrap();
    let wh_fg = *wh_serials.get("WH-FG").unwrap();

    // list + get warehouse
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/warehouses")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list warehouses: {s} {body}");
    let n_wh = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n_wh >= 3, "expected ≥3 warehouses, got {n_wh}");

    let wh_uuid = wh_uuids.get("WH-RM").unwrap();
    let (s, body) = ctx
        .client
        .get(&format!("/api/inventory/get/warehouse/{wh_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "get warehouse: {s} {body}");
    println!("✓ warehouses list/get");

    // patch warehouse
    let (s, body) = ctx
        .client
        .patch(
            &format!("/api/inventory/update/warehouse/{wh_uuid}"),
            json!({
                "code": "WH-RM",
                "name": "Raw Materials Store",
                "description": "Electronics & mechanical leaves (updated)",
                "location": "Kampala"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "update warehouse: {s} {body}");
    println!("✓ warehouse updated");

    // =========================================================================
    // 2. Categories
    // =========================================================================
    let categories = [
        ("RAW-ELEC", "Raw – Electronics"),
        ("RAW-MECH", "Raw – Mechanical"),
        ("SA", "Subassemblies"),
        ("FG", "Finished goods"),
    ];
    let mut cat_uuids = std::collections::HashMap::new();

    for (code, name) in categories {
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/category",
                json!({
                    "code": code,
                    "name": name,
                    "description": name
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "category {code}: {s} {body}");
        let uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
        cat_uuids.insert(code, uuid.clone());
        println!("✓ category {code}");
    }

    let (s, body) = ctx
        .client
        .get("/api/inventory/list/categories")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list categories: {s} {body}");
    assert!(
        body["data"].as_array().map(|a| a.len()).unwrap_or(0) >= 4,
        "expected ≥4 categories"
    );

    let cat_raw = cat_uuids.get("RAW-ELEC").unwrap().clone();
    let (s, body) = ctx
        .client
        .get(&format!("/api/inventory/get/category/{cat_raw}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "get category: {s} {body}");
    println!("✓ categories list/get");

    // =========================================================================
    // 3. RM items (purchased later in e2e_05)
    // =========================================================================
    for rm in &rms {
        let cat = if rm.sku.starts_with("FRM") || rm.sku.starts_with("FST") {
            cat_uuids.get("RAW-MECH").unwrap()
        } else {
            cat_uuids.get("RAW-ELEC").unwrap()
        };
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": rm.sku,
                    "name": rm.name,
                    "warehouse_serial": wh_rm,
                    "category_uuid": cat,
                    "unit": rm.unit,
                    "selling_price": "0",
                    "standard_cost": rm.standard_cost,
                    "track_quantity": true,
                    "reorder_level": "5",
                    "asset_account": inv_rm,
                    "cogs_account": cogs,
                    "income_account": income
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "RM {}: {s} {body}", rm.sku);
        println!("✓ RM {}", rm.sku);
    }

    // =========================================================================
    // 4. Subassembly + FG shells (qty 0 until manufacturing / sales)
    // =========================================================================
    let sa_cat = cat_uuids.get("SA").unwrap();
    let fg_cat = cat_uuids.get("FG").unwrap();

    for (sku, name, cost, price, wh) in [
        (
            sa_a,
            "Control core subassembly",
            "150000",
            "0",
            wh_rm,
        ),
        (
            sa_b,
            "Ground propulsion subassembly",
            "200000",
            "0",
            wh_rm,
        ),
        (
            primary_fg.as_str(),
            "CargoMule site delivery robot",
            "0",
            "1500000",
            wh_fg,
        ),
    ] {
        let cat = if sku.starts_with("FG") {
            fg_cat
        } else {
            sa_cat
        };
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": sku,
                    "name": name,
                    "warehouse_serial": wh,
                    "category_uuid": cat,
                    "unit": "pc",
                    "selling_price": price,
                    "standard_cost": cost,
                    "track_quantity": true,
                    "reorder_level": "1",
                    "asset_account": if sku.starts_with("FG") { &inv_fg } else { &inv_rm },
                    "cogs_account": cogs,
                    "income_account": income
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "item {sku}: {s} {body}");
        println!("✓ item {sku}");
    }

    // =========================================================================
    // 5. List / get / patch item (catalog stays; temp row for delete)
    // =========================================================================
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {inv}");
    let n = inv["data"].as_array().map(|a| a.len()).unwrap_or(0);
    // RMS + 2 SA + 1 FG
    assert!(
        n >= rms.len() + 3,
        "expected ≥{} items, got {n}",
        rms.len() + 3
    );

    for rm in &rms {
        let _ = find_by_sku(&inv, rm.sku.as_str())?;
    }
    let _ = find_by_sku(&inv, primary_fg.as_str())?;
    let _ = find_by_sku(&inv, sa_a)?;
    let _ = find_by_sku(&inv, sa_b)?;
    println!("✓ list inventory n={n} (all catalog SKUs present)");

    let fg_row = find_by_sku(&inv, primary_fg.as_str())?;
    let fg_uuid = extract_uuid(fg_row, &["uuid"]).map_err(|e| e.to_string())?;
    let (s, body) = ctx
        .client
        .get(&format!("/api/inventory/get/item/{fg_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "get FG item: {s} {body}");
    println!("✓ get item {primary_fg}");

    ctx.save_state().map_err(|e| e.to_string())?;*/
    
        let line = product_line::active();
        let items = product_line::expand_items(&line);
        let rms = product_line::purchasable_rms(&line);
        let primary_fg = product_line::primary_fg(&line);
        let sa_codes = product_line::pilot_sa_codes(&line);
    
        println!(
            "✓ active product_line id={} items={} purchasable={} fg={} pilot_sas={:?}",
            line.meta.id,
            items.len(),
            rms.len(),
            primary_fg,
            sa_codes
        );
    
        let inv_rm = acct(&ctx, &["110701"]);
        let inv_sa = acct(&ctx, &["110702", "110701"]);
        let inv_fg = acct(&ctx, &["110703"]);
        let cogs = acct(&ctx, &["560000"]);
        let income = acct(&ctx, &["410100"]);
    
        // =========================================================================
        // 1. Warehouses — use the selected product-line definition
        // =========================================================================
        let warehouse_specs: Vec<(String, String)> = line
            .warehouses
            .iter()
            .map(|w| {
                let code = w["code"]
                    .as_str()
                    .unwrap_or_else(|| panic!("warehouse without code in {}", line.meta.id))
                    .to_string();
    
                let name = w["name"]
                    .as_str()
                    .unwrap_or(&code)
                    .to_string();
    
                (code, name)
            })
            .collect();
    
        assert!(
            !warehouse_specs.is_empty(),
            "product line {} has no warehouse definitions",
            line.meta.id
        );
    
        let mut wh_serials: std::collections::HashMap<String, i64> =
            std::collections::HashMap::new();
        let mut wh_uuids: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
    
        for (code, name) in &warehouse_specs {
            let (s, body) = ctx
                .client
                .post(
                    "/api/inventory/create/warehouse",
                    json!({
                        "code": code,
                        "name": name,
                        "description": format!("{} — {name}", line.meta.name),
                        "location": "Kampala"
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
    
            assert!(ok(s), "warehouse {code}: {s} {body}");
    
            let serial = body["data"]["serial_id"]
                .as_i64()
                .ok_or("warehouse serial missing")?;
    
            let uuid =
                extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    
            wh_serials.insert(code.clone(), serial);
            wh_uuids.insert(code.clone(), uuid.to_string());
    
            println!("✓ warehouse {code} serial={serial}");
        }
    
        let wh_rm = *wh_serials
            .get("WH-RM")
            .ok_or("active product line must define WH-RM")?;
    
        let wh_fg = *wh_serials
            .get("WH-FG")
            .ok_or("active product line must define WH-FG")?;
    
        // Packaging can share the RM warehouse when a product line has no WH-PKG.
        let wh_pkg = *wh_serials.get("WH-PKG").unwrap_or(&wh_rm);
    
        let (s, body) = ctx
            .client
            .get("/api/inventory/list/warehouses")
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "list warehouses: {s} {body}");
    
        let n_wh = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    
        assert!(
            n_wh >= warehouse_specs.len(),
            "expected at least {} product-line warehouses, got {n_wh}",
            warehouse_specs.len()
        );
    
        let wh_uuid = wh_uuids
            .get("WH-RM")
            .ok_or("WH-RM UUID missing")?
            .clone();
    
        let (s, body) = ctx
            .client
            .get(&format!("/api/inventory/get/warehouse/{wh_uuid}"))
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "get warehouse: {s} {body}");
    
        let wh_rm_name = warehouse_specs
            .iter()
            .find(|(code, _)| code == "WH-RM")
            .map(|(_, name)| name.as_str())
            .unwrap_or("Raw materials");
    
        let (s, body) = ctx
            .client
            .patch(
                &format!("/api/inventory/update/warehouse/{wh_uuid}"),
                json!({
                    "code": "WH-RM",
                    "name": wh_rm_name,
                    "description": "Raw materials warehouse — updated",
                    "location": "Kampala"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "update warehouse: {s} {body}");
    
        println!("✓ warehouses list/get/update");
    
        // =========================================================================
        // 2. Categories — product-line categories plus stress-test categories
        // =========================================================================
        let mut category_codes: std::collections::BTreeSet<String> = items
            .iter()
            .map(|item| item.cat.clone())
            .filter(|cat| !cat.is_empty())
            .collect();
    
        // These are also used by the independent synthetic volume fixtures below.
        category_codes.extend(
            ["RAW-ELEC", "RAW-MECH", "SA", "FG"]
                .into_iter()
                .map(str::to_string),
        );
    
        let mut cat_uuids: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
    
        for code in &category_codes {
            let (s, body) = ctx
                .client
                .post(
                    "/api/inventory/create/category",
                    json!({
                        "code": code,
                        "name": code,
                        "description": format!("Product-line category {code}")
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
    
            assert!(ok(s), "category {code}: {s} {body}");
    
            let uuid =
                extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    
            cat_uuids.insert(code.clone(), uuid.to_string());
    
            println!("✓ category {code}");
        }
    
        let (s, body) = ctx
            .client
            .get("/api/inventory/list/categories")
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "list categories: {s} {body}");
    
        let n_categories = body["data"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0);
    
        assert!(
            n_categories >= category_codes.len(),
            "expected at least {} categories, got {n_categories}",
            category_codes.len()
        );
    
        let cat_raw = cat_uuids
            .get("RAW-ELEC")
            .ok_or("RAW-ELEC category missing")?
            .clone();
    
        let (s, body) = ctx
            .client
            .get(&format!("/api/inventory/get/category/{cat_raw}"))
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "get category: {s} {body}");
    
        println!("✓ categories list/get");
    
        // =========================================================================
        // 3. Complete expanded product-line catalogue
        // =========================================================================
        for item in &items {
            let cat = cat_uuids
                .get(&item.cat)
                .ok_or_else(|| format!("category {} missing for {}", item.cat, item.sku))?;
    
            let warehouse_serial = match item.item_type.as_str() {
                "FG" => wh_fg,
                "PKG" => wh_pkg,
                _ => wh_rm,
            };
    
            let item_type_api = match item.item_type.as_str() {
                "SA" | "FG" => "Manufactured",
                _ => "Purchased",
            };
    
            let asset_account = match item.cat.as_str() {
                "FG" => inv_fg.as_str(),
                "SA" => inv_sa.as_str(),
                _ => inv_rm.as_str(),
            };
    
            // Roll-up items have no explicit standard cost in the JSON.
            // They start at zero and receive their manufactured cost downstream.
            // let standard_cost = item.std_cost.unwrap_or(0.0);

            let standard_cost = product_line::to_books_currency(
                &line,
                item.std_cost.unwrap_or(0.0),
                "UGX",
            );
    
            let (s, body) = ctx
                .client
                .post(
                    "/api/inventory/create/item",
                    json!({
                        "sku": item.sku,
                        "name": item.name,
                        "warehouse_serial": warehouse_serial,
                        "category_uuid": cat,
                        "unit": item.uom,
                        "item_type": item_type_api,
                        "standard_cost": format!("{standard_cost:.4}"),
                        "selling_price": "0",
                        "track_quantity": true,
                        "valuation_method": "WAVG",
                        "asset_account": asset_account,
                        "cogs_account": cogs,
                        "income_account": income,
                        "status": "Active"
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
    
            assert!(
                ok(s),
                "product-line item {} ({}): {s} {body}",
                item.sku,
                item.item_type
            );
    
            println!("✓ item {} type={}", item.sku, item.item_type);
        }
    
        // =========================================================================
        // 4. Verify the complete selected catalogue
        // =========================================================================
        let (s, inv) = ctx
            .client
            .get("/api/inventory/list/inventory")
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "list inventory: {s} {inv}");
    
        let n = inv["data"].as_array().map(|a| a.len()).unwrap_or(0);
    
        assert!(
            n >= items.len(),
            "expected at least {} product-line items, got {n}",
            items.len()
        );
    
        for item in &items {
            let _ = find_by_sku(&inv, &item.sku)?;
        }
    
        for rm in &rms {
            let _ = find_by_sku(&inv, &rm.sku)?;
        }
    
        let _ = find_by_sku(&inv, &primary_fg)?;
    
        for sa in &sa_codes {
            let _ = find_by_sku(&inv, sa)?;
        }
    
        println!(
            "✓ inventory catalogue verified: {} expanded items, {} purchasable items, {} pilot subassemblies",
            items.len(),
            rms.len(),
            sa_codes.len()
        );
    
        let fg_row = find_by_sku(&inv, &primary_fg)?;
        let fg_uuid = extract_uuid(fg_row, &["uuid"]).map_err(|e| e.to_string())?;
    
        let (s, body) = ctx
            .client
            .get(&format!("/api/inventory/get/item/{fg_uuid}"))
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(ok(s), "get primary FG {primary_fg}: {s} {body}");
    
        println!("✓ get primary FG {primary_fg}");
    
        ctx.save_state().map_err(|e| e.to_string())?;
    

    // -------------------------------------------------------------------------
    // Bulk catalog: modules (L1) + extra RMs toward 100-component class products
    // -------------------------------------------------------------------------
    let cat_sa = cat_uuids.get("SA").unwrap();
    let cat_elec = cat_uuids.get("RAW-ELEC").unwrap();
    let cat_mech = cat_uuids.get("RAW-MECH").unwrap();
    for i in 1..=fixtures::SCALE_MODULES {
        let sku = format!("MOD-PWR-{i:02}");
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": sku,
                    "name": format!("Power Module {i:02}"),
                    "warehouse_serial": wh_rm,
                    "category_uuid": cat_sa,
                    "unit": "pc",
                    "selling_price": "0",
                    "standard_cost": "250000",
                    "track_quantity": true,
                    "reorder_level": "2",
                    "asset_account": inv_rm,
                    "cogs_account": cogs,
                    "income_account": income
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            ok(s) || s.as_u16() == 409 || s.as_u16() == 400,
            "module {sku}: {s} {body}"
        );
    }
    for i in 1..=fixtures::SCALE_BULK_RMS {
        let sku = format!("RM-BULK-{i:03}");
        let cost = 5000 + (i as i64 * 137) % 90000;
        let cat = if i % 2 == 0 { cat_elec } else { cat_mech };
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": sku,
                    "name": format!("Bulk Raw {i:03}"),
                    "warehouse_serial": wh_rm,
                    "category_uuid": cat,
                    "unit": "pc",
                    "selling_price": "0",
                    "standard_cost": cost.to_string(),
                    "track_quantity": true,
                    "reorder_level": "10",
                    "asset_account": inv_rm,
                    "cogs_account": cogs,
                    "income_account": income
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            ok(s) || s.as_u16() == 409 || s.as_u16() == 400,
            "bulk rm {sku}: {s} {body}"
        );
    }
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory after bulk: {s}");
    let n_all = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(
        n_all >= rms.len() + 3 + fixtures::SCALE_MODULES,
        "expected expanded catalog ≥{}, got {n_all}",
        rms.len() + 3 + fixtures::SCALE_MODULES
    );
    println!(
        "✓ bulk catalog modules={} rms+ ≥{} total_items={n_all}",
        fixtures::SCALE_MODULES,
        fixtures::SCALE_BULK_RMS
    );

    // Deep manufacturing shells (used by e2e_08 manufacturing_deep_bom_volume)
    let cat_fg = cat_uuids.get("FG").unwrap();
    for i in 1..=fixtures::SCALE_MFG_COMPONENTS {
        let sku = format!("CMP-DEEP-{i:02}");
        let (s, body) = ctx
            .client
            .post(
                "/api/inventory/create/item",
                json!({
                    "sku": sku,
                    "name": format!("Deep Component {i:02}"),
                    "warehouse_serial": wh_rm,
                    "category_uuid": cat_sa,
                    "unit": "pc",
                    "selling_price": "0",
                    "standard_cost": "500000",
                    "track_quantity": true,
                    "reorder_level": "1",
                    "asset_account": inv_rm,
                    "cogs_account": cogs,
                    "income_account": income
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            ok(s) || s.as_u16() == 409 || s.as_u16() == 400,
            "cmp {sku}: {s} {body}"
        );
    }
    let (s, body) = ctx
        .client
        .post(
            "/api/inventory/create/item",
            json!({
                "sku": fixtures::FG_DEEP_VOLUME,
                "name": "Deep volume multi-level FG",
                "warehouse_serial": wh_fg,
                "category_uuid": cat_fg,
                "unit": "pc",
                "selling_price": "5000000",
                "standard_cost": "0",
                "track_quantity": true,
                "reorder_level": "1",
                "asset_account": inv_rm,
                "cogs_account": cogs,
                "income_account": income
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(
        ok(s) || s.as_u16() == 409 || s.as_u16() == 400,
        "FG-DEEP-VOLUME: {s} {body}"
    );
    println!(
        "✓ deep manufacturing shells CMP×{} + {}",
        fixtures::SCALE_MFG_COMPONENTS,
        fixtures::FG_DEEP_VOLUME
    );

    println!("✅ inventory_master_data OK for {}", ctx.company_name);
    Ok(())
}
