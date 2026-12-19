# Fix: auto labour/OH on the FINAL complete_production_order in 07

## Root cause
`07_manufacturing.sql` defines `complete_production_order` **three times**.
Auto-apply was added to an **earlier** copy; the **last** CREATE OR REPLACE
(at ~186639) overwrote it without auto-apply. Migration order → last wins.

## This patch
1. `migrations/tenant/07_manufacturing.sql` — inject auto labour/OH into the **last**
   `complete_production_order` only (no new migration file).
2. `tests/e2e_08_manufacturing.rs` — `manufacture_into_warehouse` applies labour + OH
   before complete (covers all SA bulk builds).

## Deploy existing tenants
Editing 07 does not re-run on DBs that already applied it. Re-apply the final
function definitions:

```bash
# Extract or run the three objects from the end of 07:
#   auto_apply_overhead_for_order
#   apply_overhead_to_order (idempotent)
#   complete_production_order (with auto-on-complete)
psql "$TENANT_URL" -c "\sf manufacturing.complete_production_order"  # optional check
# After replacing 07 in the repo, for the live test DB:
psql "$TENANT_URL" -f /tmp/reload_complete.sql   # or paste the last CREATE OR REPLACE bodies
```

Simplest for CI tenants: `E2E_FRESH_TENANT=1` so 07 is applied from scratch.

```bash
cargo test --test e2e_08_manufacturing -- --test-threads=1
cargo test --test e2e_14_financial_statements -- --nocapture
```
