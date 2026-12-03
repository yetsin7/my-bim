//! Model estimate by type and its unit price per placed element.

use crate::error::{EngineError, Result};
use crate::refs::{self, Ref};
use crate::{Command, CommandKind, Session, t};
use cc_core::{Category, ElementTypeId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Deserialize, Serialize)]
pub struct CostRow {
    pub type_id: u64,
    pub name: String,
    pub category: String,
    pub quantity: u64,
    pub unit_price: Option<f64>,
    pub subtotal: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CostEstimate {
    pub rows: Vec<CostRow>,
    pub priced_subtotal: f64,
    pub unpriced_elements: u64,
}

/// Count physical elements by type and multiply each count by the type's
/// unit cost. Prices are rounded to two decimals before multiplication.
/// Unpriced elements remain visible and do not contribute to the subtotal.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelCostEstimate {
    /// Only these categories (empty includes every model category).
    #[serde(default)]
    pub categories: Vec<String>,
    /// Only elements assigned to this base level (id or name).
    pub level: Option<Ref>,
    /// Apply this model view's phase, design options and permanent visibility (id or name).
    pub view: Option<Ref>,
}

pub(super) fn price_cents(price: f64) -> Result<i64> {
    let cents = (100.0 * price).round();
    if cents >= i64::MIN as f64 && cents < i64::MAX as f64 {
        return Ok(cents as i64);
    }
    Err(EngineError::invalid(t!("cost-out-of-range")))
}

pub(super) fn amount(cents: i64) -> f64 {
    cents as f64 / 100.0
}

impl Command for ModelCostEstimate {
    const NAME: &'static str = "model_cost_estimate";
    const KIND: CommandKind = CommandKind::Query;

    fn run(self, session: &mut Session) -> Result<Value> {
        let only: BTreeSet<Category> =
            self.categories.iter().map(|name| refs::category(name)).collect::<Result<_>>()?;
        let visible = if self.view.is_some() {
            let (project, geometry) = session.project_and_geometry();
            super::review_scope::visible(project, geometry, self.view.as_ref())?
        } else {
            None
        };
        let project = session.project();
        let level = super::review_scope::level(project, self.level.as_ref())?;
        let primary = project.shown_options(None);
        let mut counts = BTreeMap::<ElementTypeId, u64>::new();
        for element in project.elements.values() {
            let category = element.category();
            if Category::MODEL.contains(&category)
                && (only.is_empty() || only.contains(&category))
                && level.is_none_or(|level| element.level == level)
                && visible.as_ref().map_or_else(
                    || element.phase_demolished.is_none() && element.design_option.is_none_or(|o| primary.contains(&o)),
                    |ids| ids.contains(&element.id),
                )
            {
                *counts.entry(element.type_id).or_default() += 1;
            }
        }
        let mut rows = Vec::new();
        let mut subtotal = 0i64;
        let mut unpriced = 0;
        let overflow = || EngineError::invalid(t!("cost-out-of-range"));
        for (id, quantity) in counts {
            let Some(ty) = project.element_type(id) else { continue };
            let unit_price = ty.info.cost.map(price_cents).transpose()?;
            let row_total = match unit_price {
                Some(cost) => {
                    let quantity = i64::try_from(quantity).map_err(|_| overflow())?;
                    let total = cost.checked_mul(quantity).ok_or_else(overflow)?;
                    subtotal = subtotal.checked_add(total).ok_or_else(overflow)?;
                    Some(total)
                }
                None => {
                    unpriced += quantity;
                    None
                }
            };
            rows.push(CostRow {
                type_id: id.0,
                name: ty.name.clone(),
                category: refs::category_name(ty.category()),
                quantity,
                unit_price: unit_price.map(amount),
                subtotal: row_total.map(amount),
            });
        }
        rows.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
        Ok(json!(CostEstimate { rows, priced_subtotal: amount(subtotal), unpriced_elements: unpriced }))
    }
}
