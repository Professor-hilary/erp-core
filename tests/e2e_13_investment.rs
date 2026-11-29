mod common;

use common::{E2eResult, TestContext, client::extract_uuid};
use serde_json::json;

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

#[tokio::test]
async fn investment_case_pipeline() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    // Currency from COA currencies endpoint (CreateInvestmentCase requires currency_id)
    let currency_id = ctx
        .currency_id("UGX")
        .ok_or("UGX missing — run e2e_02 seed_currencies")?;

    // ----- Program -----
    let (s, body) = ctx
        .client
        .post(
            "/api/investment/programs",
            json!({
                "program_code": format!("PROG-{}", chrono::Utc::now().timestamp_millis() % 100000),
                "name": "Capacity Expansion 2026",
                "description": "E2E program",
                "horizon_start": "2026-01-01",
                "horizon_end": "2028-12-31"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create program: {s} {body}");
    let program_id = extract_uuid(&body, &["data", "id"])
        .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
        .map_err(|e| e.to_string())?;
    println!("✓ program {program_id}");

    // ----- Case -----
    let (s, body) = ctx
        .client
        .post(
            "/api/investment/cases",
            json!({
                "case_code": format!("CASE-{}", chrono::Utc::now().timestamp_millis() % 100000),
                "title": "New packaging line",
                "description": "E2E expansion case",
                "investment_type": "EXPANSION",
                "program_id": program_id,
                "strategic_score": "8.5",
                "risk_rating": "MEDIUM",
                "currency_id": currency_id,
                "hurdle_rate": "0.12"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create case: {s} {body}");
    let case_id = extract_uuid(&body, &["data", "id"])
        .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
        .map_err(|e| e.to_string())?;
    println!("✓ case {case_id}");

    // ----- Scenario -----
    let (s, body) = ctx
        .client
        .post(
            &format!("/api/investment/cases/{case_id}/scenarios"),
            json!({
                "scenario_code": "BASE",
                "name": "Base case",
                "probability": "0.6",
                "inflation_rate": "0.05",
                "is_primary": true
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create scenario: {s} {body}");
    let scenario_id = extract_uuid(&body, &["data", "id"])
        .or_else(|_| extract_uuid(&body, &["data", "uuid"]))
        .map_err(|e| e.to_string())?;
    println!("✓ scenario {scenario_id}");

    // ----- Cash flows (t0 CAPEX + inflows) -----
    for (period, line_type, amount, desc) in [
        (0, "CAPEX", "-50000000", "Equipment outlay"),
        (1, "REVENUE", "18000000", "Year 1 revenue"),
        (2, "REVENUE", "22000000", "Year 2 revenue"),
        (3, "REVENUE", "25000000", "Year 3 revenue"),
    ] {
        let (s, body) = ctx
            .client
            .post(
                &format!("/api/investment/scenarios/{scenario_id}/cashflows"),
                json!({
                    "period_no": period,
                    "period_date": format!("202{}-12-31", 5 + period),
                    "line_type": line_type,
                    "description": desc,
                    "amount": amount,
                    "is_cash": true,
                    "tax_deductible": line_type == "CAPEX"
                }),
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(ok(s), "cashflow {period}: {s} {body}");
    }
    println!("✓ cashflows added");

    // ----- Recalculate metrics -----
    let (s, body) = ctx
        .client
        .post(
            &format!("/api/investment/cases/{case_id}/scenarios/{scenario_id}/recalculate"),
            json!({ "discount_rate": "0.12" }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "recalculate: {s} {body}");
    println!("✓ metrics recalculated");

    // ----- Portfolio board -----
    let (s, body) = ctx
        .client
        .get("/api/investment/portfolio")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "portfolio: {s} {body}");
    println!("✓ portfolio board");

    // Investment is decisioning, not always GL — still assert TB unbroken
    ctx.assert_trial_balance_ok("2026-01-31")
        .await
        .map_err(|e| e.to_string())?;

    ctx.save_state().map_err(|e| e.to_string())?;
    println!("✅ investment_case_pipeline OK for {}", ctx.company_name);
    Ok(())
}


/// Board acquisition of a controlling stake in ABG Manufacturers (vertical integration).
///
/// Economics (board minute):
/// - Total consideration for controlling ordinary shares (incl. 5% premium): UGX 100,000,000
/// - Cash allocation settled now: UGX 50,000,000
/// - Balance as long-term liability (unpaid share consideration): UGX 50,000,000
///
/// Board acquisition of a controlling stake in ABG Manufacturers via the **capital module**
/// (party → instrument → investment position → capital event → GL), not a raw weekend journal.
///
/// Economics:
/// - Total consideration (incl. 5% premium): UGX 100,000,000
/// - Cash allocation settled now: UGX 50,000,000
/// - Unpaid share consideration (long-term liability): UGX 50,000,000
///
/// Treasury: bank UGX 90,000,000 of excess cash on hand.
#[tokio::test]
async fn abg_controlling_stake_purchase() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    let ugx = ctx
        .currency_id("UGX")
        .ok_or("UGX missing — run e2e_02")?;

    // --- CoA accounts for the stake ---
    let (s, body) = ctx
        .client
        .post(
            "/api/accounts/create",
            json!({
                "name": "Equity Investment — ABG Manufacturers",
                "category": "asset",
                "code": "120601",
                "normal_balance": "dr",
                "parent_code": "120600",
                "is_contra": false,
                "cash_flow_category": "investing"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create ABG investment account: {s} {body}");
    let inv_acct = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    let (s, body) = ctx
        .client
        .post(
            "/api/accounts/create",
            json!({
                "name": "Unpaid Share Consideration — ABG",
                "category": "liability",
                "code": "220501",
                "normal_balance": "cr",
                "parent_code": "220500",
                "is_contra": false,
                "cash_flow_category": null
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create unpaid stock liability: {s} {body}");
    let liab_acct = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;

    let (s, accounts) = ctx
        .client
        .get("/api/accounts/list")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list accounts: {s}");
    let find = |code: &str| {
        accounts["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["code"].as_str() == Some(code))
            .and_then(|a| a["uuid"].as_str())
            .map(|u| u.to_string())
            .ok_or_else(|| format!("{code} not found"))
    };
    let bank_uuid = find("110200")?;
    let cash_uuid = find("110100")?;

    // --- Capital-module acquisition (not /api/transactions/create) ---
    let (s, body) = ctx
        .client
        .post(
            "/api/capital/investments/acquire",
            json!({
                "target_legal_name": "ABG Manufacturers Limited",
                "target_short_name": "ABG",
                "instrument_code": "EQ-ABG-CTRL-2026",
                "instrument_name": "Controlling ordinary stake — ABG Manufacturers",
                "acquisition_date": "2026-03-15",
                "currency_id": ugx,
                "total_consideration": "100000000",
                "cash_paid": "50000000",
                "quantity": "510000",
                "investment_account_id": inv_acct,
                "cash_account_id": bank_uuid,
                "unpaid_liability_account_id": liab_acct,
                "notes": "Board-approved vertical integration; 5% premium on 50%-of-value stake; 50% cash / 50% deferred"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "capital acquire ABG: {s} {body}");
    let data = &body["data"];
    assert!(data["instrument_id"].as_str().is_some(), "instrument_id missing: {body}");
    assert!(data["position_id"].as_str().is_some(), "position_id missing: {body}");
    assert!(data["event_id"].as_str().is_some(), "event_id missing: {body}");
    println!(
        "✓ ABG via capital module instrument={} position={} journal={}",
        data["instrument_id"], data["position_id"], data["journal_serial"]
    );

    // Capital register read-backs
    let (s, inst) = ctx
        .client
        .get("/api/capital/instruments")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "list instruments: {s}");
    let has_abg = inst["data"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|i| i["instrument_code"].as_str() == Some("EQ-ABG-CTRL-2026"));
    assert!(has_abg, "ABG instrument not listed");
    println!("✓ ABG instrument on capital register");

    // Treasury: bank excess cash on hand
    let (s, body) = ctx
        .client
        .post(
            "/api/transactions/create",
            json!({
                "txn_date": "2026-03-16",
                "reference": "BANK-DEP-90M",
                "description": "Deposit excess cash on hand to bank accounts",
                "module": "treasury",
                "posted": true,
                "lines": [
                    {
                        "account_uuid": bank_uuid,
                        "debit": 90_000_000,
                        "credit": 0,
                        "memo": "Bank deposit from cash on hand"
                    },
                    {
                        "account_uuid": cash_uuid,
                        "debit": 0,
                        "credit": 90_000_000,
                        "memo": "Cash on hand transferred to bank"
                    }
                ]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "bank 90m from cash on hand: {s} {body}");
    println!("✓ banked 90m from cash on hand");

    let (s, tb) = ctx
        .client
        .get("/api/reports/trial-balance?as_of=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "TB after ABG: {s}");
    let rows = tb["data"].as_array().cloned().unwrap_or_default();
    let bal = |code: &str| {
        rows.iter()
            .find(|r| r["code"].as_str() == Some(code))
            .and_then(|r| {
                r["balance"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| r["balance"].as_f64())
                    .or_else(|| r["debit"].as_str().and_then(|s| s.parse().ok()))
                    .or_else(|| r["credit"].as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(0.0)
            .abs()
    };
    // Codes must match the accounts created above (120601 / 220501).
    // 220300 in the manufacturing CoA is Mortgage Payable — not unpaid stock.
    assert!(
        bal("120601") >= 99_000_000.0,
        "ABG investment (120601) expected ~100m, got {}",
        bal("120601")
    );
    assert!(
        bal("220501") >= 49_000_000.0,
        "unpaid stock liability (220501) expected ~50m, got {}",
        bal("220501")
    );
    println!(
        "✓ ABG investment(120601)={} unpaid_liability(220501)={}",
        bal("120601"),
        bal("220501")
    );

    ctx.assert_trial_balance_ok("2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ abg_controlling_stake_purchase OK for {}", ctx.company_name);
    Ok(())
}
