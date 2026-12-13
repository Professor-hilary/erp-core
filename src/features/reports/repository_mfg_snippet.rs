// TRAIT methods (add to ReportRepository):

    // --- Manufacturing management reports ---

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

// IMPL (PostgresReportRepo):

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
        .map_err(|e| AppError::Database(e.to_string()))?;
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
        .map_err(|e| AppError::Database(e.to_string()))?;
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
        .map_err(|e| AppError::Database(e.to_string()))?;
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
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(rows)
    }
