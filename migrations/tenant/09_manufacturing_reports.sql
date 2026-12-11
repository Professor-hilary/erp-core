-- Manufacturing cost origin reports
-- Answers: where did materials / labour / OH / variances land for each production order?

CREATE OR REPLACE FUNCTION manufacturing.report_order_cost_sheet(p_order_uuid uuid)
RETURNS TABLE (
    section text,
    line_type text,
    reference text,
    quantity numeric,
    amount numeric,
    applied_at timestamptz
)
LANGUAGE sql
STABLE
AS $$
    -- Header metrics as pseudo-lines
    SELECT
        'header'::text,
        'order'::text,
        po.order_number || ' / ' || po.status,
        po.quantity_ordered,
        COALESCE(po.standard_unit_cost, 0) * po.quantity_ordered,
        po.created_at
    FROM manufacturing.production_orders po
    WHERE po.uuid = p_order_uuid

    UNION ALL

    SELECT
        'header'::text,
        'completed'::text,
        'quantity_completed',
        po.quantity_completed,
        NULL::numeric,
        po.actual_completion_date::timestamptz
    FROM manufacturing.production_orders po
    WHERE po.uuid = p_order_uuid

    UNION ALL

    -- Cost applications (materials, labour, OH)
    SELECT
        'application'::text,
        ca.type,
        COALESCE(ca.reference, ca.type),
        NULL::numeric,
        ca.amount,
        ca.applied_at
    FROM manufacturing.cost_applications ca
    WHERE ca.production_order_uuid = p_order_uuid

    UNION ALL

    -- Material plan vs issued
    SELECT
        'material'::text,
        'planned'::text,
        COALESCE(i.sku, pom.component_item_uuid::text),
        pom.required_qty,
        NULL::numeric,
        NULL::timestamptz
    FROM manufacturing.production_order_materials pom
    LEFT JOIN inventory.items i ON i.uuid = pom.component_item_uuid
    WHERE pom.production_order_uuid = p_order_uuid

    UNION ALL

    SELECT
        'material'::text,
        'issued'::text,
        mi.stock_item_name,
        mi.quantity,
        mi.total_cost,
        mi.issued_at
    FROM manufacturing.material_issues mi
    WHERE mi.production_order_uuid = p_order_uuid

    UNION ALL

    -- Variances stored on the order
    SELECT
        'variance'::text,
        'material_usage'::text,
        'material_usage_variance',
        NULL::numeric,
        po.material_usage_variance,
        po.updated_at
    FROM manufacturing.production_orders po
    WHERE po.uuid = p_order_uuid

    UNION ALL
    SELECT
        'variance'::text,
        'labor_efficiency'::text,
        'labor_efficiency_variance',
        NULL::numeric,
        po.labor_efficiency_variance,
        po.updated_at
    FROM manufacturing.production_orders po
    WHERE po.uuid = p_order_uuid

    UNION ALL
    SELECT
        'variance'::text,
        'overhead'::text,
        'overhead_variance',
        NULL::numeric,
        po.overhead_variance,
        po.updated_at
    FROM manufacturing.production_orders po
    WHERE po.uuid = p_order_uuid

    ORDER BY 1, 2, 6 NULLS LAST;
$$;

CREATE OR REPLACE FUNCTION manufacturing.report_wip_valuation(p_as_of date DEFAULT CURRENT_DATE)
RETURNS TABLE (
    order_uuid uuid,
    order_number text,
    product_sku text,
    status text,
    qty_ordered numeric,
    qty_completed numeric,
    qty_open numeric,
    materials_applied numeric,
    labor_applied numeric,
    overhead_applied numeric,
    actual_labor numeric,
    actual_overhead numeric,
    wip_value numeric,
    material_variance numeric,
    labor_variance numeric,
    overhead_variance numeric
)
LANGUAGE sql
STABLE
AS $$
    WITH apps AS (
        SELECT
            ca.production_order_uuid,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'DirectMaterial'), 0) AS materials,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'DirectLabor'), 0) AS labor_std,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'ActualLabor'), 0) AS labor_act,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'AppliedOverhead'), 0) AS oh_app,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'ActualOverhead'), 0) AS oh_act
        FROM manufacturing.cost_applications ca
        WHERE ca.applied_at::date <= p_as_of
        GROUP BY ca.production_order_uuid
    )
    SELECT
        po.uuid,
        po.order_number,
        COALESCE(i.sku, po.product_item_uuid::text),
        po.status,
        po.quantity_ordered,
        po.quantity_completed,
        GREATEST(po.quantity_ordered - po.quantity_completed, 0),
        COALESCE(a.materials, 0),
        COALESCE(a.labor_std, 0),
        COALESCE(a.oh_app, 0),
        COALESCE(a.labor_act, 0),
        COALESCE(a.oh_act, 0),
        -- WIP = materials + std labour + applied OH (actual OH sits in control, not WIP)
        COALESCE(a.materials, 0) + COALESCE(a.labor_std, 0) + COALESCE(a.oh_app, 0)
            - CASE
                WHEN po.quantity_ordered > 0
                THEN (COALESCE(a.materials, 0) + COALESCE(a.labor_std, 0) + COALESCE(a.oh_app, 0))
                     * (po.quantity_completed / NULLIF(po.quantity_ordered, 0))
                ELSE 0
              END,
        po.material_usage_variance,
        po.labor_efficiency_variance,
        po.overhead_variance
    FROM manufacturing.production_orders po
    LEFT JOIN inventory.items i ON i.uuid = po.product_item_uuid
    LEFT JOIN apps a ON a.production_order_uuid = po.uuid
    WHERE po.status IN ('Planned', 'In Progress', 'Completed')
      AND (po.start_date IS NULL OR po.start_date <= p_as_of)
    ORDER BY po.order_number;
