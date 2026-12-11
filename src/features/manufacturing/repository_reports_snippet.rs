
    // ---- Cost-origin reports ----

    pub async fn report_order_cost_sheet(
        &self,
        order_uuid: Uuid,
    ) -> Result<Vec<crate::models::mfg_reports::OrderCostSheetLine>, AppError> {
        let rows = sqlx::query_as::<_, crate::models::mfg_reports::OrderCostSheetLine>(
            "SELECT section, line_type, reference, quantity, amount, applied_at FROM manufacturing.report_order_cost_sheet($1)",
        )
        .bind(order_uuid)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn report_wip_valuation(
        &self,
        as_of: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::WipValuationRow>, AppError> {
        let rows = sqlx::query_as::<_, crate::models::mfg_reports::WipValuationRow>(
            r#"SELECT order_uuid, order_number, product_sku, status,
                      qty_ordered, qty_completed, qty_open,
                      materials_applied, labor_applied, overhead_applied,
                      actual_labor, actual_overhead, wip_value,
                      material_variance, labor_variance, overhead_variance
               FROM manufacturing.report_wip_valuation($1)"#,
        )
        .bind(as_of)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn report_cost_applications_period(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::CostApplicationPeriodRow>, AppError> {
        let rows = sqlx::query_as::<_, crate::models::mfg_reports::CostApplicationPeriodRow>(
            "SELECT cost_type, application_count, total_amount, order_count FROM manufacturing.report_cost_applications_period($1, $2)",
        )
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn report_production_volume(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::ProductionVolumeRow>, AppError> {
        let rows = sqlx::query_as::<_, crate::models::mfg_reports::ProductionVolumeRow>(
            r#"SELECT product_sku, orders, qty_ordered, qty_completed,
                      materials_cost, labor_cost, overhead_applied, unit_cost_completed
               FROM manufacturing.report_production_volume($1, $2)"#,
        )
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn report_variance_summary(
        &self,
        from: chrono::NaiveDate,
        to: chrono::NaiveDate,
    ) -> Result<Vec<crate::models::mfg_reports::VarianceSummaryRow>, AppError> {
        let rows = sqlx::query_as::<_, crate::models::mfg_reports::VarianceSummaryRow>(
            r#"SELECT order_number, product_sku, status,
                      material_usage_variance, labor_efficiency_variance,
                      overhead_variance, total_variance
               FROM manufacturing.report_variance_summary($1, $2)"#,
        )
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }
