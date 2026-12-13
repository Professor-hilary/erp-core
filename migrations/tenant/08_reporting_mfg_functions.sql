
-- =============================================================================
-- Manufacturing management reports (edit in place on migration 08)
-- COGM, Production Order Cost Sheet, Variance Statement, WIP Reconciliation
-- Deploy: run this DDL on existing tenants (do not re-run full migration 08)
-- =============================================================================

CREATE OR REPLACE FUNCTION reporting.get_cost_of_goods_manufactured(
    p_start_date date,
    p_end_date   date,
    p_wip_account text
)
RETURNS TABLE (
    description text,
    amount      numeric(18, 2)
)
LANGUAGE sql
STABLE
AS $$
    WITH
    beg_wip AS (
        SELECT COALESCE(SUM(te.debit - te.credit), 0)::numeric(18, 2) AS beginning_wip
        FROM accounting.transaction_entries te
        JOIN accounting.transactions tx ON tx.uuid = te.transaction_uuid
        JOIN accounting.accounts a ON a.uuid = te.account_uuid
        WHERE a.code = p_wip_account
          AND tx.txn_date < p_start_date
    ),
    -- Event date: material_issues.issued_at (not PO completion)
    direct_materials_used AS (
        SELECT COALESCE(SUM(mi.total_cost), 0)::numeric(18, 2) AS amount
        FROM manufacturing.material_issues mi
        WHERE mi.issued_at::date BETWEEN p_start_date AND p_end_date
    ),
    -- Per-order labour: ActualLabor when present, else DirectLabor (applied). Never sum both.
    labor_by_order AS (
        SELECT
            ca.production_order_uuid,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'ActualLabor'), 0) AS actual_labor,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'DirectLabor'), 0) AS applied_labor
        FROM manufacturing.cost_applications ca
        WHERE ca.applied_at::date BETWEEN p_start_date AND p_end_date
          AND ca.type IN ('ActualLabor', 'DirectLabor')
        GROUP BY ca.production_order_uuid
    ),
    direct_labor AS (
        SELECT COALESCE(SUM(
            CASE
                WHEN actual_labor <> 0 THEN actual_labor
                ELSE applied_labor
            END
        ), 0)::numeric(18, 2) AS amount
        FROM labor_by_order
    ),
    -- Applied overhead only (not ActualOverhead)
    applied_overhead AS (
        SELECT COALESCE(SUM(ca.amount), 0)::numeric(18, 2) AS amount
        FROM manufacturing.cost_applications ca
        WHERE ca.type = 'AppliedOverhead'
          AND ca.applied_at::date BETWEEN p_start_date AND p_end_date
    ),
    end_wip AS (
        SELECT COALESCE(SUM(te.debit - te.credit), 0)::numeric(18, 2) AS ending_wip
        FROM accounting.transaction_entries te
        JOIN accounting.transactions tx ON tx.uuid = te.transaction_uuid
        JOIN accounting.accounts a ON a.uuid = te.account_uuid
        WHERE a.code = p_wip_account
          AND tx.txn_date <= p_end_date
    ),
    calc AS (
        SELECT
            b.beginning_wip,
            dm.amount AS materials,
            dl.amount AS labor,
            ao.amount AS overhead,
            (dm.amount + dl.amount + ao.amount)::numeric(18, 2) AS total_mfg_costs,
            (b.beginning_wip + dm.amount + dl.amount + ao.amount)::numeric(18, 2) AS total_wip_available,
            e.ending_wip,
            (b.beginning_wip + dm.amount + dl.amount + ao.amount - e.ending_wip)::numeric(18, 2) AS cogm
        FROM beg_wip b, direct_materials_used dm, direct_labor dl, applied_overhead ao, end_wip e
    )
    SELECT * FROM (
        SELECT 1 AS seq, 'Beginning WIP'::text, beginning_wip FROM calc
        UNION ALL SELECT 2, 'Direct materials used', materials FROM calc
        UNION ALL SELECT 3, 'Direct labour', labor FROM calc
        UNION ALL SELECT 4, 'Manufacturing overhead applied', overhead FROM calc
        UNION ALL SELECT 5, 'Total manufacturing costs', total_mfg_costs FROM calc
        UNION ALL SELECT 6, 'Total cost of work in process', total_wip_available FROM calc
        UNION ALL SELECT 7, 'Less: Ending WIP', ending_wip FROM calc
        UNION ALL SELECT 8, 'Cost of Goods Manufactured', cogm FROM calc
    ) s(seq, description, amount)
    ORDER BY seq;
$$;

