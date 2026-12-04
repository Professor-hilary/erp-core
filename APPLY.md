# JSON product-line for all product-coupled e2e tests

## Convention
- **engine()** (`manifest.engine` = `cargo_mule`): e2e_03, e2e_07, e2e_08 — manufacturing engine certs
- **active()** (`manifest.default` = `chiefalry_phone`): e2e_17, e2e_09 preference

Both are JSON under `tests/fixtures/product_lines/`. No product topology in Rust.

## Files
- tests/common/product_line.rs  — engine(), purchasable_rms(), pilot_sa_codes()
- tests/fixtures/product_lines/manifest.json — engine key
- tests/e2e_03_inventory.rs
- tests/e2e_07_procure_to_pay.rs
- tests/e2e_08_manufacturing.rs
- tests/common/fixtures.rs — deprecated product consts

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf json_all_tests.tar.gz
cargo test -- --nocapture
```
