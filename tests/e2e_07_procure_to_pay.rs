mod common;

use common::{
    E2eResult, TestContext,
    client::extract_uuid,
    fixtures::{self},
    product_line,
};
// FG only if needed
use serde_json::json;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

#[tokio::test]
async fn procure_to_pay() -> E2eResult<()> {
    let mut ctx = TestContext::from_saved_state().await?;
    // let line = product_line::engine();
    let line = product_line::active();
    let rms = product_line::purchasable_rms(&line);

    // Ensure we have cash / equity / AP context from earlier phases
    if ctx.vendors.is_empty() {
        ctx.seed_trading_partners()
            .await
            .map_err(|e| e.to_string())?;
    }
    assert!(
        !ctx.vendors.is_empty(),
        "need at least one vendor — run e2e_02 first"
    );

    let vendor_uuid = *ctx
        .vendors
        .values()
        .next()
        .expect("need a vendor from e2e_02");

    // ----- 1. Warehouse -----

    // asset_account / cogs / income = COA codes (strings)
    let _inv_code = if ctx.account_uuid("110701").is_some() {
        "110701"
    } else {
        "110700"
    };

    // ----- Resolve RM serials from inventory (created in e2e_03) -----
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {inv}");

    let rows = inv["data"]
        .as_array()
        .ok_or_else(|| String::from("inventory data not an array"))?;

    let mut bill_items = Vec::new();
    for rm in &rms {
        let row = rows
            .iter()
            .find(|i| i["sku"].as_str() == Some(rm.sku.as_str()))
            .ok_or_else(|| format!("sku {} missing — run e2e_03_inventory first", rm.sku))?;
        let stock_item_id = row["serial_id"]
            .as_i64()
            .ok_or_else(|| format!("serial_id missing for {}", rm.sku))?;
        bill_items.push(json!({
            "stock_item_id": stock_item_id,
            "description": rm.name.as_str(),
            "quantity": fixtures::scaled_qty_buy(rm.qty_buy.as_str()),
            "unit_price": rm.unit_price.as_str(),
            "tax_rate": "18"
        }));
        println!(
            "✓ bill line {} serial={stock_item_id} qty={}",
            rm.sku,
            fixtures::scaled_qty_buy(rm.qty_buy.as_str())
        );
    }
    assert!(!bill_items.is_empty(), "no RM lines for purchase bill");

    // let vendor_uuid = *ctx.vendors.values().next().expect("vendor");

    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/create/purchase",
            json!({
                "bill_number": format!("BILL-{}", chrono::Utc::now().timestamp_millis()),
                "vendor_uuid": vendor_uuid,
                "bill_date": "2026-01-20",
                "due_date": "2026-02-20",
                "reference": format!("PO-{}-RM", line.meta.id),
                "settlement_type": "credit",
                "payment_status": "unpaid",
                "items": bill_items
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create purchase: {s} {body}");

    // post credit
    let bill_serial = body["data"]["serial_id"]
        .as_i64()
        .ok_or("bill serial_id missing")?;
    let bill_uuid = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ bill serial={bill_serial} uuid={bill_uuid}");

    // ----- 5. Post credit purchase → inventory + input VAT + AP -----
    // Adjust VAT code if your COA uses a different input-VAT account.
    let vat_input = "110501"; // common placeholder; change if your COA differs
    let ap_code = "210100";

    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/post/credit/purchase",
            json!({
                "bill_serial_id": bill_serial,
                "vat_tax_account": vat_input,
                "payables_account": ap_code,
                "cash_account": null
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "post credit purchase: {s} {body}");
    println!("✓ credit purchase posted");

    // ----- 6. Vendor bills list -----
    let (s, body) = ctx
        .client
        .get(&format!("/api/procurement/list/vendor-bills/{vendor_uuid}"))
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list vendor bills: {s} {body}");
    let bills = body["data"].as_array().map(|a| a.len()).unwrap_or(0);
    assert!(bills >= 1, "expected at least one vendor bill");
    println!("✓ vendor bills n={bills}");

    // Cash purchase
    // Reuse first inventory item (from credit P2P) or fail clearly
    /*let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list inventory: {s} {inv}");
    let stock_item_id = inv["data"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|i| i["serial_id"].as_i64())
        .ok_or("need stock item — run procure_to_pay first")?;*/
    // Cash purchase — deliberately select a purchasable item from this product line.
    let first_rm = rms
        .first()
        .ok_or("no purchasable RM/PKG in active product line")?;
    
    let (s, inv) = ctx
        .client
        .get("/api/inventory/list/inventory")
        .await
        .map_err(|e| e.to_string())?;
    
    assert!(ok(s), "list inventory: {s} {inv}");
    
    let stock_item_id = inv["data"]
        .as_array()
        .and_then(|rows| {
            rows.iter().find(|item| {
                item["sku"].as_str() == Some(first_rm.sku.as_str())
            })
        })
        .and_then(|item| item["serial_id"].as_i64())
        .ok_or_else(|| {
            format!("cash-purchase item {} missing from inventory", first_rm.sku)
        })?;

    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/create/purchase",
            json!({
                "bill_number": format!("CASH-BILL-{}", chrono::Utc::now().timestamp_millis()),
                "vendor_uuid": vendor_uuid,
                "bill_date": "2026-01-22",
                "due_date": "2026-01-22",
                "reference": "CASH-E2E",
                "settlement_type": "cash",
                "payment_status": "paid",
                "items": [{
                    "stock_item_id": stock_item_id,
                    "description": format!("{} cash top-up", first_rm.sku),
                    "quantity": "10",
                    "unit_price": first_rm.unit_price.as_str(),
                    // "description": "Cash buy top-up",
                    // "quantity": "10",
                    // "unit_price": "32000",
                    "tax_rate": "18"
                }]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create cash bill: {s} {body}");
    let bill_serial = body["data"]["serial_id"].as_i64().ok_or("bill serial")?;

    let (s, body) = ctx
        .client
        .post(
            "/api/procurement/post/cash/purchase",
            json!({
                "bill_serial_id": bill_serial,
                "vat_tax_account": "110501",
                "payables_account": "210100",
                "cash_account": "110100"   // bank/cash — adjust if COA differs
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "post cash purchase: {s} {body}");
    println!("✓ cash purchase posted");

    // ----- 7. Trial balance still healthy -----
    ctx.assert_trial_balance_ok("2026-01-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✓ trial balance OK after procure-to-pay");

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ procure_to_pay OK for {}", ctx.company_name);
    Ok(())
}
