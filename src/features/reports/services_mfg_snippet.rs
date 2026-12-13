
    pub async fn cogm(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        wip_account: &str,
    ) -> Result<Vec<ManufacturingStatementRow>, AppError> {
        self.repo.get_cogm(tenant_pool, from, to, wip_account).await
    }

    pub async fn production_order_costs(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        order_number: Option<String>,
    ) -> Result<Vec<ProductionOrderCostRow>, AppError> {
        self.repo
            .get_production_order_costs(tenant_pool, from, to, order_number)
            .await
    }

    pub async fn manufacturing_variances(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<ManufacturingVarianceRow>, AppError> {
        self.repo
            .get_manufacturing_variances(tenant_pool, from, to)
            .await
    }

    pub async fn wip_reconciliation(
        &self,
        tenant_pool: &PgPool,
        from: NaiveDate,
        to: NaiveDate,
        wip_account: &str,
    ) -> Result<Vec<ManufacturingStatementRow>, AppError> {
        self.repo
            .get_wip_reconciliation(tenant_pool, from, to, wip_account)
            .await
    }
