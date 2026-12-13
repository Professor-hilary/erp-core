// src/features/reports/handlers.rs
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    response::Response,
    routing::{get, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::{
    features::{
        fixedassets::{repository::PostgresFixedAssetRepository, services::FixedAssetService},
        rbac::{Actor, Module},
        reports::{
            repository::{ForceReload, PostgresReportRepo},
            services::ReportService,
        },
    },
    interface::api::{errors::AppError, responses::ApiResponse},
    middleware::auth::AuthenticatedTenant,
    models::reports::*,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct DateRangeQuery {
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AsOfQuery {
    pub as_of: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MfgPeriodQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub wip_account: Option<String>,
    pub order_number: Option<String>,
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/materialize-reports", post(refresh_reports_manual))
        .route("/balancesheet/single", get(http_balancesheet))
        .route("/balancesheet/compare", get(http_balancesheet_compare))
        .route("/income", get(http_income))
        .route("/cashflow/direct", get(http_cf_direct))
        .route("/cashflow/indirect", get(http_cf_indirect))
        .route("/aging/receivables", get(http_aging_ar))
        .route("/aging/payables", get(http_aging_ap))
        .route("/sales", get(http_sales_report))
        .route("/purchase", get(http_purchases_report))
        .route("/trial-balance", get(http_trial_balance))
        .route("/inventory-valuation", get(http_inventory_valuation))
        .route("/customer-statement", get(http_customer_report))
        .route("/payroll", get(http_payroll))
        .route("/asset/register", get(http_asset_register))
        .route("/asset/movement", get(http_asset_movement_report))
        .route("/asset/depreciation", get(http_asset_depreciation_report))
        .route("/asset/disposal", get(http_asset_disposal_report))
        .route("/change-of-equity", get(http_change_equity))
        .route("/manufacturing/cogm", get(http_mfg_cogm))
        .route("/manufacturing/order-costs", get(http_mfg_order_costs))
        .route("/manufacturing/variances", get(http_mfg_variances))
        .route("/manufacturing/wip-reconciliation", get(http_mfg_wip_recon))
}

fn parse_date_opt(s: Option<String>) -> Option<NaiveDate> {
    s.and_then(|x| NaiveDate::parse_from_str(&x, "%Y-%m-%d").ok())
}

/// GET /api/reports/balancesheet/single?as_of=yyyy-mm-dd
async fn http_balancesheet(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<AsOfQuery>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let as_of: String = q
        .as_of
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let as_of: NaiveDate = NaiveDate::parse_from_str(&as_of, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let report: Vec<Node> = service
        .balancesheet(&user.tenant_pool, as_of)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::created(report, "Report created"))
}

/// GET /api/reports/balancesheet?start=yyyy-mm-dd&end=yyyy-mm-dd
async fn http_balancesheet_compare(
    State(_state): State<Arc<AppState>>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let start = q
        .from
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());
    let end =
        q.to.unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let start = NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid date: {}", e)))?;
    let end = NaiveDate::parse_from_str(&end, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let report: Vec<BalanceSheetCompareRow> = service
        .balancesheet_compare(&user.tenant_pool, start, end)
        .await
        .map_err(|e: AppError| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(report, "Report updated"))
}

/// GET /api/reports/income?start=yyyy-mm-dd&end=yyyy-mm-dd
async fn http_income(
    State(_state): State<Arc<AppState>>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let start = q
        .from
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());
    let end =
        q.to.unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let start: NaiveDate = NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;
    let end = NaiveDate::parse_from_str(&end, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let report: Vec<Node> = service
        .income_statement(&user.tenant_pool, start, end)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(report, "Reports fetched"))
}

async fn http_aging_ap(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Path(uuid): Path<Uuid>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .aging_ap(&user.tenant_pool, uuid, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_aging_ar(
    State(_state): State<Arc<AppState>>,
    Path(uuid): Path<Uuid>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .aging_ar(&user.tenant_pool, uuid, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_cf_direct(
    State(_state): State<Arc<AppState>>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let start: String = q
        .from
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());
    let end =
        q.to.unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let start: NaiveDate = NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid date: {}", e)))?;
    let end: NaiveDate = NaiveDate::parse_from_str(&end, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let report: Vec<Node> = service
        .cf_direct(&user.tenant_pool, start, end)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(
        report,
        "Direct Cash Flow Report Generated",
    ))
}

async fn http_cf_indirect(
    State(_state): State<Arc<AppState>>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let start = q
        .from
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());
    let end =
        q.to.unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let start: NaiveDate = NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;
    let end: NaiveDate = NaiveDate::parse_from_str(&end, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let report: Vec<Node> = service
        .cf_indirect(&user.tenant_pool, start, end)
        .await
        .map_err(|e: AppError| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(
        report,
        "Indirect CashFlow Statement fetched",
    ))
}

async fn http_change_equity(
    State(_state): State<Arc<AppState>>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let start: String = q
        .from
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());
    let end: String =
        q.to.unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let start: NaiveDate = NaiveDate::parse_from_str(&start, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;
    let end: NaiveDate = NaiveDate::parse_from_str(&end, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let report: Vec<EquityChangeRow> = service
        .change_of_equity(&user.tenant_pool, start, end)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(
        report,
        "Change of Equity Statement fetched",
    ))
}

async fn http_sales_report(
    State(_state): State<Arc<AppState>>,
    Path(uuid): Path<Uuid>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let from = parse_date_opt(q.from);
    let to = parse_date_opt(q.to);

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .sales_report(&user.tenant_pool, uuid, user.user_id, from, to)
        .await?;
    Ok(ApiResponse::success(report, "Report deleted"))
}

async fn http_purchases_report(
    State(_state): State<Arc<AppState>>,
    Path(uuid): Path<Uuid>,
    Query(q): Query<DateRangeQuery>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let from = parse_date_opt(q.from);
    let to = parse_date_opt(q.to);

    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .purchase_report(&user.tenant_pool, uuid, user.user_id, from, to)
        .await?;
    Ok(ApiResponse::success(report, "Report deleted"))
}

async fn refresh_reports_manual(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Json(payload): Json<ForceReload>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    service.refresh_all(&user.tenant_pool, &payload).await?;

    Ok(ApiResponse::success((), "Reports refreshed"))
}

/// GET /api/reports/trial-balance?as_of=yyyy-mm-dd
async fn http_trial_balance(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Query(q): Query<AsOfQuery>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);

    let as_of: String = q
        .as_of
        .unwrap_or_else(|| chrono::Local::now().naive_local().to_string());

    let as_of: NaiveDate = NaiveDate::parse_from_str(&as_of, "%Y-%m-%d")
        .map_err(|e: chrono::ParseError| AppError::BadRequest(format!("invalid date: {}", e)))?;

    let report: Vec<TrialBalanceRow> = service
        .trial_balance(&user.tenant_pool, as_of)
        .await
        .map_err(|e: AppError| AppError::Internal(e.to_string()))?;

    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_inventory_valuation(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Path(_uuid): Path<Uuid>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .inventory_valuation(&user.tenant_pool, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_customer_report(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Path(_uuid): Path<Uuid>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .customer_statement(&user.tenant_pool, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_payroll(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Path(_uuid): Path<Uuid>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo: PostgresReportRepo = PostgresReportRepo::new();
    let service: ReportService<PostgresReportRepo> = ReportService::new(repo);
    let report = service
        .payroll_statement(&user.tenant_pool, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_asset_register(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Path(_uuid): Path<Uuid>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let repo = PostgresFixedAssetRepository::new();
    let service = FixedAssetService::new(repo);
    let report = service
        .fixed_asset_register(&user.tenant_pool, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_asset_movement_report(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Query(date): Query<(NaiveDate, NaiveDate)>,
    Path(_uuid): Path<Uuid>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let from_date = date.0;
    let to_date = date.1;

    let repo = PostgresFixedAssetRepository::new();
    let service = FixedAssetService::new(repo);
    let report = &service
        .asset_movements_report(&user.tenant_pool, from_date, to_date, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_asset_depreciation_report(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Query(date): Query<(NaiveDate, NaiveDate)>,
    Path(_uuid): Path<Uuid>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let from_date = date.0;
    let to_date = date.1;

    let repo = PostgresFixedAssetRepository::new();
    let service = FixedAssetService::new(repo);
    let report = &service
        .depreciation_report(&user.tenant_pool, from_date, to_date, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

async fn http_asset_disposal_report(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Extension(actor): Extension<Actor>,
    Query(date): Query<(NaiveDate, NaiveDate)>,
    Path(_uuid): Path<Uuid>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let from_date = date.0;
    let to_date = date.1;

    let repo = PostgresFixedAssetRepository::new();
    let service = FixedAssetService::new(repo);
    let report = &service
        .disposed_assets_report(&user.tenant_pool, from_date, to_date, user.user_id)
        .await?;
    Ok(ApiResponse::success(report, "Report fetched"))
}

fn parse_period(q: &MfgPeriodQuery) -> Result<(NaiveDate, NaiveDate), AppError> {
    let from = q
        .from
        .as_deref()
        .unwrap_or("2026-01-01");
    let to = q.to.as_deref().unwrap_or("2026-12-31");
    let from = NaiveDate::parse_from_str(from, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid from: {e}")))?;
    let to = NaiveDate::parse_from_str(to, "%Y-%m-%d")
        .map_err(|e| AppError::BadRequest(format!("invalid to: {e}")))?;
    Ok((from, to))
}

async fn http_mfg_cogm(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<MfgPeriodQuery>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let (from, to) = parse_period(&q)?;
    let wip = q.wip_account.as_deref().unwrap_or("110702");
    let repo = PostgresReportRepo::new();
    let service = ReportService::new(repo);
    let rows = service
        .cogm(&user.tenant_pool, from, to, wip)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(ApiResponse::success(rows, "Cost of Goods Manufactured"))
}

async fn http_mfg_order_costs(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<MfgPeriodQuery>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let (from, to) = parse_period(&q)?;
    let repo = PostgresReportRepo::new();
    let service = ReportService::new(repo);
    let rows = service
        .production_order_costs(&user.tenant_pool, from, to, q.order_number.clone())
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(ApiResponse::success(rows, "Production order cost sheets"))
}

async fn http_mfg_variances(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<MfgPeriodQuery>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let (from, to) = parse_period(&q)?;
    let repo = PostgresReportRepo::new();
    let service = ReportService::new(repo);
    let rows = service
        .manufacturing_variances(&user.tenant_pool, from, to)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(ApiResponse::success(rows, "Manufacturing variance statement"))
}

async fn http_mfg_wip_recon(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<MfgPeriodQuery>,
    Extension(actor): Extension<Actor>,
) -> Result<Response, AppError> {
    actor.require_module(Module::Reports)?;
    actor.require("reports.view")?;
    let (from, to) = parse_period(&q)?;
    let wip = q.wip_account.as_deref().unwrap_or("110702");
    let repo = PostgresReportRepo::new();
    let service = ReportService::new(repo);
    let rows = service
        .wip_reconciliation(&user.tenant_pool, from, to, wip)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(ApiResponse::success(rows, "WIP reconciliation"))
}
