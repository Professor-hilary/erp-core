//! Company-level fixtures (opex, FA lifecycle) — not product topology.
//! Product lines live in `product_lines/*.json`.

#![allow(dead_code)]

use serde::Deserialize;
use std::sync::OnceLock;

const RAW: &str = include_str!("../fixtures/company_seed.json");

#[derive(Debug, Clone, Deserialize)]
pub struct CompanySeed {
    pub operating_costs: Vec<OpexLine>,
    pub asset_classes: Vec<AssetClassSpec>,
    pub fixed_assets: Vec<FaSpec>,
    #[serde(default)]
    pub cwip: Option<CwipSpec>,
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
