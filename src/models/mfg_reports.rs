//! Manufacturing report row types (cost origin).

use bigdecimal::BigDecimal;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct OrderCostSheetLine {
    pub section: String,
    pub line_type: String,
    pub reference: Option<String>,
    pub quantity: Option<BigDecimal>,
    pub amount: Option<BigDecimal>,
    pub applied_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct WipValuationRow {
    pub order_uuid: Uuid,
    pub order_number: String,
    pub product_sku: String,
    pub status: String,
    pub qty_ordered: BigDecimal,
    pub qty_completed: BigDecimal,
    pub qty_open: BigDecimal,
    pub materials_applied: BigDecimal,
    pub labor_applied: BigDecimal,
    pub overhead_applied: BigDecimal,
    pub actual_labor: BigDecimal,
    pub actual_overhead: BigDecimal,
    pub wip_value: BigDecimal,
    pub material_variance: BigDecimal,
    pub labor_variance: BigDecimal,
    pub overhead_variance: BigDecimal,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct CostApplicationPeriodRow {
    pub cost_type: String,
    pub application_count: i64,
    pub total_amount: BigDecimal,
    pub order_count: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProductionVolumeRow {
    pub product_sku: String,
    pub orders: i64,
    pub qty_ordered: BigDecimal,
    pub qty_completed: BigDecimal,
    pub materials_cost: BigDecimal,
    pub labor_cost: BigDecimal,
    pub overhead_applied: BigDecimal,
    pub unit_cost_completed: Option<BigDecimal>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct VarianceSummaryRow {
    pub order_number: String,
    pub product_sku: String,
    pub status: String,
    pub material_usage_variance: BigDecimal,
    pub labor_efficiency_variance: BigDecimal,
    pub overhead_variance: BigDecimal,
    pub total_variance: BigDecimal,
}
