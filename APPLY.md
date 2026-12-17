# Fix null labor_variance decode on order-costs

Orders without posted variances return NULL for `material_usage_variance` /
`labor_efficiency_variance` / `overhead_variance`. sqlx refused to decode into
`BigDecimal`.

1. Replace `src/models/reports.rs` (variance fields → `Option<BigDecimal>`).
2. Run SQL on the **current** tenant (and fold COALESCE into `08_reporting.sql`):

```bash
psql "$TENANT_URL" -f migrations/tenant/fix_null_variances.sql
# or apply CREATE OR REPLACE into 08 for new companies
cargo test --test e2e_14_financial_statements -- --nocapture
```
