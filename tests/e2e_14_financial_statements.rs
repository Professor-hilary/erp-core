//! Financial statements + manufacturing cost-origin reports (single reports module).
mod common;
use common::TestContext;

use crate::common::E2eResult;
use serde_json::Value;

fn data_array(body: &Value) -> &[Value] {
    body.get("data")
        .and_then(|d| d.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[])
}

fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(x)) => x.clone(),
        Some(other) => other.to_string(),
    }
}

fn parse_amount(raw: &str) -> f64 {
    raw.replace(',', "").parse::<f64>().unwrap_or(0.0)
}

fn fmt_money(raw: &str) -> String {
    let n = parse_amount(raw);
    let neg = n < 0.0;
    let abs = n.abs();
    let whole = abs.floor() as i64;
    let frac = ((abs - abs.floor()) * 100.0).round() as i64;
    let whole_s = whole
        .to_string()
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(",");
    let s = format!("{whole_s}.{:02}", frac.max(0));
    if neg {
        format!("({s})")
    } else {
        s
    }
}

fn ok(status: reqwest::StatusCode) -> bool {
    status.is_success() || status.as_u16() == 201
}

fn money(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
}

fn print_section(title: &str) {
    println!();
    println!("{}", "=".repeat(88));
    println!("{title}");
    println!("{}", "=".repeat(88));
}



fn indent_depth(code: &str) -> usize {
    let digits: String = code.chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.len() {
        0..=2 => 0,
        3 => 1,
        4 => 2,
        5 => 3,
        _ => 4,
    }
}

fn render_tree_rows(body: &Value, title: &str) {
    print_section(title);
    let rows = data_array(body);
    if rows.is_empty() {
        // nested node tree
        if let Some(arr) = body.get("data").and_then(|d| d.as_array()) {
            for n in arr {
                render_node(n, 0);
            }
        } else if let Some(obj) = body.get("data") {
            println!("{}", serde_json::to_string_pretty(obj).unwrap_or_default());
        }
        return;
    }
    // flat trial-balance style
    if rows.first().map(|r| r.get("debit").is_some() || r.get("balance").is_some()).unwrap_or(false) {
        println!(
            "{:<10} {:<40} {:>14} {:>14} {:>14}",
            "Code", "Account", "Debit", "Credit", "Balance"
        );
        println!("{}", "-".repeat(96));
        let mut td = 0.0;
        let mut tc = 0.0;
        for r in rows {
            let code = s(r, "code");
            let name = {
                let n = s(r, "name");
                if n.is_empty() { s(r, "account_name") } else { n }
            };
            let debit = s(r, "debit");
            let credit = s(r, "credit");
            let bal = s(r, "balance");
            let d = parse_amount(&debit);
            let c = parse_amount(&credit);
            td += d;
            tc += c;
            println!(
                "{:<10} {:<40} {:>14} {:>14} {:>14}",
                code,
                name.chars().take(40).collect::<String>(),
                fmt_money(&debit),
                fmt_money(&credit),
                fmt_money(&bal)
            );
        }
        println!("{}", "-".repeat(96));
        println!(
            "{:<10} {:<40} {:>14} {:>14}",
            "",
            "TOTALS",
            fmt_money(&format!("{td}")),
            fmt_money(&format!("{tc}"))
        );
        return;
    }
    // generic key dump
    for r in rows {
        println!("{}", serde_json::to_string(r).unwrap_or_default());
    }
}

fn render_node(n: &Value, depth: usize) {
    let pad = "  ".repeat(depth);
    let code = s(n, "code");
    let name = s(n, "name");
    let amount = s(n, "amount");
    let bal = s(n, "balance");
    let val = if !amount.is_empty() { amount } else { bal };
    println!(
        "{pad}{code:<8} {name:<50} {:>18}",
        fmt_money(&val)
    );
    if let Some(children) = n.get("children").and_then(|c| c.as_array()) {
        for c in children {
            render_node(c, depth + 1);
        }
    }
}

fn render_report(path: &str, body: &Value) {
    let title = if path.contains("trial-balance") {
        "TRIAL BALANCE"
    } else if path.contains("balancesheet") {
        "STATEMENT OF FINANCIAL POSITION (Balance Sheet)"
    } else if path.contains("income") {
        "STATEMENT OF COMPREHENSIVE INCOME (P&L)"
    } else if path.contains("cashflow") {
        "STATEMENT OF CASH FLOWS"
    } else if path.contains("change-of-equity") {
        "STATEMENT OF CHANGES IN EQUITY"
    } else {
        path
    };
    render_tree_rows(body, title);
}


