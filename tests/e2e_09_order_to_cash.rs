mod common;

use common::{
    E2eResult, TestContext, client::extract_uuid,
    product_line,
};
use serde_json::json;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

fn dec(v: &serde_json::Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
}

/// After credit sales, AR control must hold the receivable and the allowance
/// account must remain zero or credit-only (never the AR control).
///
/// CoA convention (post-rename):
///   110301  Trade receivables / Accounts Receivable  (debit control)
///   110302  Allowance for doubtful accounts            (credit contra)
async fn assert_ar_control_not_allowance(ctx: &TestContext, as_of: &str) -> E2eResult<()> {
    let (s, body) = ctx
        .client
        .get(&format!("/api/reports/trial-balance?as_of={as_of}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "trial balance for AR assert: {s} {body}");

    let rows = body["data"]
        .as_array()
        .or_else(|| body["data"]["rows"].as_array())
        .or_else(|| body["accounts"].as_array())
        .cloned()
        .unwrap_or_default();

    let mut ar_bal = 0.0_f64;
    let mut allowance_bal = 0.0_f64;
    let mut saw_ar = false;
    let mut saw_allowance = false;

    for row in &rows {
        let code = row["code"]
            .as_str()
            .or_else(|| row["account_code"].as_str())
            .unwrap_or("");
        // Prefer signed balance; fall back to debit - credit.
        let bal = if row.get("balance").is_some() {
            dec(&row["balance"])
        } else {
            dec(row.get("debit").unwrap_or(&json!(0))) - dec(row.get("credit").unwrap_or(&json!(0)))
        };

        match code {
            "110301" => {
                saw_ar = true;
                ar_bal = bal;
            }
            "110302" => {
                saw_allowance = true;
                allowance_bal = bal;
            }
            _ => {}
        }
    }

    assert!(
        saw_ar || ar_bal != 0.0,
        "expected AR control 110301 on trial balance after credit sale"
    );
    assert!(
        ar_bal > 0.0,
        "AR control 110301 must be debit (receivable) after credit sale, got {ar_bal}"
    );
    // Allowance may be absent (0) or credit-only (negative if debit-positive convention).
    assert!(
        !saw_allowance || allowance_bal <= 0.0,
        "allowance 110302 must be 0 or credit-only, got debit balance {allowance_bal} — \
         credit sales must not post to the allowance account"
    );
    println!("✓ AR control 110301={ar_bal} allowance 110302={allowance_bal} (credit-only or zero)");
    Ok(())
}

#[tokio::test]
async fn order_to_cash() -> E2eResult<()> {
    let mut ctx = TestContext::from_saved_state().await?;

    if ctx.customers.is_empty() {
        ctx.seed_trading_partners()
            .await
            .map_err(|e| e.to_string())?;
    }
    assert!(
        !ctx.customers.is_empty(),
        "need at least one customer — run e2e_02 first"
    );
    let customer_uuid = *ctx.customers.values().next().expect("customer");

    let (s, items_body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {items_body}");

    // Mid-suite OTC cert uses the *engine* product line (manifest.engine → cargo_mule JSON).
    // Business product (Chiefalry Phone) is sold in e2e_17; statements run after that (e2e_18).
    /*let line = product_line::engine();
    let primary = product_line::primary_fg(&line);
    let rows = items_body["data"].as_array().cloned().unwrap_or_default();
    let fg_row = rows
        .iter()
        .find(|i| i["sku"].as_str() == Some(primary.as_str()))
        .or_else(|| {
            rows.iter().find(|i| {
                i["sku"]
                    .as_str()
                    .map(|s| s.starts_with("FG-"))
                    .unwrap_or(false)
            })
        })
        .ok_or_else(|| {
            format!(
                "engine FG {primary} missing — run e2e_03/08 first"
            )
        })?;
    let stock_item_id = fg_row["serial_id"]
        .as_i64()
        .ok_or("FG serial_id missing")?;
    let fg_sku = fg_row["sku"].as_str().unwrap_or(primary.as_str());
    println!(
        "✓ OTC engine FG sku={fg_sku} (engine product_line id={})",
        line.meta.id
    );*/
    
    // Sell the primary finished good belonging to the selected product line.
    let line = product_line::active();
    let primary = product_line::primary_fg(&line);

    let rows = items_body["data"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let fg_row = rows
        .iter()
        .find(|item| item["sku"].as_str() == Some(primary.as_str()))
        .ok_or_else(|| {
            format!(
                "primary FG {primary} for product line {} is missing — run e2e_03_inventory and e2e_08_manufacturing first",
                line.meta.id
            )
        })?;

    let stock_item_id = fg_row["serial_id"]
        .as_i64()
        .ok_or("primary FG serial_id missing")?;

    let fg_sku = fg_row["sku"]
        .as_str()
        .ok_or("primary FG SKU missing")?;

    println!(
        "✓ OTC primary FG sku={fg_sku} (active product_line id={})",
        line.meta.id
    );
 

    let invoice_number = format!("INV-{}", chrono::Utc::now().timestamp_millis());
    let (s, body) = ctx
        .client
        .post(
            "/api/sales/create/sale",
            json!({
                "invoice_number": invoice_number,
                "customer_uuid": customer_uuid,
                "issue_date": "2026-01-25",
                "due_date": "2026-02-25",
                "settlement_type": "credit",
                "items": [{
                    "stock_item_id": stock_item_id,
                    "description": format!("{fg_sku} finished good"),
                    "quantity": "9",
                    "unit_price": "0",
                    "markup_percent": "40",
                    "tax_rate": "18"
                }]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create sale: {s} {body}");
    let inv_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ invoice {invoice_number} uuid={inv_uuid}");
    if let Some(total) = body["data"]["total_amount"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| body["data"]["total_amount"].as_f64())
    {
        assert!(
            total > 0.0,
            "invoice total must be > 0 under markup pricing, got {total}"
        );
        println!("✓ invoice total under 40% markup = {total}");
    }

    // 110301 = Trade receivables (renamed); allowance is 110302.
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
    assert!(ok(s), "post invoice: {s} {body}");
    println!("✓ credit invoice posted");

    let (s, body) = ctx
        .client
        .get(&format!("/api/sales/list/invoices/{customer_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list invoices: {s} {body}");
    let n = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n >= 1, "expected at least one invoice");
    println!("✓ customer invoices n={n}");

    ctx.assert_trial_balance_ok("2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after order-to-cash");

    // Regression: AR control vs allowance (phone-factory assertion #3 early).
    assert_ar_control_not_allowance(&ctx, "2026-01-31").await?;

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ order_to_cash OK for {}", ctx.company_name);
    Ok(())
}
