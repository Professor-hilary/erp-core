//! Product-line fixtures: tests execute a production line, not a brand.
//!
//! `chiefalry_phone.json` is the only phone definition — `phone_seed` expands
//! variants from the same file; do not reintroduce `phone_factory.json`.
//!
//! JSON under `tests/fixtures/product_lines/`:
//!   manifest.json          — default + registry
//!   chiefalry_phone.json   — primary product
//!   cargo_mule.json        — same schema (regression / second line)
//!
//! Selection:
//!   E2E_PRODUCT=chiefalry_phone|cargo_mule   (default: manifest.default)
//!
//! Tests should use `active()` / `pilot_*` helpers — never hardcode FG-CARGO-MULE
//! or FG-PHN-* in flow logic. SKUs come from the selected JSON only.

#![allow(dead_code)]

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

const MANIFEST_RAW: &str = include_str!("../fixtures/product_lines/manifest.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub default: String,
    pub products: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ManifestEntry {
    pub id: String,
    pub file: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PilotSpec {
    pub build_order: Vec<String>,
    pub primary_fg: String,
    #[serde(default = "default_pilot_qty")]
    pub default_qty: i64,
}

fn default_pilot_qty() -> i64 {
    5
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProductMeta {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScaleConfig {
    #[serde(default)]
    pub default: Option<f64>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub distribution: String,
    #[serde(default)]
    pub seed_env: Option<String>,
    #[serde(default)]
    pub log_seed_at_start: bool,
    #[serde(default)]
    pub base: Option<ScaleBase>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScaleBase {
    #[serde(default)]
    pub annual_units: Option<f64>,
    #[serde(default)]
    pub headcount: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct RuntimeScale {
    pub scale: f64,
    pub seed: Option<u64>,
    pub annual_units: u64,
    pub headcount_total: u32,
}

/// Minimal view every execution test needs (works for all product JSONs).
#[derive(Debug, Clone, Deserialize)]
pub struct ProductLine {
    pub meta: ProductMeta,
    #[serde(default)]
    pub pilot: Option<PilotSpec>,
    #[serde(default)]
    pub items: Vec<Value>,
    #[serde(default)]
    pub boms: Vec<Value>,
    #[serde(default)]
    pub routings: Vec<Value>,
    #[serde(default)]
    pub work_centers: Vec<Value>,
    #[serde(default)]
    pub warehouses: Vec<Value>,
    #[serde(default)]
    pub vendors: Vec<Value>,
    #[serde(default)]
    pub customers: Vec<Value>,
    /// Full document for product-specific expanders (e.g. phone variants).
    #[serde(flatten)]
    pub rest: HashMap<String, Value>,
    #[serde(default)]
    pub scale: Option<ScaleConfig>,
}

fn manifest() -> &'static Manifest {
    static M: OnceLock<Manifest> = OnceLock::new();
    M.get_or_init(|| serde_json::from_str(MANIFEST_RAW).expect("manifest.json"))
}

fn raw_for(id: &str) -> String {
    let entry = manifest()
        .products
        .iter()
        .find(|product| product.id == id)
        .unwrap_or_else(|| {
            panic!("unknown product id: {id}");
        });

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/product_lines")
        .join(&entry.file);

    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read product fixture {}: {e}", path.display()))
}

/// Resolve product id: env `E2E_PRODUCT` → manifest.default.
pub fn active_id() -> String {
    if let Ok(v) = std::env::var("E2E_PRODUCT") {
        let v = v.trim().to_lowercase();
        if !v.is_empty() {
            return match v.as_str() {
                "phone" | "chiefalry" => "chiefalry_phone".into(),
                "cargo" | "cargomule" | "mule" => "cargo_mule".into(),
                _ => v,
            };
        }
    }
    manifest().default.clone()
}

pub fn active() -> ProductLine {
    let id = active_id();
    let raw = raw_for(&id);

    let mut line: ProductLine =
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {id}: {e}"));

    line.meta.id = id;
    line
}

pub fn pilot(line: &ProductLine) -> PilotSpec {
    line.pilot.clone().unwrap_or_else(|| {
        // Fallback: first FG item as primary, no SA order
        let fg = line
            .items
            .iter()
            .find(|i| i["type"].as_str() == Some("FG") || i["item_type"].as_str() == Some("FG"))
            .and_then(|i| i["code"].as_str().or_else(|| i["sku"].as_str()))
            .unwrap_or("FG-UNKNOWN")
            .to_string();
        PilotSpec {
            build_order: vec![fg.clone()],
            primary_fg: fg,
            default_qty: 5,
        }
    })
}

pub fn primary_fg(line: &ProductLine) -> String {
    pilot(line).primary_fg
}

pub fn build_order(line: &ProductLine) -> Vec<String> {
    pilot(line).build_order
}

pub fn pilot_qty(line: &ProductLine) -> i64 {
    pilot(line).default_qty
}

/// RM / PKG item codes from JSON (for procure loops).
pub fn purchasable_codes(line: &ProductLine) -> Vec<String> {
    line.items
        .iter()
        .filter(|i| {
            matches!(
                i["type"].as_str().or_else(|| i["item_type"].as_str()),
                Some("RM") | Some("PKG")
            )
        })
        .filter_map(|i| {
            i["code"]
                .as_str()
                .or_else(|| i["sku"].as_str())
                .map(|s| s.to_string())
        })
        .collect()
}

pub fn item_std_cost(line: &ProductLine, code: &str) -> Option<f64> {
    line.items.iter().find_map(|i| {
        let c = i["code"].as_str().or_else(|| i["sku"].as_str())?;
        if c != code {
            return None;
        }
        i["std_cost"].as_f64().or_else(|| {
            i["std_cost"]
                .as_str()
                .and_then(|s| s.parse().ok())
        })
    })
}

/// Values available on a variant axis, returned in deterministic order.
pub fn variant_axis_values(variants: &Value, axis: &str) -> Vec<String> {
    let mut values: Vec<String> = variants
        .get(axis)
        .and_then(Value::as_object)
        .map(|entries| entries.keys().cloned().collect())
        .unwrap_or_default();

    values.sort();
    values
}

/// Expand a template code over the Cartesian product of its variant axes.
pub fn expand_code(
    code: &str,
    axes: &[String],
    variants: &Value,
) -> Vec<(String, HashMap<String, String>)> {
    let mut expanded = vec![(code.to_string(), HashMap::new())];

    for axis in axes {
        let values = variant_axis_values(variants, axis);

        if values.is_empty() {
            continue;
        }

        let token = format!("{{{axis}}}");
        let mut next = Vec::new();

        for (current_code, bindings) in expanded {
            if current_code.contains(&token) {
                for value in &values {
                    let mut next_bindings = bindings.clone();
                    next_bindings.insert(axis.clone(), value.clone());

                    next.push((
                        current_code.replace(&token, value),
                        next_bindings,
                    ));
                }
            } else {
                next.push((current_code, bindings));
            }
        }

        expanded = next;
    }

    expanded
}

/// Replace variant placeholders in a name using the labels defined in JSON.
pub fn substitute_name(
    name: &str,
    bindings: &HashMap<String, String>,
    variants: &Value,
) -> String {
    let mut result = name.to_string();

    for (axis, key) in bindings {
        let token = format!("{{{axis}}}");

        let label = variants
            .get(axis)
            .and_then(|axis_values| axis_values.get(key))
            .and_then(|variant| variant.get("label"))
            .and_then(Value::as_str)
            .unwrap_or(key);

        result = result.replace(&token, label);
    }

    result
}

/// Expanded inventory item produced from a product-line JSON template.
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
    pub storage: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExpandedBomLine {
    pub component_sku: String,
    pub quantity_per: f64,
    pub scrap_pct: f64,
}

#[derive(Debug, Clone)]
pub struct ExpandedBom {
    pub output_sku: String,
    pub qty: f64,
    pub lines: Vec<ExpandedBomLine>,
}

#[derive(Debug, Clone)]
pub struct ExpandedRouting {
    pub item_sku: String,
    pub ops: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct ExpandedWorkCenter {
    pub code: String,
    pub name: String,
    pub department: Option<String>,
    pub labor_rate_hr: Option<f64>,
    pub overhead_rate_hr: Option<f64>,
}

fn resolve_item_std_cost(
    item: &Value,
    bindings: &HashMap<String, String>,
) -> Option<f64> {
    if let Some(cost_by) = item.get("std_cost_by").and_then(Value::as_object) {
        for key in bindings.values() {
            if let Some(cost) = cost_by.get(key).and_then(Value::as_f64) {
                return Some(cost);
            }
        }
    }

    match item.get("std_cost")? {
        Value::Number(number) => number.as_f64(),
        Value::String(value) if value == "rollup" => None,
        _ => None,
    }
}

/// Expand product-line item templates into concrete inventory items.
pub fn expand_items(line: &ProductLine) -> Vec<ExpandedItem> {
    let variants = line.rest.get("variants").unwrap_or(&Value::Null);
    let mut expanded = Vec::new();

    for item in &line.items {
        let code = item["code"]
            .as_str()
            .or_else(|| item["sku"].as_str())
            .unwrap_or_else(|| panic!("product {} has an item without code", line.meta.id));

        let name = item["name"].as_str().unwrap_or(code);

        let axes: Vec<String> = item["expand"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        for (sku, bindings) in expand_code(code, &axes, variants) {
            expanded.push(ExpandedItem {
                sku,
                name: substitute_name(name, &bindings, variants),
                item_type: item["type"]
                    .as_str()
                    .or_else(|| item["item_type"].as_str())
                    .unwrap_or("RM")
                    .to_string(),
                cat: item["cat"].as_str().unwrap_or("").to_string(),
                uom: item["uom"]
                    .as_str()
                    .or_else(|| item["unit"].as_str())
                    .unwrap_or("pc")
                    .to_string(),
                std_cost: resolve_item_std_cost(item, &bindings),
                vendor: item["vendor"].as_str().map(str::to_string),
                lead_days: item["lead_days"].as_u64().map(|v| v as u32),
                moq: item["moq"].as_u64(),
                tracking: item["tracking"].as_str().map(str::to_string),
                storage: bindings.get("storage").cloned(),
                color: bindings.get("color").cloned(),
            });
        }
    }

    expanded
}

fn substitute_bindings(
    code: &str,
    bindings: &HashMap<String, String>,
) -> String {
    let mut result = code.to_string();

    for (axis, value) in bindings {
        result = result.replace(&format!("{{{axis}}}"), value);
    }

    result
}

pub fn expand_boms(line: &ProductLine) -> Vec<ExpandedBom> {
    let variants = line.rest.get("variants").unwrap_or(&Value::Null);
    let mut expanded = Vec::new();

    for bom in &line.boms {
        let output = bom["output"]
            .as_str()
            .or_else(|| bom["output_sku"].as_str())
            .expect("BOM template missing output");

        let axes: Vec<String> = bom["expand"]
            .as_array()
            .map(|values| {
                values.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let qty = bom["qty"].as_f64().unwrap_or(1.0);

        for (output_sku, bindings) in expand_code(output, &axes, variants) {
            let mut lines = Vec::new();

            for raw in bom["lines"].as_array().into_iter().flatten() {
                let (component, quantity, scrap_pct) =
                    if let Some(values) = raw.as_array() {
                        (
                            values.first().and_then(Value::as_str),
                            values.get(1).and_then(Value::as_f64),
                            values.get(2).and_then(Value::as_f64).unwrap_or(0.0),
                        )
                    } else {
                        (
                            raw["component"]
                                .as_str()
                                .or_else(|| raw["component_sku"].as_str()),
                            raw["qty"]
                                .as_f64()
                                .or_else(|| raw["quantity_per"].as_f64()),
                            raw["scrap_pct"].as_f64().unwrap_or(0.0),
                        )
                    };

                let component = component.expect("BOM component missing SKU");
                let quantity = quantity.unwrap_or(1.0);

                lines.push(ExpandedBomLine {
                    component_sku: substitute_bindings(component, &bindings),
                    quantity_per: quantity,
                    scrap_pct,
                });
            }

            expanded.push(ExpandedBom {
                output_sku,
                qty,
                lines,
            });
        }
    }

    expanded
}

pub fn expand_routings(line: &ProductLine) -> Vec<ExpandedRouting> {
    let variants = line.rest.get("variants").unwrap_or(&Value::Null);
    let mut expanded = Vec::new();

    for routing in &line.routings {
        let Some(item) = routing["item"].as_str() else {
            continue;
        };

        let axes: Vec<String> = routing["expand"]
            .as_array()
            .map(|values| {
                values.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let ops = routing["ops"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        for (item_sku, _) in expand_code(item, &axes, variants) {
            expanded.push(ExpandedRouting {
                item_sku,
                ops: ops.clone(),
            });
        }
    }

    expanded
}

pub fn expand_work_centers(line: &ProductLine) -> Vec<ExpandedWorkCenter> {
    line.work_centers
        .iter()
        .filter_map(|wc| {
            let code = wc["code"].as_str()?.to_string();

            Some(ExpandedWorkCenter {
                code,
                name: wc["name"].as_str().unwrap_or("").to_string(),
                department: wc["dept"]
                    .as_str()
                    .or_else(|| wc["department"].as_str())
                    .map(str::to_string),
                labor_rate_hr: wc["labour_rate_hr"]
                    .as_f64()
                    .or_else(|| wc["labor_rate_hr"].as_f64()),
                overhead_rate_hr: wc["overhead_rate_hr"].as_f64(),
            })
        })
        .collect()
}

/// Topological-ish demand from pilot BOMs only (simple one-level expansion chain).
// pub fn pilot_rm_demand(line: &ProductLine, qty: f64) -> HashMap<String, f64> {
//     let mut bom_map: HashMap<String, Vec<(String, f64, f64)>> = HashMap::new();
//     for b in &line.boms {
//         let out = b["output"]
//             .as_str()
//             .or_else(|| b["output_sku"].as_str())
//             .unwrap_or("")
//             .to_string();
//         if out.is_empty() {
//             continue;
//         }
//         let mut lines = Vec::new();
//         if let Some(arr) = b["lines"].as_array() {
//             for ln in arr {
//                 let comp = ln["component"]
//                     .as_str()
//                     .or_else(|| ln["component_sku"].as_str())
//                     .unwrap_or("")
//                     .to_string();
//                 let q = ln["qty"].as_f64().or_else(|| ln["quantity_per"].as_f64()).unwrap_or(1.0);
//                 let scrap = ln["scrap_pct"].as_f64().unwrap_or(0.0);
//                 if !comp.is_empty() {
//                     lines.push((comp, q, scrap));
//                 }
//             }
//         }
//         bom_map.insert(out, lines);
//     }
// 
//     fn acc(
//         sku: &str,
//         need: f64,
//         bom_map: &HashMap<String, Vec<(String, f64, f64)>>,
//         demand: &mut HashMap<String, f64>,
//         depth: usize,
//     ) {
//         if depth > 10 {
//             return;
//         }
//         if let Some(lines) = bom_map.get(sku) {
//             for (comp, q, scrap) in lines {
//                 let child = need * q * (1.0 + scrap / 100.0);
//                 if bom_map.contains_key(comp) {
//                     acc(comp, child, bom_map, demand, depth + 1);
//                 } else {
//                     *demand.entry(comp.clone()).or_insert(0.0) += child;
//                 }
//             }
//         } else {
//             *demand.entry(sku.to_string()).or_insert(0.0) += need;
//         }
//     }
// 
//     let mut demand = HashMap::new();
//     for sku in build_order(line) {
//         acc(&sku, qty, &bom_map, &mut demand, 0);
//     }
//     for v in demand.values_mut() {
//         *v *= 1.25;
//     }
//     demand
// }

pub fn pilot_rm_demand(line: &ProductLine, qty: f64) -> HashMap<String, f64> {
    let bom_map: HashMap<String, ExpandedBom> = expand_boms(line)
        .into_iter()
        .map(|bom| (bom.output_sku.clone(), bom))
        .collect();

    fn acc(
        sku: &str,
        need: f64,
        bom_map: &HashMap<String, ExpandedBom>,
        demand: &mut HashMap<String, f64>,
        depth: usize,
    ) {
        if depth > 10 {
            return;
        }

        if let Some(bom) = bom_map.get(sku) {
            for component in &bom.lines {
                let child = need
                    * component.quantity_per
                    * (1.0 + component.scrap_pct / 100.0);

                if bom_map.contains_key(&component.component_sku) {
                    acc(
                        &component.component_sku,
                        child,
                        bom_map,
                        demand,
                        depth + 1,
                    );
                } else {
                    *demand.entry(component.component_sku.clone())
                        .or_insert(0.0) += child;
                }
            }
        } else {
            *demand.entry(sku.to_string()).or_insert(0.0) += need;
        }
    }

    let mut demand = HashMap::new();

    for sku in build_order(line) {
        acc(&sku, qty, &bom_map, &mut demand, 0);
    }

    // for value in demand.values_mut() {
    //     *value *= 1.25;
    // }

    demand
}

/// Engine-cert product line (manifest.engine, default cargo_mule).
/// Small BOM for labour/OH/scrap certs — still JSON, not Rust constants.
pub fn engine_id() -> String {
    #[derive(Deserialize)]
    struct M {
        #[serde(default)]
        engine: Option<String>,
        default: String,
    }
    let m: M = serde_json::from_str(MANIFEST_RAW).expect("manifest");
    m.engine.unwrap_or_else(|| "cargo_mule".into())
}

pub fn load(id: &str) -> ProductLine {
	let raw = raw_for(id);
	let mut line: ProductLine =
	    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {id}: {e}"));
    line.meta.id = id.to_string();
    line
}

pub fn engine() -> ProductLine {
    load(&engine_id())
}

#[derive(Debug, Clone)]
pub struct PurchasableRm {
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub standard_cost: String,
    pub unit_price: String,
    pub qty_buy: String,
}

/// RM rows for P2P / catalog (from JSON items type=RM|PKG).
// pub fn purchasable_rms(line: &ProductLine) -> Vec<PurchasableRm> {
//     let mut out = Vec::new();
//     for i in &line.items {
//         let ty = i["type"].as_str().or_else(|| i["item_type"].as_str()).unwrap_or("");
//         if ty != "RM" && ty != "PKG" {
//             continue;
//         }
//         let sku = i["code"]
//             .as_str()
//             .or_else(|| i["sku"].as_str())
//             .unwrap_or("")
//             .to_string();
//         if sku.is_empty() {
//             continue;
//         }
//         let name = i["name"].as_str().unwrap_or(&sku).to_string();
//         let unit = i["uom"].as_str().or_else(|| i["unit"].as_str()).unwrap_or("pc").to_string();
//         let cost = i["std_cost"]
//             .as_f64()
//             .or_else(|| i["std_cost"].as_str().and_then(|s| s.parse().ok()))
//             .unwrap_or(0.0);
//         if cost <= 0.0 {
//             continue;
//         }
//         let cost_s = if cost.fract() == 0.0 {
//             format!("{}", cost as i64)
//         } else {
//             format!("{cost:.4}")
//         };
//         let moq = i["moq"].as_u64().unwrap_or(10);
//         out.push(PurchasableRm {
//             sku,
//             name,
//             unit,
//             standard_cost: cost_s.clone(),
//             unit_price: cost_s,
//             qty_buy: moq.to_string(),
//         });
//     }
//     out
// }


/// RM / PKG rows for P2P, resolved to concrete product-line SKUs.
///
/// Important: inventory is seeded from `expand_items()`. Procurement must
/// use that same expansion or variant templates such as RM-NAND-{storage}
/// will never match an inventory SKU.
pub fn purchasable_rms(line: &ProductLine) -> Vec<PurchasableRm> {
    let mut out = Vec::new();

    for item in expand_items(line) {
        if !matches!(item.item_type.as_str(), "RM" | "PKG") {
            continue;
        }

        let Some(cost) = item.std_cost.filter(|cost| *cost > 0.0) else {
            continue;
        };

        let cost_s = if cost.fract() == 0.0 {
            format!("{}", cost as i64)
        } else {
            format!("{cost:.4}")
        };

        let moq = item.moq.unwrap_or(10);

        out.push(PurchasableRm {
            sku: item.sku,
            name: item.name,
            unit: item.uom,
            standard_cost: cost_s.clone(),
            unit_price: cost_s,
            qty_buy: moq.to_string(),
        });
    }

    out
}


pub fn item_codes_of_type(line: &ProductLine, ty: &str) -> Vec<String> {
    line.items
        .iter()
        .filter(|i| i["type"].as_str().or_else(|| i["item_type"].as_str()) == Some(ty))
        .filter_map(|i| {
            i["code"]
                .as_str()
                .or_else(|| i["sku"].as_str())
                .map(|s| s.to_string())
        })
        .collect()
}

/// SA codes in pilot build_order (everything before primary FG).
pub fn pilot_sa_codes(line: &ProductLine) -> Vec<String> {
    let fg = primary_fg(line);
    build_order(line)
        .into_iter()
        .filter(|s| s != &fg && !s.starts_with("FG-"))
        .collect()
}


#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn manifest_default_is_phone() {
        assert_eq!(manifest().default, "chiefalry_phone");
    }

    #[test]
    fn cargo_has_build_order() {
    	let line = load("cargo_mule");
        // let line: ProductLine = serde_json::from_str(CARGO_RAW).unwrap();
        let p = pilot(&line);
        assert_eq!(p.primary_fg, "FG-CARGO-MULE");
        assert!(p.build_order.contains(&"SA-CTRL-CORE".into()));
    }

    #[test]
    fn cargo_demand_includes_motors() {
        let line = load("cargo_mule");
        let d = pilot_rm_demand(&line, 10.0);
    
        // SA-PROP needs 2 motors per unit × 10 × 1.25 buffer
        let mtr = d.get("MTR-BLDC").copied().unwrap_or(0.0);
        assert!(mtr >= 20.0, "MTR-BLDC demand {mtr}");
    }

    #[test]
    fn variant_expansion_generates_cartesian_product() {
        let variants = serde_json::json!({
            "storage": {
                "128": {},
                "256": {}
            },
            "color": {
                "BLK": {},
                "SLV": {}
            }
        });
    
        let axes = vec!["storage".to_string(), "color".to_string()];
    
        let expanded = expand_code(
            "FG-PHN-{storage}-{color}",
            &axes,
            &variants,
        );
    
        assert_eq!(expanded.len(), 4);
    
        let codes: Vec<String> = expanded
            .into_iter()
            .map(|(code, _)| code)
            .collect();
    
        assert!(codes.contains(&"FG-PHN-128-BLK".to_string()));
        assert!(codes.contains(&"FG-PHN-128-SLV".to_string()));
        assert!(codes.contains(&"FG-PHN-256-BLK".to_string()));
        assert!(codes.contains(&"FG-PHN-256-SLV".to_string()));
    }

    #[test]
    fn variant_name_substitution_uses_json_labels() {
        let variants = serde_json::json!({
            "storage": {
                "256": {
                    "label": "256GB"
                }
            },
            "color": {
                "BLK": {
                    "label": "Obsidian Black"
                }
            }
        });
    
        let bindings = HashMap::from([
            ("storage".to_string(), "256".to_string()),
            ("color".to_string(), "BLK".to_string()),
        ]);
    
        let name = substitute_name(
            "Chiefalry Phone {storage} {color}",
            &bindings,
            &variants,
        );
    
        assert_eq!(name, "Chiefalry Phone 256GB Obsidian Black");
    }

    #[test]
    fn phone_items_expand_from_product_line_json() {
        let line = load("chiefalry_phone");
        let items = expand_items(&line);
    
        let fgs: Vec<_> = items
            .iter()
            .filter(|item| item.item_type == "FG")
            .collect();
    
        assert_eq!(fgs.len(), 12);
    
        assert!(fgs.iter().any(|item| {
            item.sku == "FG-PHN-256-BLK"
                && item.name.contains("256GB")
                && item.name.contains("Obsidian Black")
        }));
    
        let nand = items
            .iter()
            .find(|item| item.sku == "RM-NAND-256")
            .expect("256GB NAND item");
    
        assert_eq!(nand.std_cost, Some(24.0));
    }

    #[test]
    fn phone_boms_expand_variant_templates() {
        let line = load("chiefalry_phone");
        let boms = expand_boms(&line);
    
        assert!(boms.iter().any(|bom| {
            bom.output_sku == "FG-PHN-256-BLK"
        }));
    
        let fg = boms.iter()
            .find(|bom| bom.output_sku == "FG-PHN-256-BLK")
            .expect("phone FG BOM");
    
        assert!(fg.lines.iter().any(|component| {
            component.component_sku == "SA-PHONE-UNIT-256-BLK"
        }));
    }
    
    #[test]
    fn cargo_boms_expand_object_lines() {
        let line = load("cargo_mule");
        let boms = expand_boms(&line);
    
        let propulsion = boms.iter()
            .find(|bom| bom.output_sku == "SA-PROP-GROUND")
            .expect("propulsion BOM");
    
        assert!(propulsion.lines.iter().any(|component| {
            component.component_sku == "MTR-BLDC"
                && component.quantity_per == 2.0
        }));
    }
    
    #[test]
    fn phone_routings_expand_and_skip_notes() {
        let line = load("chiefalry_phone");
        let routings = expand_routings(&line);
    
        assert!(routings.iter().any(|routing| {
            routing.item_sku == "FG-PHN-256-BLK"
        }));
    
        assert!(routings.iter().all(|routing| {
            !routing.item_sku.contains('{')
        }));
    }
    
    #[test]
    fn both_product_lines_expand_work_centers() {
        let phone = expand_work_centers(&load("chiefalry_phone"));
        let cargo = expand_work_centers(&load("cargo_mule"));
    
        assert!(phone.len() >= 10);
        assert_eq!(cargo.len(), 2);
    
        assert!(phone.iter().all(|wc| wc.labor_rate_hr.is_some()));
        assert!(cargo.iter().all(|wc| wc.labor_rate_hr.is_some()));
    }
}

pub fn resolve_scale(line: &ProductLine) -> RuntimeScale {
    let cfg = line
        .scale
        .as_ref()
        .unwrap_or_else(|| panic!("product {} has no scale configuration", line.meta.id));

    let (scale, seed_val) = match cfg.distribution.as_str() {
        "log_uniform" => {
            let seed_env = cfg.seed_env.as_deref().unwrap_or("E2E_SEED");

            match std::env::var(seed_env) {
                Ok(s) if !s.is_empty() => {
                    let seed_u: u64 = s.parse().unwrap_or_else(|_| {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        s.hash(&mut h);
                        h.finish()
                    });

                    let min = cfg.min.expect("log_uniform scale requires min");
                    let max = cfg.max.expect("log_uniform scale requires max");

                    assert!(
                        min > 0.0 && max >= min,
                        "invalid log_uniform scale range: {min}..{max}"
                    );

                    let u = seed_u as f64 / u64::MAX as f64;
                    let scale = (min.ln() + u * (max.ln() - min.ln())).exp();

                    (scale, Some(seed_u))
                }
                _ => (cfg.default.unwrap_or(0.10), None),
            }
        }

        "fixed" => (cfg.default.or(cfg.min).unwrap_or(1.0), None),

        other => panic!(
            "unsupported scale distribution '{other}' for product {}",
            line.meta.id
        ),
    };

    if cfg.log_seed_at_start {
        match seed_val {
            Some(s) => println!("✓ E2E_SEED={s} → SCALE={scale:.4}"),
            None => println!("✓ E2E_SEED unset → SCALE={scale:.4}"),
        }
    }

    let annual_units = cfg
        .base
        .as_ref()
        .and_then(|b| b.annual_units)
        .map(|v| (v * scale).round().max(1.0) as u64)
        .unwrap_or(0);

    let headcount_total = cfg
        .base
        .as_ref()
        .and_then(|b| b.headcount)
        .map(|v| ((v * scale).round() as u32).max(40))
        .unwrap_or(0);

    RuntimeScale {
        scale,
        seed: seed_val,
        annual_units,
        headcount_total,
    }
}
