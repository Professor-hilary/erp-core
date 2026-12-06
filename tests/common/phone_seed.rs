//! Chiefalry Phone expanders (variants, SCALE) over the canonical product-line JSON.
#![allow(dead_code)]
//!
//! Source of truth: `tests/fixtures/product_lines/chiefalry_phone.json`
//! (shared with `product_line`). Legacy `phone_factory.json` is retired.
//!
//! SCALE: env `E2E_SEED` (u64). Unset → 0.10 (CI). Set → log-uniform in [min, max].

use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use serde::{Deserialize, Serialize};

/// Canonical phone product definition (same file as product_line::PHONE_RAW).
const RAW: &str = include_str!("../fixtures/product_lines/chiefalry_phone.json");

#[derive(Debug, Clone, Deserialize)]
pub struct PhoneSeed {
    pub meta: Value,
    pub scale: ScaleConfig,
    pub calendar: Value,
    pub variants: Variants,
    pub demand_plan: DemandPlan,
    pub capital: Value,
    pub warehouses: Vec<WarehouseSpec>,
    pub departments: Vec<DeptSpec>,
    pub payroll: Value,
    pub work_centers: Vec<WorkCenterSpec>,
    pub rework_policy: Value,
    pub vendors: Vec<VendorSpec>,
    pub landed_cost: Value,
    pub items: Vec<ItemTemplate>,
    pub boms: Vec<BomTemplate>,
    pub routings: Vec<RoutingTemplate>,
    pub fixed_assets: Vec<FixedAssetSpec>,
    pub depreciation: Value,
    pub plant_overheads: Vec<OverheadSpec>,
    pub admin_overheads: Vec<OverheadSpec>,
    pub costing: Value,
    pub customers: Vec<CustomerSpec>,
    pub sales_terms: Value,
    pub simulation: Value,
    pub assertions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScaleConfig {
    pub min: f64,
    pub max: f64,
    pub distribution: String,
    pub seed_env: String,
    pub log_seed_at_start: bool,
    pub base: ScaleBase,
    pub rules: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScaleBase {
    pub annual_units: f64,
    pub headcount: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Variants {
    pub storage: HashMap<String, VariantAxis>,
    pub color: HashMap<String, VariantAxis>,
    pub finished_goods_pattern: String,
    pub imei: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct VariantAxis {
    pub label: String,
    pub mix: f64,
    #[serde(default)]
    pub list_price_usd: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DemandPlan {
    pub annual_units_at_scale_1: f64,
    pub monthly_weights: Vec<f64>,
    pub quarter_shares: Vec<f64>,
    pub expected_asp_usd: f64,
    pub expected_gross_margin_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WarehouseSpec {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeptSpec {
    pub code: String,
    pub name: String,
    pub kind: String,
    pub headcount_at_scale_1: f64,
    pub min: u32,
    pub monthly_loaded_usd: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WorkCenterSpec {
    pub code: String,
    pub name: String,
    pub dept: String,
    pub labour_rate_hr: f64,
    pub overhead_rate_hr: f64,
    pub first_pass_yield: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VendorSpec {
    pub code: String,
    pub name: String,
    pub country: String,
    pub terms_days: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CustomerSpec {
    pub code: String,
    pub name: String,
    pub kind: String,
    pub share: f64,
    pub terms_days: u32,
    pub rebate_pct: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ItemTemplate {
    pub code: String,
    pub name: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub cat: String,
    pub uom: String,
    #[serde(default)]
    pub std_cost: Option<Value>,
    #[serde(default)]
    pub std_cost_by: Option<HashMap<String, f64>>,
    #[serde(default)]
    pub vendor: Option<String>,
    #[serde(default)]
    pub lead_days: Option<u32>,
    #[serde(default)]
    pub moq: Option<u64>,
    #[serde(default)]
    pub tracking: Option<String>,
    #[serde(default)]
    pub expand: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BomTemplate {
    pub output: String,
    #[serde(default)]
    pub expand: Option<Vec<String>>,
    pub qty: f64,
    pub lines: Vec<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RoutingTemplate {
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub expand: Option<Vec<String>>,
    #[serde(default)]
    pub ops: Option<Vec<Value>>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FixedAssetSpec {
    pub code: String,
    pub class: String,
    pub name: String,
    pub count_at_scale_1: f64,
    pub min_count: u32,
    pub cost_each_usd: f64,
    pub life_years: f64,
    #[serde(default)]
    pub wc: Option<String>,
    #[serde(default)]
    pub sizing: Option<String>,
    #[serde(default)]
    pub min_cost_factor: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OverheadSpec {
    pub name: String,
    #[serde(default)]
    pub coa: Option<String>,
    pub monthly_at_scale_1: f64,
    pub scale_exponent: f64,
}

/// One concrete item after variant expansion.
#[derive(Debug, Clone)]
pub struct ExpandedItem {
    pub sku: String,
    pub name: String,
    pub item_type: String,
    pub cat: String,
    pub uom: String,
    pub std_cost: Option<f64>,
    pub vendor: Option<String>,
    pub lead_days: Option<u32>,
    pub moq: Option<u64>,
    pub tracking: Option<String>,
    /// Storage key if this SKU is storage-specific (e.g. "256").
    pub storage: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExpandedBom {
    pub output_sku: String,
    pub qty: f64,
    /// (component_sku, qty_per, scrap_pct)
    pub lines: Vec<(String, f64, f64)>,
}

#[derive(Debug, Clone)]
pub struct ExpandedRouting {
    pub item_sku: String,
    pub ops: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct RuntimeScale {
    pub scale: f64,
    pub seed: Option<u64>,
    pub annual_units: u64,
    pub headcount_total: u32,
}

fn parse_seed() -> PhoneSeed {
    serde_json::from_str(RAW).expect("chiefalry_phone.json must parse")
}

pub fn seed() -> &'static PhoneSeed {
    static S: OnceLock<PhoneSeed> = OnceLock::new();
    S.get_or_init(parse_seed)
}

/// Resolve SCALE from E2E_SEED or default 0.10.
pub fn resolve_scale() -> RuntimeScale {
    let cfg = &seed().scale;
    let (scale, seed_val) = match std::env::var(&cfg.seed_env) {
        Ok(s) if !s.is_empty() => {
            let seed_u: u64 = s.parse().unwrap_or_else(|_| {
                // hash string seed
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                s.hash(&mut h);
                h.finish()
            });
            let u = (seed_u as f64) / (u64::MAX as f64);
            // log-uniform between min and max
            let ln_min = cfg.min.ln();
            let ln_max = cfg.max.ln();
            let sc = (ln_min + u * (ln_max - ln_min)).exp();
            (sc, Some(seed_u))
        }
        _ => (0.10, None),
    };

    if cfg.log_seed_at_start {
        match seed_val {
            Some(s) => println!("✓ E2E_SEED={s} → SCALE={scale:.4}"),
            None => println!("✓ E2E_SEED unset → SCALE={scale:.4} (CI default)"),
        }
    }

    let annual_units = (cfg.base.annual_units * scale).round().max(1.0) as u64;
    let headcount_total = ((cfg.base.headcount * scale).round() as u32).max(40);

    RuntimeScale {
        scale,
        seed: seed_val,
        annual_units,
        headcount_total,
    }
}

// fn axis_values(seed: &PhoneSeed, axis: &str) -> Vec<String> {
//     match axis {
//         "storage" => {
//             let mut k: Vec<_> = seed.variants.storage.keys().cloned().collect();
//             k.sort();
//             k
//         }
//         "color" => {
//             let mut k: Vec<_> = seed.variants.color.keys().cloned().collect();
//             k.sort();
//             k
//         }
//         _ => vec![],
//     }
// }

/// Expand a template code over the given axes (cartesian product).
// pub fn expand_code(code: &str, axes: &[String], seed: &PhoneSeed) -> Vec<(String, HashMap<String, String>)> {
//     let mut acc: Vec<(String, HashMap<String, String>)> = vec![(code.to_string(), HashMap::new())];
//     for axis in axes {
//         let vals = axis_values(seed, axis);
//         if vals.is_empty() {
//             continue;
//         }
//         let token = format!("{{{axis}}}");
//         let mut next = Vec::new();
//         for (c, binds) in acc {
//             if c.contains(&token) {
//                 for v in &vals {
//                     let mut b = binds.clone();
//                     b.insert(axis.clone(), v.clone());
//                     next.push((c.replace(&token, v), b));
//                 }
//             } else {
//                 next.push((c, binds));
//             }
//         }
//         acc = next;
//     }
//     acc
// }

pub fn expand_code(
    code: &str,
    axes: &[String],
    seed: &PhoneSeed,
) -> Vec<(String, HashMap<String, String>)> {
    let variants = serde_json::to_value(&seed.variants)
        .expect("phone variants must serialize");

    crate::common::product_line::expand_code(code, axes, &variants)
}

// fn substitute_name(name: &str, binds: &HashMap<String, String>, seed: &PhoneSeed) -> String {
//     let mut out = name.to_string();
//     for (axis, key) in binds {
//         let token = format!("{{{axis}}}");
//         let label = match axis.as_str() {
//             "storage" => seed
//                 .variants
//                 .storage
//                 .get(key)
//                 .map(|v| v.label.as_str())
//                 .unwrap_or(key),
//             "color" => seed
//                 .variants
//                 .color
//                 .get(key)
//                 .map(|v| v.label.as_str())
//                 .unwrap_or(key),
//             _ => key,
//         };
//         out = out.replace(&token, label);
//         // also allow raw key replacement if template used the key form
//         out = out.replace(&format!("{{{axis}}}"), key);
//     }
//     out
// }

fn substitute_name(
    name: &str,
    binds: &HashMap<String, String>,
    seed: &PhoneSeed,
) -> String {
    let variants = serde_json::to_value(&seed.variants)
        .expect("phone variants must serialize");

    crate::common::product_line::substitute_name(
        name,
        binds,
        &variants,
    )
}

fn resolve_std_cost(tmpl: &ItemTemplate, binds: &HashMap<String, String>) -> Option<f64> {
    if let Some(by) = &tmpl.std_cost_by {
        if let Some(st) = binds.get("storage") {
            if let Some(c) = by.get(st) {
                return Some(*c);
            }
        }
    }
    match &tmpl.std_cost {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) if s == "rollup" => None,
        _ => None,
    }
}

fn resolve_item_std_cost(
    item: &Value,
    bindings: &HashMap<String, String>,
) -> Option<f64> {
    if let Some(cost_by) = item.get("std_cost_by").and_then(Value::as_object) {
        for (axis, key) in bindings {
            if let Some(cost) = cost_by.get(key).and_then(Value::as_f64) {
                return Some(cost);
            }

            // Keep the lookup axis-aware if multiple axes are introduced.
            let _ = axis;
        }
    }

    match item.get("std_cost")? {
        Value::Number(number) => number.as_f64(),
        Value::String(value) if value != "rollup" => value.parse().ok(),
        _ => None,
    }
}

pub fn expand_items(seed: &PhoneSeed) -> Vec<ExpandedItem> {
    let mut out = Vec::new();
    for tmpl in &seed.items {
        let axes = tmpl.expand.clone().unwrap_or_default();
        for (sku, binds) in expand_code(&tmpl.code, &axes, seed) {
            out.push(ExpandedItem {
                sku,
                name: substitute_name(&tmpl.name, &binds, seed),
                item_type: tmpl.item_type.clone(),
                cat: tmpl.cat.clone(),
                uom: tmpl.uom.clone(),
                std_cost: resolve_std_cost(tmpl, &binds),
                vendor: tmpl.vendor.clone(),
                lead_days: tmpl.lead_days,
                moq: tmpl.moq,
                tracking: tmpl.tracking.clone(),
                storage: binds.get("storage").cloned(),
                color: binds.get("color").cloned(),
            });
        }
    }
    out
}

/// Expand product-line item templates into concrete inventory items.
// pub fn expand_items(line: &ProductLine) -> Vec<ExpandedItem> {
//     let variants = line.rest.get("variants").unwrap_or(&Value::Null);
//     let mut expanded = Vec::new();
// 
//     for item in &line.items {
//         let code = item["code"]
//             .as_str()
//             .or_else(|| item["sku"].as_str())
//             .unwrap_or_else(|| panic!("product {} has an item without code", line.meta.id));
// 
//         let name = item["name"].as_str().unwrap_or(code);
// 
//         let axes: Vec<String> = item["expand"]
//             .as_array()
//             .map(|values| {
//                 values
//                     .iter()
//                     .filter_map(Value::as_str)
//                     .map(str::to_string)
//                     .collect()
//             })
//             .unwrap_or_default();
// 
//         for (sku, bindings) in expand_code(code, &axes, variants) {
//             expanded.push(ExpandedItem {
//                 sku,
//                 name: substitute_name(name, &bindings, variants),
//                 item_type: item["type"]
//                     .as_str()
//                     .or_else(|| item["item_type"].as_str())
//                     .unwrap_or("RM")
//                     .to_string(),
//                 cat: item["cat"].as_str().unwrap_or("").to_string(),
//                 uom: item["uom"]
//                     .as_str()
//                     .or_else(|| item["unit"].as_str())
//                     .unwrap_or("pc")
//                     .to_string(),
//                 std_cost: resolve_item_std_cost(item, &bindings),
//                 vendor: item["vendor"].as_str().map(str::to_string),
//                 lead_days: item["lead_days"].as_u64().map(|v| v as u32),
//                 moq: item["moq"].as_u64(),
//                 tracking: item["tracking"].as_str().map(str::to_string),
//                 storage: bindings.get("storage").cloned(),
//                 color: bindings.get("color").cloned(),
//             });
//         }
//     }
// 
//     expanded
// }

fn expand_component_code(code: &str, parent_binds: &HashMap<String, String>, _seed: &PhoneSeed) -> String {
    let mut c = code.to_string();
    for (axis, val) in parent_binds {
        c = c.replace(&format!("{{{axis}}}"), val);
    }
    // If still has tokens, expand is ambiguous — leave as-is (caller should only use bound axes).
    c
}

pub fn expand_boms(seed: &PhoneSeed) -> Vec<ExpandedBom> {
    let mut out = Vec::new();
    for tmpl in &seed.boms {
        let axes = tmpl.expand.clone().unwrap_or_default();
        for (output_sku, binds) in expand_code(&tmpl.output, &axes, seed) {
            let mut lines = Vec::new();
            for line in &tmpl.lines {
                let arr = line.as_array().expect("bom line array");
                let comp = arr[0].as_str().expect("component code");
                let qty = arr[1].as_f64().unwrap_or(0.0);
                let scrap = arr.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let comp_sku = expand_component_code(comp, &binds, seed);
                lines.push((comp_sku, qty, scrap));
            }
            out.push(ExpandedBom {
                output_sku,
                qty: tmpl.qty,
                lines,
            });
        }
    }
    out
}

pub fn expand_routings(seed: &PhoneSeed) -> Vec<ExpandedRouting> {
    let mut out = Vec::new();
    for tmpl in &seed.routings {
        let Some(item) = &tmpl.item else { continue };
        let axes = tmpl.expand.clone().unwrap_or_default();
        let ops = tmpl.ops.clone().unwrap_or_default();
        for (sku, _) in expand_code(item, &axes, seed) {
            out.push(ExpandedRouting {
                item_sku: sku,
                ops: ops.clone(),
            });
        }
    }
    out
}

/// Department headcount after SCALE, respecting per-dept minimums and total floor.
pub fn scaled_headcount(seed: &PhoneSeed, scale: f64) -> HashMap<String, u32> {
    let mut map = HashMap::new();
    for d in &seed.departments {
        let n = ((d.headcount_at_scale_1 * scale).round() as u32).max(d.min);
        map.insert(d.code.clone(), n);
    }
    map
}

pub fn scaled_equipment_count(fa: &FixedAssetSpec, scale: f64) -> u32 {
    let n = (fa.count_at_scale_1 * scale).ceil() as u32;
    n.max(fa.min_count)
}

pub fn scaled_monthly_overhead(oh: &OverheadSpec, scale: f64) -> f64 {
    oh.monthly_at_scale_1 * scale.powf(oh.scale_exponent)
}

/// List price for an FG SKU from storage axis (colour does not change list price in seed).
pub fn list_price_usd(seed: &PhoneSeed, storage_key: &str) -> Option<f64> {
    seed.variants
        .storage
        .get(storage_key)
        .and_then(|v| v.list_price_usd)
}

/// Inventory asset account hint by category.
pub fn asset_account_for_cat(cat: &str) -> &'static str {
    match cat {
        "FG" => "110703",
        "SA" => "110702",
        "PKG" => "110701",
        _ => "110701", // RAW-*
    }
}

pub fn item_type_api(t: &str) -> &'static str {
    match t {
        "RM" | "PKG" => "Purchased",
        "SA" | "FG" => "Manufactured",
        _ => "Purchased",
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn expands_to_expected_counts() {
        let s = seed();
        let items = expand_items(s);
        let boms = expand_boms(s);
        let rts = expand_routings(s);
        // 12 FG + 12 phone units + 3 mainboards + 4 enclosures + shared RMs/SAs...
        assert!(items.len() >= 100, "items={}", items.len());
        assert!(boms.len() >= 30, "boms={}", boms.len());
        assert!(rts.len() >= 20, "routings={}", rts.len());
        let fgs: Vec<_> = items.iter().filter(|i| i.item_type == "FG").collect();
        assert_eq!(fgs.len(), 12, "3 storage × 4 colour");
    }

    // #[test]
    // fn phone_items_expand_from_product_line_json() {
    //     let line = load("chiefalry_phone");
    //     let items = expand_items(&line);
    // 
    //     let fgs: Vec<_> = items
    //         .iter()
    //         .filter(|item| item.item_type == "FG")
    //         .collect();
    // 
    //     assert_eq!(fgs.len(), 12);
    // 
    //     assert!(fgs.iter().any(|item| {
    //         item.sku == "FG-PHN-256-BLK"
    //             && item.name.contains("256GB")
    //             && item.name.contains("Obsidian Black")
    //     }));
    // 
    //     let nand = items
    //         .iter()
    //         .find(|item| item.sku == "RM-NAND-256")
    //         .expect("256GB NAND item");
    // 
    //     assert_eq!(nand.std_cost, Some(24.0));
    // }
}
