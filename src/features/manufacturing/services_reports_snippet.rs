
    // ---- Cost-origin reports (see migrations/tenant/09_manufacturing_reports.sql) ----

    pub async fn report_order_cost_sheet(
        &self,
        order_uuid: Uuid,
    ) -> Result<Vec<crate::models::mfg_reports::OrderCostSheetLine>, AppError> {
        self.repo.report_order_cost_sheet(order_uuid).await
    }

    pub async fn report_wip_valuation(
        &self,
        as_of: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::WipValuationRow>, AppError> {
        self.repo.report_wip_valuation(as_of).await
    }

    pub async fn report_cost_applications_period(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::CostApplicationPeriodRow>, AppError> {
        self.repo.report_cost_applications_period(from, to).await
    }

    pub async fn report_production_volume(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::ProductionVolumeRow>, AppError> {
        self.repo.report_production_volume(from, to).await
    }

    pub async fn report_variance_summary(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::VarianceSummaryRow>, AppError> {
        self.repo.report_variance_summary(from, to).await
    }
