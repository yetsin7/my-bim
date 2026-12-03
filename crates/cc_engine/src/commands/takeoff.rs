//! Material takeoff: the volume of each material in the model.

use crate::error::{EngineError, Result};
use crate::refs::{self, Ref};
use crate::{Command, CommandKind, Session};
use cc_core::{Category, DetailLevel, Element};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Add up the volume of each material over the elements of the model: layered
/// walls layer by layer. By default, excludes demolished elements and
/// non-primary options. Terrain and conceptual masses are always excluded.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialTakeoff {
    /// Only elements of these categories (default: all).
    #[serde(default)]
    pub categories: Vec<String>,
    /// Include elements assigned to this base level (id or name).
    pub level: Option<Ref>,
    /// Use a model view's phase, options and permanent visibility (id or name), independent of crop or cut.
    pub view: Option<Ref>,
    /// Include prices per cubic meter, estimated amounts and unpriced material quantities.
    #[serde(default)]
    pub estimate_by_volume: bool,
}

#[derive(Default)]
struct Total {
    volume: f64,
    elements: usize,
    categories: BTreeMap<String, f64>,
    category_elements: BTreeMap<String, usize>,
}

impl Command for MaterialTakeoff {
    const NAME: &'static str = "material_takeoff";
    const KIND: CommandKind = CommandKind::Query;

    fn run(self, session: &mut Session) -> Result<Value> {
        let only: BTreeSet<Category> = self.categories.iter().map(|n| refs::category(n)).collect::<Result<_>>()?;
        let (project, geometry) = session.project_and_geometry();
        let level = super::review_scope::level(project, self.level.as_ref())?;
        let visible = super::review_scope::visible(project, geometry, self.view.as_ref())?;
        let options = project.shown_options(None);
        let counted = |e: &Element| {
            let category = e.category();
            (only.is_empty() || only.contains(&category))
                && !matches!(category, Category::Topography | Category::Mass)
                && level.is_none_or(|l| e.level == l)
                && visible.as_ref().map_or_else(
                    || e.phase_demolished.is_none() && e.design_option.is_none_or(|o| options.contains(&o)),
                    |ids| ids.contains(&e.id),
                )
        };
        // The elements with a body, each once.
        let ids: BTreeSet<_> = geometry.solids.iter().filter(|s| !s.secondary).map(|s| s.element).collect();
        let mut totals = BTreeMap::<String, Total>::new();
        for element in ids.into_iter().filter_map(|id| project.element(id)).filter(|e| counted(e)) {
            let layered = geometry.walls.get(&element.id).filter(|w| w.curtain.is_none() && !w.layers.is_empty());
            let mut parts = BTreeMap::<String, f64>::new();
            if let Some(wall) = layered {
                for (material, volume) in wall.volumes_by_material() {
                    *parts.entry(material).or_default() += volume;
                }
            } else {
                for solid in geometry.body_of(element.id).filter(|s| s.detail.shows(DetailLevel::Fine)) {
                    *parts.entry(solid.material.clone().unwrap_or_default()).or_default() += solid.volume().abs();
                }
            }
            // The element's own volume counts joins and exact curves; openings
            // keep their frame and panes as meshed.
            let meshed: f64 = parts.values().sum();
            let own = geometry.volume(element.id);
            let opening = matches!(element.category(), Category::Door | Category::Window);
            let scale = if !opening && meshed > 1e-12 && own > 1e-12 { own / meshed } else { 1.0 };
            for (material, volume) in parts {
                let volume = volume * scale;
                if !(volume.is_finite() && volume > 1e-9) {
                    continue;
                }
                let total = totals.entry(material).or_default();
                total.volume += volume;
                total.elements += 1;
                let category = refs::category_name(element.category());
                *total.categories.entry(category.clone()).or_default() += volume;
                *total.category_elements.entry(category).or_default() += 1;
            }
        }
        let mut materials = Vec::with_capacity(totals.len());
        let mut subtotal = 0i64;
        let mut unpriced_materials = 0u64;
        let mut unpriced_volume = 0.0;
        for (material, t) in totals {
            let mut row = json!({
                "material": material,
                "volume": t.volume,
                "elements": t.elements,
                "categories": t.categories,
                "category_elements": t.category_elements
            });
            if self.estimate_by_volume {
                use super::cost_estimate::{amount, price_cents};
                let price = project.material(&material).and_then(|m| m.identity.cost_per_cubic_meter);
                let cost = if let Some(price) = price {
                    let cents = price_cents(price * t.volume)?;
                    subtotal = subtotal
                        .checked_add(cents)
                        .ok_or_else(|| EngineError::invalid(crate::t!("cost-out-of-range")))?;
                    Some(amount(cents))
                } else {
                    unpriced_materials += 1;
                    unpriced_volume += t.volume;
                    None
                };
                row["cost_per_cubic_meter"] = json!(price);
                row["estimated_cost"] = json!(cost);
            }
            materials.push(row);
        }
        let mut out = json!({ "materials": materials });
        if self.estimate_by_volume {
            out["estimate"] = json!({
                "priced_subtotal": super::cost_estimate::amount(subtotal),
                "unpriced_materials": unpriced_materials,
                "unpriced_volume": unpriced_volume,
            });
        }
        Ok(out)
    }
}
