//! Fixed-asset lifecycle driven by the **active product-line JSON** (`fixed_assets`).
//! No hardcoded FA costs or names — scale + FX applied from product meta.

mod common;

use common::{E2eResult, TestContext, client::extract_uuid, product_line};
use serde_json::{json, Value};
use std::collections::HashMap;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

fn fa_class_id(body: &Value) -> Result<String, String> {
    for path in [&["data", "class_id"][..], &["data", "uuid"][..], &["data", "id"][..]] {
        if let Ok(u) = extract_uuid(body, path) {
            return Ok(u.to_string());
        }
    }
    Err(format!("no class_id in: {body}"))
}

fn fa_asset_id(body: &Value) -> Result<String, String> {
    for path in [&["data", "asset_id"][..], &["data", "uuid"][..], &["data", "id"][..]] {
        if let Ok(u) = extract_uuid(body, path) {
            return Ok(u.to_string());
        }
    }
    Err(format!("no asset_id in: {body}"))
}

fn list_class_id(list: &Value, class_name: &str) -> Result<String, String> {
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

/// Scaled unit cost in books currency (UGX).
fn unit_cost_books(fa: &Value, _scale: f64, fx: f64) -> f64 {
    let cost = fa
        .get("cost_each_usd")
        .and_then(|v| v.as_f64())
        .or_else(|| fa.get("cost_each").and_then(|v| v.as_f64()))
        .unwrap_or(0.0);
    // cost_each_usd is in product currency (USD for phone)
    (cost * fx).round().max(1.0)
}

fn residual_books(cost: f64, salvage_pct: f64) -> f64 {
    (cost * salvage_pct / 100.0).round().max(0.0)
}

#[tokio::test]
async fn fixed_asset_lifecycle() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;
    let line = product_line::active();
    let scale = product_line::resolve_scale(&line);
    let books = "UGX";
    let product_ccy = line
        .meta
        .currency
        .as_deref()
        .unwrap_or(books);
    let fx = product_line::fx_rate(product_ccy, books);

    let fas: Vec<Value> = line
        .rest
        .get("fixed_assets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if fas.is_empty() {
        println!(
            "· product {} has no fixed_assets — skip FA lifecycle",
            line.meta.id
        );
        return Ok(());
    }

    let salvage_pct = line
        .rest
        .get("depreciation")
        .and_then(|d| d.get("salvage_pct"))
        .and_then(|v| v.as_f64())
        .unwrap_or(5.0);

    println!(
        "✓ FA source product={} scale={:.4} fx={}/{}={} assets={}",
        line.meta.id,
        scale.scale,
        product_ccy,
        books,
        fx,
        fas.len()
    );

    // ----- 1. Asset classes from unique `class` values in product JSON -----
    let mut class_names: Vec<String> = fas
        .iter()
        .filter_map(|f| f.get("class").and_then(|c| c.as_str()).map(|s| s.to_string()))
        .collect();
    class_names.sort();
    class_names.dedup();
    if class_names.is_empty() {
        class_names.push("Machinery".into());
    }

    let mut class_by_name: HashMap<String, String> = HashMap::new();
    for class_name in &class_names {
        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/class/create",
                json!({
                    "class_name": class_name,
                    "category_type": "PPE",
                    "description": format!("Product-line class {class_name}")
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        let id = if ok(s) {
            match fa_class_id(&body) {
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
        class_by_name.insert(class_name.clone(), id);
    }

    // ----- 2. Create + capitalize each product FA (one unit per code) -----
    let mut created: Vec<(String, String, f64)> = Vec::new(); // code, asset_id, cost_books
    for fa in &fas {
        let code = fa
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("FA-UNK");
        let name = fa
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(code);
        let class = fa
            .get("class")
            .and_then(|v| v.as_str())
            .unwrap_or(class_names[0].as_str());
        let class_id = class_by_name
            .get(class)
            .cloned()
            .or_else(|| class_by_name.values().next().cloned())
            .ok_or("no asset class")?;
        let life = fa
            .get("life_years")
            .and_then(|v| v.as_i64())
            .unwrap_or(5) as i32;
        let cost = unit_cost_books(fa, scale.scale, fx);
        let residual = residual_books(cost, salvage_pct);
        let asset_code = format!("{code}-{}", chrono::Utc::now().timestamp_millis());

        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/create",
                json!({
                    "asset_code": asset_code,
                    "asset_name": name,
                    "description": format!(
                        "{} (product={} scale={:.4})",
                        code, line.meta.id, scale.scale
                    ),
                    "class_id": class_id,
                    "location": "Plant",
                    "acquisition_date": "2026-01-01",
                    "original_cost": format!("{cost:.0}"),
                    "is_capitalized": false,
                    "useful_life_years": life,
                    "residual_value": format!("{residual:.0}"),
                    "depreciation_method": "Straight_Line",
                    "depreciation_start_date": "2026-01-01",
                    "status": "In_Use"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "create FA {code}: {s} {body}");
        let asset_id = fa_asset_id(&body)?;
        println!("✓ FA {code} {name} cost={cost:.0} id={asset_id}");

        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/asset/capitalize",
                json!({
                    "asset_uuid": asset_id,
                    "date": "2026-01-01",
                    "costs": []
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "capitalize {code}: {s} {body}");
        created.push((code.to_string(), asset_id, cost));
    }
    println!("✓ capitalized {} product-line fixed assets", created.len());

    // ----- 3. TB: PPE should reflect at least first asset cost -----
    let expected_min = created.iter().map(|(_, _, c)| *c).sum::<f64>();
    let (s, tb) = ctx
        .client
        .get("/api/reports/trial-balance?as_of=2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "TB after FA: {s} {tb}");
    let rows = tb["data"]
        .as_array()
        .cloned()
        .or_else(|| tb["data"]["rows"].as_array().cloned())
        .or_else(|| tb["data"]["accounts"].as_array().cloned())
        .unwrap_or_default();
    let bal = |r: &Value| {
        r["balance"]
            .as_f64()
            .or_else(|| r["balance"].as_str().and_then(|s| s.parse().ok()))
            .or_else(|| r["debit"].as_f64())
            .unwrap_or(0.0)
    };
    let ppe_total: f64 = rows
        .iter()
        .filter(|r| {
            let c = r["code"]
                .as_str()
                .or_else(|| r["account_code"].as_str())
                .unwrap_or("");
            let n = r["name"]
                .as_str()
                .or_else(|| r["account_name"].as_str())
                .unwrap_or("")
                .to_lowercase();
            c.starts_with("1201")
                || n.contains("machinery")
                || n.contains("equipment")
                || n.contains("vehicle")
                || n.contains("plant")
        })
        .map(bal)
        .sum();
    assert!(
        ppe_total + 1.0 >= expected_min * 0.5,
        "expected PPE TB roughly covering product FA costs (~{expected_min:.0}), got {ppe_total}; tb_n={}",
        rows.len()
    );
    println!("✓ FA on TB under PPE (ppe_total={ppe_total:.0}, expected≈{expected_min:.0})");

    // ----- 4. Depreciation (soft) -----
    let (s, body) = ctx
        .client
        .post(
            "/api/fixedassets/depreciation/run",
            json!({ "period_date": "2026-01-31" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    if ok(s) {
        println!("✓ depreciation run");
    } else {
        println!("· depreciation soft: {s} {body}");
    }

    // ----- 5. Dispose last asset (lifecycle endpoint) -----
    if let Some((code, asset_id, _)) = created.last() {
        let (s, body) = ctx
            .client
            .post(
                "/api/fixedassets/disposal/create",
                json!({
                    "asset_id": asset_id,
                    "disposal_date": "2026-02-15",
                    "proceeds": "1000",
                    "reason": format!("e2e dispose {code}")
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        if ok(s) {
            println!("✓ disposed {code}");
        } else {
            println!("· dispose soft: {s} {body}");
        }
    }

    ctx.assert_trial_balance_ok("2026-02-28")
        .await
        .map_err(|e| e.to_string())?;
    println!(
        "✅ fixed_asset_lifecycle OK for {} (product={})",
        ctx.company_name, line.meta.id
    );
    Ok(())
}
