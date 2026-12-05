# Retire phone_factory.json — single phone fixture

## Change
- `phone_seed.rs` loads `product_lines/chiefalry_phone.json` (not `phone_factory.json`)
- Delete `tests/fixtures/phone_factory.json`

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf retire_phone_factory.tar.gz
rm -f tests/fixtures/phone_factory.json
cargo test --test e2e_17_phone_factory -- --nocapture
```
