# Three follow-ups: SA routings, WIP variance lines, OH variance discipline

## 1. chiefalry_phone.json
- Removed kit-only note for SA-AUDIO-HAPTIC / SA-ENCLOSURE
- Added routings:
  - SA-AUDIO-HAPTIC → WC-FINAL-ASSY 0.3 min/unit
  - SA-ENCLOSURE-{color} → WC-FINAL-ASSY 0.4 min/unit (expand color)

## 2. 07_manufacturing.sql — calculate_and_post_variances
- `overhead_variance` only when actual OH amount > 0.01
- Otherwise NULL (applied-only OH is absorption, not favourable variance)

## 3. 08_reporting.sql — get_wip_reconciliation
- New line: **Add: Variance journals (net to WIP)** (references `%-MAT-VAR`, `%-LAB-VAR`, `%-OH-VAR`)
- Calculated close includes that net so recon difference should drop toward 0

Also refreshes get_manufacturing_variances total/sign from components with null OH = 0.

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf fix_three_conversion_followups.tar.gz
# Prefer fresh tenant (07/08 already applied on old DBs):
E2E_FRESH_TENANT=1 cargo test --test e2e_08_manufacturing -- --test-threads=1
E2E_FRESH_TENANT=1 cargo test --test e2e_14_financial_statements -- --nocapture

# Existing tenant: re-CREATE OR REPLACE the variance + WIP functions from 07/08
psql "$TENANT_URL" -c "SELECT manufacturing.calculate_and_post_variances"  # after replacing 07
```
