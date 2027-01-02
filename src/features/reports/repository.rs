// src/features/reports/repository.rs
use crate::{interface::api::errors::AppError, models::reports::*};

use async_trait::async_trait;
use bigdecimal::{BigDecimal, FromPrimitive, Zero};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

//=====================================================================
// Helpers
//=====================================================================
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AccountBalance {
    pub code: String,
    pub name: String,
    pub category: String,
    pub cash_flow_category: Option<String>,
    pub normal_balance: String,
    pub is_contra: bool,
    pub end_balance: BigDecimal,
    pub begin_balance: BigDecimal,
}

fn prettify_activity_name(activity_type: &str) -> String {
    activity_type
        .split('_')
        .map(|s: &str| {
            let mut chars: std::str::Chars<'_> = s.chars();

            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

#[derive(Serialize, Debug, Clone, Deserialize)]
pub struct ForceReload {
    pub force_reload: bool,
}

#[async_trait]
pub trait ReportRepository: Send + Sync {
    fn calculate_wc_adjustment(&self, acc: &AccountBalance, delta: &BigDecimal) -> BigDecimal;

    async fn get_balancesheet(
        &self,
        pool: &PgPool,
        as_of: NaiveDate,
    ) -> Result<Vec<Node>, AppError>;

    async fn get_balancesheet_comparison(
        &self,
        pool: &PgPool,
        as_of_1: NaiveDate,
        as_of_2: NaiveDate,
    ) -> Result<Vec<BalanceSheetCompareRow>, AppError>;

    async fn income_statement(
        &self,
        pool: &PgPool,
        period_start: NaiveDate,
        period_end: NaiveDate,
    ) -> Result<Vec<Node>, AppError>;

    async fn get_cf_direct(
        &self,
        pool: &PgPool,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<Node>, AppError>;

    async fn get_cf_indirect(
        &self,
        pool: &PgPool,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<Node>, AppError>;

    async fn get_change_of_equity(
        &self,
        pool: &PgPool,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<EquityChangeRow>, AppError>;

    async fn get_aging_ar(
        &self,
        pool: &PgPool,
        customer_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<ArAgingDto>, AppError>;

    async fn get_aging_ap(
        &self,
        pool: &PgPool,
        vendor_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<ApAgingDto>, AppError>;

    async fn get_sales_report(
        &self,
        pool: &PgPool,
        customer_uuid: Uuid,
        user_id: Uuid,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<CashbookRowDto>, AppError>;

    async fn get_purchase_report(
        &self,
        pool: &PgPool,
        vendor_uuid: Uuid,
        user_id: Uuid,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<CashbookRowDto>, AppError>;

    async fn get_trial_balance(
        &self,
        pool: &PgPool,
        as_of: NaiveDate,
    ) -> Result<Vec<TrialBalanceRow>, AppError>;

    async fn get_inventory_valuation(
        &self,
        pool: &PgPool,
        user_id: Uuid,
    ) -> Result<InventoryValuationDto, AppError>;

    async fn get_customer_report(
        &self,
        pool: &PgPool,
        user_id: Uuid,
    ) -> Result<CustomerStatementDto, AppError>;

    async fn get_payroll(
        &self,
        pool: &PgPool,
        user_id: Uuid,
    ) -> Result<PayrollSummaryDto, AppError>;

    async fn get_cogm(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        wip_account: &str,
    ) -> Result<Vec<ManufacturingStatementRow>, AppError>;

    async fn get_production_order_costs(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        order_number: Option<String>,
    ) -> Result<Vec<ProductionOrderCostRow>, AppError>;

    async fn get_manufacturing_variances(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<ManufacturingVarianceRow>, AppError>;

    async fn get_wip_reconciliation(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        wip_account: &str,
    ) -> Result<Vec<ManufacturingStatementRow>, AppError>;


    async fn refresh_reports(&self, pool: &PgPool, payload: &ForceReload) -> Result<(), AppError>;
}

pub struct PostgresReportRepo;

impl PostgresReportRepo {
    pub fn new() -> Self {
        Self
    }
}
#[async_trait]
impl ReportRepository for PostgresReportRepo {
    async fn get_balancesheet(
        &self,
        pool: &PgPool,
        as_of: NaiveDate,
    ) -> Result<Vec<Node>, AppError> {
        // 1) Pull flat balances from accounts table
        let rows: Vec<FlatAccount> = sqlx::query_as::<_, FlatAccount>(
            r#"SELECT
                acc.code,
                acc.name,
                acc.parent_code,
                acc.category,
                acc.normal_balance,
                acc.is_contra,
                COALESCE(SUM(te.debit) FILTER (WHERE txn.txn_date <= $1), 0)
                - COALESCE(SUM(te.credit) FILTER (WHERE txn.txn_date <= $1), 0)
                    AS balance
                FROM accounting.accounts acc
                LEFT JOIN accounting.transaction_entries te
                    ON te.account_uuid = acc.uuid
                LEFT JOIN accounting.transactions txn
                    ON txn.uuid = te.transaction_uuid
                WHERE acc.category IN ('asset', 'liability', 'equity')
                GROUP BY acc.code, acc.name, acc.parent_code,
                    acc.category, acc.normal_balance, acc.is_contra
            "#
        )
        .bind(as_of)
        .fetch_all(pool)
        .await?;

        // 2) Normalize sign si:
        //  income  => positive when credit >  debit
        //  expense => positive when debit  > credit
        let mut nodes: HashMap<String, Node> = HashMap::new();
        let mut children_map: HashMap<String, Vec<String>> = HashMap::new();

        for row in &rows {
            let mut signed: BigDecimal = row.balance.clone();

            // credit normal accounts (income) should be positive when credits exceed debits
            if row.normal_balance == "cr" {
                signed = -signed;
            }
            if row.is_contra {
                signed = -signed;
            }

            nodes.insert(
                row.code.clone(),
                Node {
                    code: row.code.clone(),
                    name: row.name.clone(),
                    category: row.category.clone(),
                    total: signed,
                    children: vec![],
                },
            );

            if let Some(p) = &row.parent_code {
                children_map
                    .entry(p.to_string())
                    .or_default()
                    .push(row.code.clone());
            }
        }

        // 3) Build + aggregate in one recursive closure
        fn build(
            code: &str,
            nodes: &mut HashMap<String, Node>,
            children_map: &HashMap<String, Vec<String>>,
        ) -> Option<Node> {
            let mut node = nodes.remove(code)?;

            if let Some(children) = children_map.get(code) {
                for c in children {
                    if let Some(child) = build(c, nodes, children_map) {
                        node.total += child.total.clone();
                        node.children.push(child);
                    }
                }
            }

            // 4) Prune zero branches
            if node.total.abs() < BigDecimal::from_f64(0.01).unwrap() && node.children.is_empty() {
                None
            } else {
                Some(node)
            }
        }

        // 5) Roots = accounts without parent
        let root_codes: Vec<String> = nodes
            .keys()
            .filter(|code| {
                !children_map
                    .values()
                    .any(|v: &Vec<String>| v.contains(code))
            })
            .cloned()
            .collect();

        // 6) Build final forest
        let mut result: Vec<Node> = Vec::new();
        for code in root_codes {
            if let Some(tree) = build(&code, &mut nodes, &children_map) {
                result.push(tree);
            }
        }

        // 7) Balance Sheet specific balances
        let mut total_assets = BigDecimal::from(0);
        let mut total_liabilities = BigDecimal::from(0);
        let mut total_equity = BigDecimal::from(0);

        for node in &result {
            match node.category.as_str() {
                "asset" => total_assets += node.total.clone(),
                "liability" => total_liabilities += node.total.clone(),
                "equity" => total_equity += node.total.clone(),
                _ => (),
            }
        }

        // Current-year earnings not yet closed to RE — derive from P&L YTD
        let ytd_start = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap_or(as_of);
        let cy_earnings = match self.income_statement(pool, ytd_start, as_of).await {
            Ok(income_nodes) => income_nodes
                .iter()
                .find(|n| n.code == "NET_PROFIT")
                .map(|n| n.total.clone())
                .unwrap_or_else(BigDecimal::zero),
            Err(_) => BigDecimal::zero(),
        };

        if cy_earnings.abs() >= BigDecimal::from_f64(0.01).unwrap_or_else(BigDecimal::zero) {
            result.push(Node {
                code: "310300-CY".to_string(),
                name: "Current Year Earnings".to_string(),
                category: "equity".to_string(),
                total: cy_earnings.clone(),
                children: vec![],
            });
            total_equity += cy_earnings.clone();
        }

        let total_liabilities_equity = total_liabilities.clone() + total_equity.clone();

        result.push(Node {
            code: "TOTAL_ASSETS".to_string(),
            name: "Total Assets".to_string(),
            category: "computed".to_string(),
            total: total_assets,
            children: vec![],
        });

        result.push(Node {
            code: "TOTAL_LIABILITIES".to_string(),
            name: "Total Liabilities".to_string(),
            category: "computed".to_string(),
            total: total_liabilities,
            children: vec![],
        });

        result.push(Node {
            code: "TOTAL_EQUITY".to_string(),
            name: "Total Equity".to_string(),
            category: "computed".to_string(),
            total: total_equity,
            children: vec![],
        });

        result.push(Node {
            code: "TOTAL_LIABILITIES_EQUITY".to_string(),
            name: "Total Liabilities + Equity".to_string(),
            category: "computed".to_string(),
            total: total_liabilities_equity,
            children: vec![],
        });

        Ok(result)
    }

    //=====================================================================
    // Repo Function
    //=====================================================================

    async fn get_cf_direct(
        &self,
        pool: &PgPool,
        period_start: NaiveDate,
        period_close: NaiveDate,
    ) -> Result<Vec<Node>, AppError> {
        //=================================================================
        // 1. Fetch cash flow rows
        //=================================================================

        let rows: Vec<CashFlowRow> = sqlx::query_as::<_, CashFlowRow>(
            r#"
                SELECT
                    cfe.transaction_uuid,
                    cfe.transaction_entry_uuid,
                    cfe.activity_section,
                    cfe.activity_type,
                    cfe.direction,
                    cfe.amount,
                    cfe.description,
                    cfe.txn_date
                FROM accounting.cash_flow_entries cfe
                JOIN accounting.transactions txn
                    ON txn.uuid = cfe.transaction_uuid
                WHERE cfe.txn_date >= $1
                  AND cfe.txn_date < ($2 + INTERVAL '1 day')
                  AND txn.posted = TRUE;
            "#,
        )
        .bind(period_start)
        .bind(period_close)
        .fetch_all(pool)
        .await?;

        //=====================================================================
        // DTOs
        //=====================================================================

        #[derive(Debug, Clone)]
        struct TransactionGroup {
            transaction_uuid: Uuid,
            description: String,
            total: BigDecimal,
            lines: Vec<CashFlowRow>,
        }

        #[derive(Debug, Clone)]
        struct ActivityGroup {
            section: String,
            activity_type: String,
            total: BigDecimal,
            transactions: Vec<TransactionGroup>,
        }

        #[derive(Debug, sqlx::FromRow)]
        pub struct CashBalanceRow {
            pub opening_cash: BigDecimal,
        }

        //=================================================================
        // 2. Hierarchical aggregation
        //
        // Structure:
        //
        // Section
        //   -> Activity Type
        //        -> Transactions
        //              -> Cash Lines
        //=================================================================

        let mut activity_groups: HashMap<(String, String), ActivityGroup> = HashMap::new();

        for row in rows {
            //=============================================================
            // Determine signed amount
            //=============================================================

            let signed_amount: BigDecimal = if row.direction == "inflow" {
                row.amount.clone()
            } else {
                -row.amount.clone()
            };

            //=============================================================
            // Activity key
            //=============================================================

            let activity_key: (String, String) =
                (row.activity_section.clone(), row.activity_type.clone());

            //=============================================================
            // Get or create activity group
            //=============================================================

            let activity_group: &mut ActivityGroup =
                activity_groups
                    .entry(activity_key)
                    .or_insert(ActivityGroup {
                        section: row.activity_section.clone(),
                        activity_type: row.activity_type.clone(),
                        total: BigDecimal::from(0),
                        transactions: vec![],
                    });

            //=============================================================
            // Add to activity total
            //=============================================================

            activity_group.total += signed_amount.clone();

            //=============================================================
            // Locate transaction group
            //=============================================================

            if let Some(existing_txn) = activity_group
                .transactions
                .iter_mut()
                .find(|txn| txn.transaction_uuid == row.transaction_uuid)
            {
                existing_txn.total += signed_amount.clone();

                existing_txn.lines.push(row);
            } else {
                activity_group.transactions.push(TransactionGroup {
                    transaction_uuid: row.transaction_uuid,
                    description: row
                        .description
                        .clone()
                        .unwrap_or_else(|| "Transaction".to_string()),
                    total: signed_amount.clone(),
                    lines: vec![row],
                });
            }
        }

        //=================================================================
        // 3. Build section trees dynamically
        //=================================================================

        let mut section_nodes: HashMap<String, Vec<Node>> = HashMap::new();

        let mut section_totals: HashMap<String, BigDecimal> = HashMap::new();

        for (_, activity_group) in activity_groups {
            //=============================================================
            // Build transaction nodes
            //=============================================================

            let mut transaction_nodes: Vec<Node> = vec![];

            for txn in activity_group.transactions {
                //=========================================================
                // Optional line-level children
                //=========================================================

                let mut line_nodes: Vec<Node> = vec![];

                for line in txn.lines {
                    let signed_amount: BigDecimal = if line.direction == "inflow" {
                        line.amount.clone()
                    } else {
                        -line.amount.clone()
                    };

                    line_nodes.push(Node {
                        code: line
                            .transaction_entry_uuid
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "line".to_string()),
                        name: line
                            .description
                            .clone()
                            .unwrap_or_else(|| "Cash Line".to_string()),
                        category: "cashflow_line".to_string(),
                        total: signed_amount,
                        children: vec![],
                    });
                }

                //=========================================================
                // Transaction node
                //=========================================================

                transaction_nodes.push(Node {
                    code: txn.transaction_uuid.to_string(),
                    name: txn.description,
                    category: "cashflow_transaction".to_string(),
                    total: txn.total,
                    children: line_nodes,
                });
            }

            //=============================================================
            // Activity node
            //=============================================================

            let activity_node: Node = Node {
                code: activity_group.activity_type.clone(),
                name: prettify_activity_name(&activity_group.activity_type),
                category: "cashflow_activity".to_string(),
                total: activity_group.total.clone(),
                children: transaction_nodes,
            };

            //=============================================================
            // Insert into section map
            //=============================================================

            section_nodes
                .entry(activity_group.section.clone())
                .or_insert(vec![])
                .push(activity_node);

            //=============================================================
            // Update section totals
            //=============================================================

            let entry: &mut BigDecimal = section_totals
                .entry(activity_group.section.clone())
                .or_insert(BigDecimal::from(0));

            *entry += activity_group.total.clone();
        }

        //=================================================================
        // 4. Build top-level section nodes
        //=================================================================

        let mut result: Vec<Node> = vec![];

        let mut net_cash_flow: BigDecimal = BigDecimal::from(0);

        let ordered_sections: Vec<(&str, &str)> = vec![
            ("operating", "Cash Flows from Operating Activities"),
            ("investing", "Cash Flows from Investing Activities"),
            ("financing", "Cash Flows from Financing Activities"),
        ];

        for (section_code, section_name) in ordered_sections {
            let children: Vec<Node> = section_nodes.remove(section_code).unwrap_or_default();

            let total: BigDecimal = section_totals
                .remove(section_code)
                .unwrap_or(BigDecimal::from(0));

            net_cash_flow += total.clone();

            result.push(Node {
                code: section_code.to_uppercase(),
                name: section_name.to_string(),
                category: "cashflow_section".to_string(),
                total,
                children,
            });
        }

        //=================================================================
        // 5. Opening cash
        //=================================================================

        let opening: CashBalanceRow = sqlx::query_as::<_, CashBalanceRow>(
            r#"
            SELECT COALESCE(SUM(te.debit - te.credit), 0) AS opening_cash
            FROM accounting.transaction_entries te
            JOIN accounting.accounts acc
                ON acc.uuid = te.account_uuid
            JOIN accounting.transactions txn
                ON txn.uuid = te.transaction_uuid
            WHERE acc.cash_flow_category = 'cash'
              AND txn.posted = TRUE
              AND txn.txn_date < $1
            "#,
        )
        .bind(period_start)
        .fetch_one(pool)
        .await?;

        //=================================================================
        // 6. Closing cash
        //=================================================================

		let closing_cash: BigDecimal = sqlx::query_scalar(
		    r#"
		    SELECT COALESCE(SUM(te.debit - te.credit), 0)
		    FROM accounting.transaction_entries te
		    JOIN accounting.accounts acc
		        ON acc.uuid = te.account_uuid
		    JOIN accounting.transactions txn
		        ON txn.uuid = te.transaction_uuid
		    WHERE acc.cash_flow_category = 'cash'
		      AND txn.posted = TRUE
		      AND txn.txn_date <= $1
		    "#,
		)
		.bind(period_close)
		.fetch_one(pool)
		.await?;
		
		let book_net = closing_cash.clone() - opening.opening_cash.clone();
		
        // let closing_cash: BigDecimal = opening.opening_cash.clone() + net_cash_flow.clone();

        //=================================================================
        // 7. Computed nodes
        //=================================================================

        result.push(Node {
            code: "NET_CASH_FLOW".to_string(),
            name: "Net Increase / (Decrease) in Cash".to_string(),
            category: "computed".to_string(),
            total: book_net.clone(),
            children: vec![],
        });

        result.push(Node {
            code: "OPENING_CASH".to_string(),
            name: "Cash at Beginning of Period".to_string(),
            category: "computed".to_string(),
            total: opening.opening_cash,
            children: vec![],
        });

        result.push(Node {
            code: "CLOSING_CASH".to_string(),
            name: "Cash at End of Period".to_string(),
            category: "computed".to_string(),
            total: closing_cash,
            children: vec![],
        });

        Ok(result)
    }

    fn calculate_wc_adjustment(&self, acc: &AccountBalance, delta: &BigDecimal) -> BigDecimal {
        let mut adj: BigDecimal = delta.clone();

        // 1. Apply category logic
        match acc.category.as_str() {
            "asset" => {
                // Increase in assets uses cash
                adj = -adj;
            }
            "liability" | "equity" => {
                // Increase in liability/equity provides cash (before normal_balance flip)
            }
            _ => return BigDecimal::zero(),
        }

        // 2. Credit-normal accounts store signed balances differently
        if acc.normal_balance == "cr" {
            adj = -adj.clone();
        }
        if acc.is_contra {
            adj = -adj.clone();
        }

        adj
    }

    async fn get_cf_indirect(
        &self,
        pool: &PgPool,
        period_start: NaiveDate,
        period_end: NaiveDate,
    ) -> Result<Vec<Node>, AppError> {
        // 1. Get Net Profit from your existing income statement
        let income_nodes: Vec<Node> = self
            .income_statement(pool, period_start, period_end)
            .await?;
        let net_profit: BigDecimal = income_nodes
            .iter()
            .find(|n: &&Node| n.code == "NET_PROFIT")
            .map(|n: &Node| n.total.clone())
            .unwrap_or_else(BigDecimal::zero);

        // 2. Fetch all relevant account balances
        let accounts: Vec<AccountBalance> = sqlx::query_as::<_, AccountBalance>(
            r#"
            SELECT
                a.code, a.name, a.category, a.cash_flow_category, a.normal_balance,
                a.is_contra, a.current_balance AS end_balance,
                COALESCE(a.current_balance, 0) - COALESCE(
                    SUM(te.amount) FILTER (
                        WHERE txn.txn_date BETWEEN $1 AND $2
                    ), 0
                ) AS begin_balance
            FROM accounting.accounts a
            LEFT JOIN accounting.transaction_entries te
                ON te.account_uuid = a.uuid
            LEFT JOIN accounting.transactions txn
                ON txn.uuid = te.transaction_uuid
            WHERE a.is_active = true
              AND a.cash_flow_category IS NOT NULL
              AND a.cash_flow_category IN (
                  'non-cash', 'working-capital', 'investing', 'financing'
              )
              AND a.current_balance != 0
            GROUP BY a.code, a.name, a.category, a.cash_flow_category,
                a.normal_balance, a.is_contra, a.current_balance
        "#
        )
        .bind(period_start)
        .bind(period_end)
        .fetch_all(pool)
        .await?; 

        // 3. Calculate adjustments
        let mut non_cash_adjustments: BigDecimal = BigDecimal::zero();
        let mut working_capital_changes: BigDecimal = BigDecimal::zero();
        let mut inv_total: BigDecimal = BigDecimal::zero();
        let mut fin_total: BigDecimal = BigDecimal::zero();
        let mut wc_nodes: Vec<Node> = vec![];
        let mut nc_nodes: Vec<Node> = vec![];
        let mut inv_nodes: Vec<Node> = vec![];
        let mut fin_nodes: Vec<Node> = vec![];

        for acc in &accounts {
            let delta: BigDecimal = acc.end_balance.clone() - acc.begin_balance.clone();

            // Check that the account is not zero to proceed
            if delta.abs() < BigDecimal::from_f64(0.01).unwrap() {
                continue;
            }

            match acc.cash_flow_category.as_deref() {
                Some("non-cash") => {
                    // Only true non-cash charges (depreciation / amortisation).
                    // Production variances are already inside net profit — do not double-count.
                    let lname = acc.name.to_lowercase();
                    let is_depr = lname.contains("depreciat")
                        || lname.contains("amortis")
                        || lname.contains("amortiz")
                        || acc.code.starts_with("6208")
                        || acc.code.starts_with("5408");
                    if !is_depr {
                        continue;
                    }
                    // Period charge ≈ movement (end - begin) with expense sign
                    let charge = delta.clone();
                    non_cash_adjustments += charge.clone();
                    nc_nodes.push(Node {
                        code: acc.code.clone(),
                        name: acc.name.clone(),
                        category: "non_cash".to_string(),
                        total: charge,
                        children: vec![],
                    });
                }
                Some("working-capital") => {
                    let adjustment: BigDecimal = self.calculate_wc_adjustment(acc, &delta);
                    working_capital_changes += adjustment.clone();
                    wc_nodes.push(Node {
                        code: acc.code.clone(),
                        name: acc.name.clone(),
                        category: "working_capital".to_string(),
                        total: adjustment,
                        children: vec![],
                    });
                }
                Some("investing") => {
                    if acc.category != "asset" {
                        continue;
                    }
                    let adjustment = self.calculate_wc_adjustment(acc, &delta);
                    inv_total += adjustment.clone();
                    inv_nodes.push(Node {
                        code: acc.code.clone(),
                        name: acc.name.clone(),
                        category: "investing_line".to_string(),
                        total: adjustment,
                        children: vec![],
                    });
                }
                Some("financing") => {
                    // RE is explained by net profit — do not double count
                    if acc.code == "310300" || acc.name.to_lowercase().contains("retained") {
                        continue;
                    }
                    if acc.category != "liability" && acc.category != "equity" {
                        continue;
                    }
                    let adjustment = self.calculate_wc_adjustment(acc, &delta);
                    fin_total += adjustment.clone();
                    fin_nodes.push(Node {
                        code: acc.code.clone(),
                        name: acc.name.clone(),
                        category: "financing_line".to_string(),
                        total: adjustment,
                        children: vec![],
                    });
                }
                _ => {}
            }
        }

        let cash_from_operations: BigDecimal =
            net_profit.clone() + &non_cash_adjustments + working_capital_changes.clone();

        // 4. Build the tree (same structure as direct method)
        let mut result: Vec<Node> = vec![];

        // Operating Section (Indirect)
        let mut operating_children: Vec<Node> = vec![Node {
            code: "NET_PROFIT".to_string(),
            name: "Net Profit / (Loss)".to_string(),
            category: "cashflow_line".to_string(),
            total: net_profit,
            children: vec![],
        }];

        if !non_cash_adjustments.is_zero() {
            operating_children.push(Node {
                code: "NON_CASH_ADJ".to_string(),
                name: "Adjustments for non-cash items".to_string(),
                category: "cashflow_line".to_string(),
                total: non_cash_adjustments,
                children: nc_nodes,
            });
        }

        if !wc_nodes.is_empty() {
            operating_children.push(Node {
                code: "WC_CHANGES".to_string(),
                name: "Changes in Working Capital".to_string(),
                category: "cashflow_activity".to_string(),
                total: working_capital_changes,
                children: wc_nodes,
            });
        }

        let operating_node: Node = Node {
            code: "OPERATING".to_string(),
            name: "Cash Flows from Operating Activities".to_string(),
            category: "cashflow_section".to_string(),
            total: cash_from_operations.clone(),
            children: operating_children,
        };
        result.push(operating_node);

        // 5. Investing & Financing from BS movements (cash_flow_entries often empty).
        result.push(Node {
            code: "INVESTING".to_string(),
            name: "Cash Flows from Investing Activities".to_string(),
            category: "cashflow_section".to_string(),
            total: inv_total.clone(),
            children: inv_nodes,
        });
        result.push(Node {
            code: "FINANCING".to_string(),
            name: "Cash Flows from Financing Activities".to_string(),
            category: "cashflow_section".to_string(),
            total: fin_total.clone(),
            children: fin_nodes,
        });

        // 6. Section-based net (explanatory)
        // let section_net: BigDecimal = result
        //     .iter()
        //     .filter(|n| matches!(n.code.as_str(), "OPERATING" | "INVESTING" | "FINANCING"))
        //     .map(|n: &Node| n.total.clone())
        //     .sum::<BigDecimal>();

        // Cash balances are calculated using the accounting date,
        // not the wall-clock entry creation timestamp.
        let opening_cash: BigDecimal = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(te.debit - te.credit), 0)
            FROM accounting.transaction_entries te
            JOIN accounting.accounts acc
                ON acc.uuid = te.account_uuid
            JOIN accounting.transactions txn
                ON txn.uuid = te.transaction_uuid
            WHERE acc.cash_flow_category = 'cash'
              AND txn.txn_date < $1
            "#,
        )
        .bind(period_start)
        .fetch_one(pool)
        .await?;
        
        let closing_cash: BigDecimal = sqlx::query_scalar(
            r#"
            SELECT COALESCE(SUM(te.debit - te.credit), 0)
            FROM accounting.transaction_entries te
            JOIN accounting.accounts acc
                ON acc.uuid = te.account_uuid
            JOIN accounting.transactions txn
                ON txn.uuid = te.transaction_uuid
            WHERE acc.cash_flow_category = 'cash'
              AND txn.txn_date <= $1
            "#,
        )
        .bind(period_end)
        .fetch_one(pool)
        .await?;

        let book_net = closing_cash.clone() - opening_cash.clone();

        result.push(Node {
            code: "NET_CASH_FLOW".to_string(),
            name: "Net Increase / (Decrease) in Cash".to_string(),
            category: "computed".to_string(),
            total: book_net.clone(),
            children: vec![],
        });

        // Bridge residual so sections + residual = book movement
        let classified_net: BigDecimal = result
            .iter()
            .filter(|n| matches!(
                n.code.as_str(),
                "OPERATING" | "INVESTING" | "FINANCING"
            ))
            .map(|n| n.total.clone())
            .sum();
        
        let unclassified = book_net.clone() - classified_net;
        
        if !unclassified.is_zero() {
            result.push(Node {
                code: "UNCLASSIFIED_CASH_MOVEMENTS".to_string(),
                name: "Unclassified cash movements — investigate COA classification"
                    .to_string(),
                category: "warning".to_string(),
                total: unclassified,
                children: vec![],
            });
        }

        // let residual = book_net.clone() - section_net.clone();
        // if residual.abs() >= BigDecimal::from_f64(0.01).unwrap_or_else(BigDecimal::zero) {
        //     result.push(Node {
        //         code: "CF_RESIDUAL".to_string(),
        //         name: "Classification residual (sections vs cashbook)".to_string(),
        //         category: "computed".to_string(),
        //         total: residual,
        //         children: vec![],
        //     });
        // }

        result.push(Node {
            code: "OPENING_CASH".to_string(),
            name: "Cash at Beginning of Period".to_string(),
            category: "computed".to_string(),
            total: opening_cash,
            children: vec![],
        });

        result.push(Node {
            code: "CLOSING_CASH".to_string(),
            name: "Cash at End of Period".to_string(),
            category: "computed".to_string(),
            total: closing_cash,
            children: vec![],
        });

        Ok(result)
    }

    async fn get_balancesheet_comparison(
        &self,
        pool: &PgPool,
        as_of_1: NaiveDate,
        as_of_2: NaiveDate,
    ) -> Result<Vec<BalanceSheetCompareRow>, AppError> {
        let rows: Vec<BalanceSheetCompareRow> = sqlx::query_as::<_, BalanceSheetCompareRow>(
            r#"
        SELECT
            code,
            name,
            category,
            depth,
            path,
            balance_1,
            balance_2,
            delta
        FROM reporting.get_balance_sheet_compare($1, $2)
        ORDER BY path
        "#,
        )
        .bind(as_of_1)
        .bind(as_of_2)
        .fetch_all(pool)
        .await?;

        Ok(rows)
    }

    async fn income_statement(
        &self,
        pool: &PgPool,
        period_start: NaiveDate,
        period_end: NaiveDate,
    ) -> Result<Vec<Node>, AppError> {
        // 1) Pull flat balances from accounts table
        let rows: Vec<FlatAccount> = sqlx::query_as::<_, FlatAccount>(
            r#"SELECT
                acc.code,
                acc.name,
                acc.parent_code,
                acc.category,
                acc.normal_balance,
                acc.is_contra,
                acc.ifrs18_category,
                COALESCE(
                    SUM(te.debit) FILTER (
                    	WHERE txn.posted = TRUE AND txn.txn_date BETWEEN $1 AND $2
                    ), 0
                )
                - COALESCE(
                    SUM(te.credit) FILTER (
                    	WHERE txn.posted = TRUE AND txn.txn_date BETWEEN $1 AND $2
                    ), 0
                ) AS balance
                FROM accounting.accounts acc
                LEFT JOIN accounting.transaction_entries te
                    ON te.account_uuid = acc.uuid
                LEFT JOIN accounting.transactions txn
                    ON txn.uuid = te.transaction_uuid
                WHERE acc.category IN ('income', 'expense')
                GROUP BY
                   acc.code, acc.name, acc.parent_code, acc.category,
                   acc.normal_balance, acc.is_contra, acc.ifrs18_category
            "#
        )
        .bind(period_start)
        .bind(period_end)
        .fetch_all(pool)
        .await?;

        // 2) Normalize sign si:
        //  income  => positive when credit >  debit
        //  expense => positive when debit  > credit
        let mut nodes: HashMap<String, Node> = HashMap::new();
        let mut children_map: HashMap<String, Vec<String>> = HashMap::new();

        for row in &rows {
            let mut signed: BigDecimal = row.balance.clone();

            // credit normal accounts (income) should be positive when credits exceed debits
            if row.normal_balance == "cr" {
                signed = -signed;
            }
            if row.is_contra {
                signed = -signed;
            }

            nodes.insert(
                row.code.clone(),
                Node {
                    code: row.code.clone(),
                    name: row.name.clone(),
                    category: row.category.clone(),
                    total: signed,
                    children: vec![],
                },
            );

            if let Some(p) = &row.parent_code {
                children_map
                    .entry(p.to_string())
                    .or_default()
                    .push(row.code.clone());
            }
        }

        // 3) Build + aggregate in one recursive closure
        fn build(
            code: &str,
            nodes: &mut HashMap<String, Node>,
            children_map: &HashMap<String, Vec<String>>,
        ) -> Option<Node> {
            let mut node = nodes.remove(code)?;

            if let Some(children) = children_map.get(code) {
                for c in children {
                    if let Some(child) = build(c, nodes, children_map) {
                        node.total += child.total.clone();
                        node.children.push(child);
                    }
                }
            }

            // 4) Prune zero branches
            if node.total.abs() < BigDecimal::from_f64(0.01).unwrap() && node.children.is_empty() {
                None
            } else {
                Some(node)
            }
        }

        // 5) Roots = accounts without parent
        let root_codes: Vec<String> = nodes
            .keys()
            .filter(|code: &&String| {
                !children_map
                    .values()
                    .any(|v: &Vec<String>| v.contains(code))
            })
            .cloned()
            .collect();

        // 6) Build final forest
        let mut result: Vec<Node> = Vec::new();
        for code in root_codes {
            if let Some(tree) = build(&code, &mut nodes, &children_map) {
                result.push(tree);
            }
        }

        // 7) Classify by account **roles** (not CoA number prefixes)
        use crate::features::accounts::account_roles::{AccountRole, AccountRoleResolver};

        let role_index = AccountRoleResolver::classification_index(pool).await?;

        fn codes_for(
            index: &HashMap<String, Vec<String>>,
            roles: &[&str],
        ) -> std::collections::HashSet<String> {
            let mut set = std::collections::HashSet::new();
            for r in roles {
                if let Some(codes) = index.get(*r) {
                    set.extend(codes.iter().cloned());
                }
            }
            set
        }

        fn collect_leaves_matching(
            nodes: &[Node],
            codes: &std::collections::HashSet<String>,
        ) -> Vec<Node> {
            fn walk(n: &Node, codes: &std::collections::HashSet<String>, out: &mut Vec<Node>) {
                if n.children.is_empty() {
                    if codes.contains(&n.code) {
                        out.push(Node {
                            code: n.code.clone(),
                            name: n.name.clone(),
                            category: n.category.clone(),
                            total: n.total.clone(),
                            children: vec![],
                        });
                    }
                } else {
                    for c in &n.children {
                        walk(c, codes, out);
                    }
                }
            }
            let mut out = Vec::new();
            for n in nodes {
                walk(n, codes, &mut out);
            }
            out.sort_by(|a, b| a.code.cmp(&b.code));
            out
        }

        fn sum_nodes(nodes: &[Node]) -> BigDecimal {
            nodes
                .iter()
                .fold(BigDecimal::zero(), |acc, n| acc + n.total.clone())
        }

        let mut revenue_total = BigDecimal::zero();
        let mut revenue_children: Vec<Node> = Vec::new();
        for node in &result {
            if node.category == "income" {
                revenue_total += node.total.clone();
                revenue_children.push(node.clone());
            }
        }

        let product_cogs_codes = codes_for(&role_index, &[AccountRole::CostOfGoodsSold.key()]);
        let variance_codes = codes_for(
            &role_index,
            &[
                AccountRole::MaterialUsageVariance.key(),
                AccountRole::LabourEfficiencyVariance.key(),
                AccountRole::OverheadVariance.key(),
            ],
        );
        let period_mfg_codes = codes_for(
            &role_index,
            &[
                AccountRole::DirectLabourExpense.key(),
                AccountRole::WagesExpense.key(),
                AccountRole::PayrollLabourExpense.key(),
                AccountRole::DirectMaterialsExpense.key(),
                AccountRole::ManufacturingOverheadControl.key(),
                AccountRole::ManufacturingOverheadApplied.key(),
                AccountRole::ManufacturingOverheadExpense.key(),
                AccountRole::EmployerNssfExpense.key(),
                AccountRole::OtherEmployerPayrollExpense.key(),
            ],
        );
        let admin_codes = codes_for(
            &role_index,
            &[
                AccountRole::AdministrativeExpense.key(),
                AccountRole::DepreciationExpense.key(),
            ],
        );
        let finance_codes = codes_for(&role_index, &[AccountRole::InterestExpense.key()]);

        let product_cogs_leaves = collect_leaves_matching(&result, &product_cogs_codes);
        let variance_leaves = collect_leaves_matching(&result, &variance_codes);
        let period_mfg_leaves = collect_leaves_matching(&result, &period_mfg_codes);
        let admin_leaves = collect_leaves_matching(&result, &admin_codes);
        let finance_leaves = collect_leaves_matching(&result, &finance_codes);

        let product_cogs = sum_nodes(&product_cogs_leaves);
        let variances = sum_nodes(&variance_leaves);
        let cost_of_sales = product_cogs.clone() + variances.clone();
        let period_mfg = sum_nodes(&period_mfg_leaves);
        let admin = sum_nodes(&admin_leaves);
        let finance = sum_nodes(&finance_leaves);

        let mut all_expense = BigDecimal::zero();
        for node in &result {
            if node.category == "expense" {
                all_expense += node.total.clone();
            }
        }
        let classified =
            cost_of_sales.clone() + period_mfg.clone() + admin.clone() + finance.clone();
        let other_period = all_expense - classified;

        let gross_profit = revenue_total.clone() - cost_of_sales.clone();
        let operating_profit =
            gross_profit.clone() - period_mfg.clone() - admin.clone() - other_period.clone();
        // IAS 1: finance costs below operating profit
        let net_profit = operating_profit.clone() - finance.clone();

        // 8) Statement of comprehensive income — presentation order
        let mut cos_children = product_cogs_leaves;
        cos_children.extend(variance_leaves);

        let mut opex_children = period_mfg_leaves;
        opex_children.extend(admin_leaves);
        if other_period.abs() >= BigDecimal::from_f64(0.005).unwrap_or_else(BigDecimal::zero) {
            opex_children.push(Node {
                code: "OTHER_OPEX".to_string(),
                name: "Other operating costs".to_string(),
                category: "expense".to_string(),
                total: other_period.clone(),
                children: vec![],
            });
        }

        let mut sci: Vec<Node> = Vec::new();

        sci.push(Node {
            code: "REVENUE".to_string(),
            name: "Revenue".to_string(),
            category: "income".to_string(),
            total: revenue_total,
            children: revenue_children,
        });

        sci.push(Node {
            code: "COST_OF_SALES".to_string(),
            name: "Cost of sales".to_string(),
            category: "expense".to_string(),
            total: cost_of_sales,
            children: cos_children,
        });

        sci.push(Node {
            code: "GROSS_PROFIT".to_string(),
            name: "Gross profit".to_string(),
            category: "computed".to_string(),
            total: gross_profit,
            children: vec![],
        });

        sci.push(Node {
            code: "OPERATING_EXPENSES".to_string(),
            name: "Operating expenses".to_string(),
            category: "expense".to_string(),
            total: period_mfg + admin + other_period,
            children: opex_children,
        });

        sci.push(Node {
            code: "OPERATING_PROFIT".to_string(),
            name: "Operating profit".to_string(),
            category: "computed".to_string(),
            total: operating_profit,
            children: vec![],
        });

        if finance.abs() >= BigDecimal::from_f64(0.005).unwrap_or_else(BigDecimal::zero)
            || !finance_leaves.is_empty()
        {
            sci.push(Node {
                code: "FINANCE_COSTS".to_string(),
                name: "Finance costs".to_string(),
                category: "expense".to_string(),
                total: finance,
                children: finance_leaves,
            });
        }

        sci.push(Node {
            code: "NET_PROFIT".to_string(),
            name: "Profit for the period".to_string(),
            category: "computed".to_string(),
            total: net_profit,
            children: vec![],
        });

        Ok(sci)
    }

    async fn get_aging_ar(
        &self,
        pool: &PgPool,
        customer_uuid: Uuid,
        _user_id: Uuid,
    ) -> Result<Vec<ArAgingDto>, AppError> {
        let rows: Vec<ArAgingDto> = sqlx::query_as::<_, ArAgingDto>(
            r#"SELECT * FROM reporting.ar_aging_detailed WHERE customer_serial_id = (
                    SELECT serial_id FROM sales.customers WHERE uuid = $1
                )"#,
        )
        .bind(customer_uuid)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    async fn get_aging_ap(
        &self,
        pool: &PgPool,
        vendor_uuid: Uuid,
        _user_id: Uuid,
    ) -> Result<Vec<ApAgingDto>, AppError> {
        let rows: Vec<ApAgingDto> = sqlx::query_as::<_, ApAgingDto>(
            r#"SELECT * FROM reporting.ap_aging_detailed WHERE vendor_serial_id = (
                    SELECT serial_id FROM procurement.vendors WHERE uuid = $1
                )"#,
        )
        .bind(vendor_uuid)
        .fetch_all(pool)
        .await?;
        Ok(rows)
    }

    async fn get_change_of_equity(
        &self,
        pool: &PgPool,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<Vec<EquityChangeRow>, AppError> {
        use crate::features::accounts::account_roles::{AccountRole, AccountRoleResolver};
        use std::collections::HashMap;

        #[derive(Debug, sqlx::FromRow)]
        struct EqRow {
            code: String,
            name: String,
            opening: BigDecimal,
            movement: BigDecimal,
        }

        // Use the accounting transaction date consistently with the
        // trial balance and the other financial statements.
        let rows: Vec<EqRow> = sqlx::query_as::<_, EqRow>(
            r#"
            SELECT
                a.code,
                a.name,
                COALESCE(SUM(te.debit - te.credit) FILTER (
                    WHERE txn.txn_date < $1
                ), 0) AS opening,
                COALESCE(SUM(te.debit - te.credit) FILTER (
                    WHERE txn.txn_date >= $1
                      AND txn.txn_date <= $2
                ), 0) AS movement
            FROM accounting.accounts a
            LEFT JOIN accounting.transaction_entries te
                ON te.account_uuid = a.uuid
            LEFT JOIN accounting.transactions txn
                ON txn.uuid = te.transaction_uuid
            WHERE a.category = 'equity'
              AND COALESCE(a.is_postable, true) = true
              AND a.code NOT IN ('300000', '310000')
            GROUP BY a.code, a.name
            ORDER BY a.code
            "#,
        )
        .bind(start)
        .bind(end)
        .fetch_all(pool)
        .await?;

        let role_index = AccountRoleResolver::classification_index(pool)
            .await
            .unwrap_or_else(|_| HashMap::new());

        let sc_codes: std::collections::HashSet<String> = role_index
            .get(AccountRole::ShareCapital.key())
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let sp_codes: std::collections::HashSet<String> = role_index
            .get(AccountRole::SharePremium.key())
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let re_codes: std::collections::HashSet<String> = role_index
            .get(AccountRole::RetainedEarnings.key())
            .into_iter()
            .flatten()
            .cloned()
            .collect();

        fn is_share_capital(code: &str, name: &str, sc: &std::collections::HashSet<String>) -> bool {
            if sc.contains(code) {
                return true;
            }
            let n = name.to_lowercase();
            (n.contains("share capital") || (n.contains("owner") && n.contains("capital")))
                && !n.contains("premium")
        }
        fn is_share_premium(code: &str, name: &str, sp: &std::collections::HashSet<String>) -> bool {
            if sp.contains(code) {
                return true;
            }
            name.to_lowercase().contains("premium")
        }
        fn is_retained(code: &str, name: &str, re: &std::collections::HashSet<String>) -> bool {
            if re.contains(code) {
                return true;
            }
            let n = name.to_lowercase();
            n.contains("retained") || code == "310300"
        }

        let net_profit = self
            .income_statement(pool, start, end)
            .await?
            .into_iter()
            .find(|n| n.code == "NET_PROFIT")
            .map(|n| n.total)
            .unwrap_or_else(BigDecimal::zero);

        // Aggregate by component bucket so we never emit duplicate codes
        let mut sc_open = BigDecimal::zero();
        let mut sc_issues = BigDecimal::zero();
        let mut sp_open = BigDecimal::zero();
        let mut sp_issues = BigDecimal::zero();
        let mut re_open = BigDecimal::zero();
        let mut other_open = BigDecimal::zero();
        let mut other_issues = BigDecimal::zero();
        let mut sc_code = String::from("310100");
        let mut sc_name = String::from("Share capital");
        let mut sp_code = String::from("310500");
        let mut sp_name = String::from("Share premium");
        let mut re_code = String::from("310300");
        let mut re_name = String::from("Retained earnings");
        let mut other_code = String::from("OTHER");
        let mut other_name = String::from("Other equity");
        let mut saw_sc = false;
        let mut saw_sp = false;
        let mut saw_re = false;
        let mut saw_other = false;

        for r in &rows {
            // Credit-normal equity → positive presentation amounts
            let open_pos = -r.opening.clone();
            let move_pos = -r.movement.clone();

            if is_retained(&r.code, &r.name, &re_codes) {
                // Opening RE only; period profit is injected once below (not book RE moves)
                re_open += open_pos;
                re_code = r.code.clone();
                re_name = r.name.clone();
                saw_re = true;
                continue;
            }
            if is_share_capital(&r.code, &r.name, &sc_codes) {
                sc_open += open_pos;
                sc_issues += move_pos;
                sc_code = r.code.clone();
                sc_name = r.name.clone();
                saw_sc = true;
            } else if is_share_premium(&r.code, &r.name, &sp_codes) {
                sp_open += open_pos;
                sp_issues += move_pos;
                sp_code = r.code.clone();
                sp_name = r.name.clone();
                saw_sp = true;
            } else {
                other_open += open_pos;
                other_issues += move_pos;
                other_code = r.code.clone();
                other_name = r.name.clone();
                saw_other = true;
            }
        }

        fn opt(v: BigDecimal) -> Option<BigDecimal> {
            Some(v)
        }
        fn z() -> BigDecimal {
            BigDecimal::zero()
        }

        let sc_close = sc_open.clone() + sc_issues.clone();
        let sp_close = sp_open.clone() + sp_issues.clone();
        let re_close = re_open.clone() + net_profit.clone();
        let other_close = other_open.clone() + other_issues.clone();

        let mut out: Vec<EquityChangeRow> = Vec::with_capacity(5);

        // Always show the main three components (even if zero) for a stable matrix
        let _ = (saw_sc, saw_sp, saw_re);
        out.push(EquityChangeRow {
            code: sc_code,
            name: sc_name,
            opening: opt(sc_open.clone()),
            issues: opt(sc_issues.clone()),
            profit: opt(z()),
            closing: opt(sc_close.clone()),
        });
        out.push(EquityChangeRow {
            code: sp_code,
            name: sp_name,
            opening: opt(sp_open.clone()),
            issues: opt(sp_issues.clone()),
            profit: opt(z()),
            closing: opt(sp_close.clone()),
        });
        out.push(EquityChangeRow {
            code: re_code,
            name: re_name,
            opening: opt(re_open.clone()),
            issues: opt(z()),
            profit: opt(net_profit.clone()),
            closing: opt(re_close.clone()),
        });

        if saw_other
            && (other_open.abs() + other_issues.abs()
                >= BigDecimal::from_f64(0.005).unwrap_or_else(BigDecimal::zero))
        {
            out.push(EquityChangeRow {
                code: other_code,
                name: other_name,
                opening: opt(other_open.clone()),
                issues: opt(other_issues.clone()),
                profit: opt(z()),
                closing: opt(other_close.clone()),
            });
        }

        let tot_open = sc_open + sp_open + re_open + other_open;
        let tot_issues = sc_issues + sp_issues + other_issues;
        let tot_close = sc_close + sp_close + re_close + other_close;

        out.push(EquityChangeRow {
            code: "TOTAL".into(),
            name: "Total equity".into(),
            opening: opt(tot_open),
            issues: opt(tot_issues),
            profit: opt(net_profit),
            closing: opt(tot_close),
        });

        Ok(out)
    }

    async fn get_sales_report(
        &self,
        pool: &PgPool,
        customer_uuid: Uuid,
        _user_id: Uuid,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<CashbookRowDto>, AppError> {
        // We'll map customer_uuid -> account_uuid or filter by txn_date
        let from_d: NaiveDate =
            from.unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
        let to_d: NaiveDate = to.unwrap_or_else(|| NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());

        let rows: Vec<CashbookRowDto> = sqlx::query_as::<_, CashbookRowDto>(
            r#"
            SELECT cb.*
            FROM reporting.cashbook cb
            JOIN sales.turnover i ON i.serial_id = cb.txn_serial_id  -- adapt as needed
            WHERE i.customer_uuid = $1
              AND cb.txn_date BETWEEN $2 AND $3
            ORDER BY cb.txn_date DESC
            "#,
        )
        .bind(customer_uuid)
        .bind(from_d)
        .bind(to_d)
        .fetch_all(pool)
        .await?;

        Ok(rows)
    }

    async fn get_purchase_report(
        &self,
        pool: &PgPool,
        vendor_uuid: Uuid,
        _user_id: Uuid,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<CashbookRowDto>, AppError> {
        let from_d: NaiveDate =
            from.unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
        let to_d: NaiveDate = to.unwrap_or_else(|| NaiveDate::from_ymd_opt(9999, 12, 31).unwrap());

        let rows: Vec<CashbookRowDto> = sqlx::query_as::<_, CashbookRowDto>(
            r#"
            SELECT cb.*
            FROM reporting.cashbook cb
            JOIN procurement.purchases b ON b.serial_id = cb.txn_serial_id  -- adapt as needed
            WHERE b.vendor_uuid = $1
              AND cb.txn_date BETWEEN $2 AND $3
            ORDER BY cb.txn_date DESC
            "#,
        )
        .bind(vendor_uuid)
        .bind(from_d)
        .bind(to_d)
        .fetch_all(pool)
        .await?;

        Ok(rows)
    }

    async fn get_trial_balance(
        &self,
        pool: &PgPool,
        as_of: NaiveDate,
    ) -> Result<Vec<TrialBalanceRow>, AppError> {
        let rows: Vec<TrialBalanceRow> = sqlx::query_as::<_, TrialBalanceRow>(
            r#"SELECT * FROM reporting.get_trial_balance($1)"#,
        )
        .bind(as_of)
        .fetch_all(pool)
        .await?;

        Ok(rows)
    }

    async fn get_inventory_valuation(
        &self,
        pool: &PgPool,
        _user_id: Uuid,
    ) -> Result<InventoryValuationDto, AppError> {
        let row: InventoryValuationDto = sqlx::query_as::<_, InventoryValuationDto>(
            r#"SELECT * FROM reporting.inventory_valuation"#,
        )
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    async fn get_customer_report(
        &self,
        pool: &PgPool,
        _user_id: Uuid,
    ) -> Result<CustomerStatementDto, AppError> {
        let row: CustomerStatementDto = sqlx::query_as::<_, CustomerStatementDto>(
            r#"SELECT * FROM reporting.customer_statement"#,
        )
        .fetch_one(pool)
        .await?;
        Ok(row)
    }

    async fn get_payroll(
        &self,
        pool: &PgPool,
        _user_id: Uuid,
    ) -> Result<PayrollSummaryDto, AppError> {
        let row: PayrollSummaryDto =
            sqlx::query_as::<_, PayrollSummaryDto>(r#"SELECT * FROM reporting.payroll_summary"#)
                .fetch_one(pool)
                .await?;
        Ok(row)
    }

    async fn get_cogm(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        wip_account: &str,
    ) -> Result<Vec<ManufacturingStatementRow>, AppError> {
        let rows = sqlx::query_as::<_, ManufacturingStatementRow>(
            "SELECT description, amount FROM reporting.get_cost_of_goods_manufactured($1, $2, $3)",
        )
        .bind(from)
        .bind(to)
        .bind(wip_account)
        .fetch_all(tenant_pool)
        .await
        .map_err(|e| AppError::Database(e))?;
        Ok(rows)
    }
    
    async fn get_production_order_costs(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        order_number: Option<String>,
    ) -> Result<Vec<ProductionOrderCostRow>, AppError> {
        let rows = sqlx::query_as::<_, ProductionOrderCostRow>(
            r#"SELECT order_number, product_name, quantity_ordered, quantity_completed, status,
                      actual_material, labor_cost, applied_overhead, actual_overhead,
                      actual_total_cost, standard_unit_cost, actual_unit_cost,
                      material_variance, labor_variance, overhead_variance, total_variance
               FROM reporting.get_production_order_costs($1, $2, $3)"#,
        )
        .bind(from)
        .bind(to)
        .bind(order_number)
        .fetch_all(tenant_pool)
        .await
        .map_err(|e| AppError::Database(e))?;
        Ok(rows)
    }

    async fn get_manufacturing_variances(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<ManufacturingVarianceRow>, AppError> {
        let rows = sqlx::query_as::<_, ManufacturingVarianceRow>(
            r#"SELECT order_number, product_name, status,
                      material_variance, labor_variance, overhead_variance,
                      total_variance, variance_sign
               FROM reporting.get_manufacturing_variances($1, $2)"#,
        )
        .bind(from)
        .bind(to)
        .fetch_all(tenant_pool)
        .await
        .map_err(|e| AppError::Database(e))?;
        Ok(rows)
    }

	async fn get_wip_reconciliation(
	     &self,
	     tenant_pool: &PgPool,
	     from: NaiveDate,
	     to: NaiveDate,
	     wip_account: &str,
	 ) -> Result<Vec<ManufacturingStatementRow>, AppError> {
	     let rows = sqlx::query_as::<_, ManufacturingStatementRow>(
	         "SELECT description, amount FROM reporting.get_wip_reconciliation($1, $2, $3)",
	     )
	     .bind(from)
	     .bind(to)
	     .bind(wip_account)
	     .fetch_all(tenant_pool)
	     .await
	     .map_err(|e| AppError::Database(e))?;
	     Ok(rows)
	 }


    async fn refresh_reports(&self, pool: &PgPool, payload: &ForceReload) -> Result<(), AppError> {
        sqlx::query(r#"SELECT reporting.refresh_all($1)"#)
            .bind(payload.force_reload)
            .execute(pool)
            .await?;

        Ok(())
    }
}
