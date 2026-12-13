//! Financial statements + manufacturing management reports (tabular).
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

fn money_val(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0)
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

fn fmt_f(n: f64) -> String {
    fmt_money(&format!("{n:.2}"))
}

fn print_header(title: &str) {
    println!();
    println!("{}", "=".repeat(126));
    println!("{title}");
    println!("{}", "=".repeat(126));
}

fn print_trial_balance(body: &Value) {
    print_header("TRIAL BALANCE");
    println!(
        "{:<10} {:<40} {:>24} {:>24} {:>24}",
        "Code", "Account", "Debit", "Credit", "Balance"
    );
    println!("{}", "-".repeat(126));
    let mut td = 0.0;
    let mut tc = 0.0;
    for r in data_array(body) {
        let code = s(r, "code");
        let name = {
            let n = s(r, "name");
            if n.is_empty() {
                s(r, "account_name")
            } else {
                n
            }
        };
        let debit = s(r, "debit");
        let credit = s(r, "credit");
        let bal = s(r, "balance");
        td += parse_amount(&debit);
        tc += parse_amount(&credit);
        println!(
            "{:<10} {:<40} {:>24} {:>24} {:>24}",
            code,
            name.chars().take(40).collect::<String>(),
            fmt_money(&debit),
            fmt_money(&credit),
            fmt_money(&bal)
        );
    }
    println!("{}", "-".repeat(126));
    println!(
        "{:<10} {:<40} {:>24} {:>24}",
        "",
        "TOTALS",
        fmt_f(td),
        fmt_f(tc)
    );
}

fn collect_leaves(n: &Value, out: &mut Vec<(String, String, String, f64)>) {
    let code = s(n, "code");
    let name = s(n, "name");
    let cat = s(n, "category");
    let total = money_val(n.get("total").unwrap_or(&Value::Null));
    let children = n
        .get("children")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    if children.is_empty() {
        if !code.is_empty() {
            out.push((code, name, cat, total));
        }
        return;
    }
    // parent header with blank amount optional — show parent then children
    if !code.is_empty() && !code.starts_with("TOTAL") {
        out.push((code.clone(), name.clone(), cat.clone(), total));
    }
    for c in &children {
        collect_leaves(c, out);
    }
}

fn print_tree_statement(title: &str, body: &Value) {
    print_header(title);
    println!(
        "{:<12} {:<52} {:>24}",
        "Code", "Account / Line", "Amount"
    );
    println!("{}", "-".repeat(90));
    let mut rows: Vec<(String, String, String, f64)> = Vec::new();
    if let Some(arr) = body.get("data").and_then(|d| d.as_array()) {
        for n in arr {
            collect_leaves(n, &mut rows);
        }
    }
    for (code, name, _cat, total) in rows {
        println!(
            "{:<12} {:<52} {:>24}",
            code,
            name.chars().take(52).collect::<String>(),
            fmt_f(total)
        );
    }
    println!("{}", "-".repeat(90));
}

fn print_equity_change(body: &Value) {
    print_header("STATEMENT OF CHANGES IN EQUITY");
    println!(
        "{:<10} {:<24} {:>24} {:>24} {:>24} {:>24}",
        "Code", "Component", "Opening", "Issues/contrib", "Profit", "Closing"
    );
    println!("{}", "-".repeat(135));
    for r in data_array(body) {
        println!(
            "{:<10} {:<24} {:>24} {:>24} {:>24} {:>24}",
            s(r, "code"),
            {
                let n = s(r, "name");
                n.chars().take(24).collect::<String>()
            },
            fmt_money(&s(r, "opening")),
            fmt_money(&s(r, "issues")),
            fmt_money(&s(r, "profit")),
            fmt_money(&s(r, "closing")),
        );
    }
    println!("{}", "-".repeat(135));
}

fn print_desc_amount(title: &str, body: &Value) {
    print_header(title);
    println!("{:<64} {:>24}", "Description", "Amount");
    println!("{}", "-".repeat(90));
    for r in data_array(body) {
        let desc = s(r, "description");
        let amt = money_val(r.get("amount").unwrap_or(&Value::Null));
        println!("{:<64} {:>24}", desc.chars().take(64).collect::<String>(), fmt_f(amt));
    }
    println!("{}", "-".repeat(90));
}

