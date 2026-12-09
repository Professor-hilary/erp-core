mod common;

use common::{
    E2eResult, TestContext,
    client::extract_uuid,
    fixtures::{self},
    product_line,
};
use serde_json::json;
use std::sync::{Mutex, OnceLock};

/// All tests in this file share one tenant / company state.
/// Parallel runs race inventory, POs, timesheets and labour summaries.
fn e2e_mfg_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}


/// Selected product-line helpers.
///
/// These deliberately resolve against the active product line rather than
/// the manifest's engine product. This keeps manufacturing tests aligned
/// with the catalogue seeded by E2E03.
fn selected_fg() -> String {
    product_line::primary_fg(&product_line::active())
}

fn selected_sa(index: usize) -> String {
    let line = product_line::active();
    let sas = product_line::pilot_sa_codes(&line);

    sas.get(index)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "active product line {} has no pilot subassembly at index {}. Available: {:?}",
                line.meta.id,
                index,
                sas
            )
        })
}

fn selected_rms() -> Vec<product_line::PurchasableRm> {
    product_line::purchasable_rms(&product_line::active())
}

fn selected_first_rm_sku() -> String {
    selected_rms()
        .first()
        .map(|rm| rm.sku.clone())
        .expect("active product line has no purchasable RM/PKG items")
}

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

/// Work centres / master data may already exist when tests run out of order.
fn already_exists(status: reqwest::StatusCode, body: &serde_json::Value) -> bool {
    let msg = body
        .pointer("/message")
        .and_then(|v| v.as_str())
        .or_else(|| body.pointer("/error").and_then(|v| v.as_str()))
        .unwrap_or("");
    let overlap = msg.contains("Overlapping labour_rates")
        || msg.contains("duplicate key")
        || msg.contains("unique constraint")
        || msg.contains("already exists");
    if status.as_u16() == 409 {
        return true;
    }
    if status.as_u16() == 400 && overlap {
        return true;
    }
    if status.as_u16() == 500 && overlap {
        return true;
    }
    false
}

fn dec(v: &serde_json::Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .or_else(|| v.as_i64().map(|i| i as f64))
        .unwrap_or(0.0)
}

fn assert_approx(actual: f64, expected: f64, tol: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected} ± {tol}, got {actual}"
    );
}

fn find_item<'a>(inv: &'a serde_json::Value, sku: &str) -> Result<&'a serde_json::Value, String> {
    inv["data"]
        .as_array()
        .ok_or_else(|| String::from("inventory data not an array"))?
        .iter()
        .find(|i| i["sku"].as_str() == Some(sku))
        .ok_or_else(|| format!("sku {sku} not in inventory — run e2e_05 first"))
}

fn inventory_uuid_map(
    inv: &serde_json::Value,
) -> Result<std::collections::HashMap<String, String>, String> {
    let rows = inv["data"]
        .as_array()
        .ok_or_else(|| "inventory data not an array".to_string())?;

    let mut map = std::collections::HashMap::new();

    for row in rows {
        let sku = row["sku"]
            .as_str()
            .ok_or_else(|| "inventory row missing SKU".to_string())?;

        let uuid = extract_uuid(row, &["uuid"])
            .map_err(|e| format!("inventory item {sku}: {e}"))?;

        map.insert(sku.to_string(), uuid.to_string());
    }

    Ok(map)
}

fn required_item_uuid(
    map: &std::collections::HashMap<String, String>,
    sku: &str,
) -> Result<String, String> {
    map.get(sku)
        .cloned()
        .ok_or_else(|| format!("SKU {sku} not found in inventory"))
}

#[allow(dead_code)]
async fn uuid_by_sku(ctx: &TestContext, sku: &str) -> Result<String, String> {
    let (s, body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["sku"].as_str() == Some(sku))
        .and_then(|i| i["uuid"].as_str())
        .map(|u| u.to_string())
        .ok_or_else(|| format!("sku {sku} not found — run e2e_05"))
}


/// Manufacture a stocked (non-phantom) assembly into the given warehouse so a
/// parent order can issue it. BOM must already exist; RM stock must cover the
/// leaf requirements. Completes into `warehouse_serial` (typically WH-RM).
async fn manufacture_into_warehouse(
    ctx: &TestContext,
    product_uuid: impl std::fmt::Display,
    qty: &str,
    warehouse_serial: i64,
    label: &str,
) -> Result<(), String> {
    let order_no = format!(
        "PO-{}-{}",
        label,
        chrono::Utc::now().timestamp_millis()
    );
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": product_uuid.to_string(),
                "quantity_ordered": qty,
                "start_date": "2026-01-08",
                "expected_completion_date": "2026-01-14"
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
                .pointer("/message")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .contains("In Progress")
            || body
                .pointer("/data/status")
                .and_then(|v| v.as_str())
                == Some("In Progress"),
        "start {label}: {s} {body}"
    );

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
    assert!(
        ok(s),
        "complete {label} into WH {warehouse_serial}: {s} {body}"
    );
    println!("✓ stocked {label} qty={qty} into warehouse_serial={warehouse_serial}");
    Ok(())
}


/// Applied labour from routing ops: sum(min_per_unit * qty / 60 * labor_rate_hr).
fn expected_applied_labor_from_routing(
    ops: &[serde_json::Value],
    labor_rate_by_wc: &std::collections::HashMap<String, f64>,
    qty: f64,
) -> f64 {
    ops.iter()
        .map(|op| {
            let wc = op["wc"]
                .as_str()
                .or_else(|| op["work_center"].as_str())
                .unwrap_or("");
            let minutes = op["min_per_unit"]
                .as_f64()
                .or_else(|| op["run_time_minutes"].as_f64())
                .unwrap_or(0.0);
            let rate = labor_rate_by_wc.get(wc).copied().unwrap_or(0.0);
            minutes * qty / 60.0 * rate
        })
        .sum()
}

fn expected_routing_hours(ops: &[serde_json::Value], qty: f64) -> f64 {
    ops.iter()
        .map(|op| {
            let minutes = op["min_per_unit"]
                .as_f64()
                .or_else(|| op["run_time_minutes"].as_f64())
                .unwrap_or(0.0);
            minutes * qty / 60.0
        })
        .sum()
}

fn labor_rate_map(work_centers: &[product_line::ExpandedWorkCenter]) -> std::collections::HashMap<String, f64> {
    work_centers
        .iter()
        .map(|wc| (wc.code.clone(), wc.labor_rate_hr.unwrap_or(0.0)))
        .collect()
}

async fn ensure_product_line_work_centers(
    ctx: &TestContext,
    line: &product_line::ProductLine,
) -> Result<(), String> {
    let work_centers = product_line::expand_work_centers(line);

    assert!(
        !work_centers.is_empty(),
        "product {} must define work centres",
        line.meta.id
    );

    for wc in &work_centers {
        let (status, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/routing/workcenter",
                json!({
                    "code": wc.code,
                    "name": wc.name,
                    "labor_rate": format!(
                        "{:.4}",
                        wc.labor_rate_hr.unwrap_or(0.0)
                    ),
                    "allocation_base": "DirectLaborHours",
                    "department_code": wc.department.as_deref().unwrap_or("")
                }),
            )
            .await
            .map_err(|e| e.to_string())?;

        assert!(
            ok(status) || already_exists(status, &body),
            "work centre {} creation failed: {status} {body}",
            wc.code
        );
    }

    println!(
        "✓ product {} work centres ready: {}",
        line.meta.id,
        work_centers.len()
    );

    Ok(())
}

/// Create active product-line BOMs in build order (idempotent via already_exists).
async fn ensure_active_product_line_boms(
    ctx: &TestContext,
    inv: &serde_json::Value,
) -> Result<(), String> {
    let line = product_line::active();
    let boms = product_line::expand_boms(&line);
    let build_order = product_line::build_order(&line);
    let sku_uuid = inventory_uuid_map(inv)?;
    let mut bom_uuid_by_output: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut bom_count = 0usize;

    for sku in &build_order {
        let Some(bom) = boms.iter().find(|b| &b.output_sku == sku) else {
            continue;
        };
        let product_uuid = required_item_uuid(&sku_uuid, sku)?;
        let mut lines = Vec::new();
        for (idx, component) in bom.lines.iter().enumerate() {
            let component_uuid = required_item_uuid(&sku_uuid, &component.component_sku)?;
            // let scrap_factor = 1.0 + component.scrap_pct.unwrap_or(0.0) / 100.0;
            let scrap_factor = 1.0 + component.scrap_pct / 100.0;
            let mut line_payload = json!({
                "line_number": idx + 1,
                "component_item_uuid": component_uuid,
                // "quantity_per": format!("{:.6}", component.qty_per),
                "quantity_per": format!("{:.6}", component.quantity_per),
                "uom": "EA",
                "scrap_factor": format!("{scrap_factor:.6}"),
                "is_phantom": false
            });
            if let Some(child_bom_uuid) = bom_uuid_by_output.get(&component.component_sku) {
                line_payload["child_bom_uuid"] = json!(child_bom_uuid);
            }
            lines.push(line_payload);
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
                        "description": format!("Product-line BOM for {}", bom.output_sku),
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
            let bom_uuid = extract_uuid(&body, &["data", "header", "uuid"])
                .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
                .map_err(|e| e.to_string())?;
            bom_uuid_by_output.insert(bom.output_sku.clone(), bom_uuid.to_string());
            bom_count += 1;
            println!("✓ BOM {} created", bom.output_sku);
        } else if already_exists(s, &body) {
            println!("· BOM {} already exists", bom.output_sku);
            bom_count += 1;
        } else {
            return Err(format!("create BOM {}: {s} {body}", bom.output_sku));
        }
    }
    println!("✓ product-line BOMs ready count={bom_count}");
    Ok(())
}

