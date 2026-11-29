// src/routes/vendors/service.rs
use crate::{
    features::fixedassets::repository::FixedAssetRepository, interface::api::errors::AppError,
    models::fixed_assets::*,
};
use bigdecimal::BigDecimal;
use bigdecimal::Zero;
use chrono::NaiveDate;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
pub struct FixedAssetService<R: FixedAssetRepository> {
    repo: R,
}

impl<R: FixedAssetRepository> FixedAssetService<R> {
    pub fn new(repo: R) -> Self {
        Self { repo }
    }

    // Asset Class
    pub async fn new_asset_class(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetClass,
    ) -> Result<AssetClass, AppError> {
        self.repo
            .create_asset_class(tenant_pool, user_id, payload)
            .await
    }

    pub async fn list_asset_classes(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<AssetClass>, AppError> {
        self.repo.list_asset_classes(tenant_pool, user_id).await
    }

    pub async fn get_asset_class(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetClass, AppError> {
        self.repo.get_asset_class(tenant_pool, uuid, user_id).await
    }

    pub async fn update_asset_class(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAssetClass,
    ) -> Result<AssetClass, AppError> {
        self.repo
            .update_asset_class(tenant_pool, uuid, user_id, payload)
            .await
    }

    pub async fn delete_asset_class(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .delete_asset_class(tenant_pool, uuid, user_id)
            .await
    }

    // Asset
    pub async fn new_asset(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAsset,
    ) -> Result<FixedAsset, AppError> {
        self.repo.create_asset(tenant_pool, user_id, payload).await
    }

    pub async fn capitalize_asset(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        asset_id: Uuid,
        capitalized_date: Option<NaiveDate>,
        capitalized_amount: Option<BigDecimal>,
        costs: Option<Vec<AdditionalCost>>,
    ) -> Result<CapitalizationResult, AppError> {
        // Step 1: Get base asset (and refuse double-capitalization)
        let asset = self.repo.get_asset(tenant_pool, asset_id, user_id).await?;
        if asset.is_capitalized {
            return Err(AppError::Unprocessable(format!(
                "Asset {} is already capitalized",
                asset.asset_code
            )));
        }

        // Step 2: Compute total capitalized amount (system does the math)
        // - With cost lines: sum(costs) is authoritative (purchase + installation + …).
        // - Without cost lines: original_cost, or explicit capitalized_amount if given.
        // - If both costs and capitalized_amount are sent, amounts must agree (tolerance 1);
        //   this catches fat-finger totals while still letting the breakdown drive the GL.
        let base_cost: BigDecimal = asset.original_cost.clone();
        let costs_sum: BigDecimal = costs.as_ref().map_or(BigDecimal::zero(), |costs| {
            costs.iter().map(|cost| cost.amount.clone()).sum()
        });

        let total_capitalized = if costs_sum > BigDecimal::zero() {
            if let Some(ref explicit) = capitalized_amount {
                let diff = if &costs_sum >= explicit {
                    costs_sum.clone() - explicit.clone()
                } else {
                    explicit.clone() - costs_sum.clone()
                };
                if diff > BigDecimal::from(1) {
                    return Err(AppError::Unprocessable(format!(
                        "capitalized_amount ({explicit}) does not match sum of cost lines ({costs_sum})"
                    )));
                }
            }
            costs_sum.clone()
        } else if let Some(ref explicit) = capitalized_amount {
            explicit.clone()
        } else {
            base_cost.clone()
        };

        // Step 3: Build detailed breakdown
        let breakdown: Option<serde_json::Value> = if let Some(costs) = &costs {
            let mut map: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();
            map.insert("base_purchased".to_string(), json!(base_cost));

            for cost in costs {
                let key = cost.description.to_lowercase().replace([' ', '-'], "_");
                map.insert(key, json!(cost.amount));
            }
            map.insert("additional_total".to_string(), json!(costs_sum));
            map.insert("grand_total".to_string(), json!(total_capitalized));
            Some(serde_json::Value::Object(map))
        } else {
            None
        };

        let cap_date = capitalized_date.unwrap_or_else(|| chrono::Local::now().date_naive());

        // Step 4: Resolve GL accounts — PPE cost by class, credit by financing method
        let class_name = if let Some(cid) = asset.class_id {
            self.repo
                .get_asset_class(tenant_pool, cid, user_id)
                .await
                .ok()
                .map(|c| c.class_name)
        } else {
            None
        };
        let (cost_code, accum_code, depr_exp_code) =
            Self::resolve_ppe_account_codes(tenant_pool, class_name.as_deref()).await?;
        let credit_code =
            Self::resolve_capitalization_credit(tenant_pool, asset.financing_method.as_deref())
                .await?;

        // Step 5: Post capitalization journal
        //   Dr PPE cost (Machinery / Vehicles / Building / …)
        //   Cr Cash / Bank / AP / Equipment loan  (by financing_method)
        //
        // IMPORTANT: accounting.post_transaction parses lines via
        // jsonb_to_recordset(... debit NUMERIC, credit NUMERIC ...).
        // BigDecimal serializes as a JSON *string* under serde, which
        // becomes NULL in that cast → a zero-amount "balanced" journal.
        // Force true JSON numbers so the GL actually moves.
        let amount_json: serde_json::Value = serde_json::Value::Number(
            total_capitalized
                .to_string()
                .parse()
                .map_err(|e| {
                    AppError::Internal(format!(
                        "capitalized amount is not a JSON number: {e}"
                    ))
                })?,
        );
        let zero_json = serde_json::Value::Number(0.into());
        let lines = json!([
            {
                "account_ref": cost_code,
                "debit": amount_json,
                "credit": zero_json,
                "memo": format!("Capitalize asset {}", asset.asset_code)
            },
            {
                "account_ref": credit_code,
                "debit": zero_json,
                "credit": amount_json,
                "memo": format!("Funding for asset {}", asset.asset_code)
            }
        ]);
        let reference = format!("FA-CAP-{}", asset.asset_code);
        let description = format!(
            "Capitalization of {} ({})",
            asset.asset_name, asset.asset_code
        );
        let _journal_serial: (i64,) = sqlx::query_as(
            r#"
            SELECT accounting.post_transaction(
                $1, $2, $3, $4, $5, $6::jsonb
            )
            "#,
        )
        .bind(&reference)
        .bind(&description)
        .bind(user_id)
        .bind("fixed_asset_capitalization")
        .bind(cap_date)
        .bind(lines)
        .fetch_one(tenant_pool)
        .await
        .map_err(AppError::Database)?;

        // Step 6: Flip register flags
        self.repo
            .capitalize_asset(
                tenant_pool,
                asset_id,
                user_id,
                Some(cap_date),
                Some(total_capitalized.clone()),
                breakdown.clone(),
            )
            .await?;

        // Step 7: Persist default depr accounts when missing (needed for GL depreciation)
        sqlx::query(
            r#"
            UPDATE fixedassets.fixed_assets
            SET accumulated_depr_acc = COALESCE(accumulated_depr_acc, $2),
                depreciation_exp_acc = COALESCE(depreciation_exp_acc, $3),
                updated_at = NOW()
            WHERE asset_id = $1 AND user_id = $4
            "#,
        )
        .bind(asset_id)
        .bind(&accum_code)
        .bind(&depr_exp_code)
        .bind(user_id)
        .execute(tenant_pool)
        .await
        .map_err(AppError::Database)?;

        Ok(CapitalizationResult {
            asset_id,
            capitalized_amount: total_capitalized,
            breakdown,
            additional_costs_count: costs.map_or(0, |v| v.len()),
        })
    }

    /// Map asset class name → postable CoA codes for cost / accum depr / depr expense.
    async fn resolve_ppe_account_codes(
        pool: &PgPool,
        class_name: Option<&str>,
    ) -> Result<(String, String, String), AppError> {
        let key = class_name.unwrap_or("").to_lowercase();
        let (cost_pat, accum_pat, exp_pat): (&str, &str, &str) = if key.contains("vehicle") {
            ("%vehicle%", "%acc%vehicle%", "%depreciation%mach%")
        } else if key.contains("build") {
            ("%building%", "%acc%building%", "%depreciation%mach%")
        } else if key.contains("furniture") || key.contains("office") {
            ("%furniture%", "%acc%depr%", "%depreciation%office%")
        } else if key.contains("land") {
            ("%land%", "%acc%depr%", "%depreciation%mach%")
        } else {
            // Plant & Machinery and generic PPE
            ("%machiner%", "%acc%mach%", "%depreciation%mach%")
        };

        let cost = Self::lookup_postable_code(pool, cost_pat, "120103").await?;
        let accum = Self::lookup_postable_code(pool, accum_pat, "120202").await?;
        let exp = Self::lookup_postable_code(pool, exp_pat, "540300").await?;
        Ok((cost, accum, exp))
    }

    async fn resolve_capitalization_credit(
        pool: &PgPool,
        financing: Option<&str>,
    ) -> Result<String, AppError> {
        let f = financing.unwrap_or("Cash").to_lowercase();
        if f.contains("supplier") || f.contains("credit") {
            return Self::lookup_postable_code(pool, "%accounts payable%", "210100").await;
        }
        if f.contains("loan") || f.contains("finance") {
            // Prefer equipment/term loan liability; fall back to bank loan / AP
            if let Ok(code) = Self::lookup_postable_code(pool, "%equipment loan%", "220200").await {
                return Ok(code);
            }
            if let Ok(code) = Self::lookup_postable_code(pool, "%bank loan%", "220100").await {
                return Ok(code);
            }
            return Self::lookup_postable_code(pool, "%accounts payable%", "210100").await;
        }
        // Cash / Bank settlement — prefer bank, then cash on hand
        if let Ok(code) = Self::lookup_postable_code(pool, "%bank account%", "110200").await {
            return Ok(code);
        }
        Self::lookup_postable_code(pool, "%cash on hand%", "110100").await
    }

    async fn lookup_postable_code(
        pool: &PgPool,
        name_ilike: &str,
        fallback_code: &str,
    ) -> Result<String, AppError> {
        let found: Option<String> = sqlx::query_scalar(
            r#"
            SELECT code FROM accounting.accounts
            WHERE is_active = TRUE AND is_postable = TRUE
              AND name ILIKE $1
            ORDER BY code
            LIMIT 1
            "#,
        )
        .bind(name_ilike)
        .fetch_optional(pool)
        .await
        .map_err(AppError::Database)?;

        if let Some(code) = found {
            return Ok(code);
        }

        let by_code: Option<String> = sqlx::query_scalar(
            r#"
            SELECT code FROM accounting.accounts
            WHERE is_active = TRUE AND is_postable = TRUE AND code = $1
            LIMIT 1
            "#,
        )
        .bind(fallback_code)
        .fetch_optional(pool)
        .await
        .map_err(AppError::Database)?;

        by_code.ok_or_else(|| {
            AppError::Unprocessable(format!(
                "No postable GL account matching '{name_ilike}' or code {fallback_code}"
            ))
        })
    }

    pub async fn list_asset(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<FixedAsset>, AppError> {
        self.repo.list_assets(tenant_pool, user_id).await
    }

    pub async fn get_asset(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<FixedAsset, AppError> {
        self.repo.get_asset(tenant_pool, uuid, user_id).await
    }

    pub async fn update_asset(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAsset,
    ) -> Result<FixedAsset, AppError> {
        self.repo
            .update_asset(tenant_pool, uuid, user_id, payload)
            .await
    }

    pub async fn delete_asset(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo.delete_asset(tenant_pool, uuid, user_id).await
    }

    // Asset Books
    pub async fn new_asset_book(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetBook,
    ) -> Result<AssetBook, AppError> {
        self.repo
            .create_asset_book(tenant_pool, user_id, payload)
            .await
    }

    pub async fn list_asset_books(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetBook>, AppError> {
        self.repo
            .list_asset_books(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn get_asset_book(
        &self,
        tenant_pool: &PgPool,
        assetbook_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetBook, AppError> {
        self.repo
            .get_asset_book(tenant_pool, assetbook_uuid, user_id)
            .await
    }

    pub async fn update_asset_book(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAssetBook,
    ) -> Result<AssetBook, AppError> {
        self.repo
            .update_asset_book(tenant_pool, uuid, user_id, payload)
            .await
    }

    pub async fn delete_asset_book(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .delete_asset_book(tenant_pool, uuid, user_id)
            .await
    }

    // CWIP
    pub async fn new_cwip(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateCWIP,
    ) -> Result<CapitalWorkInProgress, AppError> {
        self.repo.create_cwip(tenant_pool, user_id, payload).await
    }

    pub async fn list_cwip(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<CapitalWorkInProgress>, AppError> {
        self.repo.list_cwip(tenant_pool, user_id).await
    }

    pub async fn get_cwip(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<CapitalWorkInProgress, AppError> {
        self.repo.get_cwip(tenant_pool, uuid, user_id).await
    }

    pub async fn update_cwip(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
        payload: &CreateCWIP,
    ) -> Result<CapitalWorkInProgress, AppError> {
        self.repo
            .update_cwip(tenant_pool, uuid, user_id, payload)
            .await
    }

    pub async fn capitalize_cwip(
        &self,
        tenant_pool: &PgPool,
        cwip_uuid: Uuid,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .capitalize_cwip(tenant_pool, cwip_uuid, asset_uuid, user_id)
            .await
    }

    pub async fn delete_cwip(
        &self,
        tenant_pool: &PgPool,
        uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo.delete_cwip(tenant_pool, uuid, user_id).await
    }

    // Depreciation
    pub async fn compute_depreciation_and_post(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        period: chrono::NaiveDate,
        asset_uuid: Uuid,
    ) -> Result<AssetDepreciation, AppError> {
        self.repo
            .calculate_and_post_depreciation(tenant_pool, asset_uuid, period, user_id)
            .await
    }

    pub async fn run_depreciation(
        &self,
        tenant_pool: &PgPool,
        period_date: chrono::NaiveDate,
        user_id: Uuid,
    ) -> Result<Vec<AssetDepreciation>, AppError> {
        self.repo
            .run_periodic_depreciation(tenant_pool, period_date, user_id)
            .await
    }

    pub async fn get_depreciation_schedule(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetDepreciation>, AppError> {
        self.repo
            .get_depreciation_schedule(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn post_depreciation_to_gl(
        &self,
        tenant_pool: &PgPool,
        depreciation_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetDepreciation, AppError> {
        self.repo
            .post_depreciation_to_gl(tenant_pool, depreciation_uuid, user_id)
            .await
    }

    // Components
    pub async fn create_asset_component(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetComponent,
    ) -> Result<AssetComponent, AppError> {
        self.repo
            .create_asset_component(tenant_pool, user_id, payload)
            .await
    }

    pub async fn list_asset_components(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetComponent>, AppError> {
        self.repo
            .list_asset_components(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn get_asset_component(
        &self,
        tenant_pool: &PgPool,
        asset_comp_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetComponent, AppError> {
        self.repo
            .get_asset_component(tenant_pool, asset_comp_uuid, user_id)
            .await
    }

    pub async fn update_asset_component(
        &self,
        tenant_pool: &PgPool,
        asset_comp_uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAssetComponent,
    ) -> Result<AssetComponent, AppError> {
        self.repo
            .update_asset_component(tenant_pool, asset_comp_uuid, user_id, payload)
            .await
    }

    pub async fn delete_asset_component(
        &self,
        tenant_pool: &PgPool,
        asset_comp_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .delete_asset_component(tenant_pool, asset_comp_uuid, user_id)
            .await
    }

    // Transfer asset
    pub async fn transfer_asset(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetTransfer,
    ) -> Result<AssetTransfer, AppError> {
        self.repo
            .transfer_asset(tenant_pool, user_id, payload)
            .await
    }

    pub async fn asset_transfer_history(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetTransfer>, AppError> {
        self.repo
            .asset_transfer_history(tenant_pool, asset_uuid, user_id)
            .await
    }

    // Maintanance
    pub async fn create_maintenance(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetMaintenance,
    ) -> Result<AssetMaintenance, AppError> {
        self.repo
            .create_maintenance(tenant_pool, user_id, payload)
            .await
    }

    pub async fn list_maintenance(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetMaintenance>, AppError> {
        self.repo
            .list_maintenance(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn get_maintenance(
        &self,
        tenant_pool: &PgPool,
        maintanance_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetMaintenance, AppError> {
        self.repo
            .get_maintenance(tenant_pool, maintanance_uuid, user_id)
            .await
    }

    pub async fn update_maintenance(
        &self,
        tenant_pool: &PgPool,
        maintanance_uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAssetMaintenance,
    ) -> Result<AssetMaintenance, AppError> {
        self.repo
            .update_maintenance(tenant_pool, maintanance_uuid, user_id, payload)
            .await
    }

    pub async fn delete_maintenance(
        &self,
        tenant_pool: &PgPool,
        maintanance_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .delete_maintenance(tenant_pool, maintanance_uuid, user_id)
            .await
    }

    // Insurance
    pub async fn create_insurance(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetInsurance,
    ) -> Result<AssetInsurance, AppError> {
        self.repo
            .create_insurance(tenant_pool, user_id, payload)
            .await
    }

    pub async fn list_insurance(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetInsurance>, AppError> {
        self.repo
            .list_insurance(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn get_insurance(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<AssetInsurance, AppError> {
        self.repo
            .get_insurance(tenant_pool, asset_uuid, user_id)
            .await
    }

    pub async fn update_insurance(
        &self,
        tenant_pool: &PgPool,
        insurance_uuid: Uuid,
        user_id: Uuid,
        payload: &CreateAssetInsurance,
    ) -> Result<AssetInsurance, AppError> {
        self.repo
            .update_insurance(tenant_pool, insurance_uuid, user_id, payload)
            .await
    }

    pub async fn delete_insurance(
        &self,
        tenant_pool: &PgPool,
        insurance_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<(), AppError> {
        self.repo
            .delete_insurance(tenant_pool, insurance_uuid, user_id)
            .await
    }

    // Revaluation
    pub async fn create_revaluation(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetRevaluation,
    ) -> Result<AssetRevaluation, AppError> {
        self.repo
            .create_revaluation(tenant_pool, user_id, payload)
            .await
    }

    pub async fn asset_revaluation_history(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetRevaluation>, AppError> {
        self.repo
            .asset_revaluation_history(tenant_pool, asset_uuid, user_id)
            .await
    }

    // Disposal
    pub async fn dispose_asset(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
        payload: &CreateAssetDisposal,
    ) -> Result<AssetDisposal, AppError> {
        self.repo.dispose_asset(tenant_pool, user_id, payload).await
    }

    pub async fn disposal_history(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetDisposal>, AppError> {
        self.repo
            .disposal_history(tenant_pool, asset_uuid, user_id)
            .await
    }

    // Reports
    pub async fn fixed_asset_register(
        &self,
        tenant_pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<FixedAsset>, AppError> {
        self.repo.fixed_asset_register(tenant_pool, user_id).await
    }

    pub async fn asset_movements_report(
        &self,
        tenant_pool: &PgPool,
        from_date: chrono::NaiveDate,
        to_date: chrono::NaiveDate,
        user_id: Uuid,
    ) -> Result<Vec<AssetTransaction>, AppError> {
        self.repo
            .asset_movements_report(tenant_pool, from_date, to_date, user_id)
            .await
    }

    pub async fn depreciation_report(
        &self,
        tenant_pool: &PgPool,
        from_date: chrono::NaiveDate,
        to_date: chrono::NaiveDate,
        user_id: Uuid,
    ) -> Result<Vec<AssetDepreciation>, AppError> {
        self.repo
            .depreciation_report(tenant_pool, from_date, to_date, user_id)
            .await
    }

    pub async fn disposed_assets_report(
        &self,
        tenant_pool: &PgPool,
        from_date: chrono::NaiveDate,
        to_date: chrono::NaiveDate,
        user_id: Uuid,
    ) -> Result<Vec<AssetDisposal>, AppError> {
        self.repo
            .disposed_assets_report(tenant_pool, from_date, to_date, user_id)
            .await
    }

    pub async fn asset_transaction_history(
        &self,
        tenant_pool: &PgPool,
        asset_uuid: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<AssetTransaction>, AppError> {
        self.repo
            .asset_transaction_history(tenant_pool, asset_uuid, user_id)
            .await
    }
}
