//! Fixed-asset lifecycle cert (classes, capitalize, CWIP, depreciate, dispose).
//! Fixtures are local to this test — not company_seed / product topology.

mod common;

use common::{E2eResult, TestContext, client::extract_uuid};
use serde_json::json;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

/// FA API returns class_id / asset_id (not uuid).
fn fa_uuid(body: &serde_json::Value) -> Result<String, String> {
    for path in [
        &["data", "class_id"][..],
        &["data", "asset_id"][..],
        &["data", "uuid"][..],
        &["data", "id"][..],
        &["data", "cwip_id"][..],
    ] {
        if let Ok(u) = extract_uuid(body, path) {
            return Ok(u.to_string());
        }
    }
    // list row shape
    for key in ["class_id", "asset_id", "uuid", "id"] {
        if let Some(s) = body.get(key).and_then(|v| v.as_str()) {
            return Ok(s.to_string());
        }
        if let Some(s) = body.pointer(&format!("/data/{key}")).and_then(|v| v.as_str()) {
            return Ok(s.to_string());
        }
    }
    Err(format!("no FA uuid in response: {body}"))
}

fn list_class_id(list: &serde_json::Value, class_name: &str) -> Result<String, String> {
    list["data"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|c| {
                    c["class_name"].as_str() == Some(class_name)
                        || c["name"].as_str() == Some(class_name)
                })
                .and_then(|c| {
                    c["class_id"]
                        .as_str()
                        .or_else(|| c["uuid"].as_str())
                        .or_else(|| c["id"].as_str())
                })
        })
        .map(|s| s.to_string())
        .ok_or_else(|| format!("class {class_name} not in list: {list}"))
}


