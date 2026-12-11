# Manufacturing reports wired + consolidated into e2e_14

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf mfg_reports_e2e14.tar.gz

# 1. Migration (if not already applied)
# ensure migrations/tenant/09_manufacturing_reports.sql is run for the tenant

# 2. Delete old test
rm -f tests/e2e_18_mfg_reports.rs

# 3. Build & run reports module
cargo test --test e2e_14_financial_statements -- --nocapture
```

## Files replaced
- `src/features/manufacturing/handlers.rs` — five `/report/*` routes registered
- `src/features/manufacturing/repository.rs` — report queries
- `src/features/manufacturing/services.rs` — report service methods
- `src/models/mfg_reports.rs` + `mod.rs` entry
- `tests/e2e_14_financial_statements.rs` — financial statements **and** manufacturing cost-origin reports
- **Remove** `tests/e2e_18_mfg_reports.rs`

## Routes
- GET `/api/manufacturing/report/cost-applications?from=&to=`
- GET `/api/manufacturing/report/wip?as_of=`
- GET `/api/manufacturing/report/production-volume?from=&to=`
- GET `/api/manufacturing/report/variances?from=&to=`
- GET `/api/manufacturing/report/order-cost/{uuid}`
