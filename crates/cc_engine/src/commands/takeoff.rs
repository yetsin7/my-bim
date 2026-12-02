//! Material takeoff: the volume of each material in the model.

use crate::error::Result;
use crate::refs;
use crate::{Command, CommandKind, Session};
use cc_core::{Category, DetailLevel, Element};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Add up the volume of each material over the elements of the model: layered
/// walls layer by layer. Demolished elements, the options that are not
/// primary, terrain and conceptual masses are left out.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialTakeoff {
    /// Only elements of these categories (default: all).
    #[serde(default)]
    pub categories: Vec<String>,
}

#[derive(Default)]
struct Total {
    volume: f64,
    elements: usize,
    categories: BTreeMap<String, f64>,
}

impl Command for MaterialTakeoff {
    const NAME: &'static str = "material_takeoff";
    const KIND: CommandKind = CommandKind::Query;

    fn run(self, session: &mut Session) -> Result<Value> {
        let only: BTreeSet<Category> = self.categories.iter().map(|n| refs::category(n)).collect::<Result<_>>()?;
        let (project, geometry) = session.project_and_geometry();
        let options = project.shown_options(None);
        let counted = |e: &Element| {
            let category = e.category();
            (only.is_empty() || only.contains(&category))
                && !matches!(category, Category::Topography | Category::Mass)
                && e.phase_demolished.is_none()
                && e.design_option.is_none_or(|o| options.contains(&o))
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
                *total.categories.entry(refs::category_name(element.category())).or_default() += volume;
            }
        }
        let materials: Vec<Value> = totals
            .into_iter()
            .map(|(material, t)| {
                json!({"material": material, "volume": t.volume, "elements": t.elements, "categories": t.categories})
            })
            .collect();
        Ok(json!({ "materials": materials }))
    }
}
