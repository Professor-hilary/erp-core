# Reporting layer — date rules & Postgres vs Rust

## Hard rule (all financial reports)

**Filter and cut off on `accounting.transactions.txn_date` (economic date).**

Never use `transaction_entries.created_at` (wall-clock insert time).

| Wrong | Right |
|-------|--------|
| `te.created_at <= as_of` | `JOIN transactions txn … txn.txn_date <= as_of` |
| `te.created_at BETWEEN a AND b` | `txn.txn_date BETWEEN a AND b` |

Why: e2e and backdated journals post **Jan–Dec 2027** as `txn_date` while `created_at` is “now”. BS/P&L/CF went to zero while TB stayed correct after TB was migrated to `txn_date`.

Manufacturing reports already use event dates (`issued_at`, `applied_at`, `completed_at`) and WIP GL via `txn_date` — keep that discipline.

## Postgres vs Rust — decision rule

| Report | Owner | Why |
|--------|--------|-----|
| Trial balance | **Postgres** | Single cut-off sum; trivial SQL; source of truth for balance |
| Balance sheet (account roll-up) | **Postgres** | Tree roll-up + normal_balance/contra is set-based |
| Income statement (account roll-up) | **Postgres** | Same as BS for P&L accounts |
| Statement of changes in equity | **Postgres** (thin) | Opening + period movements on equity codes; NI from P&L SQL |
| COGM / order costs / variances / WIP recon | **Postgres** | Bound to manufacturing tables + simple GL ties |
| Aging AR/AP | **Postgres** | Date buckets over open items |
| **Cash flow (indirect)** | **Rust preferred** | Working-capital classification, non-cash adjustments, financing vs investing splits get messy in SQL; SQL can still supply **raw period deltas by account** |
| **Cash flow (direct)** | **Rust preferred** | Needs receipt/payment semantics, not only GL deltas |
| Inventory valuation / complex allocations | **Hybrid** | SQL aggregates; Rust for policy |
| Management packs / multi-report narrative | **Rust** | Orchestration only |

### Principle

1. **Postgres** owns *account-period math* that is pure: sum debits/credits by `txn_date`, roll up charts of accounts, manufacturing subledger totals.
2. **Rust** owns *classification and presentation policy* that needs branching: cash-flow sections, “is this bank movement financing?”, multi-statement packs, formatting APIs.
3. Do **not** reimplement TB/BS/P&L account math in Rust — call SQL and map rows.
4. For CF today: SQL remains available after the `txn_date` fix (so e2e is not blind); a later step can replace `get_cash_flow_statement` with Rust that consumes per-account deltas + TB opening/closing cash.

## Apply

Editing `08_reporting.sql` does not re-run on tenants that already applied migration 8.

```bash
# Dev: fresh tenant
E2E_FRESH_TENANT=1 cargo test --test e2e_14_financial_statements -- --test-threads=1 --nocapture

# Or re-CREATE the five functions on an existing tenant DB from the updated file
```

## Functions changed in this patch

- `get_balance_sheet` → `txn_date`
- `get_income_statement` → `txn_date`
- `get_cash_flow_statement` → `txn_date`
- `get_cashflow_direct_full` → `txn_date`
- `get_statement_of_changes_in_equity` → `txn_date`
- `get_trial_balance` — already correct (unchanged)

Manufacturing report functions were already event/`txn_date` based.
