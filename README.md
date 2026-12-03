# Chiefalry Phone factory — Phase 1

## Files to drop into the repo

```
tests/fixtures/phone_factory.json
tests/common/phone_seed.rs
tests/common/mod.rs          # adds `pub mod phone_seed`
tests/e2e_09_order_to_cash.rs
tests/e2e_17_phone_factory.rs
```

## What Phase 1 delivers

1. **Seed loader** — `include_str!` JSON, typed structs, `resolve_scale()` from `E2E_SEED`.
2. **Variant expander** — `{storage}` × `{color}` → 12 FGs, 3 mainboards, 4 enclosures, …
3. **SCALE helpers** — headcount floors, equipment counts, plant OH with exponents.
4. **AR regression** in `e2e_09` — after credit post, `110301` debit > 0 and `110302` is 0 or credit-only.
5. **e2e_17** — warehouses, categories, vendor/customer parties, full expanded catalog.

## Run

```bash
# deterministic CI scale 0.10
cargo test --test e2e_17_phone_factory -- --nocapture

# reproducible random scale in [0.08, 0.30]
E2E_SEED=42 cargo test --test e2e_17_phone_factory -- --nocapture

# AR regression (needs prior suite state with FG stock)
cargo test --test e2e_09_order_to_cash -- --nocapture
```

## CoA convention (your rename)

| Code   | Role                                      |
|--------|-------------------------------------------|
| 110301 | Trade receivables (AR control, debit)     |
| 110302 | Allowance for doubtful accounts (contra)  |

## Next phases (backend + tests together)

- Phase 2: BOMs + routings + work centres from expanded seed
- Phase 3: serial/IMEI registry, landed cost on receipt, op yield/scrap
- Phase 4: operating cycle at SCALE (POs, production, distributor sales)
- Phase 5: full assertion set from `seed.assertions`