CREATE OR REPLACE FUNCTION reporting.get_production_order_costs(
    p_start_date date,
    p_end_date date,
    p_order_number text DEFAULT NULL
)
RETURNS TABLE (
    order_number text,
    product_name text,
    quantity_ordered numeric,
    quantity_completed numeric,
    status text,
    actual_material numeric,
    labor_cost numeric,
    applied_overhead numeric,
    actual_overhead numeric,
    actual_total_cost numeric,
    standard_unit_cost numeric,
    actual_unit_cost numeric,
    material_variance numeric,
    labor_variance numeric,
    overhead_variance numeric,
    total_variance numeric
)
LANGUAGE sql
STABLE
AS $$
    SELECT
        ocs.order_number,
        ocs.product_name,
        ocs.quantity_ordered,
        ocs.quantity_completed,
        ocs.status,
        ocs.actual_material,
        COALESCE(NULLIF(ocs.actual_labor, 0), ocs.applied_labor, 0) AS labor_cost,
        ocs.applied_overhead,
        ocs.actual_overhead,
        (
            ocs.actual_material
            + COALESCE(NULLIF(ocs.actual_labor, 0), ocs.applied_labor, 0)
            + ocs.applied_overhead
        )::numeric(18, 2) AS actual_total_cost,
        ocs.standard_unit_cost,
        ocs.actual_unit_cost,
        ocs.material_usage_variance,
        ocs.labor_efficiency_variance,
        ocs.overhead_variance,
        ocs.total_variance
    FROM manufacturing.order_cost_summary ocs
    JOIN manufacturing.production_orders po ON po.order_number = ocs.order_number
    WHERE (
        p_order_number IS NOT NULL AND ocs.order_number = p_order_number
    ) OR (
        p_order_number IS NULL
        AND (
            EXISTS (
                SELECT 1 FROM manufacturing.material_issues mi
                WHERE mi.production_order_uuid = po.uuid
                  AND mi.issued_at::date BETWEEN p_start_date AND p_end_date
            )
            OR EXISTS (
                SELECT 1 FROM manufacturing.cost_applications ca
                WHERE ca.production_order_uuid = po.uuid
                  AND ca.applied_at::date BETWEEN p_start_date AND p_end_date
            )
            OR EXISTS (
                SELECT 1 FROM manufacturing.completions c
                WHERE c.production_order_uuid = po.uuid
                  AND c.completed_at::date BETWEEN p_start_date AND p_end_date
            )
            OR COALESCE(po.actual_completion_date, po.start_date) BETWEEN p_start_date AND p_end_date
        )
    )
    ORDER BY ocs.order_number;
$$;

CREATE OR REPLACE FUNCTION reporting.get_manufacturing_variances(
    p_start_date date,
    p_end_date date
)
RETURNS TABLE (
    order_number text,
    product_name text,
    status text,
    material_variance numeric,
    labor_variance numeric,
    overhead_variance numeric,
    total_variance numeric,
    variance_sign text
)
LANGUAGE sql
STABLE
AS $$
    -- Aggregate variances as stored by manufacturing.calculate_and_post_variances.
    -- Positive = unfavourable; negative = favourable (module convention).
    SELECT
        ocs.order_number,
        ocs.product_name,
        ocs.status,
        ocs.material_usage_variance,
        ocs.labor_efficiency_variance,
        ocs.overhead_variance,
        ocs.total_variance,
        CASE
            WHEN ocs.total_variance > 0 THEN 'Unfavourable'
            WHEN ocs.total_variance < 0 THEN 'Favourable'
            ELSE 'None'
        END AS variance_sign
    FROM manufacturing.order_cost_summary ocs
    JOIN manufacturing.production_orders po ON po.order_number = ocs.order_number
    WHERE EXISTS (
            SELECT 1 FROM manufacturing.material_issues mi
            WHERE mi.production_order_uuid = po.uuid
              AND mi.issued_at::date BETWEEN p_start_date AND p_end_date
        )
        OR EXISTS (
            SELECT 1 FROM manufacturing.cost_applications ca
            WHERE ca.production_order_uuid = po.uuid
              AND ca.applied_at::date BETWEEN p_start_date AND p_end_date
        )
        OR EXISTS (
            SELECT 1 FROM manufacturing.completions c
            WHERE c.production_order_uuid = po.uuid
              AND c.completed_at::date BETWEEN p_start_date AND p_end_date
        )
        OR COALESCE(po.actual_completion_date, po.start_date) BETWEEN p_start_date AND p_end_date
    ORDER BY ABS(ocs.total_variance) DESC, ocs.order_number;
$$;

