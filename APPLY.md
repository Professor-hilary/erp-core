# Fix migration 8: return type mismatch

## Cause
`get_cost_of_goods_manufactured` (and WIP recon) did:

```sql
SELECT * FROM (SELECT seq, description, amount ...) s
```

while `RETURNS TABLE (description text, amount numeric)` — **3 columns vs 2**.
PostgreSQL: `return type mismatch in function declared to return record`.

## Fix
Outer select must be only the declared columns:

```sql
SELECT description, amount FROM (SELECT seq, description, amount ...) s ORDER BY seq;
```

## Apply

### A) Source tree (new tenants)
1. In `migrations/tenant/08_reporting.sql`, **replace** the existing
   `reporting.get_cost_of_goods_manufactured` body with the version in
   `08_reporting_mfg_functions.sql` (or replace the whole manufacturing section
   with that file after the balance-sheet-compare function).
2. Ensure no second COGM definition remains.
3. `DROP FUNCTION` lines are safe for migrate-from-scratch (function does not exist yet).

### B) Quick test
```bash
# optional: wipe leftover tenant DBs from failed creates
# psql -p 5433 -U master_user -c "SELECT datname FROM pg_database WHERE datname LIKE 'tenant_%';"

cargo test --test e2e_01_onboarding -- --nocapture
```

If a previous failed create left a half-migrated DB and `CREATE DATABASE` is ignored
by slug reuse, set `E2E_FRESH_TENANT=1` (if you applied that provisioner patch) or
drop the `tenant_*` database manually.
