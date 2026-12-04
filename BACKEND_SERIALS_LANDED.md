# Backend: tracking, IMEI serials, landed cost

Migration: `migrations/tenant/15_serials_landed_cost.sql`

## 1. Item.tracking

On create/update item accept optional `tracking`: `none` | `batch` | `serial`.

Phone seed:
- `FG-PHN-*`, `SA-PHONE-UNIT-*` → `serial`
- most RMs with `tracking: batch` in JSON → `batch`
- else `none`

Wire in `CreateItem` + INSERT.

## 2. Serial / IMEI service (`inventory`)

```text
POST /api/inventory/serials/allocate
{
  "item_uuid": "...",
  "warehouse_uuid": "...",
  "production_order_uuid": "...",
  "quantity": 5,
  // optional explicit list; else auto-generate
  "serial_numbers": null
}
```

**Luhn + TAC** (from seed `variants.imei`):

```rust
fn luhn_check_digit(body14: &str) -> char { /* standard Luhn */ }
fn generate_imei(tac8: &str, counter: u64) -> String {
    let serial6 = format!("{counter:06}");
    let body = format!("{tac8}{serial6}"); // 14 digits
    format!("{body}{}", luhn_check_digit(&body))
}
```

Hook **after** `manufacturing.complete_production_order` succeeds when item.tracking = `serial`:
allocate `completed_quantity` rows, status `in_stock`.

Ship on sales post (later):
`UPDATE unit_serials SET status='shipped', sales_invoice_uuid=..., shipped_at=now()`.

## 3. Landed cost service (`procurement`)

```text
POST /api/procurement/landed-cost/create
POST /api/procurement/landed-cost/post/{voucher_uuid}
```

**Allocate** (policy from phone_factory.json):
- freight+insurance: `pct * line_fob_value` across imported lines
- duty: `duty_pct_by_category[cat] * line_fob_value`
- clearing: fixed fee split by line count

**Post**:
```
Dr Inventory (sum allocations)     // revalue lots / adjustment movement
Dr Input VAT (recoverable)         // if any
   Cr AP or clearing               // charge payees
```

Revalue: for each allocation, increase open lot `original_cost_per_unit` by `per_unit` (WAVG: fold into warehouse layer).

## 4. E2E hard asserts (after services)

In `phone_factory_pilot_cycle`:
- post landed voucher on last phone bill
- assert lot cost > pure FOB
- after FG complete, `GET /api/inventory/serials?sku=FG-PHN-256-BLK&status=in_stock` count == qty

## 5. Suggested file touch list

```
migrations/tenant/15_serials_landed_cost.sql
src/models/inventory.rs          # tracking, UnitSerial, CreateItem.tracking
src/features/inventory/handlers.rs  # serials routes
src/features/inventory/services.rs
src/features/inventory/repository.rs
src/features/procurement/handlers.rs # landed-cost routes
src/features/procurement/services.rs
src/features/manufacturing/services.rs # allocate serials on complete
```
