-- ============================================================================
-- 15_serials_landed_cost.sql
-- Unit serial / IMEI registry + landed-cost vouchers
-- Apply after 04_inventory / 05_procurement.
-- ============================================================================

-- Item tracking mode (none | batch | serial)
ALTER TABLE inventory.items
    ADD COLUMN IF NOT EXISTS tracking text NOT NULL DEFAULT 'none';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'items_tracking_check'
    ) THEN
        ALTER TABLE inventory.items
            ADD CONSTRAINT items_tracking_check
            CHECK (tracking IN ('none', 'batch', 'serial'));
    END IF;
END $$;

-- ---------------------------------------------------------------------------
-- Unit serials (IMEI and other unit-level IDs)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS inventory.unit_serials (
    uuid                    uuid PRIMARY KEY DEFAULT uuidv7(),
    serial_id               bigserial UNIQUE,
    item_uuid               uuid NOT NULL REFERENCES inventory.items(uuid) ON DELETE RESTRICT,
    warehouse_uuid          uuid NOT NULL REFERENCES inventory.warehouses(uuid) ON DELETE RESTRICT,
    serial_number           text NOT NULL,
    status                  text NOT NULL DEFAULT 'in_stock'
        CHECK (status IN ('in_stock', 'reserved', 'shipped', 'returned', 'scrapped', 'rma')),
    lot_uuid                uuid REFERENCES inventory.lots(uuid) ON DELETE SET NULL,
    production_order_uuid   uuid,
    sales_invoice_uuid      uuid,
    manufactured_at         timestamptz,
    shipped_at              timestamptz,
    created_at              timestamptz DEFAULT now(),
    CONSTRAINT unit_serials_item_serial_unique UNIQUE (item_uuid, serial_number)
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_unit_serials_serial_global
    ON inventory.unit_serials (serial_number);

CREATE INDEX IF NOT EXISTS idx_unit_serials_item_status
    ON inventory.unit_serials (item_uuid, status);

CREATE INDEX IF NOT EXISTS idx_unit_serials_warehouse
    ON inventory.unit_serials (warehouse_uuid)
    WHERE status = 'in_stock';

-- ---------------------------------------------------------------------------
-- Landed cost
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS procurement.landed_cost_vouchers (
    uuid                    uuid PRIMARY KEY DEFAULT uuidv7(),
    serial_id               bigserial UNIQUE,
    voucher_number          text NOT NULL UNIQUE,
    bill_uuid               uuid NOT NULL REFERENCES procurement.purchases(uuid) ON DELETE RESTRICT,
    voucher_date            date NOT NULL,
    currency                text NOT NULL DEFAULT 'USD',
    status                  text NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'posted', 'void')),
    gl_transaction_uuid     uuid REFERENCES accounting.transactions(uuid),
    notes                   text,
    created_at              timestamptz DEFAULT now(),
    updated_at              timestamptz DEFAULT now()
);

CREATE TABLE IF NOT EXISTS procurement.landed_cost_charges (
    uuid                    uuid PRIMARY KEY DEFAULT uuidv7(),
    voucher_uuid            uuid NOT NULL
        REFERENCES procurement.landed_cost_vouchers(uuid) ON DELETE CASCADE,
    charge_type             text NOT NULL
        CHECK (charge_type IN ('freight', 'insurance', 'duty', 'clearing', 'other')),
    description             text,
    amount                  numeric(18, 2) NOT NULL CHECK (amount >= 0),
    payee_party_uuid        uuid,
    recoverable_vat         numeric(18, 2) NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS procurement.landed_cost_allocations (
    uuid                    uuid PRIMARY KEY DEFAULT uuidv7(),
    voucher_uuid            uuid NOT NULL
        REFERENCES procurement.landed_cost_vouchers(uuid) ON DELETE CASCADE,
    purchase_item_uuid      uuid NOT NULL
        REFERENCES procurement.purchase_items(uuid) ON DELETE RESTRICT,
    stock_item_id           bigint NOT NULL,
    allocated_amount        numeric(18, 2) NOT NULL,
    qty                     numeric(18, 4) NOT NULL,
    per_unit                numeric(18, 6) NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_landed_cost_bill
    ON procurement.landed_cost_vouchers (bill_uuid);

COMMENT ON TABLE inventory.unit_serials IS
    'Per-unit identity (IMEI etc.). qty on hand for tracking=serial items must match in_stock rows.';
COMMENT ON TABLE procurement.landed_cost_vouchers IS
    'Freight/duty/clearing allocated onto a posted purchase; revalues inventory lots.';
