
// Add to router():
//   .route("/manufacturing/cogm", get(http_mfg_cogm))
//   .route("/manufacturing/order-costs", get(http_mfg_order_costs))
//   .route("/manufacturing/variances", get(http_mfg_variances))
//   .route("/manufacturing/wip-reconciliation", get(http_mfg_wip_recon))

#[derive(Debug, Deserialize)]
struct MfgPeriodQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub wip_account: Option<String>,
    pub order_number: Option<String>,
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