CREATE OR REPLACE FUNCTION reporting.get_wip_reconciliation(
    p_start_date date,
    p_end_date date,
    p_wip_account text
)
RETURNS TABLE (
    description text,
    amount numeric(18, 2)
)
LANGUAGE sql
STABLE
AS $$
    WITH
    beg_wip AS (
        SELECT COALESCE(SUM(te.debit - te.credit), 0)::numeric(18, 2) AS amount
        FROM accounting.transaction_entries te
        JOIN accounting.transactions tx ON tx.uuid = te.transaction_uuid
        JOIN accounting.accounts a ON a.uuid = te.account_uuid
        WHERE a.code = p_wip_account
          AND tx.txn_date < p_start_date
    ),
    materials AS (
        SELECT COALESCE(SUM(mi.total_cost), 0)::numeric(18, 2) AS amount
        FROM manufacturing.material_issues mi
        WHERE mi.issued_at::date BETWEEN p_start_date AND p_end_date
    ),
    labor_by_order AS (
        SELECT
            ca.production_order_uuid,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'ActualLabor'), 0) AS actual_labor,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'DirectLabor'), 0) AS applied_labor
        FROM manufacturing.cost_applications ca
        WHERE ca.applied_at::date BETWEEN p_start_date AND p_end_date
          AND ca.type IN ('ActualLabor', 'DirectLabor')
        GROUP BY ca.production_order_uuid
    ),
    labor AS (
        SELECT COALESCE(SUM(
            CASE WHEN actual_labor <> 0 THEN actual_labor ELSE applied_labor END
        ), 0)::numeric(18, 2) AS amount
        FROM labor_by_order
    ),
    applied_oh AS (
        SELECT COALESCE(SUM(ca.amount), 0)::numeric(18, 2) AS amount
        FROM manufacturing.cost_applications ca
        WHERE ca.type = 'AppliedOverhead'
          AND ca.applied_at::date BETWEEN p_start_date AND p_end_date
    ),
    transfers_fg AS (
        SELECT COALESCE(SUM(c.quantity_completed * c.unit_cost), 0)::numeric(18, 2) AS amount
        FROM manufacturing.completions c
        WHERE c.completed_at::date BETWEEN p_start_date AND p_end_date
    ),
    gl_period AS (
        SELECT
            COALESCE(SUM(te.debit), 0)::numeric(18, 2) AS debits,
            COALESCE(SUM(te.credit), 0)::numeric(18, 2) AS credits,
            COALESCE(SUM(te.debit - te.credit), 0)::numeric(18, 2) AS net
        FROM accounting.transaction_entries te
        JOIN accounting.transactions tx ON tx.uuid = te.transaction_uuid
        JOIN accounting.accounts a ON a.uuid = te.account_uuid
        WHERE a.code = p_wip_account
          AND tx.txn_date BETWEEN p_start_date AND p_end_date
    ),
    end_wip AS (
        SELECT COALESCE(SUM(te.debit - te.credit), 0)::numeric(18, 2) AS amount
        FROM accounting.transaction_entries te
        JOIN accounting.transactions tx ON tx.uuid = te.transaction_uuid
        JOIN accounting.accounts a ON a.uuid = te.account_uuid
        WHERE a.code = p_wip_account
          AND tx.txn_date <= p_end_date
    ),
    calc AS (
        SELECT
            b.amount AS opening,
            m.amount AS mat,
            l.amount AS lab,
            o.amount AS oh,
            t.amount AS xfer,
            (b.amount + m.amount + l.amount + o.amount - t.amount)::numeric(18, 2) AS calculated_close,
            e.amount AS gl_close,
            g.debits AS gl_debits,
            g.credits AS gl_credits,
            g.net AS gl_net,
            (e.amount - (b.amount + m.amount + l.amount + o.amount - t.amount))::numeric(18, 2) AS recon_diff
        FROM beg_wip b, materials m, labor l, applied_oh o, transfers_fg t, end_wip e, gl_period g
    )
    SELECT * FROM (
        SELECT 1 AS seq, 'Opening WIP (GL)'::text, opening FROM calc
        UNION ALL SELECT 2, 'Add: Material issues (subledger)', mat FROM calc
        UNION ALL SELECT 3, 'Add: Direct labour (actual else applied)', lab FROM calc
        UNION ALL SELECT 4, 'Add: Applied overhead', oh FROM calc
        UNION ALL SELECT 5, 'Less: Transfers to finished goods', xfer FROM calc
        UNION ALL SELECT 6, 'Calculated closing WIP', calculated_close FROM calc
        UNION ALL SELECT 7, 'GL closing WIP', gl_close FROM calc
        UNION ALL SELECT 8, 'GL WIP debits (period)', gl_debits FROM calc
        UNION ALL SELECT 9, 'GL WIP credits (period)', gl_credits FROM calc
        UNION ALL SELECT 10, 'GL WIP net movement (period)', gl_net FROM calc
        UNION ALL SELECT 11, 'Reconciliation difference (GL close − calculated)', recon_diff FROM calc
    ) s(seq, description, amount)
    ORDER BY seq;
$$;
