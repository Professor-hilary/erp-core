mod common;

use common::{E2eResult, TestContext, client::extract_uuid, fixtures::FG_CARGO_MULE};
use serde_json::json;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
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

    // ----- Ensure we have a sellable stock item (reuse from P2P or create) -----
    let (s, items_body) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {items_body}");

    //let stock_item_id = items_body["data"]
    //    .as_array()
    //    .and_then(|arr| arr.first())
    //    .and_then(|i| i["serial_id"].as_i64())
    //    .unwrap_or(0);

    let stock_item_id = items_body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["sku"].as_str() == Some(FG_CARGO_MULE))
        .and_then(|i| i["serial_id"].as_i64())
        .ok_or("FG-CARGO-MULE missing — run e2e_06")?;

    // ----- Create credit invoice (unposted) -----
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
                    "description": "CargoMule finished good",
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

    // ----- Post credit invoice → AR + revenue + output VAT (+ stock/COGS via DB fn) -----
    // Adjust codes if your COA differs.
    let (s, body) = ctx
        .client
        .post(
            "/api/sales/post/sale/invoice",
            json!({
                "invoice_number": invoice_number,
                "receivable_code": "110301",   // Accounts Receivable (adjust if needed)
                "revenue_code": "410100",
                "output_vat_code": "210701",   // Output VAT liability (adjust if needed)
                "cash_account_code": null
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "post invoice: {s} {body}");
    println!("✓ credit invoice posted");

    // ----- List customer invoices -----
    let (s, body) = ctx
        .client
        .get(&format!("/api/sales/list/invoices/{customer_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list invoices: {s} {body}");
    let n = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(n >= 1, "expected at least one invoice");
    println!("✓ customer invoices n={n}");

    // ----- Trial balance -----
    ctx.assert_trial_balance_ok("2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after order-to-cash");

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ order_to_cash OK for {}", ctx.company_name);
    Ok(())
}
