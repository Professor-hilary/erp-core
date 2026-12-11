# Manufacturing cost-origin reports

## Why
Financial statements only show *balances*. These reports show *where manufacturing numbers come from*:
materials issued, labour/OH applied, WIP, unit cost, and variances that feed 550xxx.

## New endpoints (`/api/manufacturing/...`)

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/report/order-cost/{order_uuid}` | Cost sheet: plan/issue materials, applications, variances |
| GET | `/report/wip?as_of=` | WIP valuation by order |
| GET | `/report/cost-applications?from=&to=` | Applications by type (period) |
| GET | `/report/production-volume?from=&to=` | Qty + unit cost by SKU |
| GET | `/report/variances?from=&to=` | Material / labour / OH variance by order |

## Wire-up (manual, one-time)

1. Copy `migrations/tenant/09_manufacturing_reports.sql` and run tenant migrations.
2. Add `pub mod mfg_reports;` to `src/models/mod.rs`.
3. Copy `src/models/mfg_reports.rs`.
4. Append methods from `repository_reports_snippet.rs` into `ManufacturingRepo`.
5. Append methods from `services_reports_snippet.rs` into `ManufacturingService`.
6. In `handlers.rs` `router()`, add the five `.route(...)` lines from the snippet header; paste the five handlers.
7. Copy `tests/e2e_18_mfg_reports.rs`.

```bash
# after wiring
cargo test --test e2e_18_mfg_reports -- --nocapture
```

Run the main suite first so production orders exist.
