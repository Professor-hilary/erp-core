
// ----- Manufacturing management reports -----

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ManufacturingStatementRow {
    pub description: String,
    pub amount: BigDecimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ProductionOrderCostRow {
    pub order_number: String,
    pub product_name: String,
    pub quantity_ordered: BigDecimal,
    pub quantity_completed: BigDecimal,
    pub status: String,
    pub actual_material: BigDecimal,
    pub labor_cost: BigDecimal,
    pub applied_overhead: BigDecimal,
    pub actual_overhead: BigDecimal,
    pub actual_total_cost: BigDecimal,
    pub standard_unit_cost: Option<BigDecimal>,
    pub actual_unit_cost: Option<BigDecimal>,
    pub material_variance: BigDecimal,
    pub labor_variance: BigDecimal,
    pub overhead_variance: BigDecimal,
    pub total_variance: BigDecimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ManufacturingVarianceRow {
    pub order_number: String,
    pub product_name: String,
    pub status: String,
    pub material_variance: BigDecimal,
    pub labor_variance: BigDecimal,
    pub overhead_variance: BigDecimal,
    pub total_variance: BigDecimal,
    pub variance_sign: String,
}
