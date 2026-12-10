# Opex from active product-line JSON

## Principle
One active product JSON → one coherent simulation → one consistent P&L.

## Changes
1. `company_seed.json` — `operating_costs` cleared; FA/setup retained; `fx_rates` USD→UGX 3700.
2. `post_operating_costs()` — reads `plant_overheads` + `admin_overheads` from `product_line::active()`,
   amount = `monthly_at_scale_1 * SCALE^scale_exponent * fx(product_ccy → UGX)`.
3. Cargo with empty overhead arrays posts nothing (no phantom 7.7m UGX).

## Verify
```bash
cargo test --test e2e_06_opening_balances -- --nocapture
# phone: opex lines in USD×FX×scale
# cargo: skip message
```
