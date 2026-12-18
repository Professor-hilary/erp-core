# Auto-apply labour + OH before complete

## Problem
`complete_production_order` under **standard** credits WIP at **full standard unit cost**
(materials + labour + OH). Most SA paths only **issued materials**, so WIP was
over-credited → credit balance, thin COGM labour/OH, recon noise.

## Fix
1. New helper `manufacturing.auto_apply_overhead_for_order`
2. `apply_overhead_to_order` becomes **idempotent** (return existing AppliedOverhead)
3. `complete_production_order` for **standard** and **normal**:
   - if no DirectLabor/ActualLabor → `apply_direct_labor_from_routing` (idempotent)
   - if no AppliedOverhead → auto OH from first matching active rate base
   - failures to apply are NOTICE (complete still proceeds if no routing/rates)
4. Rust `apply_direct_labor` bind order fixed: `(order, wip, labor_acct, user, ref)`

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf auto_apply_conversion.tar.gz

# New tenants: copy the three CREATE OR REPLACE bodies into 07_manufacturing.sql
#   (replace existing complete_production_order + apply_overhead_to_order)
# Existing tenants / current e2e DB:
psql "$TENANT_URL" -f migrations/tenant/16_auto_apply_conversion_on_complete.sql

# Prefer a new version number if 16 is taken — content is CREATE OR REPLACE only.

cargo test --test e2e_08_manufacturing -- --test-threads=1
cargo test --test e2e_14_financial_statements -- --nocapture
```

After a full suite, WIP should move toward debit/near-zero for finished volume,
COGM labour/OH should rise, and recon difference should shrink.