/// Stock every SA in the active build order (before FG) into WH.
async fn stock_build_order_sas(
    ctx: &TestContext,
    inv: &serde_json::Value,
    warehouse_serial: i64,
    qty: &str,
    fg_sku: &str,
) -> Result<(), String> {
    let line = product_line::active();
    let build_order = product_line::build_order(&line);
    let sku_uuid = inventory_uuid_map(inv)?;
    for sku in &build_order {
        if sku == fg_sku || !sku.starts_with("SA-") {
            continue;
        }
        let product_uuid = required_item_uuid(&sku_uuid, sku)?;
        manufacture_into_warehouse(ctx, product_uuid, qty, warehouse_serial, sku)
            .await
            .map_err(|e| format!("stock subassembly {sku}: {e}"))?;
    }
    Ok(())
}

/// Ensure engine-product SAs exist in WH-RM before parent material issue.
// async fn ensure_pilot_sas_stocked(
//     ctx: &TestContext,
//     sa_ctrl: impl std::fmt::Display,
//     sa_prop: impl std::fmt::Display,
//     warehouse_serial: i64,
//     qty: &str,
// ) -> Result<(), String> {
//     manufacture_into_warehouse(ctx, sa_ctrl, qty, warehouse_serial, "SA-CTRL").await?;
//     manufacture_into_warehouse(ctx, sa_prop, qty, warehouse_serial, "SA-PROP").await?;
//     Ok(())
// }