$$;

CREATE OR REPLACE FUNCTION manufacturing.report_cost_applications_period(
    p_from date,
    p_to date
)
RETURNS TABLE (
    cost_type text,
    application_count bigint,
    total_amount numeric,
    order_count bigint
)
LANGUAGE sql
STABLE
AS $$
    SELECT
        ca.type,
        COUNT(*)::bigint,
        COALESCE(SUM(ca.amount), 0),
        COUNT(DISTINCT ca.production_order_uuid)::bigint
    FROM manufacturing.cost_applications ca
    WHERE ca.applied_at::date BETWEEN p_from AND p_to
    GROUP BY ca.type
    ORDER BY ca.type;
$$;

CREATE OR REPLACE FUNCTION manufacturing.report_production_volume(
    p_from date,
    p_to date
)
RETURNS TABLE (
    product_sku text,
    orders bigint,
    qty_ordered numeric,
    qty_completed numeric,
    materials_cost numeric,
    labor_cost numeric,
    overhead_applied numeric,
    unit_cost_completed numeric
)
LANGUAGE sql
STABLE
AS $$
    WITH po AS (
        SELECT *
        FROM manufacturing.production_orders
        WHERE COALESCE(actual_completion_date, expected_completion_date, start_date, created_at::date)
              BETWEEN p_from AND p_to
    ),
    apps AS (
        SELECT
            ca.production_order_uuid,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'DirectMaterial'), 0) AS mat,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type IN ('DirectLabor', 'ActualLabor')), 0) AS lab,
            COALESCE(SUM(ca.amount) FILTER (WHERE ca.type = 'AppliedOverhead'), 0) AS oh
        FROM manufacturing.cost_applications ca
        JOIN po ON po.uuid = ca.production_order_uuid
        GROUP BY ca.production_order_uuid
    )
    SELECT
        COALESCE(i.sku, po.product_item_uuid::text),
        COUNT(*)::bigint,
        SUM(po.quantity_ordered),
        SUM(po.quantity_completed),
        COALESCE(SUM(a.mat), 0),
        COALESCE(SUM(a.lab), 0),
        COALESCE(SUM(a.oh), 0),
        CASE
            WHEN SUM(po.quantity_completed) > 0
            THEN (COALESCE(SUM(a.mat), 0) + COALESCE(SUM(a.lab), 0) + COALESCE(SUM(a.oh), 0))
                 / SUM(po.quantity_completed)
            ELSE NULL
        END
    FROM po
    LEFT JOIN inventory.items i ON i.uuid = po.product_item_uuid
    LEFT JOIN apps a ON a.production_order_uuid = po.uuid
    GROUP BY COALESCE(i.sku, po.product_item_uuid::text)
    ORDER BY 1;
$$;

CREATE OR REPLACE FUNCTION manufacturing.report_variance_summary(
    p_from date,
    p_to date
)
RETURNS TABLE (
    order_number text,
    product_sku text,
    status text,
    material_usage_variance numeric,
    labor_efficiency_variance numeric,
    overhead_variance numeric,
    total_variance numeric
)
LANGUAGE sql
STABLE
AS $$
    SELECT
        po.order_number,
        COALESCE(i.sku, po.product_item_uuid::text),
        po.status,
        po.material_usage_variance,
        po.labor_efficiency_variance,
        po.overhead_variance,
        po.total_variance
    FROM manufacturing.production_orders po
    LEFT JOIN inventory.items i ON i.uuid = po.product_item_uuid
    WHERE COALESCE(po.actual_completion_date, po.expected_completion_date, po.start_date)
          BETWEEN p_from AND p_to
    ORDER BY ABS(po.total_variance) DESC, po.order_number;
$$;
