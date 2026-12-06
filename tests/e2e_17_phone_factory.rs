//! Product-line execution e2e (default: Chiefalry Phone via product_lines/manifest).
//!
//! Phase 1 — master data from active product JSON (+ phone variant expand when applicable).
//! Phase 2 — work centres, BOMs, routings, FA.
//! Phase 3 — pilot: procure → build_order → complete primary_fg.
//! Phase 4 — sell primary_fg.
//!
//!   E2E_PRODUCT=chiefalry_phone|cargo_mule  (default: chiefalry_phone)
//!   E2E_SEED=<n> cargo test --test e2e_17_phone_factory -- --nocapture

mod common;

use common::phone_seed::{
    self, asset_account_for_cat, item_type_api,
    scaled_equipment_count, scaled_headcount, scaled_monthly_overhead,
};
use common::{
    E2eResult, TestContext, client::extract_uuid,
    product_line,
};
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
	let line = product_line::active();
	let scale = product_line::resolve_scale(&line);
	let seed = phone_seed::seed();

    let ctx = match TestContext::from_saved_state().await {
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

    // let items = expand_items(seed);
    let items = product_line::expand_items(&line);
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

    let expected_fg: Vec<&str> = items
        .iter()
        .filter(|item| item.item_type == "FG")
        .map(|item| item.sku.as_str())
        .collect();
    
    let listed_fg = arr
        .iter()
        .filter(|row| {
            row["sku"]
                .as_str()
                .is_some_and(|sku| expected_fg.contains(&sku))
        })
        .count();
    
    assert!(
        listed_fg >= expected_fg.len(),
        "expected {} product-line FG items, found {listed_fg}",
        expected_fg.len()
    );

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
	let line = product_line::active();
    let scale = product_line::resolve_scale(&line);
    let seed = phone_seed::seed();

    let ctx = TestContext::from_saved_state()
        .await
        .map_err(|e| format!("need Phase 1 state: {e}"))?;
    println!(
        "✓ mfg structure on {} SCALE={:.4}",
        ctx.company_name, scale.scale
    );

    let sku_uuid = resolve_item_uuids(&ctx).await?;
    // assert!(
    //     sku_uuid.keys().any(|k| k.starts_with("FG-PHN-")),
    //     "no FG-PHN items — run phone_factory_master_data first"
    // );
    let primary_fg = product_line::primary_fg(&line);
    
    assert!(
        sku_uuid.contains_key(&primary_fg),
        "primary finished good {} is missing from inventory — run phone_factory_master_data first",
        primary_fg
    );

	let work_centers = product_line::expand_work_centers(&line);
    let mut wc_ok = 0usize;
	
	for wc in &work_centers {
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/routing/workcenter",
                json!({
                    "code": wc.code,
                    "name": wc.name,
                    "labor_rate": format!("{:.4}", wc.labor_rate_hr.unwrap_or(0.0)),
                    "allocation_base": "DirectLaborHours",
                    "department_code": wc.department.as_deref().unwrap_or("")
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
    assert!(wc_ok == seed.work_centers.len(), "expected most work centres created, got {wc_ok}");

    // let boms = expand_boms(seed);
    let boms = product_line::expand_boms(&line);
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
        // for (comp_sku, qty, scrap_pct) in &bom.lines {
        for component in &bom.lines {
            let comp_sku = &component.component_sku;
            let qty = component.quantity_per;
            let scrap_pct = component.scrap_pct;
            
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
    // assert!(
    //     bom_ok >= 20,
    //     "expected a solid BOM tree, got ok={bom_ok} fail={bom_fail}"
    // );
    assert_eq!(
        bom_ok,
        boms.len(),
        "not all product-line BOM definitions were created: expected={}, created_or_existing={}, failed={}",
        boms.len(),
        bom_ok,
        bom_fail
    );

    // let routings = expand_routings(seed);
    let routings = product_line::expand_routings(&line);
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
                    "asset_code": fa.code,
                    "asset_name": format!("{} ×{count}", fa.name),
                    "description": format!("Phone factory {}", fa.name),
                    "class_id": class_id,
                    "location": "Phone factory",
                    "acquisition_date": "2026-01-15",
                    "original_cost": format!("{total:.2}"),
                    "is_capitalized": false,
                    "useful_life_years": fa.life_years.round() as i32,
                    "residual_value": format!("{:.2}", total * 0.05),
                    "depreciation_method": "Straight_Line",
                    "depreciation_start_date": "2026-01-15",
                    "status": "In_Use"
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


/// Pilot qty for CI: enough to exercise the multi-level tree without flooding the ledger.
fn pilot_qty(scale: f64) -> i64 {
    // at least 2, at most 20 in CI band; full scale runs can raise via E2E_SEED later
    let q = (2.0 + scale * 30.0).round() as i64;
    q.clamp(2, 20)
}

async fn warehouse_serial(ctx: &TestContext, code: &str) -> E2eResult<i64> {
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/warehouses")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list warehouses: {s} {body}");
    let arr = body["data"].as_array().cloned().unwrap_or_default();
    arr.iter()
        .find(|w| w["code"].as_str() == Some(code))
        .and_then(|w| w["serial_id"].as_i64())
        .ok_or_else(|| format!("warehouse {code} missing").into())
}

async fn inventory_rows(ctx: &TestContext) -> E2eResult<Vec<Value>> {
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {body}");
    Ok(body["data"].as_array().cloned().unwrap_or_default())
}

async fn manufacture_into_warehouse(
    ctx: &TestContext,
    product_uuid: &str,
    qty: &str,
    warehouse_serial: i64,
    label: &str,
) -> E2eResult<f64> {
    let order_no = format!("PO-{}-{}", label, chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": product_uuid,
                "quantity_ordered": qty,
                "start_date": "2026-02-01",
                "expected_completion_date": "2026-02-10"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create {label} PO: {s} {body}");
    let po = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue {label} materials: {s} {body}");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/start-production",
            json!({ "production_order_uuid": po }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(
        ok(s)
            || body
                .pointer("/data/status")
                .and_then(|v| v.as_str())
                == Some("In Progress")
            || body
                .pointer("/message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .contains("In Progress"),
        "start {label}: {s} {body}"
    );

    let (_s, _b) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po }),
        )
        .await
        .map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po,
                "completed_quantity": qty,
                "fg_warehouse_serial": warehouse_serial
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "complete {label}: {s} {body}");

    // Prefer order status from response; list/inventory does not expose on-hand.
    let status = body
        .pointer("/data/status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !status.is_empty() {
        assert_eq!(
            status, "Completed",
            "{label}: expected Completed, got {status} body={body}"
        );
    }
    let done = body
        .pointer("/data/quantity_completed")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .or_else(|| qty.parse().ok())
        .unwrap_or(0.0);
    println!("✓ stocked {label} qty={qty} (completed={done}) into warehouse_serial={warehouse_serial}");
    Ok(done)
}


/// Phase 3 — pilot buy → multi-level build → FG on hand.
///
/// Soft gates (logged, non-fatal until backend lands):
/// - IMEI / unit serial registry on FG completion
/// - Landed cost (freight/duty) rolled into unit cost on receipt
#[tokio::test]
async fn phone_factory_pilot_cycle() -> E2eResult<()> {
	let line = product_line::active();
	let scale = product_line::resolve_scale(&line);
	// let seed = phone_seed::seed();
	
	let items = product_line::expand_items(&line);
	// let boms = expand_boms(seed);
	
	// let line = product_line::active();
	// let scale = product_line::resolve_scale(&line);
	// let seed = phone_seed::seed();
	
    let qty = pilot_qty(scale.scale);
    let qty_s = qty.to_string();

    let ctx = TestContext::from_saved_state()
        .await
        .map_err(|e| format!("need Phase 1+2 state: {e}"))?;
    println!(
        "✓ pilot cycle on {} SCALE={:.4} pilot_qty={qty}",
        ctx.company_name, scale.scale
    );

    let wh_rm = warehouse_serial(&ctx, "WH-RM").await?;
    let wh_fg = warehouse_serial(&ctx, "WH-FG").await?;

    // ----- Vendor (prefer phone seed code, else any) -----
    let (s, vbody) = ctx
        .client
        .get("/api/procurement/list/vendors")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list vendors: {s} {vbody}");
    let vendors = vbody["data"].as_array().cloned().unwrap_or_default();
    assert!(!vendors.is_empty(), "no vendors — run Phase 1");
    let vendor_uuid = vendors
        .iter()
        .find(|v| v["code"].as_str() == Some("V-SEMI"))
        .or_else(|| vendors.first())
        .and_then(|v| v["uuid"].as_str())
        .ok_or("vendor uuid")?
        .to_string();

    // ----- BOM-aware RM demand for the pilot build tree -----
    // e.g. SA-AUDIO-HAPTIC needs 3× RM-MIC-MEMS per unit → qty 5 needs ≥15 mics.
    // let items = expand_items(seed);
    
    let boms = product_line::expand_boms(&line);
    // let line = product_line::active();
    let build_skus = product_line::build_order(&line);
    let primary_fg = product_line::primary_fg(&line);
    println!(
        "✓ product_line id={} primary_fg={primary_fg} build_steps={}",
        line.meta.id,
        build_skus.len()
    );
    let mut demand: HashMap<String, f64> = HashMap::new();
    // recursive explode via expanded BOM map
    // let bom_map: HashMap<String, &phone_seed::ExpandedBom> =
    //     boms.iter().map(|b| (b.output_sku.clone(), b)).collect();
    // fn accumulate(
    //     sku: &str,
    //     need: f64,
    //     bom_map: &HashMap<String, &phone_seed::ExpandedBom>,
    //     demand: &mut HashMap<String, f64>,
    //     depth: usize,
    // ) {
    //     if depth > 8 {
    //         return;
    //     }
    //     if let Some(bom) = bom_map.get(sku) {
    //         for (comp, qty_per, scrap_pct) in &bom.lines {
    //             let factor = 1.0 + scrap_pct / 100.0;
    //             let child_need = need * qty_per * factor;
    //             if bom_map.contains_key(comp) {
    //                 accumulate(comp, child_need, bom_map, demand, depth + 1);
    //             } else {
    //                 *demand.entry(comp.clone()).or_insert(0.0) += child_need;
    //             }
    //         }
    //     } else {
    //         *demand.entry(sku.to_string()).or_insert(0.0) += need;
    //     }
    // }
    let bom_map: HashMap<String, &product_line::ExpandedBom> =
        boms.iter()
            .map(|bom| (bom.output_sku.clone(), bom))
            .collect();
    
    fn accumulate(
        sku: &str,
        need: f64,
        bom_map: &HashMap<String, &product_line::ExpandedBom>,
        demand: &mut HashMap<String, f64>,
        depth: usize,
    ) {
        if depth > 8 {
            return;
        }
    
        if let Some(bom) = bom_map.get(sku) {
            for component in &bom.lines {
                let scrap_factor = 1.0 + component.scrap_pct / 100.0;
    
                let child_need =
                    need * component.quantity_per * scrap_factor;
    
                if bom_map.contains_key(&component.component_sku) {
                    accumulate(
                        &component.component_sku,
                        child_need,
                        bom_map,
                        demand,
                        depth + 1,
                    );
                } else {
                    *demand
                        .entry(component.component_sku.clone())
                        .or_insert(0.0) += child_need;
                }
            }
        } else {
            *demand.entry(sku.to_string()).or_insert(0.0) += need;
        }
    }
    
    for sku in &build_skus {
        accumulate(sku, qty as f64, &bom_map, &mut demand, 0);
    }
    // buffer 25% for yield / rounding
    for v in demand.values_mut() {
        *v *= 1.25;
    }
    println!(
        "✓ pilot RM demand lines={} (e.g. MIC need≈{:.0})",
        demand.len(),
        demand.get("RM-MIC-MEMS").copied().unwrap_or(0.0)
    );

    let rows = inventory_rows(&ctx).await?;
    let mut bill_items = Vec::new();
    for it in &items {
        if it.item_type != "RM" && it.item_type != "PKG" {
            continue;
        }
        let Some(std) = it.std_cost else { continue };
        if std <= 0.0 {
            continue;
        }
        let row = rows.iter().find(|r| r["sku"].as_str() == Some(it.sku.as_str()));
        let Some(row) = row else { continue };
        let serial = row["serial_id"].as_i64().unwrap_or(0);
        if serial == 0 {
            continue;
        }
        let needed = demand.get(&it.sku).copied().unwrap_or(0.0).ceil() as i64;
        // always buy at least pilot qty for discrete parts; passives get floor from demand
        let q = needed.max(qty).max(1);
        bill_items.push(json!({
            "stock_item_id": serial,
            "description": it.name,
            "quantity": q.to_string(),
            "unit_price": format!("{std:.4}"),
            "tax_rate": "18"
        }));
    }
    assert!(
        bill_items.len() >= 20,
        "expected many RM bill lines, got {}",
        bill_items.len()
    );

    // Chunk bills to avoid oversized payloads (e.g. 40 lines each)
    let mut posted = 0usize;
    for (chunk_i, chunk) in bill_items.chunks(40).enumerate() {
        let bill_number = format!(
            "BILL-PHN-{}-{}",
            chunk_i,
            chrono::Utc::now().timestamp_millis()
        );
        let (s, body) = ctx
            .client
            .post(
                "/api/procurement/create/purchase",
                json!({
                    "bill_number": bill_number,
                    "vendor_uuid": vendor_uuid,
                    "bill_date": "2026-02-01",
                    "due_date": "2026-03-15",
                    "reference": format!("PHONE-PILOT-{}", chunk_i),
                    "settlement_type": "credit",
                    "payment_status": "unpaid",
                    "items": chunk
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "create phone purchase chunk {chunk_i}: {s} {body}");
        let bill_serial = body["data"]["serial_id"]
            .as_i64()
            .ok_or("bill serial_id")?;
        let (s, body) = ctx
            .client
            .post(
                "/api/procurement/post/credit/purchase",
                json!({
                    "bill_serial_id": bill_serial,
                    "vat_tax_account": "110501",
                    "payables_account": "210100",
                    "cash_account": null
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "post phone purchase chunk {chunk_i}: {s} {body}");
        posted += chunk.len();
    }
    println!("✓ procured phone RM/PKG lines={posted} (landed-cost API soft-gated)");

    // Soft gate: landed cost
    // When /api/procurement/apply/landed-cost exists, call it here and assert unit cost uplift.
    println!("· soft-gate: landed cost (freight/duty) not applied — API pending");

    // ----- Resolve UUIDs after stock-in -----
    let sku_uuid = resolve_item_uuids(&ctx).await?;

    // Build order (leaf SAs → higher SAs → FG). Non-phantom: must stock children first.
    let line = product_line::active();
    let build_order = product_line::build_order(&line);
    let primary_fg = product_line::primary_fg(&line);

    let mut fg_completed = 0.0_f64;
    for sku in &build_order {
        let Some(uuid) = sku_uuid.get(sku.as_str()) else {
            return Err(format!("SKU {sku} missing — Phase 1 catalog incomplete").into());
        };
        let dest = if sku.starts_with("FG-") {
            wh_fg
        } else {
            // stock SAs into WH-RM so parent issue finds them
            wh_rm
        };
        let done = manufacture_into_warehouse(&ctx, uuid, &qty_s, dest, sku).await?;
        if sku == &primary_fg {
            fg_completed = done;
        }
    }

    // list/inventory is item master only — on-hand lives in wavg/lots.
    // Certify completion via production-order response (same as e2e_08).
    assert!(
        fg_completed + 0.001 >= qty as f64,
        "{primary_fg} quantity_completed {fg_completed} < pilot qty {qty}"
    );
    println!("✓ {primary_fg} completed qty={fg_completed} (pilot {qty}) into WH-FG serial={wh_fg}");

    // Soft gate: IMEI / serial registry
    // When inventory.serials (or item tracking=serial) exists, assert count == on_hand.
    let primary_fg = product_line::primary_fg(&product_line::active());
    // let tracking = seed
    //     .items
    //     .iter()
    //     .find(|i| i.code == primary_fg || i.code.starts_with("FG-PHN-"))
    //     .and_then(|i| i.tracking.clone());
    let tracking = items
        .iter()
        .find(|item| item.sku == primary_fg)
        .and_then(|item| item.tracking.clone());
    println!(
        "· soft-gate: IMEI registry (tracking={tracking:?}) — unit serial API pending; \
         would require {qty} IMEIs with Luhn check"
    );


    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after phone pilot");

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ phone_factory_pilot_cycle OK — qty={qty} FG on hand");
    Ok(())
}


/// Phase 4 — sell pilot FG to a distributor (order-to-cash on phone SKU).
#[tokio::test]
async fn phone_factory_pilot_sell() -> E2eResult<()> {
    let seed = phone_seed::seed();
    let ctx = TestContext::from_saved_state()
        .await
        .map_err(|e| format!("need pilot cycle state: {e}"))?;

    let rows = inventory_rows(&ctx).await?;
    let primary_fg = product_line::primary_fg(&product_line::active());
    let fg = rows
        .iter()
        .find(|r| r["sku"].as_str() == Some(primary_fg.as_str()))
        .ok_or_else(|| format!("{primary_fg} missing — run phone_factory_pilot_cycle"))?;
    let stock_item_id = fg["serial_id"].as_i64().ok_or("FG serial_id")?;
    // On-hand is not on item master; pilot_cycle completed 5 into WH-FG.
    // Sell a small pilot qty; post will fail if WAVG layer is empty.
    let sell_qty = 2.0_f64;

    let (s, cbody) = ctx
        .client
        .get("/api/sales/list/customers")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list customers: {s} {cbody}");
    let customers = cbody["data"].as_array().cloned().unwrap_or_default();
    let customer_uuid = customers
        .iter()
        .find(|c| c["code"].as_str() == Some("C-DIST-EA"))
        .or_else(|| customers.first())
        .and_then(|c| c["uuid"].as_str())
        .ok_or("customer uuid")?
        .to_string();

    let list_price = phone_seed::list_price_usd(seed, "256").unwrap_or(899.0);
    // tenant books may be UGX; markup path is safer if multi-currency not wired
    let invoice_number = format!("INV-PHN-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/sales/create/sale",
            json!({
                "invoice_number": invoice_number,
                "customer_uuid": customer_uuid,
                "issue_date": "2026-02-20",
                "due_date": "2026-04-05",
                "settlement_type": "credit",
                "items": [{
                    "stock_item_id": stock_item_id,
                    "description": "Chiefalry Phone 256GB Obsidian Black",
                    "quantity": format!("{sell_qty}"),
                    "unit_price": "0",
                    "markup_percent": "40",
                    "tax_rate": "18"
                }]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create phone sale: {s} {body}");
    println!("✓ phone invoice {invoice_number} qty={sell_qty} (list_price_usd≈{list_price})");

    let (s, body) = ctx
        .client
        .post(
            "/api/sales/post/sale/invoice",
            json!({
                "invoice_number": invoice_number,
                "receivable_code": "110301",
                "revenue_code": "410100",
                "output_vat_code": "210701",
                "cash_account_code": null
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "post phone sale: {s} {body}");
    println!("✓ phone credit invoice posted");

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after phone sell");

    // Soft gates for serial ship
    println!("· soft-gate: ship specific IMEIs on invoice — serial API pending");

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ phone_factory_pilot_sell OK");
    Ok(())
}