#[tokio::test]
async fn manufacturing_flow() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    // Shared tenant: always force standard so gate tests cannot leak method
    {
        let (st, body) = ctx
            .client
            .put(
                "/api/manufacturing/costing-policy",
                serde_json::json!({ "costing_method": "standard" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(st.is_success(), "ensure standard costing: {st} {body}");
    }

    // Stage A: costing policy defaults to standard; timesheet + payroll both allowed
    {
        let (st, body) = ctx.client.get("/api/manufacturing/costing-policy").await?;
        assert!(st.is_success(), "costing-policy get: {st} {body}");
        let data = body.get("data").cloned().unwrap_or(body);
        let method = data
            .get("costing_method")
            .or_else(|| data.pointer("/policy/costing_method"))
            .and_then(|v| v.as_str());
        assert_eq!(method, Some("standard"), "default costing_method");
        assert_eq!(data.get("use_timesheet_actual").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(data.get("use_payroll_allocation").and_then(|v| v.as_bool()), Some(true));
        println!("✓ costing policy default standard (timesheet+payroll enabled)");
    }

    // ----- Inventory baseline: RMs from P2P + SA/FG shells from e2e_03 -----
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {inv}");

    let sku_uuid = inventory_uuid_map(&inv)?;
    let fg_sku = selected_fg();

	let rms = selected_rms();
	
	for rm in &rms {
	    let _ = find_item(&inv, rm.sku.as_str())?;
	}
	
	println!("✓ all {} RM/PKG SKUs present", rms.len());

    // Warehouse: from any known RM (same WH-RM from e2e_05)
    let anchor = find_item(&inv, selected_first_rm_sku().as_str())?;
    let warehouse_serial = anchor["warehouse_serial"]
        .as_i64()
        .or_else(|| anchor["warehouse_serial_id"].as_i64())
        .unwrap_or(1);

    // Subassembly + FG shells (created in e2e_03, qty 0 until this flow)
    let sa_ctrl =
        extract_uuid(find_item(&inv, selected_sa(0).as_str())?, &["uuid"]).map_err(|e| e.to_string())?;
    let sa_prop =
        extract_uuid(find_item(&inv, selected_sa(1).as_str())?, &["uuid"]).map_err(|e| e.to_string())?;
    let fg_uuid =
        extract_uuid(find_item(&inv, selected_fg().as_str())?, &["uuid"]).map_err(|e| e.to_string())?;
    println!("✓ SA-CTRL-CORE={sa_ctrl} SA-PROP-GROUND={sa_prop} FG={fg_uuid}");

    // =========================================================================
    // 1. Work centers (labor rate + allocation base for OH)
    // =========================================================================
    let line = product_line::active();
    let work_centers = product_line::expand_work_centers(&line);
    
    assert!(
        !work_centers.is_empty(),
        "active product line must define work centres"
    );
    let line = product_line::active();
    ensure_product_line_work_centers(&ctx, &line).await?;
    
    // for wc in &work_centers {
    //     let (s, body) = ctx
    //         .client
    //         .post(
    //             "/api/manufacturing/create/routing/workcenter",
    //             json!({
    //                 "code": wc.code,
    //                 "name": wc.name,
    //                 "labor_rate": format!(
    //                     "{:.4}",
    //                     wc.labor_rate_hr.unwrap_or(0.0)
    //                 ),
    //                 "allocation_base": "DirectLaborHours",
    //                 "department_code": wc.department.as_deref().unwrap_or("")
    //             }),
    //         )
    //         .await
    //         .map_err(|e| e.to_string())?;
    // 
    //     assert!(
    //         ok(s) || already_exists(s, &body),
    //         "work centre {} creation failed: {s} {body}",
    //         wc.code
    //     );
    // }

    // =========================================================================
    // 2. Routing header + operations (sequence on work centers) — FG only
    // =========================================================================
    
        // =========================================================================
        // 2. Product-line routings — every routing defined in the selected JSON
        // =========================================================================
        let routings = product_line::expand_routings(&line);
    
        assert!(
            !routings.is_empty(),
            "product {} must define routings",
            line.meta.id
        );
    
        let fg_routing = routings
            .iter()
            .find(|routing| routing.item_sku == fg_sku)
            .cloned()
            .ok_or_else(|| format!("no routing defined for selected FG {fg_sku}"))?;
    
        let mut routing_ready = 0usize;
    
        for routing in &routings {
            let product_uuid = required_item_uuid(&sku_uuid, &routing.item_sku)?;
    
            let routing_code = format!("RT-{}", routing.item_sku);
    
            let (s, body) = ctx
                .client
                .post(
                    "/api/manufacturing/create/routing/header",
                    json!({
                        "product_item_uuid": product_uuid,
                        "routing_code": routing_code,
                        "notes": format!(
                            "Product-line routing for {}",
                            routing.item_sku
                        ),
                        "version": "1",
                        "base_quantity": 1,
                        "effective_date": "2026-01-01",
                        "status": "active",
                        "is_default": true
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
    
            if already_exists(s, &body) {
                // Existing routing is retained; do not create duplicate operations.
                routing_ready += 1;
                println!("· routing {} already exists", routing.item_sku);
                continue;
            }
    
            assert!(
                ok(s),
                "routing header {} failed: {s} {body}",
                routing.item_sku
            );
    
            let routing_uuid =
                extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    
            for op in &routing.ops {
                let sequence = op["seq"]
                    .as_i64()
                    .or_else(|| op["sequence"].as_i64())
                    .unwrap_or(10);
    
                let work_center = op["wc"]
                    .as_str()
                    .or_else(|| op["work_center"].as_str())
                    .unwrap_or("");
    
                let minutes_per_unit = op["min_per_unit"]
                    .as_f64()
                    .or_else(|| op["run_time_minutes"].as_f64())
                    .unwrap_or(1.0);
    
                assert!(
                    !work_center.is_empty(),
                    "routing {} operation {sequence} has no work centre",
                    routing.item_sku
                );
    
                let (s, body) = ctx
                    .client
                    .post(
                        "/api/manufacturing/create/routing/operation",
                        json!({
                            "routing_uuid": routing_uuid,
                            "sequence": sequence,
                            "operation_name": format!(
                                "{work_center} seq{sequence}"
                            ),
                            "work_center": work_center,
                            "description": format!(
                                "{work_center} @ {minutes_per_unit:.3} min/unit"
                            ),
                            "setup_time_minutes": "0",
                            "run_time_minutes": format!("{minutes_per_unit}")
                        }),
                    )
                    .await
                    .map_err(|e| e.to_string())?;
    
                assert!(
                    ok(s) || already_exists(s, &body),
                    "routing {} operation {sequence} failed: {s} {body}",
                    routing.item_sku
                );
            }
    
            routing_ready += 1;
            println!("✓ routing {} ready", routing.item_sku);
        }
    
        assert_eq!(
            routing_ready,
            routings.len(),
            "not all product-line routings were prepared"
        );
    
        println!(
            "✓ product-line routings ready: {routing_ready}/{}",
            routings.len()
        );
    
//     let fg_routing = product_line::expand_routings(&line)
//         .into_iter()
//         .find(|routing| routing.item_sku == fg_sku)
//         .ok_or_else(|| format!("no routing defined for selected FG {fg_sku}"))?;
// 
//     let routing_code = format!("RT-{fg_sku}-v1");
//     let (s, body) = ctx
//         .client
//         .post(
//             "/api/manufacturing/create/routing/header",
//             json!({
//                 "product_item_uuid": fg_uuid,
//                 "routing_code": routing_code,
//                 "notes": format!("Product-line routing for {fg_sku}"),
//                 "version": "1",
//                 "base_quantity": 1,
//                 "effective_date": "2026-01-01",
//                 "status": "active",
//                 "is_default": true
//             }),
//         )
//         .await
//         .map_err(|e| e.to_string())?;
//     assert!(ok(s), "routing header: {s} {body}");
//     let routing_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
//     println!("✓ routing {routing_uuid}");
// 
//     let mut op_seqs = Vec::new();
//     for op in &fg_routing.ops {
//         let sequence = op["seq"]
//             .as_i64()
//             .or_else(|| op["sequence"].as_i64())
//             .unwrap_or(10);
//         let work_center = op["wc"]
//             .as_str()
//             .or_else(|| op["work_center"].as_str())
//             .unwrap_or("");
//         let minutes_per_unit = op["min_per_unit"]
//             .as_f64()
//             .or_else(|| op["run_time_minutes"].as_f64())
//             .unwrap_or(1.0);
//         assert!(
//             !work_center.is_empty(),
//             "routing operation {sequence} has no work centre"
//         );
//         let (s, body) = ctx
//             .client
//             .post(
//                 "/api/manufacturing/create/routing/operation",
//                 json!({
//                     "routing_uuid": routing_uuid,
//                     "sequence": sequence,
//                     "operation_name": format!("{work_center} seq{sequence}"),
//                     "work_center": work_center,
//                     "description": format!("{work_center} @ {minutes_per_unit:.3} min/unit"),
//                     "setup_time_minutes": "0",
//                     "run_time_minutes": format!("{minutes_per_unit}")
//                 }),
//             )
//             .await
//             .map_err(|e| e.to_string())?;
//         assert!(ok(s), "op {sequence} ({work_center}): {s} {body}");
//         op_seqs.push(sequence);
//     }
//     println!("✓ routing operations {op_seqs:?}");

    // =========================================================================
    // 3. Overhead rate (predetermined OH for the period)
    // =========================================================================
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/overhead-rate",
            json!({
                "period_start": "2026-01-01",
                "period_end": "2026-12-31",
                "allocation_base": "DirectLaborHours",
                "estimated_overhead": "12000000",  // budgeted MOH
                "estimated_base": "800",           // budgeted labor hours
                "department_code": "Production",
                "is_active": true
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "overhead rate: {s} {body}");
    println!("✓ overhead rate LABOR_HOURS");

    // =========================================================================
    // 4. Multi-level BOM
    //    Level 1 (subassemblies) → Level 0 (FG)
    //    explode_bom + production_order_materials already recurse to leaves.
    // =========================================================================
    let boms = product_line::expand_boms(&line);
    let build_order = product_line::build_order(&line);
    
    let mut bom_uuid_by_output: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    
    let mut bom_count = 0usize;
    
    for bom in boms
        .iter()
        .filter(|bom| build_order.contains(&bom.output_sku))
    {
        let product_uuid = required_item_uuid(&sku_uuid, &bom.output_sku)?;
    
        let mut lines = Vec::new();
    
        for (index, component) in bom.lines.iter().enumerate() {
            let component_uuid =
                required_item_uuid(&sku_uuid, &component.component_sku)?;
    
            let scrap_factor = 1.0 + component.scrap_pct / 100.0;
    
            let mut line_payload = json!({
                "line_number": index + 1,
                "component_item_uuid": component_uuid,
                "quantity_per": format!("{}", component.quantity_per),
                "uom": "EA",
                "scrap_factor": format!("{scrap_factor:.6}"),
                "is_phantom": false
            });
    
            if let Some(child_bom_uuid) =
                bom_uuid_by_output.get(&component.component_sku)
            {
                line_payload["child_bom_uuid"] = json!(child_bom_uuid);
            }
    
            lines.push(line_payload);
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
                        "description": format!(
                            "Product-line BOM for {}",
                            bom.output_sku
                        ),
                        "revision": "1",
                        "is_default": true,
                        "is_active": true
                    },
                    "lines": lines
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
    
        assert!(
            ok(s),
            "create BOM {}: {s} {body}",
            bom.output_sku
        );
    
        let bom_uuid = extract_uuid(&body, &["data", "header", "uuid"])
            .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
            .map_err(|e| e.to_string())?;
    
        bom_uuid_by_output.insert(bom.output_sku.clone(), bom_uuid.to_string());
        bom_count += 1;
    
        println!("✓ BOM {} created", bom.output_sku);
    }
    
    assert_eq!(
        bom_count,
        build_order.len(),
        "not every BOM in the selected build order was created"
    );
    
    println!("✓ {} product-line BOMs created", bom_count);

    // =========================================================================
    // 5. Production order (material requirements explode to leaves via explode_bom)
    // =========================================================================
    let order_no = format!("PO-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "10",
                "start_date": "2026-01-15",
                "expected_completion_date": "2026-01-25"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create production order: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ production order {order_no} uuid={po_uuid}");

    // Stocked SA default: manufacture subassemblies into WH-RM before parent issue
    // ensure_pilot_sas_stocked(&ctx, &sa_ctrl, &sa_prop, warehouse_serial, "10")
    //     .await
    //     .map_err(|e| e.to_string())?;
    for sku in &build_order {
        if sku == &fg_sku || !sku.starts_with("SA-") {
            continue;
        }
    
        let product_uuid = required_item_uuid(&sku_uuid, sku)?;
    
        manufacture_into_warehouse(
            &ctx,
            product_uuid,
            "10",
            warehouse_serial,
            sku,
        )
        .await
        .map_err(|e| format!("stock subassembly {sku}: {e}"))?;
    }

    // =========================================================================
    // 6. Bulk issue materials (BOM explode → Dr WIP / Cr RM on leaves only)
    // =========================================================================
    // Account codes resolved server-side from account roles (no client UUID bag).
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue materials: {s} {body}");
    // Bulk issue returns material lines — remaining should be 0 after full issue
    if let Some(arr) = body["data"].as_array() {
        assert!(!arr.is_empty(), "expected material issue result rows");
        for row in arr {
            let rem = dec(&row["remaining_qty"]);
            assert_approx(rem, 0.0, 0.001, "remaining after full issue");
        }
        println!("✓ materials issued; {} lines fully issued", arr.len());
    } else {
        println!("✓ materials issued to WIP (multi-level leaves)");
    }

    // Re-issue should not silently double-post: remaining is 0 → no materials or error
    let (s2, body2) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(
        !ok(s2)
            || body2["data"]
                .as_array()
                .map(|a| a.is_empty())
                .unwrap_or(true),
        "second full issue should fail or issue nothing, got {s2} {body2}"
    );
    println!("✓ repeat full issue rejected or no-op");

    // =========================================================================
    // 7–8. Apply DL + predetermined OH — expectations from active fixture routing
    // =========================================================================
    let rate_map = labor_rate_map(&work_centers);
    let expected_applied_labor =
        expected_applied_labor_from_routing(&fg_routing.ops, &rate_map, 10.0);
    let expected_routing_hours = expected_routing_hours(&fg_routing.ops, 10.0);
    // OH rate from the period rate created above: 12_000_000 / 800 = 15_000 per hour
    let expected_applied_oh = expected_routing_hours * 15_000.0;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({
                "production_order_uuid": po_uuid,
                "reference": format!("DL-{fg_sku}-10")
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "apply direct labor: {s} {body}");
    let labor_amt = dec(&body["data"]["amount"]);
    if labor_amt > 0.0 {
        assert_approx(labor_amt, expected_applied_labor, 1.0, "applied direct labour");
        println!("✓ direct labor applied amount={labor_amt} (expected {expected_applied_labor:.4})");
    } else {
        println!("✓ direct labor applied (amount not in response body)");
    }

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/overhead/applied",
            json!({
                "production_order": order_no,
                "allocation_base": "DirectLaborHours"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "apply overhead: {s} {body}");
    let oh_amt = dec(&body["data"]["amount"]);
    if oh_amt > 0.0 {
        assert_approx(oh_amt, expected_applied_oh, 1.0, "applied overhead from routing hours");
        println!("✓ applied overhead amount={oh_amt} (expected {expected_applied_oh:.4})");
    } else {
        println!("✓ applied overhead (predetermined)");
    }

    // =========================================================================
    // 9. Actual overhead 140000 (over-applied vs 112500 routing OH)
    // =========================================================================
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/overhead/actual",
            json!({
                "production_order_uuid": po_uuid,
                "base_amount": "140000",
                "allocation_base": "DirectLaborHours",
                "reference": "ACT-OH-JAN-UTILITIES"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "actual overhead: {s} {body}");
    println!("✓ actual overhead recognized 140000");

    // =========================================================================
    // 9b. Start production + seed operations (Stage 6)
    // =========================================================================
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/start-production",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "start production: {s} {body}");
    assert_eq!(
        body["data"]["status"].as_str().unwrap_or(""),
        "In Progress",
        "order must be In Progress before complete"
    );
    // Spec pin (Stage 3)
    assert!(
        body["data"]["bom_header_uuid"].as_str().is_some()
            || body["data"].get("bom_header_uuid").is_some(),
        "order should pin bom_header_uuid: {body}"
    );
    println!("✓ production started (In Progress) with BOM/routing pin");

    let (s, ops) = ctx
        .client
        .get(&format!("/api/manufacturing/operation/list/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list operations: {s} {ops}");
    let op_rows = ops["data"].as_array().cloned().unwrap_or_default();
    assert!(
        op_rows.len() >= 2,
        "expected ≥2 operation executions from routing, got {}",
        op_rows.len()
    );
    println!("✓ operation executions n={}", op_rows.len());

    // =========================================================================
    // 10. Reject over-complete, then complete full qty
    // =========================================================================
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po_uuid,
                "completed_quantity": "99"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(!ok(s), "over-complete must fail, got {s} {body}");
    println!("✓ over-complete rejected");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po_uuid,
                "completed_quantity": "10"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "complete production: {s} {body}");
    let status = body["data"]["status"].as_str().unwrap_or("");
    assert_eq!(status, "Completed", "expected Completed, got {status}");
    let qty_done = dec(&body["data"]["quantity_completed"]);
    assert_approx(qty_done, 10.0, 0.001, "quantity_completed");
    println!("✓ production completed → FG qty=10");

    // FG inventory should show finished goods on hand
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv after complete: {s}");
    let fg_uuid_str = fg_uuid.to_string();
    if let Some(fg) = inv["data"].as_array().and_then(|a| {
        a.iter().find(|i| {
            i["sku"].as_str() == Some(&selected_fg())
                || i["uuid"].as_str() == Some(fg_uuid_str.as_str())
        })
    }) {
        let q = dec(fg
            .get("quantity_on_hand")
            .unwrap_or(&fg["quantity"].clone()));
        // quantity field names vary; only assert if present
        if q > 0.0 {
            assert!(q >= 10.0 - 0.01, "FG on hand expected ≥10, got {q}");
            println!("✓ FG inventory on hand ≥ 10 ({q})");
        }
    }

    // =========================================================================
    // 11. Trial balance (balanced ≠ correct unit cost, but required)
    // =========================================================================
    ctx.assert_trial_balance_ok("2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after manufacturing");

    ctx.save_state().map_err(|e| e.to_string())?;
    println!(
        "✅ manufacturing_flow + Stage 7 cert checks OK for {}",
        ctx.company_name
    );
    Ok(())
}

/// Stage 7: partial completion + operation execution + scrap path
#[tokio::test]
async fn manufacturing_partial_ops_cert() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let mut ctx = TestContext::from_saved_state().await?;

    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;

    // Issue from RM warehouse (WH-RM serial=1), not FG warehouse
    let warehouse_serial = inv["data"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|w| w["code"].as_str() == Some("WH-RM"))
                .and_then(|w| w["serial_id"].as_i64())
        })
        .or_else(|| {
            // warehouses may be separate list
            None
        });
    let (s, whs) = ctx
        .client
        .get("/api/inventory/list/warehouses")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list warehouses: {s}");
    let warehouse_serial = warehouse_serial
        .or_else(|| {
            whs["data"].as_array().and_then(|a| {
                a.iter()
                    .find(|w| w["code"].as_str() == Some("WH-RM"))
                    .and_then(|w| w["serial_id"].as_i64())
            })
        })
        .unwrap_or(1);

    // manufacturing_flow already consumed stock for qty 10 — restock RMs for qty 4
    if ctx.vendors.is_empty() {
        let _ = ctx.seed_trading_partners().await;
    }
    let vendor_uuid = *ctx
        .vendors
        .values()
        .next()
        .ok_or("need a vendor — run e2e_02 first")?;
    let rows = inv["data"]
        .as_array()
        .ok_or("inventory data not an array")?;
    let mut bill_items = Vec::new();
    // for rm in product_line::purchasable_rms(&product_line::engine()) {
    for rm in selected_rms(){
        let row = rows
            .iter()
            .find(|i| i["sku"].as_str() == Some(rm.sku.as_str()))
            .ok_or_else(|| format!("sku {} missing", rm.sku))?;
        let stock_item_id = row["serial_id"]
            .as_i64()
            .ok_or_else(|| format!("serial_id missing for {}", rm.sku))?;
        // Enough for 4 finished units with headroom (same pack sizes as P2P is fine)
        bill_items.push(json!({
            "stock_item_id": stock_item_id,
            "description": rm.name,
            "quantity": rm.qty_buy,
            "unit_price": rm.unit_price,
            "tax_rate": "18"
        }));
    }
    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/create/purchase",
            json!({
                "bill_number": format!("BILL-PART-{}", chrono::Utc::now().timestamp_millis()),
                "vendor_uuid": vendor_uuid,
                "bill_date": "2026-02-01",
                "due_date": "2026-02-28",
                "reference": "RESTOCK-FOR-PARTIAL-PO",
                "settlement_type": "credit",
                "payment_status": "unpaid",
                "items": bill_items
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "restock create purchase: {s} {body}");
    let bill_serial = body["data"]["serial_id"]
        .as_i64()
        .ok_or("bill serial_id missing")?;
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
    assert!(ok(s), "restock post purchase: {s} {body}");
    println!("✓ RM restocked for partial PO");

    let order_no = format!("PO-PART-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "4",
                "start_date": "2026-02-01",
                "expected_completion_date": "2026-02-10"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create partial PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    stock_build_order_sas(&ctx, &inv, warehouse_serial, "4", &fg_sku)
        .await
        .map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue materials partial PO: {s} {body}");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/start-production",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "start partial PO: {s} {body}");

    let (s, ops) = ctx
        .client
        .get(&format!("/api/manufacturing/operation/list/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list ops: {s} {ops}");
    let op_rows = ops["data"].as_array().cloned().unwrap_or_default();
    if let Some(first) = op_rows.first() {
        let exec_uuid = extract_uuid(first, &["uuid"]).map_err(|e| e.to_string())?;
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/operation/start",
                json!({ "execution_uuid": exec_uuid, "qty_started": "4" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "start op: {s} {body}");
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/operation/complete",
                json!({
                    "execution_uuid": exec_uuid,
                    "qty_completed": "3",
                    "qty_scrapped": "1",
                    "run_minutes_actual": "90",
                    "setup_minutes_actual": "15"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "complete op: {s} {body}");
        assert_eq!(body["data"]["status"].as_str().unwrap_or(""), "Completed");
        println!("✓ operation completed with scrap");
    } else {
        println!("! no operations seeded — ensure routing exists for FG");
    }

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/scrap-rework",
            json!({
                "production_order_uuid": po_uuid,
                "event_type": "Rework",
                "quantity": "1",
                "reason_code": "WIRE",
                "reason_text": "Harness rework"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "scrap-rework: {s} {body}");
    println!("✓ rework event recorded");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/quality-inspection",
            json!({
                "production_order_uuid": po_uuid,
                "qty_inspected": "3",
                "qty_passed": "3",
                "qty_failed": "0",
                "result": "Pass",
                "inspection_type": "Final"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "QC: {s} {body}");
    println!("✓ final QC pass");

    // Partial complete 2 of 4
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po_uuid,
                "completed_quantity": "2"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "partial complete: {s} {body}");
    let st = body["data"]["status"].as_str().unwrap_or("");
    assert_eq!(
        st, "In Progress",
        "partial complete should leave In Progress, got {st}"
    );
    assert_approx(
        dec(&body["data"]["quantity_completed"]),
        2.0,
        0.001,
        "partial qty",
    );
    println!("✓ partial completion 2/4 still In Progress");

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ manufacturing_partial_ops_cert OK");
    Ok(())
}

/// Stage labour: actual timesheet path vs routing-applied labour
#[tokio::test]
async fn manufacturing_labour_actual_path() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    // Shared tenant: always force standard so gate tests cannot leak method
    {
        let (st, body) = ctx
            .client
            .put(
                "/api/manufacturing/costing-policy",
                serde_json::json!({ "costing_method": "standard" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(st.is_success(), "ensure standard costing: {st} {body}");
    }

    // Employees from workforce
    let (s, emps) = ctx
        .client
        .get("/api/workforce/list/employees")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list employees: {s}");
    let emp_rows = emps["data"].as_array().cloned().unwrap_or_default();
    assert!(
        emp_rows.len() >= 2,
        "need ≥2 employees for team timesheet — run e2e_02 first"
    );

    // FG product + open or any production order
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;

    let order_no = format!("PO-LAB-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "2",
                "start_date": "2026-02-15",
                "expected_completion_date": "2026-02-20"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create labour PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    // Actual rate for ASSY category (seeded in migration)
    let (s, cats) = ctx
        .client
        .get("/api/manufacturing/labour/categories")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "labour categories: {s} {cats}");
    let cat_uuid = cats["data"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|c| c["code"].as_str() == Some("ASSY"))
                .and_then(|c| c["uuid"].as_str())
        })
        .map(|s| s.to_string());

    if let Some(ref cu) = cat_uuid {
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/labour/rates",
                json!({
                    "labour_category_uuid": cu,
                    "rate_kind": "Actual",
                    "hourly_rate": "15000",
                    "effective_from": "2026-01-01"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            ok(s) || already_exists(s, &body),
            "create actual rate: {s} {body}"
        );
        println!("✓ Actual ASSY rate 15000");
    }

    let (s, emps) = ctx
        .client
        .get("/api/workforce/list/employees")
        .await
        .map_err(|e| e.to_string())?;
    
    assert!(ok(s), "employees: {s} {emps}");
    
    let emp_rows = emps["data"].as_array().cloned().unwrap_or_default();
    
    assert!(emp_rows.len() >= 2, "need at least two employees");
    
    let emp1 = extract_uuid(&emp_rows[0], &["uuid"])
        .map_err(|e| e.to_string())?;
    
    let emp2 = extract_uuid(&emp_rows[1], &["uuid"])
        .map_err(|e| e.to_string())?;

    // Team timesheet: 2 employees × 4 hours Direct on this order
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/team",
            json!({
                "employee_uuids": [emp1, emp2],
                "work_date": "2026-02-16",
                "hours": "4",
                "activity_type": "Direct",
                "production_order_uuid": po_uuid,
                "work_center_code": "WC-ASSY",
                "labour_category_uuid": cat_uuid,
                "memo": "e2e team assembly"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "team timesheet: {s} {body}");
    let entries = body["data"].as_array().cloned().unwrap_or_default();
    assert_eq!(entries.len(), 2, "expected 2 team entries");
    let entry_ids: Vec<_> = entries
        .iter()
        .filter_map(|e| e["uuid"].as_str().map(|s| s.to_string()))
        .collect();
    println!("✓ team timesheet n={}", entry_ids.len());

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/bulk-submit",
            json!({ "entry_uuids": entry_ids }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "bulk submit: {s} {body}");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/bulk-approve",
            json!({ "entry_uuids": entry_ids }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "bulk approve: {s} {body}");
    println!("✓ bulk submit + approve");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/bulk-post",
            json!({ "entry_uuids": entry_ids }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "bulk post: {s} {body}");
    println!("✓ bulk post → ActualLabor");

    // Attendance for recon
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/attendance/upsert",
            json!({
                "employee_uuid": emp1,
                "work_date": "2026-02-16",
                "status": "Present",
                "hours_present": "8"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "attendance: {s} {body}");

    let (s, recon) = ctx
        .client
        .get("/api/manufacturing/labour/reconcile")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "reconcile: {s} {recon}");
    println!("✓ attendance vs timesheet reconcile");

    let (s, var) = ctx
        .client
        .post(
            &format!("/api/manufacturing/labour/variances/{po_uuid}"),
            json!({}),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "variances: {s} {var}");
    let actual_hours = dec(var["data"].get("actual_hours").unwrap_or(&json!(0)));
    assert!(
        actual_hours >= 7.9,
        "expected ~8 actual hours from 2×4 team entry, got {actual_hours}"
    );
    println!("✓ labour variance actual_hours={actual_hours}");

    let (s, sum) = ctx
        .client
        .get(&format!("/api/manufacturing/labour/summary/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "labour summary: {s} {sum}");
    let actual_lab = dec(sum["data"].get("actual_labour").unwrap_or(&json!(0)));
    // 2 employees × 4h × 15000 = 120_000
    assert_approx(actual_lab, 120_000.0, 1.0, "actual_labour from timesheets");
    let applied_lab = dec(sum["data"].get("applied_labour").unwrap_or(&json!(0)));
    assert_approx(
        applied_lab,
        0.0,
        0.01,
        "applied_labour on timesheet-only PO",
    );
    println!("✓ labour summary actual_labour={actual_lab} applied_labour={applied_lab}");
    // Authoritative actual present; variance cost = actual - applied (= 120000 - 0)
    let cost_var = dec(sum["data"]
        .get("labour_cost_variance")
        .unwrap_or(&json!(actual_lab)));
    assert_approx(
        cost_var,
        120_000.0,
        1.0,
        "labour_cost_variance timesheet-only",
    );

    let (s, prod) = ctx
        .client
        .get(&format!(
            "/api/manufacturing/labour/report/productivity/{po_uuid}"
        ))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "productivity: {s} {prod}");
    println!("✓ productivity report");

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ manufacturing_labour_actual_path OK");
    Ok(())
}

/// Missing actual must not invent a favourable labour variance on a completed order
/// that only has routing-applied DirectLabor.
#[tokio::test]
async fn manufacturing_labour_std_only_no_false_actual() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    // Shared tenant: always force standard so gate tests cannot leak method
    {
        let (st, body) = ctx
            .client
            .put(
                "/api/manufacturing/costing-policy",
                serde_json::json!({ "costing_method": "standard" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(st.is_success(), "ensure standard costing: {st} {body}");
    }

    // Re-use FG and create PO, apply routing labour only, complete — no timesheets
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;

    let order_no = format!("PO-STD-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "1",
                "start_date": "2026-02-01",
                "expected_completion_date": "2026-02-05"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "apply labor: {s} {body}");

    let (s, sum) = ctx
        .client
        .get(&format!("/api/manufacturing/labour/summary/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "summary: {s} {sum}");
    let applied = dec(sum["data"].get("applied_labour").unwrap_or(&json!(0)));
    let actual = dec(sum["data"].get("actual_labour").unwrap_or(&json!(0)));
    assert!(
        applied > 0.0,
        "expected applied labour from routing, got {applied}"
    );
    assert_approx(
        actual,
        0.0,
        0.01,
        "no timesheet/payroll → actual must be 0, not invented",
    );
    println!("✓ std-only applied={applied} actual={actual} (no false actual)");
    Ok(())
}

/// Standard applied + actual timesheet on the SAME order — exact variance.
/// Applied (routing qty 10) = 120,750; actual = 9h × 15,000 = 135,000; variance = +14,250 U.
#[tokio::test]
async fn manufacturing_labour_std_plus_actual_cert() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    // Shared tenant: always force standard so gate tests cannot leak method
    {
        let (st, body) = ctx
            .client
            .put(
                "/api/manufacturing/costing-policy",
                serde_json::json!({ "costing_method": "standard" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(st.is_success(), "ensure standard costing: {st} {body}");
    }

    let (s, emps) = ctx
        .client
        .get("/api/workforce/list/employees")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list employees: {s}");
    let emp_rows = emps["data"].as_array().cloned().unwrap_or_default();
    assert!(emp_rows.len() >= 1, "need an employee");
    let emp1 = extract_uuid(&emp_rows[0], &["uuid"]).map_err(|e| e.to_string())?;

    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;

    let order_no = format!("PO-STD-ACT-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "10",
                "start_date": "2026-02-10",
                "expected_completion_date": "2026-02-20"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    let line = product_line::active();
    let work_centers = product_line::expand_work_centers(&line);
    let rate_map = labor_rate_map(&work_centers);
    let fg_routing = product_line::expand_routings(&line)
        .into_iter()
        .find(|r| r.item_sku == fg_sku)
        .ok_or_else(|| format!("no routing for {fg_sku}"))?;
    let expected_applied =
        expected_applied_labor_from_routing(&fg_routing.ops, &rate_map, 10.0);

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "apply labor: {s} {body}");

    let (s, sum0) = ctx
        .client
        .get(&format!("/api/manufacturing/labour/summary/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "summary after apply: {s} {sum0}");
    let applied = dec(sum0["data"].get("applied_labour").unwrap_or(&json!(0)));
    assert_approx(applied, expected_applied, 1.0, "applied labour qty10 routing");
    println!("✓ applied labour={applied}");

    let (s, cats) = ctx
        .client
        .get("/api/manufacturing/labour/categories")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "categories: {s}");
    let cat_uuid = cats["data"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|c| c["code"].as_str() == Some("ASSY"))
                .and_then(|c| c["uuid"].as_str())
        })
        .map(|s| s.to_string());

    if let Some(ref cu) = cat_uuid {
        let _ = ctx
            .client
            .post(
                "/api/manufacturing/labour/rates",
                json!({
                    "labour_category_uuid": cu,
                    "rate_kind": "Actual",
                    "hourly_rate": "15000",
                    "effective_from": "2026-01-01"
                }),
            )
            .await;
    }

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/team",
            json!({
                "employee_uuids": [emp1],
                "work_date": "2026-02-12",
                "hours": "9",
                "activity_type": "Direct",
                "production_order_uuid": po_uuid,
                "work_center_code": "WC-ASSY",
                "labour_category_uuid": cat_uuid,
                "memo": "std+actual cert 9h"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "timesheet: {s} {body}");
    let entries = body["data"].as_array().cloned().unwrap_or_default();
    let entry_ids: Vec<_> = entries
        .iter()
        .filter_map(|e| e["uuid"].as_str().map(|s| s.to_string()))
        .collect();
    assert!(!entry_ids.is_empty(), "expected timesheet entry");

    for path in [
        "/api/manufacturing/timesheet/bulk-submit",
        "/api/manufacturing/timesheet/bulk-approve",
        "/api/manufacturing/timesheet/bulk-post",
    ] {
        let (s, body) = ctx
            .client
            .post(path, json!({ "entry_uuids": entry_ids }))
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "{path}: {s} {body}");
    }
    println!("✓ actual labour posted 9h × 15000 = 135000");

    let (s, sum) = ctx
        .client
        .get(&format!("/api/manufacturing/labour/summary/{po_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "summary: {s} {sum}");
    let applied = dec(sum["data"].get("applied_labour").unwrap_or(&json!(0)));
    let actual = dec(sum["data"].get("actual_labour").unwrap_or(&json!(0)));
    let cost_var = dec(sum["data"].get("labour_cost_variance").unwrap_or(&json!(0)));
    assert_approx(applied, expected_applied, 1.0, "applied still from routing");
    assert_approx(actual, 135_000.0, 1.0, "actual 9h×15k");
    let expected_var = 135_000.0 - expected_applied;
    assert_approx(cost_var, expected_var, 1.0, "labour variance actual-std");
    println!("✓ std+actual applied={applied} actual={actual} variance={cost_var}");

    let (s, var) = ctx
        .client
        .post(
            &format!("/api/manufacturing/labour/variances/{po_uuid}"),
            json!({}),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "compute variances: {s} {var}");
    let act_h = dec(var["data"].get("actual_hours").unwrap_or(&json!(0)));
    assert_approx(act_h, 9.0, 0.05, "variance actual_hours");
    println!("✓ labour variance rows actual_hours={act_h}");

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ manufacturing_labour_std_plus_actual_cert OK");
    Ok(())
}

/// 4-level BOM volume: RM-BULK → MOD-PWR → CMP-DEEP → FG-DEEP-VOLUME.
/// Proves explode_bom + bulk issue across ≥40 leaf lines without changing engine-product certs.
#[tokio::test]
async fn manufacturing_deep_bom_volume() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    // Shared tenant: always force standard so gate tests cannot leak method
    {
        let (st, body) = ctx
            .client
            .put(
                "/api/manufacturing/costing-policy",
                serde_json::json!({ "costing_method": "standard" }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(st.is_success(), "ensure standard costing: {st} {body}");
    }

    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    let rows = inv["data"].as_array().cloned().unwrap_or_default();

    let mut bulk_rms: Vec<(String, String)> = Vec::new();
    for i in 1..=(fixtures::SCALE_MFG_MODULES * fixtures::SCALE_MFG_LEAVES_PER_MODULE) {
        let sku = format!("RM-BULK-{i:03}");
        if let Some(row) = rows.iter().find(|r| r["sku"].as_str() == Some(&sku)) {
            let u = extract_uuid(row, &["uuid"]).map_err(|e| e.to_string())?;
            bulk_rms.push((sku, u.to_string()));
        }
    }
    assert!(
        bulk_rms.len() >= fixtures::SCALE_MFG_MODULES * fixtures::SCALE_MFG_LEAVES_PER_MODULE,
        "need bulk RMs from e2e_03 scale seed, got {}",
        bulk_rms.len()
    );

    let mut modules: Vec<(String, String)> = Vec::new();
    for i in 1..=fixtures::SCALE_MFG_MODULES {
        let sku = format!("MOD-PWR-{i:02}");
        if let Some(row) = rows.iter().find(|r| r["sku"].as_str() == Some(&sku)) {
            let u = extract_uuid(row, &["uuid"]).map_err(|e| e.to_string())?;
            modules.push((sku, u.to_string()));
        }
    }
    assert_eq!(
        modules.len(),
        fixtures::SCALE_MFG_MODULES,
        "need modules from e2e_03"
    );

    // Self-contained: deep_bom may run before manufacturing_flow alphabetically
    // for (code, name, rate, base) in [
    //     ("WC-ASSY", "Assembly Bench", "15000", "DirectLaborHours"),
    //     ("WC-FINISH", "Finishing Station", "12000", "MachineHours"),
    //     ("WC-VOL-03", "Volume Cell 3", "10000", "DirectLaborHours"),
    //     ("WC-VOL-04", "Volume Cell 4", "10000", "DirectLaborHours"),
    //     ("WC-VOL-05", "Volume Cell 5", "10000", "DirectLaborHours"),
    //     ("WC-VOL-06", "Volume Cell 6", "10000", "DirectLaborHours"),
    // ] {
    //     let (s, body) = ctx
    //         .client
    //         .post(
    //             "/api/manufacturing/create/routing/workcenter",
    //             json!({
    //                 "code": code,
    //                 "name": name,
    //                 "labor_rate": rate,
    //                 "allocation_base": base,
    //                 "department_code": "Production"
    //             }),
    //         )
    //         .await
    //         .map_err(|e| e.to_string())?;
    //     // 409/400 if manufacturing_flow already created ASSY/FINISH
    //     assert!(
    //         ok(s) || s.as_u16() == 409 || s.as_u16() == 400,
    //         "wc {code}: {s} {body}"
    //     );
    // }
    // println!(
    //     "✓ work centres ASSY/FINISH + volume toward {}",
    //     fixtures::SCALE_MFG_WORK_CENTERS
    // );

    // Work centres come exclusively from the active product-line JSON.
    let line = product_line::active();
    ensure_product_line_work_centers(&ctx, &line).await?;

    let mut module_bom_uuids: Vec<String> = Vec::new();
    for (mi, (mod_sku, mod_uuid)) in modules.iter().enumerate() {
        let start = mi * fixtures::SCALE_MFG_LEAVES_PER_MODULE;
        let leaf_slice = &bulk_rms[start..start + fixtures::SCALE_MFG_LEAVES_PER_MODULE];
        let lines: Vec<_> = leaf_slice
            .iter()
            .enumerate()
            .map(|(li, (_sku, uuid))| {
                json!({
                    "line_number": li + 1,
                    "component_item_uuid": uuid,
                    "quantity_per": "1",
                    "uom": "pc",
                    "scrap_factor": "1.0",
                    "is_phantom": false
                })
            })
            .collect();
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/bom",
                json!({
                    "header": {
                        "bom_code": format!("BOM-{mod_sku}-v1"),
                        "product_item_uuid": mod_uuid,
                        "description": format!("Module BOM {mod_sku}"),
                        "revision": "1",
                        "is_default": true,
                        "is_active": true
                    },
                    "lines": lines
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "module BOM {mod_sku}: {s} {body}");
        let bom_u = extract_uuid(&body, &["data", "header", "uuid"])
            .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
            .map_err(|e| e.to_string())?;
        module_bom_uuids.push(bom_u.to_string());
    }
    println!("✓ L1 module BOMs n={}", module_bom_uuids.len());

    let mut component_uuids: Vec<String> = Vec::new();
    let mut component_bom_uuids: Vec<String> = Vec::new();
    for i in 1..=fixtures::SCALE_MFG_COMPONENTS {
        let sku = format!("CMP-DEEP-{i:02}");
        let row = rows
            .iter()
            .find(|r| r["sku"].as_str() == Some(sku.as_str()))
            .ok_or_else(|| format!("{sku} missing — run e2e_03"))?;
        let cmp_uuid = extract_uuid(row, &["uuid"]).map_err(|e| e.to_string())?;
        component_uuids.push(cmp_uuid.to_string());

        let m0 = &modules[(i - 1) * 2];
        let m1 = &modules[(i - 1) * 2 + 1];
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/bom",
                json!({
                    "header": {
                        "bom_code": format!("BOM-{sku}-v1"),
                        "product_item_uuid": cmp_uuid,
                        "description": format!("Component BOM {sku}"),
                        "revision": "1",
                        "is_default": true,
                        "is_active": true
                    },
                    "lines": [
                        {
                            "line_number": 1,
                            "component_item_uuid": m0.1,
                            "quantity_per": "1",
                            "uom": "pc",
                            "scrap_factor": "1.0",
                            "is_phantom": false
                        },
                        {
                            "line_number": 2,
                            "component_item_uuid": m1.1,
                            "quantity_per": "1",
                            "uom": "pc",
                            "scrap_factor": "1.0",
                            "is_phantom": false
                        }
                    ]
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "component BOM {sku}: {s} {body}");
        let bom_u = extract_uuid(&body, &["data", "header", "uuid"])
            .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
            .map_err(|e| e.to_string())?;
        component_bom_uuids.push(bom_u.to_string());
    }
    println!("✓ L2 component BOMs n={}", component_bom_uuids.len());

    let fg_row = rows
        .iter()
        .find(|r| r["sku"].as_str() == Some(fixtures::FG_DEEP_VOLUME))
        .ok_or("FG-DEEP-VOLUME missing — run e2e_03")?;
    let fg_uuid = extract_uuid(fg_row, &["uuid"]).map_err(|e| e.to_string())?;

    let fg_lines: Vec<_> = component_uuids
        .iter()
        .enumerate()
        .map(|(i, cu)| {
            json!({
                "line_number": i + 1,
                "component_item_uuid": cu,
                "quantity_per": "1",
                "uom": "pc",
                "scrap_factor": "1.0",
                "child_bom_uuid": component_bom_uuids[i],
                "is_phantom": false
            })
        })
        .collect();
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/bom",
            json!({
                "header": {
                    "bom_code": "BOM-FG-DEEP-VOLUME-v1",
                    "product_item_uuid": fg_uuid,
                    "description": "4-level deep volume FG",
                    "revision": "1",
                    "is_default": true,
                    "is_active": true
                },
                "lines": fg_lines
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "FG deep BOM: {s} {body}");
    
println!("✓ L3 FG-DEEP-VOLUME BOM");

    // Deep-volume stress SKU is not product-line pilot FG — local ASSY/FINISH routing.
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/routing/header",
            json!({
                "product_item_uuid": fg_uuid,
                "routing_code": "RT-FG-DEEP-VOLUME-v1",
                "notes": "Deep volume stress routing",
                "version": "1",
                "base_quantity": 1,
                "effective_date": "2026-01-01",
                "status": "active",
                "is_default": true
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "deep routing header: {s} {body}");
    let routing_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    for (seq, name, wc, run_min) in [
        (10, "Assemble deep modules", "WC-ASSY", "25"),
        (20, "Finish deep FG", "WC-FINISH", "15"),
    ] {
        let (s, body) = ctx
            .client
            .post(
                "/api/manufacturing/create/routing/operation",
                json!({
                    "routing_uuid": routing_uuid,
                    "sequence": seq,
                    "operation_name": name,
                    "work_center": wc,
                    "description": name,
                    "setup_time_minutes": "5",
                    "run_time_minutes": run_min
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "deep op {seq}: {s} {body}");
    }
    println!("✓ deep routing ops");

    let vendor_uuid = *ctx
        .vendors
        .values()
        .next()
        .ok_or("need vendor — run e2e_02")?;
    let (s, inv2) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv for serials: {s}");
    let inv_rows = inv2["data"].as_array().cloned().unwrap_or_default();
    let mut bill_items = Vec::new();
    for (sku, _uuid) in &bulk_rms {
        let row = inv_rows
            .iter()
            .find(|i| i["sku"].as_str() == Some(sku.as_str()))
            .ok_or_else(|| format!("missing {sku}"))?;
        let stock_item_id = row["serial_id"]
            .as_i64()
            .ok_or_else(|| format!("serial_id missing for {sku}"))?;
        bill_items.push(json!({
            "stock_item_id": stock_item_id,
            "description": sku,
            "quantity": "20",
            "unit_price": "10000",
            "tax_rate": "18"
        }));
    }
    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/create/purchase",
            json!({
                "bill_number": format!("BILL-DEEP-{}", chrono::Utc::now().timestamp_millis()),
                "vendor_uuid": vendor_uuid,
                "bill_date": "2026-02-01",
                "due_date": "2026-02-28",
                "reference": "PO-DEEP-BOM-RM",
                "settlement_type": "credit",
                "payment_status": "unpaid",
                "items": bill_items
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create deep purchase: {s} {body}");
    let bill_serial = body["data"]["serial_id"]
        .as_i64()
        .ok_or("bill serial_id missing")?;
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
    assert!(ok(s), "post deep purchase: {s} {body}");
    println!("✓ purchased {} bulk RM lines for deep BOM", bulk_rms.len());

    let order_no = format!("PO-DEEP-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "2",
                "start_date": "2026-02-05",
                "expected_completion_date": "2026-02-25"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create deep PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ deep PO {order_no}");

    // Non-phantom intermediates must exist in WH-RM before parent issue
    let wh = 1i64;
    for (i, (_sku, mod_uuid)) in modules.iter().enumerate() {
        manufacture_into_warehouse(&ctx, mod_uuid, "2", wh, &format!("MOD{}", i + 1))
            .await
            .map_err(|e| e.to_string())?;
    }
    for (i, cmp_uuid) in component_uuids.iter().enumerate() {
        manufacture_into_warehouse(&ctx, cmp_uuid, "2", wh, &format!("CMP{}", i + 1))
            .await
            .map_err(|e| e.to_string())?;
    }
    println!("✓ deep intermediates stocked (modules + components) into WH-RM");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": 1,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue deep materials: {s} {body}");
    let n_lines = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    // Non-phantom intermediates were stocked above, so issue posts top-level
    // component lines (CMPs), not exploded leaf RMs.
    let min_top = fixtures::SCALE_MFG_COMPONENTS;
    assert!(
        n_lines >= min_top,
        "expected ≥{min_top} top-level component issue lines (stocked non-phantom), got {n_lines}"
    );
    println!("✓ deep BOM issue lines={n_lines} (stocked multi-level top components)");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "apply labor deep: {s} {body}");
    println!("✓ deep routing labour applied");

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ manufacturing_deep_bom_volume OK — 4 levels, {n_lines} leaf issues");
    Ok(())
}

/// Stage B: under actual costing, predetermined OH and routing applied labour are rejected.
/// Does not create orders (policy is checked before repo). Always restores standard.
#[tokio::test]
async fn manufacturing_costing_method_gates() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ctx = TestContext::from_saved_state().await?;

    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "actual" }),
        )
        .await?;
    assert!(st.is_success(), "set actual: {st} {body}");
    let data = body.get("data").cloned().unwrap_or(body.clone());
    assert_eq!(data["costing_method"].as_str(), Some("actual"));

    // Dummy order id — service rejects on policy before looking up the order
    let dummy = "00000000-0000-4000-8000-000000000001";

    let (s, oh) = ctx
        .client
        .post(
            "/api/manufacturing/apply/overhead/applied",
            serde_json::json!({
                "production_order": dummy,
                "base_hours": "1",
                "allocation_base": "LABOR_HOURS"
            }),
        )
        .await?;
    let oh_txt = oh.to_string();
    assert_eq!(
        s.as_u16(),
        422,
        "applied OH under actual must be 422 Unprocessable, got {s} {oh}"
    );
    assert!(
        oh_txt.contains("actual costing") || oh_txt.contains("Predetermined"),
        "message should mention actual/predetermined: {oh}"
    );
    println!("✓ actual costing rejects predetermined OH (422)");

    let (s, dl) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            serde_json::json!({
                "production_order_uuid": dummy,
                "reference": "gate-test"
            }),
        )
        .await?;
    let dl_txt = dl.to_string();
    assert_eq!(
        s.as_u16(),
        422,
        "routing DL under actual must be 422 Unprocessable, got {s} {dl}"
    );
    assert!(
        dl_txt.contains("standard costing") || dl_txt.contains("Routing applied"),
        "message should mention standard/routing: {dl}"
    );
    println!("✓ actual costing rejects routing applied labour (422)");

    // Always restore — shared tenant state
    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "standard" }),
        )
        .await?;
    assert!(st.is_success(), "restore standard: {st} {body}");
    println!("✅ manufacturing_costing_method_gates OK");
    let _ = ctx.save_state();
    Ok(())
}


/// Stage C: under actual costing, complete transfers FG at accumulated actual cost
/// (materials + timesheet labour + recognized OH) without routing applied labour.
#[tokio::test]
async fn manufacturing_flow_actual_completion() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let mut ctx = TestContext::from_saved_state().await?;

    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "actual" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(st.is_success(), "set actual: {st} {body}");

    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    // let fg = find_item(&inv, "FG-CARGO-MULE")
    //     .map_err(|e| format!("{e} — run manufacturing_flow first"))?;
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;
    
    let anchor = find_item(&inv, selected_first_rm_sku().as_str()).map_err(|e| e.to_string())?;
    let warehouse_serial = anchor["warehouse_serial"]
        .as_i64()
        .or_else(|| anchor["warehouse_serial_id"].as_i64())
        .unwrap_or(1);

    // Restock RMs via credit purchase (qty 1 completion needs little stock)
    if ctx.vendors.is_empty() {
        let _ = ctx.seed_trading_partners().await;
    }
    if let Some(vendor_uuid) = ctx.vendors.values().next().copied() {
        let rows = inv["data"].as_array().cloned().unwrap_or_default();
        let mut bill_items = Vec::new();
        // for rm in product_line::purchasable_rms(&product_line::engine()) {
        for rm in selected_rms(){
            let Some(row) = rows.iter().find(|i| i["sku"].as_str() == Some(rm.sku.as_str())) else {
                continue;
            };
            let Some(stock_item_id) = row["serial_id"].as_i64() else {
                continue;
            };
            bill_items.push(json!({
                "stock_item_id": stock_item_id,
                "description": rm.name,
                "quantity": "5",
                "unit_price": rm.unit_price,
                "tax_rate": "18"
            }));
        }
        if !bill_items.is_empty() {
            let (s, body) = ctx
                .client
                .post(
                    "/api/procurement/create/purchase",
                    json!({
                        "bill_number": format!(
                            "BILL-ACT-{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_millis()
                        ),
                        "vendor_uuid": vendor_uuid,
                        "bill_date": "2026-03-01",
                        "due_date": "2026-03-31",
                        "reference": "RESTOCK-ACTUAL-COMPLETION",
                        "settlement_type": "credit",
                        "payment_status": "unpaid",
                        "items": bill_items
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
            if ok(s) {
                if let Some(bill_serial) = body["data"]["serial_id"].as_i64() {
                    let _ = ctx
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
                        .await;
                    println!("✓ RM restocked for actual completion");
                }
            }
        }
    }

    let (s, emps) = ctx
        .client
        .get("/api/workforce/list/employees")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "employees: {s}");
    let emp_rows = emps["data"].as_array().cloned().unwrap_or_default();
    assert!(emp_rows.len() >= 2, "need ≥2 employees");
    let emp1 = extract_uuid(&emp_rows[0], &["uuid"]).map_err(|e| e.to_string())?;
    let emp2 = extract_uuid(&emp_rows[1], &["uuid"]).map_err(|e| e.to_string())?;

    // Self-contained: may run before manufacturing_flow (alphabetical / parallel)
    ensure_active_product_line_boms(&ctx, &inv)
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ FG BOM ready for actual-completion PO");

    let order_no = format!(
        "PO-ACT-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "1",
                "start_date": "2026-03-01",
                "expected_completion_date": "2026-03-10"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ actual-path PO {po_uuid}");

    stock_build_order_sas(&ctx, &inv, warehouse_serial, "1", &fg_sku)
        .await
        .map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue materials: {s} {body}");
    println!("✓ materials issued under actual");

    let (s, dl) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po_uuid, "reference": "should-fail" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert_eq!(s.as_u16(), 422, "routing DL forbidden under actual: {s} {dl}");
    println!("✓ routing DL rejected 422 under actual");

    let (_s, cats) = ctx
        .client
        .get("/api/manufacturing/labour/categories")
        .await
        .map_err(|e| e.to_string())?;
    let cat_uuid = cats["data"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|c| c["code"].as_str() == Some("ASSY"))
                .and_then(|c| c["uuid"].as_str())
        })
        .map(|s| s.to_string());
    if let Some(ref cu) = cat_uuid {
        let _ = ctx
            .client
            .post(
                "/api/manufacturing/labour/rates",
                json!({
                    "labour_category_uuid": cu,
                    "rate_kind": "Actual",
                    "hourly_rate": "15000",
                    "effective_from": "2026-01-01"
                }),
            )
            .await;
    }

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/team",
            json!({
                "employee_uuids": [emp1, emp2],
                "work_date": "2026-03-02",
                "hours": "2",
                "activity_type": "Direct",
                "production_order_uuid": po_uuid,
                "work_center_code": "WC-ASSY",
                "labour_category_uuid": cat_uuid,
                "memo": "actual completion labour"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "team timesheet: {s} {body}");
    let entry_ids: Vec<_> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["uuid"].as_str().map(|s| s.to_string()))
        .collect();
    for path in [
        "/api/manufacturing/timesheet/bulk-submit",
        "/api/manufacturing/timesheet/bulk-approve",
        "/api/manufacturing/timesheet/bulk-post",
    ] {
        let (s, body) = ctx
            .client
            .post(path, json!({ "entry_uuids": entry_ids.clone() }))
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "{path}: {s} {body}");
    }
    println!("✓ timesheet actual labour posted");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/overhead/actual",
            json!({
                "production_order_uuid": po_uuid,
                "base_amount": "25000",
                "allocation_base": "DirectLaborHours",
                "reference": "actual-oh-completion"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "actual OH: {s} {body}");
    println!("✓ actual overhead recognized 25000");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/start-production",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "start: {s} {body}");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po_uuid,
                "completed_quantity": "1"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "complete under actual: {s} {body}");
    let status = body["data"]["status"].as_str().unwrap_or("");
    assert_eq!(status, "Completed", "order should be Completed, got {status}");
    println!("✓ actual-cost completion → Completed");

    let (s, var) = ctx
        .client
        .post(
            &format!("/api/manufacturing/labour/variances/{po_uuid}"),
            json!({}),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert_eq!(
        s.as_u16(),
        422,
        "std labour variances forbidden under actual: {s} {var}"
    );
    println!("✓ std labour variance API returns 422 under actual");

    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "standard" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(st.is_success(), "restore standard: {st} {body}");
    println!("✅ manufacturing_flow_actual_completion OK");
    let _ = ctx.save_state();
    Ok(())
}


/// Stage D: normal costing — actual materials/labour + predetermined OH; no std variances.
#[tokio::test]
async fn manufacturing_flow_normal_completion() -> E2eResult<()> {
    let _guard = e2e_mfg_lock().lock().unwrap_or_else(|e| e.into_inner());

    let mut ctx = TestContext::from_saved_state().await?;

    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "normal" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(st.is_success(), "set normal: {st} {body}");
    let data = body.get("data").cloned().unwrap_or(body.clone());
    let method = data
        .get("costing_method")
        .or_else(|| data.pointer("/policy/costing_method"))
        .and_then(|v| v.as_str());
    assert_eq!(method, Some("normal"));
    let rules = data.get("rules").cloned().unwrap_or(json!({}));
    assert_eq!(rules.get("predetermined_overhead").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(rules.get("routing_applied_labor").and_then(|v| v.as_bool()), Some(false));
    assert_eq!(rules.get("standard_variances").and_then(|v| v.as_bool()), Some(false));
    println!("✓ normal policy rules OK");

    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inv: {s}");
    // let fg = find_item(&inv, "FG-CARGO-MULE")
    //     .map_err(|e| format!("{e} — run inventory seed first"))?;
    let fg_sku = selected_fg();
    let fg = find_item(&inv, &fg_sku)?;
    let fg_uuid = extract_uuid(fg, &["uuid"]).map_err(|e| e.to_string())?;
    let anchor = find_item(&inv, selected_first_rm_sku().as_str()).map_err(|e| e.to_string())?;
    let warehouse_serial = anchor["warehouse_serial"]
        .as_i64()
        .or_else(|| anchor["warehouse_serial_id"].as_i64())
        .unwrap_or(1);

    if ctx.vendors.is_empty() {
        let _ = ctx.seed_trading_partners().await;
    }
    if let Some(vendor_uuid) = ctx.vendors.values().next().copied() {
        let rows = inv["data"].as_array().cloned().unwrap_or_default();
        let mut bill_items = Vec::new();
        // for rm in product_line::purchasable_rms(&product_line::engine()) {
        for rm in selected_rms(){
            let Some(row) = rows.iter().find(|i| i["sku"].as_str() == Some(rm.sku.as_str())) else {
                continue;
            };
            let Some(stock_item_id) = row["serial_id"].as_i64() else {
                continue;
            };
            bill_items.push(json!({
                "stock_item_id": stock_item_id,
                "description": rm.name,
                "quantity": "5",
                "unit_price": rm.unit_price,
                "tax_rate": "18"
            }));
        }
        if !bill_items.is_empty() {
            let (s, body) = ctx
                .client
                .post(
                    "/api/procurement/create/purchase",
                    json!({
                        "bill_number": format!(
                            "BILL-NRM-{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_millis()
                        ),
                        "vendor_uuid": vendor_uuid,
                        "bill_date": "2026-04-01",
                        "due_date": "2026-04-30",
                        "reference": "RESTOCK-NORMAL-COMPLETION",
                        "settlement_type": "credit",
                        "payment_status": "unpaid",
                        "items": bill_items
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
            if ok(s) {
                if let Some(bill_serial) = body["data"]["serial_id"].as_i64() {
                    let _ = ctx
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
                        .await;
                }
            }
        }
    }

    ensure_active_product_line_boms(&ctx, &inv)
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ FG BOM ready for normal-completion PO");

    let order_no = format!(
        "PO-NORMAL-{}",
        chrono::Utc::now().timestamp_millis()
    );

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/create/production-order",
            json!({
                "order_number": order_no,
                "product_item_uuid": fg_uuid,
                "quantity_ordered": "1",
                "start_date": "2026-04-01",
                "expected_completion_date": "2026-04-15"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create PO: {s} {body}");
    let po_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ normal-path PO {po_uuid}");

    stock_build_order_sas(&ctx, &inv, warehouse_serial, "1", &fg_sku)
        .await
        .map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/material",
            json!({
                "warehouse_serial_id": warehouse_serial,
                "production_order_uuid": po_uuid
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "issue materials: {s} {body}");

    let (s, dl) = ctx
        .client
        .post(
            "/api/manufacturing/apply/direct/labor",
            json!({ "production_order_uuid": po_uuid, "reference": "should-fail-normal" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert_eq!(s.as_u16(), 422, "routing DL forbidden under normal: {s} {dl}");
    println!("✓ routing DL rejected 422 under normal");

    let (_s, cats) = ctx
        .client
        .get("/api/manufacturing/labour/categories")
        .await
        .map_err(|e| e.to_string())?;
    let cat_uuid = cats["data"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|c| c["code"].as_str() == Some("ASSY"))
                .and_then(|c| c["uuid"].as_str())
        })
        .map(|s| s.to_string());

    let (s, emps) = ctx
        .client
        .get("/api/workforce/list/employees")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "employees: {s} {emps}");
    let emp_rows = emps["data"].as_array().cloned().unwrap_or_default();
    assert!(emp_rows.len() >= 2, "need at least two employees");
    let emp1 = extract_uuid(&emp_rows[0], &["uuid"]).map_err(|e| e.to_string())?;
    let emp2 = extract_uuid(&emp_rows[1], &["uuid"]).map_err(|e| e.to_string())?;

    if let Some(ref cu) = cat_uuid {
        let _ = ctx
            .client
            .post(
                "/api/manufacturing/labour/rates",
                json!({
                    "labour_category_uuid": cu,
                    "rate_kind": "Actual",
                    "hourly_rate": "15000",
                    "effective_from": "2026-01-01"
                }),
            )
            .await;
    }

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/timesheet/team",
            json!({
                "employee_uuids": [emp1, emp2],
                "work_date": "2026-04-02",
                "hours": "2",
                "activity_type": "Direct",
                "production_order_uuid": po_uuid,
                "work_center_code": "WC-ASSY",
                "labour_category_uuid": cat_uuid,
                "memo": "normal completion labour"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "team timesheet: {s} {body}");
    let entry_ids: Vec<_> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["uuid"].as_str().map(|s| s.to_string()))
        .collect();
    for path in [
        "/api/manufacturing/timesheet/bulk-submit",
        "/api/manufacturing/timesheet/bulk-approve",
        "/api/manufacturing/timesheet/bulk-post",
    ] {
        let (s, body) = ctx
            .client
            .post(path, json!({ "entry_uuids": entry_ids.clone() }))
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "{path}: {s} {body}");
    }
    println!("✓ timesheet actual labour under normal");

    // Predetermined OH allowed under normal (API keys order by order_number, not uuid)
    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/apply/overhead/applied",
            json!({
                "production_order": order_no,
                "base_hours": "4",
                "allocation_base": "DirectLaborHours"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "applied OH under normal: {s} {body}");
    println!("✓ predetermined OH applied under normal");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/start-production",
            json!({ "production_order_uuid": po_uuid }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "start: {s} {body}");

    let (s, body) = ctx
        .client
        .post(
            "/api/manufacturing/complete-production",
            json!({
                "production_order_uuid": po_uuid,
                "completed_quantity": "1"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "complete under normal: {s} {body}");
    assert_eq!(
        body["data"]["status"].as_str(),
        Some("Completed"),
        "expected Completed"
    );
    println!("✓ normal-cost completion → Completed");

    let (s, var) = ctx
        .client
        .post(
            &format!("/api/manufacturing/labour/variances/{po_uuid}"),
            json!({}),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert_eq!(s.as_u16(), 422, "std variances forbidden under normal: {s} {var}");
    println!("✓ std labour variance API returns 422 under normal");

    let (st, body) = ctx
        .client
        .put(
            "/api/manufacturing/costing-policy",
            serde_json::json!({ "costing_method": "standard" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(st.is_success(), "restore standard: {st} {body}");
    println!("✅ manufacturing_flow_normal_completion OK");
    let _ = ctx.save_state();
    Ok(())
}

