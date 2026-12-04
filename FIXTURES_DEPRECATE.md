# fixtures.rs — deprecate product SKU constants

Near FG_CARGO_MULE / SA_* add:

```rust
#[deprecated(note = "product topology lives in tests/fixtures/product_lines/*.json — use product_line::primary_fg(&product_line::active())")]
pub const FG_CARGO_MULE: &str = "FG-CARGO-MULE";
#[deprecated(note = "use product_line JSON build_order / items")]
pub const SA_CTRL_CORE: &str = "SA-CTRL-CORE";
#[deprecated(note = "use product_line JSON build_order / items")]
pub const SA_PROP_GROUND: &str = "SA-PROP-GROUND";
```

Do not add new product SKUs to fixtures.rs. PEOPLE / INSTITUTIONS / SCALE_* stay.
