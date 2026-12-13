# Four manufacturing reports + tabular statements

## Apply

1. **SQL (existing tenants)** — run the DDL file against each tenant DB (migration 08 already applied, so do not re-run whole 08):
   ```bash
   psql "$TENANT_URL" -f migrations/tenant/08_reporting_mfg_functions.sql
   ```
   Optionally paste the same functions into `migrations/tenant/08_reporting.sql` for **new** tenants (replace the old `get_cost_of_goods_manufactured` body).

2. **Models** — append `src/models/reports_mfg_snippet.rs` contents into `src/models/reports.rs`.

3. **Repository** — add trait methods + `PostgresReportRepo` impl from `repository_mfg_snippet.rs`.
   - Import the new DTOs.
   - Match your `AppError::Database` / `AppError::Internal` variant names if different.

4. **Service** — append `services_mfg_snippet.rs` into `ReportService`.

5. **Handlers** — register routes and paste handlers from `handlers_mfg_snippet.rs`:
   ```rust
   .route("/manufacturing/cogm", get(http_mfg_cogm))
   .route("/manufacturing/order-costs", get(http_mfg_order_costs))
   .route("/manufacturing/variances", get(http_mfg_variances))
   .route("/manufacturing/wip-reconciliation", get(http_mfg_wip_recon))
   ```

6. **E2E** — replace `tests/e2e_14_financial_statements.rs` with the file in this archive.

7. Remove obsolete `tests/e2e_18_mfg_reports.rs` if present.

```bash
cargo test --test e2e_14_financial_statements -- --nocapture
```

## Accounting notes (as specified)

- COGM uses `issued_at` / `applied_at` / GL `txn_date` — not PO completion dates.
- Overhead type is `AppliedOverhead` only.
- Labour: per-order ActualLabor if non-zero, else DirectLabor — never both.
- Variances are aggregate figures from `production_orders` (no invented price/usage split).
- WIP recon shows subledger movements vs GL close; difference must be inspected, not assumed zero.