fn print_order_costs(body: &Value) {
    print_header("PRODUCTION ORDER COST SHEET");
    println!(
        "{:<18} {:<22} {:>10} {:>10} {:>16} {:>14} {:>14} {:>14} {:>12}",
        "Order", "Product", "Qty ord", "Qty done", "Materials", "Labour", "OH appl", "Actual tot", "Variance"
    );
    println!("{}", "-".repeat(140));
    for r in data_array(body) {
        println!(
            "{:<18} {:<22} {:>10} {:>10} {:>16} {:>14} {:>14} {:>14} {:>12}",
            s(r, "order_number").chars().take(18).collect::<String>(),
            s(r, "product_name").chars().take(22).collect::<String>(),
            fmt_f(money_val(r.get("quantity_ordered").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("quantity_completed").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("actual_material").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("labor_cost").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("applied_overhead").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("actual_total_cost").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("total_variance").unwrap_or(&Value::Null))),
        );
    }
    println!("{}", "-".repeat(140));
    println!("Note: labour = ActualLabor when recorded, else routing DirectLabor (not both).");
    println!("Standard unit cost uses current item.standard_cost (not a historical price snapshot).");
}

fn print_variances(body: &Value) {
    print_header("MANUFACTURING VARIANCE STATEMENT");
    println!(
        "{:<18} {:<22} {:>14} {:>14} {:>14} {:>14} {:>14}",
        "Order", "Product", "Material", "Labour", "Overhead", "Total", "Sign"
    );
    println!("{}", "-".repeat(120));
    for r in data_array(body) {
        println!(
            "{:<18} {:<22} {:>14} {:>14} {:>14} {:>14} {:>14}",
            s(r, "order_number").chars().take(18).collect::<String>(),
            s(r, "product_name").chars().take(22).collect::<String>(),
            fmt_f(money_val(r.get("material_variance").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("labor_variance").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("overhead_variance").unwrap_or(&Value::Null))),
            fmt_f(money_val(r.get("total_variance").unwrap_or(&Value::Null))),
            s(r, "variance_sign"),
        );
    }
    println!("{}", "-".repeat(120));
    println!("Convention: positive = unfavourable, negative = favourable (module).");
    println!("Figures are aggregate variances stored on production orders (not price/usage splits).");
}

fn render_report(path: &str, body: &Value) {
    if path.contains("trial-balance") {
        print_trial_balance(body);
    } else if path.contains("balancesheet") {
        print_tree_statement("STATEMENT OF FINANCIAL POSITION (Balance Sheet)", body);
    } else if path.contains("/income") {
        print_tree_statement("STATEMENT OF COMPREHENSIVE INCOME (P&L)", body);
    } else if path.contains("cashflow") {
        print_tree_statement("STATEMENT OF CASH FLOWS (Indirect)", body);
    } else if path.contains("change-of-equity") {
        print_equity_change(body);
    } else if path.contains("/cogm") {
        print_desc_amount("COST OF GOODS MANUFACTURED", body);
    } else if path.contains("order-costs") {
        print_order_costs(body);
    } else if path.contains("variances") {
        print_variances(body);
    } else if path.contains("wip-reconciliation") {
        print_desc_amount("WIP RECONCILIATION", body);
    } else {
        print_header(path);
        println!("{body}");
    }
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

    // Manufacturing management reports (Reports module)
    let wip = "110702";
    for path in [
        format!(
            "/api/reports/manufacturing/cogm?from=2026-01-01&to=2026-12-31&wip_account={wip}"
        ),
        format!(
            "/api/reports/manufacturing/order-costs?from=2026-01-01&to=2026-12-31"
        ),
        format!(
            "/api/reports/manufacturing/variances?from=2026-01-01&to=2026-12-31"
        ),
        format!(
            "/api/reports/manufacturing/wip-reconciliation?from=2026-01-01&to=2026-12-31&wip_account={wip}"
        ),
    ] {
        let (status, body) = ctx.client.get(&path).await?;
        assert!(
            status.is_success(),
            "report {path} failed ({status}): {body}"
        );
        render_report(&path, &body);
        println!("✓ {path}");
    }

    println!(
        "✅ statements + manufacturing reports for {} ({})",
        ctx.company_name, ctx.company_id
    );
    let _ = ctx.save_state();
    Ok(())
}
