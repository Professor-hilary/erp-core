# Purge company_seed

## Remove
```bash
rm -f tests/common/company_seed.rs tests/fixtures/company_seed.json
```

## Replace with this tarball
- `tests/common/mod.rs` — no `company_seed` module
- `tests/common/product_line.rs` — `fx_rate()` + `ProductMeta.currency`
- `tests/common/context.rs` — opex FX via `product_line::fx_rate`
- `tests/e2e_11_fixed_assets.rs` — FA lifecycle fixtures inline (engine cert, not product JSON)

## Principle
Product JSON = simulated business. FA engine test = local cert data. No company_seed bridge.
