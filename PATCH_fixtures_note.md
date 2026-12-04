## fixtures.rs

Leave PEOPLE / INSTITUTIONS / SCALE_* as they are.

Mark product constants deprecated:

```rust
#[deprecated(note = "use product_line::primary_fg(&product_line::active())")]
pub const FG_CARGO_MULE: &str = "FG-CARGO-MULE";
// same for SA_* and prefer product_line::purchasable_codes for RMS
```

Do not add new product SKUs here.
