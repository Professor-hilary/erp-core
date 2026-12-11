
// ===== Manufacturing cost-origin reports =====
// Mount next to existing routes in `router()`:
//   .route("/report/order-cost/{order_uuid}", get(report_order_cost_route))
//   .route("/report/wip", get(report_wip_route))
//   .route("/report/cost-applications", get(report_cost_apps_route))
//   .route("/report/production-volume", get(report_prod_volume_route))
//   .route("/report/variances", get(report_variances_route))

async fn report_order_cost_route(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Path(order_uuid): Path<Uuid>,
) -> Result<Response, AppError> {
    let repo = ManufacturingRepo::new(user.tenant_pool);
    let service = ManufacturingService::new(repo);
    match service.report_order_cost_sheet(order_uuid).await {
        Ok(rows) => Ok(ApiResponse::success(rows, "Order cost sheet")),
        Err(e) => Err(map_service_err(e)),
    }
}

async fn report_wip_route(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Response, AppError> {
    let as_of = q
        .get("as_of")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let repo = ManufacturingRepo::new(user.tenant_pool);
    let service = ManufacturingService::new(repo);
    match service.report_wip_valuation(as_of).await {
        Ok(rows) => Ok(ApiResponse::success(rows, "WIP valuation")),
        Err(e) => Err(map_service_err(e)),
    }
}

async fn report_cost_apps_route(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Response, AppError> {
    let from = q
        .get("from")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let to = q
        .get("to")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    let repo = ManufacturingRepo::new(user.tenant_pool);
    let service = ManufacturingService::new(repo);
    match service.report_cost_applications_period(from, to).await {
        Ok(rows) => Ok(ApiResponse::success(rows, "Cost applications by type")),
        Err(e) => Err(map_service_err(e)),
    }
}

async fn report_prod_volume_route(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Response, AppError> {
    let from = q
        .get("from")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let to = q
        .get("to")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    let repo = ManufacturingRepo::new(user.tenant_pool);
    let service = ManufacturingService::new(repo);
    match service.report_production_volume(from, to).await {
        Ok(rows) => Ok(ApiResponse::success(rows, "Production volume")),
        Err(e) => Err(map_service_err(e)),
    }
}

async fn report_variances_route(
    State(_state): State<Arc<AppState>>,
    Extension(user): Extension<AuthenticatedTenant>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Response, AppError> {
    let from = q
        .get("from")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let to = q
        .get("to")
        .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    let repo = ManufacturingRepo::new(user.tenant_pool);
    let service = ManufacturingService::new(repo);
    match service.report_variance_summary(from, to).await {
        Ok(rows) => Ok(ApiResponse::success(rows, "Manufacturing variances")),
        Err(e) => Err(map_service_err(e)),
    }
}