#[tokio::test]
async fn financial_statements_smoke() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    for path in [
        "/api/reports/trial-balance?as_of=2026-12-31",
        "/api/reports/balancesheet/single?as_of=2026-12-31",
        "/api/reports/income?from=2026-01-01&to=2026-12-31",
        "/api/reports/cashflow/indirect?from=2026-01-01&to=2026-12-31",
        "/api/reports/change-of-equity?from=2026-01-01&to=2026-12-31",
    ] {
        let (status, body) = ctx.client.get(path).await?;
        assert!(
            status.is_success(),
            "report {path} failed ({status}): {body}"
        );
        render_report(path, &body);
        println!("✓ {path}");
    }

    println!(
        "✅ statements rendered for {} ({})",
        ctx.company_name, ctx.company_id
    );
    let _ = ctx.save_state();
    Ok(())
}


#[tokio::test]
async fn manufacturing_cost_origin_reports() -> E2eResult<()> {
    let ctx = TestContext::from_saved_state().await?;

    // ----- 1. Cost applications by type (period roll-up) -----
    let (s, body) = ctx
        .client
        .get("/api/manufacturing/report/cost-applications?from=2026-01-01&to=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "cost-applications report: {s} {body}");
    print_section("COST APPLICATIONS BY TYPE (ledger origin of WIP / variances)");
    println!(
        "{:<18} {:>8} {:>18} {:>10}",
        "Type", "Count", "Total amount", "Orders"
    );
    println!("{}", "-".repeat(60));
    let mut app_total = 0.0;
    if let Some(rows) = body["data"].as_array() {
        for r in rows {
            let t = r["cost_type"].as_str().unwrap_or("?");
            let n = r["application_count"].as_i64().unwrap_or(0);
            let amt = money(&r["total_amount"]);
            let oc = r["order_count"].as_i64().unwrap_or(0);
            app_total += amt;
            println!("{t:<18} {n:>8} {amt:>18.2} {oc:>10}");
        }
    }
    println!("{}", "-".repeat(60));
    println!("{:<18} {:>8} {app_total:>18.2}", "TOTAL", "");
    println!("✓ cost applications report");

    // ----- 2. WIP valuation -----
    let (s, body) = ctx
        .client
        .get("/api/manufacturing/report/wip?as_of=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "wip report: {s} {body}");
    print_section("WIP VALUATION (materials + std labour + applied OH, less completed share)");
    println!(
        "{:<22} {:<18} {:>8} {:>10} {:>12} {:>12} {:>12} {:>14}",
        "Order", "SKU", "Status", "Open qty", "Materials", "Labour", "OH applied", "WIP value"
    );
    println!("{}", "-".repeat(120));
    let mut wip_total = 0.0;
    if let Some(rows) = body["data"].as_array() {
        for r in rows {
            let order = r["order_number"].as_str().unwrap_or("?");
            let sku = r["product_sku"].as_str().unwrap_or("?");
            let st = r["status"].as_str().unwrap_or("?");
            let open = money(&r["qty_open"]);
            let mat = money(&r["materials_applied"]);
            let lab = money(&r["labor_applied"]);
            let oh = money(&r["overhead_applied"]);
            let wip = money(&r["wip_value"]);
            wip_total += wip;
            println!(
                "{order:<22} {sku:<18} {st:>8} {open:>10.2} {mat:>12.2} {lab:>12.2} {oh:>12.2} {wip:>14.2}"
            );
        }
    }
    println!("{}", "-".repeat(120));
    println!("WIP total (open share) = {wip_total:.2}");
    println!("✓ WIP valuation report");

    // ----- 3. Production volume + unit cost -----
    let (s, body) = ctx
        .client
        .get("/api/manufacturing/report/production-volume?from=2026-01-01&to=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "production-volume: {s} {body}");
    print_section("PRODUCTION VOLUME & UNIT COST (where FG inventory cost originates)");
    println!(
        "{:<22} {:>6} {:>12} {:>12} {:>14} {:>12} {:>12} {:>14}",
        "SKU", "Orders", "Qty ord", "Qty done", "Materials", "Labour", "OH", "Unit cost"
    );
    println!("{}", "-".repeat(110));
    if let Some(rows) = body["data"].as_array() {
        for r in rows {
            let sku = r["product_sku"].as_str().unwrap_or("?");
            let n = r["orders"].as_i64().unwrap_or(0);
            let qo = money(&r["qty_ordered"]);
            let qc = money(&r["qty_completed"]);
            let mat = money(&r["materials_cost"]);
            let lab = money(&r["labor_cost"]);
            let oh = money(&r["overhead_applied"]);
            let uc = r
                .get("unit_cost_completed")
                .map(money)
                .unwrap_or(0.0);
            println!(
                "{sku:<22} {n:>6} {qo:>12.2} {qc:>12.2} {mat:>14.2} {lab:>12.2} {oh:>12.2} {uc:>14.4}"
            );
        }
    }
    println!("✓ production volume report");

    // ----- 4. Variances -----
    let (s, body) = ctx
        .client
        .get("/api/manufacturing/report/variances?from=2026-01-01&to=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "variances: {s} {body}");
    print_section("VARIANCE SUMMARY (links to P&L 550xxx accounts)");
    println!(
        "{:<22} {:<18} {:>12} {:>12} {:>12} {:>12}",
        "Order", "SKU", "Mat var", "Lab var", "OH var", "Total"
    );
    println!("{}", "-".repeat(95));
    if let Some(rows) = body["data"].as_array() {
        for r in rows {
            let order = r["order_number"].as_str().unwrap_or("?");
            let sku = r["product_sku"].as_str().unwrap_or("?");
            let mv = money(&r["material_usage_variance"]);
            let lv = money(&r["labor_efficiency_variance"]);
            let ov = money(&r["overhead_variance"]);
            let tv = money(&r["total_variance"]);
            println!("{order:<22} {sku:<18} {mv:>12.2} {lv:>12.2} {ov:>12.2} {tv:>12.2}");
        }
    }
    println!("✓ variance summary report");

    // ----- 5. Cost sheet for first WIP/completed order if any -----
    let (s, wip) = ctx
        .client
        .get("/api/manufacturing/report/wip?as_of=2026-12-31")
        .await
        .map_err(|e| e.to_string())?;
    assert!(ok(s), "wip for cost sheet: {s}");
    if let Some(first) = wip["data"].as_array().and_then(|a| a.first()) {
        let uuid = first["order_uuid"].as_str().unwrap_or("");
        let order = first["order_number"].as_str().unwrap_or("?");
        if !uuid.is_empty() {
            let (s, body) = ctx
                .client
                .get(&format!("/api/manufacturing/report/order-cost/{uuid}"))
                .await
                .map_err(|e| e.to_string())?;
            assert!(ok(s), "order cost sheet: {s} {body}");
            print_section(&format!("ORDER COST SHEET — {order}"));
            println!(
                "{:<12} {:<16} {:<40} {:>12} {:>14}",
                "Section", "Type", "Reference", "Qty", "Amount"
            );
            println!("{}", "-".repeat(100));
            if let Some(rows) = body["data"].as_array() {
                for r in rows {
                    let sec = r["section"].as_str().unwrap_or("");
                    let lt = r["line_type"].as_str().unwrap_or("");
                    let rf = r["reference"].as_str().unwrap_or("");
                    let q = r.get("quantity").map(money).unwrap_or(0.0);
                    let a = r.get("amount").map(money).unwrap_or(0.0);
                    println!("{sec:<12} {lt:<16} {rf:<40} {q:>12.4} {a:>14.2}");
                }
            }
            println!("✓ order cost sheet for {order}");
        }
    } else {
        println!("· no production orders yet — run e2e_08 first for cost sheets");
    }

    print_section("HOW TO READ THESE AGAINST THE FINANCIAL STATEMENTS");
    println!(
        "• DirectMaterial / DirectLabor / AppliedOverhead applications → WIP (110702) then FG on completion."
    );
    println!("• ActualOverhead sits in OH control and drives overhead variance (550400), not WIP.");
    println!("• Material usage variance (550100) is order.material_usage_variance on completion.");
    println!("• Unit cost on production-volume ≈ materials+labour+OH applied / qty completed → FG inventory.");
    println!("• Revenue still comes from sales (e2e_09), not these reports — compare COGS vs unit cost × qty sold.");
    println!("✅ manufacturing_cost_origin_reports OK for {}", ctx.company_name);
    Ok(())
}
