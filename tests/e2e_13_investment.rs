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
/// Also sweeps UGX 90,000,000 from Cash on Hand into Bank (excess cash at hand).
#[tokio::test]
async fn abg_controlling_stake_purchase() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    // --- Accounts: equity investment + unpaid share liability ---
    let (s, body) = ctx
        .client
        .post(
            "/api/accounts/create",
            json!({
                "name": "Equity Investment — ABG Manufacturers",
                "category": "asset",
                "code": "120601",
                "normal_balance": "debit",
                "parent_code": "120600",
                "is_contra": false,
                "cash_flow_category": "investing"
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create ABG investment account: {s} {body}");
    let inv_acct = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ ABG investment account {inv_acct} code=120601");

    let (s, body) = ctx
        .client
        .post(
            "/api/accounts/create",
            json!({
                "name": "Unpaid Share Consideration — ABG",
                "category": "liability",
                "code": "220501",
                "normal_balance": "credit",
                "parent_code": "220500",
                "is_contra": false,
                "cash_flow_category": null
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "create unpaid stock liability: {s} {body}");
    let liab_acct = extract_uuid(&body, &["data", "uuid"]).map_err(|e| e.to_string())?;
    println!("✓ unpaid stock liability {liab_acct} code=220501");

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

    // Total investment 100m = 50m cash + 50m unpaid long-term stock liability
    let (s, body) = ctx
        .client
        .post(
            "/api/transactions/create",
            json!({
                "txn_date": "2026-03-15",
                "reference": "INV-ABG-CTRL-2026",
                "description": "Controlling stake ABG Manufacturers: 100m total (50m cash + 50m unpaid stock @ 5% premium)",
                "module": "investment",
                "posted": true,
                "lines": [
                    {
                        "account_uuid": inv_acct,
                        "debit": 100_000_000,
                        "credit": 0,
                        "memo": "Equity investment — ABG Manufacturers (controlling stake)"
                    },
                    {
                        "account_uuid": bank_uuid,
                        "debit": 0,
                        "credit": 50_000_000,
                        "memo": "Cash allocation settled for ABG shares"
                    },
                    {
                        "account_uuid": liab_acct,
                        "debit": 0,
                        "credit": 50_000_000,
                        "memo": "Unpaid share consideration — ABG (long-term)"
                    }
                ]
            }),
        )
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "post ABG purchase journal: {s} {body}");
    println!("✓ ABG purchase: Dr investment 100m / Cr bank 50m / Cr unpaid 50m");

    // Sweep excess cash at hand into bank (90m)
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
    assert!(bal("120601") >= 99_000_000.0, "ABG investment expected ~100m, got {}", bal("120601"));
    assert!(bal("220300") >= 49_000_000.0, "unpaid stock liability expected ~50m, got {}", bal("220300"));
    println!("✓ ABG investment={} unpaid_liability={}", bal("120601"), bal("220300"));

    ctx.assert_trial_balance_ok("2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    println!("✅ abg_controlling_stake_purchase OK for {}", ctx.company_name);
    Ok(())
}

