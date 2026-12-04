# Next patch — wire product_line into execution

## Files
- tests/common/mod.rs          — `pub mod product_line`
- tests/e2e_09_order_to_cash.rs — sell primary_fg from JSON (fallback any FG-*)
- tests/e2e_17_phone_factory.rs — pilot build_order + primary_fg from product_line

## Apply
```bash
cd ~/Documents/Projects/Rust/erp-core
tar xzf next_product_line_wire.tar.gz
cargo test --test e2e_09_order_to_cash --test e2e_17_phone_factory -- --nocapture
```

Optional:
```bash
E2E_PRODUCT=cargo_mule cargo test --test e2e_17_phone_factory -- --nocapture
```
(cargo_mule pilot needs catalog/BOM seed for that product — phone path remains default green.)

## After apply
e2e_09 no longer imports FG_CARGO_MULE.
e2e_17 pilot SKUs come from product_lines/*.json `pilot` block.
