//! Product-line fixtures: tests execute a production line, not a brand.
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
const CARGO_RAW: &str = include_str!("../fixtures/product_lines/cargo_mule.json");
const PHONE_RAW: &str = include_str!("../fixtures/product_lines/chiefalry_phone.json");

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
}

fn manifest() -> &'static Manifest {
    static M: OnceLock<Manifest> = OnceLock::new();
    M.get_or_init(|| serde_json::from_str(MANIFEST_RAW).expect("manifest.json"))
}

fn raw_for(id: &str) -> &'static str {
    match id {
        "cargo_mule" => CARGO_RAW,
        "chiefalry_phone" | "phone" => PHONE_RAW,
        other => panic!(
            "unknown E2E_PRODUCT={other}; known: chiefalry_phone, cargo_mule"
        ),
    }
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
    let mut line: ProductLine =
        serde_json::from_str(raw_for(&id)).unwrap_or_else(|e| panic!("parse {id}: {e}"));
    // ensure meta.id matches selection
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

/// Topological-ish demand from pilot BOMs only (simple one-level expansion chain).
pub fn pilot_rm_demand(line: &ProductLine, qty: f64) -> HashMap<String, f64> {
    let mut bom_map: HashMap<String, Vec<(String, f64, f64)>> = HashMap::new();
    for b in &line.boms {
        let out = b["output"]
            .as_str()
            .or_else(|| b["output_sku"].as_str())
            .unwrap_or("")
            .to_string();
        if out.is_empty() {
            continue;
        }
        let mut lines = Vec::new();
        if let Some(arr) = b["lines"].as_array() {
            for ln in arr {
                let comp = ln["component"]
                    .as_str()
                    .or_else(|| ln["component_sku"].as_str())
                    .unwrap_or("")
                    .to_string();
                let q = ln["qty"].as_f64().or_else(|| ln["quantity_per"].as_f64()).unwrap_or(1.0);
                let scrap = ln["scrap_pct"].as_f64().unwrap_or(0.0);
                if !comp.is_empty() {
                    lines.push((comp, q, scrap));
                }
            }
        }
        bom_map.insert(out, lines);
    }

    fn acc(
        sku: &str,
        need: f64,
        bom_map: &HashMap<String, Vec<(String, f64, f64)>>,
        demand: &mut HashMap<String, f64>,
        depth: usize,
    ) {
        if depth > 10 {
            return;
        }
        if let Some(lines) = bom_map.get(sku) {
            for (comp, q, scrap) in lines {
                let child = need * q * (1.0 + scrap / 100.0);
                if bom_map.contains_key(comp) {
                    acc(comp, child, bom_map, demand, depth + 1);
                } else {
                    *demand.entry(comp.clone()).or_insert(0.0) += child;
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
    for v in demand.values_mut() {
        *v *= 1.25;
    }
    demand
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
        let line: ProductLine = serde_json::from_str(CARGO_RAW).unwrap();
        let p = pilot(&line);
        assert_eq!(p.primary_fg, "FG-CARGO-MULE");
        assert!(p.build_order.contains(&"SA-CTRL-CORE".into()));
    }

    #[test]
    fn cargo_demand_includes_motors() {
        let line: ProductLine = serde_json::from_str(CARGO_RAW).unwrap();
        let d = pilot_rm_demand(&line, 10.0);
        // SA-PROP needs 2 motors per unit × 10 × 1.25 buffer
        let mtr = d.get("MTR-BLDC").copied().unwrap_or(0.0);
        assert!(mtr >= 20.0, "MTR-BLDC demand {mtr}");
    }
}
