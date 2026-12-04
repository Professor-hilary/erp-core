# Product lines as data (not CargoMule-as-code)

## Principle

**Tests execute a production line.** The line is defined in JSON.  
CargoMule, Chiefalry Phone, and future SKUs are **fixtures**, not branches in Rust.

## Layout

```
tests/fixtures/product_lines/
  manifest.json              # default product + registry
  chiefalry_phone.json       # primary
  cargo_mule.json            # same schema (engine regression data)
tests/common/product_line.rs # load + pilot helpers
```

## Selection

```bash
# default = chiefalry_phone (manifest)
cargo test --test e2e_17_phone_factory

E2E_PRODUCT=cargo_mule cargo test --test e2e_17_phone_factory
E2E_PRODUCT=chiefalry_phone cargo test --test e2e_17_phone_factory
```

## What tests may do

- `product_line::active()` → JSON for this run  
- `build_order()`, `primary_fg()`, `pilot_rm_demand()`, `purchasable_codes()`  
- Generic steps: ensure warehouses/categories/items → procure by demand → manufacture build_order → sell primary_fg  

## What tests must not do

- `const FG_CARGO_MULE` / hard-coded robot SKUs in flow logic  
- `if product == phone { ... } else { ... }` for business steps  
- Encode BOM/routing/WC only in Rust  

Product-specific **expanders** (phone storage×colour) stay in a module that reads the same JSON (`phone_seed` / variant expand). Execution tests call expand only when the active document declares `variants.axes`.

## Migration of e2e_03 / 07 / 08 / 09

| Today | Target |
|--------|--------|
| `fixtures::RMS` | `product_line` items where type=RM |
| `FG_CARGO_MULE` in e2e_09 | `primary_fg(active())` |
| e2e_08 BOM tables in Rust | `boms` + `routings` from JSON |
| e2e_08 certs (labour, OH, scrap) | same asserts, SKUs from `pilot.build_order` |

Keep `fixtures.rs` for **people / institutions / scale counts** (company-level).  
Move **all product topology** to JSON.

## Multi-product later

`manifest.products` already lists many lines. Optional:

```bash
E2E_PRODUCT=all cargo test   # run pilot once per product (future harness)
```

No change to execution helpers — only a loop over manifest ids.

## Default

**Chiefalry Phone is the default product line.**  
CargoMule remains as JSON so the manufacturing *engine* can still be stressed with a small BOM without re-entering the robot into Rust source.