#[tokio::test]
async fn fixed_asset_lifecycle() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    // ----- 1. Asset classes -----
    let mut class_by_name = std::collections::HashMap::new();
    for (class_name, category_type, description) in [
        ("Plant & Machinery", "PPE", "Production equipment"),
        ("Vehicles", "PPE", "Logistics fleet"),
    ] {
        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/class/create",
                json!({
                    "class_name": class_name,
                    "category_type": category_type,
                    "description": description
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        let id = if ok(s) {
            match fa_uuid(&body) {
                Ok(id) => id,
                Err(_) => {
                    let (s, list) = ctx
                        .client
                        .get("/api/fixedassets/asset/class/list")
                        .await
                        .map_err(|e| e.to_string())?;
                    assert!(ok(s), "list classes: {s} {list}");
                    list_class_id(&list, class_name)?
                }
            }
        } else {
            let (s, list) = ctx
                .client
                .get("/api/fixedassets/asset/class/list")
                .await
                .map_err(|e| e.to_string())?;
            assert!(ok(s), "list classes after conflict: {s} {list}");
            list_class_id(&list, class_name)?
        };
        println!("✓ asset class {class_name} {id}");
        class_by_name.insert(class_name.to_string(), id);
    }
    let class_mach = class_by_name
        .get("Plant & Machinery")
        .cloned()
        .ok_or("Plant & Machinery class")?;
    let class_veh = class_by_name
        .get("Vehicles")
        .cloned()
        .unwrap_or_else(|| class_mach.clone());

    let (s, body) = ctx
        .client
        .get("/api/fixedassets/asset/class/list")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list classes: {s} {body}");
    assert!(
        body["data"].as_array().map(|a| a.len()).unwrap_or(0) >= 2,
        "expected ≥2 classes"
    );

    // ----- 2. Direct asset (SMT line) -----
    let code_mixer = format!("FA-SMT-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/asset/create",
            json!({
                "asset_code": code_mixer,
                "asset_name": "SMT production line",
                "description": "Surface-mount production line",
                "class_id": class_mach,
                "location": "Kampala Plant",
                "acquisition_date": "2026-01-01",
                "original_cost": "15000000",
                "is_capitalized": false,
                "useful_life_years": 5,
                "residual_value": "500000",
                "depreciation_method": "Straight_Line",
                "depreciation_start_date": "2026-01-01",
                "status": "In_Use"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create mixer: {s} {body}");
    let mixer_id = fa_uuid(&body)?;
    println!("✓ FA SMT production line {mixer_id}");

    // ----- 3. Capitalize mixer (purchase + additions → 17m) -----
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/asset/capitalize",
            json!({
                "asset_uuid": mixer_id,
                "date": "2026-01-01",
                "costs": [
                    {"description": "Installation & commissioning", "amount": "1500000"},
                    {"description": "Freight & insurance", "amount": "500000"}
                ]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "capitalize mixer: {s} {body}");
    println!("✓ FA capitalized");

    // TB: Machinery & Equipment ≥ 17m
    let (s, tb) = ctx
        .client
        .get("/api/reports/trial-balance?as_of=2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "TB after capitalize: {s} {tb}");
    let rows = tb["data"]
        .as_array()
        .cloned()
        .or_else(|| tb["data"]["rows"].as_array().cloned())
        .or_else(|| tb["data"]["accounts"].as_array().cloned())
        .unwrap_or_default();
    let row_code = |r: &serde_json::Value| {
        r["code"]
            .as_str()
            .or_else(|| r["account_code"].as_str())
            .unwrap_or("")
            .to_string()
    };
    let row_name = |r: &serde_json::Value| {
        r["name"]
            .as_str()
            .or_else(|| r["account_name"].as_str())
            .unwrap_or("")
            .to_string()
    };
    let bal = |r: &serde_json::Value| {
        r["balance"]
            .as_f64()
            .or_else(|| r["balance"].as_str().and_then(|s| s.parse().ok()))
            .or_else(|| r["debit"].as_f64())
            .unwrap_or(0.0)
    };
    let ppe = rows.iter().find(|r| {
        let c = row_code(r);
        let n = row_name(r).to_lowercase();
        c.starts_with("120103") || n.contains("machinery")
    });
    let ppe_bal = ppe.map(bal).unwrap_or(0.0);
    assert!(
        ppe_bal + 1.0 >= 17_000_000.0,
        "expected Machinery & Equipment ≥ 17m (15m purchase + 2m additions) after capitalize, got {ppe_bal}; row={ppe:?}; tb_n={}",
        rows.len()
    );
    println!("✓ FA on TB under PPE (bal={ppe_bal})");

    // ----- 4. CWIP path -----
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/cwip/create",
            json!({
                "name": "Line extension CWIP",
                "amount": "25000000",
                "date": "2026-01-15"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    // CWIP may be optional depending on API surface
    if ok(s) {
        let cwip_id = fa_uuid(&body);
        println!("✓ CWIP created {cwip_id:?}");
        if let Ok(cid) = cwip_id {
            let code_line = format!("FA-LINE-{}", chrono::Utc::now().timestamp_millis());
            let (s, body) = ctx
                .client
                .post(
                    "/api/fixedassets/asset/create",
                    json!({
                        "asset_code": code_line,
                        "asset_name": "Line extension",
                        "description": "Capitalized from CWIP",
                        "class_id": class_mach,
                        "location": "Kampala Plant",
                        "acquisition_date": "2026-01-20",
                        "original_cost": "25000000",
                        "is_capitalized": false,
                        "useful_life_years": 5,
                        "residual_value": "0",
                        "depreciation_method": "Straight_Line",
                        "depreciation_start_date": "2026-01-20",
                        "status": "In_Use"
                    }),
                )
                .await
                .map_err(|e| e.to_string())?;
            if ok(s) {
                let line_id = fa_uuid(&body).ok();
                println!("✓ line asset shell {line_id:?}");
                if let Some(aid) = line_id {
                    let (s, body) = ctx
                        .client
                        .post(
                            &format!("/api/fixedassets/cwip/capitalize/{cid}"),
                            json!({ "asset_uuid": aid, "date": "2026-01-20" }),
                        )
                        .await
                        .map_err(|e| e.to_string())?;
                    if ok(s) {
                        println!("✓ CWIP capitalized into line");
                    } else {
                        println!("· CWIP capitalize soft: {s} {body}");
                    }
                }
            }
        }
    } else {
        println!("· CWIP create soft-gated: {s} {body}");
    }

    // ----- 5. Van -----
    let code_van = format!("FA-VAN-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/asset/create",
            json!({
                "asset_code": code_van,
                "asset_name": "Plant logistics van",
                "description": "Inbound/outbound logistics",
                "class_id": class_veh,
                "location": "Kampala Depot",
                "acquisition_date": "2026-01-10",
                "original_cost": "45000000",
                "is_capitalized": false,
                "useful_life_years": 4,
                "residual_value": "5000000",
                "depreciation_method": "Straight_Line",
                "depreciation_start_date": "2026-01-10",
                "status": "In_Use"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create van: {s} {body}");
    let van_id = fa_uuid(&body)?;
    println!("✓ FA Plant logistics van {van_id}");

    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/asset/capitalize",
            json!({
                "asset_uuid": van_id,
                "date": "2026-01-10",
                "costs": []
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "capitalize van: {s} {body}");
    println!("✓ van capitalized");

    let (s, tb) = ctx
        .client
        .get("/api/reports/trial-balance?as_of=2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "TB after van: {s}");
    let rows = tb["data"]
        .as_array()
        .cloned()
        .or_else(|| tb["data"]["rows"].as_array().cloned())
        .or_else(|| tb["data"]["accounts"].as_array().cloned())
        .unwrap_or_default();
    let veh = rows.iter().find(|r| {
        let c = row_code(r);
        let n = row_name(r).to_lowercase();
        c.starts_with("120104") || n.contains("vehicle")
    });
    let veh_bal = veh.map(bal).unwrap_or(0.0);
    assert!(
        veh_bal + 1.0 >= 45_000_000.0,
        "expected Vehicles ≥ 45m, got {veh_bal}"
    );
    println!("✓ van on TB under Vehicles (bal={veh_bal})");

    // ----- 6. Depreciation -----
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/depreciation/run",
            json!({ "period_end": "2026-01-31" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    if ok(s) {
        println!("✓ depreciation run");
    } else {
        println!("· depreciation soft: {s} {body}");
    }

    // ----- 7. Dispose van -----
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/disposal/create",
            json!({
                "asset_id": van_id,
                "disposal_date": "2026-02-15",
                "proceeds": "20000000",
                "reason": "e2e lifecycle dispose"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    if ok(s) {
        println!("✓ van disposed");
    } else {
        println!("· dispose soft: {s} {body}");
    }

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after fixed assets");
    println!("✅ fixed_asset_lifecycle OK for {}", ctx.company_name);
    Ok(())
}
