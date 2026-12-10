//! Company-level fixtures (opex, FA lifecycle) — not product topology.
//! Product lines live in `product_lines/*.json`.

#![allow(dead_code)]

use serde::Deserialize;
use std::sync::OnceLock;

const RAW: &str = include_str!("../fixtures/company_seed.json");

#[derive(Debug, Clone, Deserialize)]
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FxPair {
    pub from: String,
    pub to: String,
    pub rate: f64,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct FxRates {
    #[serde(default)]
    pub pairs: Vec<FxPair>,
}

pub struct CompanySeed {
    /// Retired for simulation: prefer product_line plant/admin overheads.
    #[serde(default)]
    pub operating_costs: Vec<OpexLine>,
    pub asset_classes: Vec<AssetClassSpec>,
    pub fixed_assets: Vec<FaSpec>,
    #[serde(default)]
    pub cwip: Option<CwipSpec>,
    #[serde(default)]
    pub fx_rates: Option<FxRates>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpexLine {
    pub code: String,
    pub amount: String,
    pub memo: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetClassSpec {
    pub class_name: String,
    pub category_type: String,
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FaSpec {
    pub code_prefix: String,
    pub name: String,
    pub description: String,
    pub class_name: String,
    pub location: String,
    pub acquisition_date: String,
    pub original_cost: String,
    #[serde(default)]
    pub capitalized_amount: Option<String>,
    #[serde(default)]
    pub capital_costs: Vec<FaCost>,
    pub useful_life_years: i32,
    pub residual_value: String,
    pub depreciation_method: String,
    pub depreciation_start_date: String,
    pub status: String,
    #[serde(default)]
    pub tb_ppe_code: Option<String>,
    #[serde(default)]
    pub expected_tb_min: Option<f64>,
    #[serde(default)]
    pub dispose: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FaCost {
    pub description: String,
    pub amount: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CwipSpec {
    #[serde(default)]
    pub enabled: bool,
    pub name: String,
    pub amount: String,
}

pub fn load() -> &'static CompanySeed {
    static S: OnceLock<CompanySeed> = OnceLock::new();
    S.get_or_init(|| serde_json::from_str(RAW).expect("company_seed.json"))
}


/// Seed FX rate (e.g. USD→UGX). Defaults 3700 when unset.
pub fn fx_rate(from: &str, to: &str) -> f64 {
    if from.eq_ignore_ascii_case(to) {
        return 1.0;
    }
    if let Some(fx) = load().fx_rates.as_ref() {
        for p in &fx.pairs {
            if p.from.eq_ignore_ascii_case(from) && p.to.eq_ignore_ascii_case(to) {
                return p.rate;
            }
        }
    }
    if from.eq_ignore_ascii_case("USD") && to.eq_ignore_ascii_case("UGX") {
        return 3700.0;
    }
    1.0
}
