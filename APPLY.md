# Company + statements cleanup (JSON)

## Why statements looked "old"
`e2e_14` ran **before** `e2e_17` phone pilot, so P&L was engine (cargo) OTC only.

## Changes
1. `tests/fixtures/company_seed.json` — opex + FA lifecycle (no brand in Rust)
2. `tests/common/company_seed.rs` + mod
3. `context::post_operating_costs` reads company_seed.json
4. `e2e_11` FA names/costs from company_seed.json
5. `e2e_09` sells **engine** primary FG from JSON (explicit)
6. **`e2e_18_financial_statements.rs`** replaces e2e_14 (runs after e2e_17)

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf json_company_cleanup.tar.gz
rm -f tests/e2e_14_financial_statements.rs
cargo test -- --nocapture
```

Phone revenue + engine revenue both appear on final statements.
