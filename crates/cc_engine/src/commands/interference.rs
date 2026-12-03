//! Interference check between the bodies of the model's elements.

use crate::error::{EngineError, Result};
use crate::refs::{self, Ref};
use crate::{Command, CommandKind, Session, t};
use cc_core::{Category, DetailLevel, ElementId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// List the pairs of elements whose bodies occupy the same space. Bodies
/// that only touch do not count, nor do doors, windows and niches against
/// their own host wall. Reinforcement is left out.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InterferenceCheck {
    /// Check only pairs with an element of one of these categories (default: any).
    #[serde(default)]
    pub categories: Vec<String>,
    /// With `categories`: the other element of a pair must be of one of these (default: any).
    #[serde(default)]
    pub against: Vec<String>,
    /// Overlap, in meters, up to which bodies only touch (default 0.002).
    pub tolerance: Option<f64>,
    /// Require at least one element of each pair to have this base level (id or name).
    pub level: Option<Ref>,
    /// Use a model view's phase, options and permanent visibility (id or name), independent of crop or cut.
    pub view: Option<Ref>,
}

fn categories(names: &[String]) -> Result<BTreeSet<Category>> {
    names.iter().map(|n| refs::category(n)).collect()
}

impl Command for InterferenceCheck {
    const NAME: &'static str = "interference_check";
    const KIND: CommandKind = CommandKind::Query;

    fn run(self, session: &mut Session) -> Result<Value> {
        let first = categories(&self.categories)?;
        let second = categories(&self.against)?;
        let tolerance = self.tolerance.unwrap_or(0.002);
        if !(0.0..=1.0).contains(&tolerance) {
            return Err(EngineError::invalid(t!("interference-tolerance")));
        }
        let (project, geometry) = session.project_and_geometry();
        let level = super::review_scope::level(project, self.level.as_ref())?;
        let visible = super::review_scope::visible(project, geometry, self.view.as_ref())?;
        let fits = |set: &BTreeSet<Category>, c: Category| set.is_empty() || set.contains(&c);
        let wanted = |a: ElementId, b: ElementId| {
            let (Some(x), Some(y)) = (project.element(a), project.element(b)) else { return false };
            let hosted = x.as_hosted().is_some_and(|h| h.host == b) || y.as_hosted().is_some_and(|h| h.host == a);
            let (cx, cy) = (x.category(), y.category());
            !hosted
                && level.is_none_or(|l| x.level == l || y.level == l)
                && ((fits(&first, cx) && fits(&second, cy)) || (fits(&first, cy) && fits(&second, cx)))
        };
        let found = cc_geom::interference::find(
            geometry.solids.iter().filter(|s| {
                s.category != Category::Rebar
                    && s.detail.shows(DetailLevel::Fine)
                    && (fits(&first, s.category) || fits(&second, s.category))
                    && visible.as_ref().is_none_or(|ids| ids.contains(&s.element))
            }),
            tolerance,
            wanted,
        );
        let describe = |id: ElementId| {
            project.element(id).map(|e| {
                json!({
                    "id": id.0,
                    "category": refs::category_name(e.category()),
                    "type": project.type_name(e.type_id),
                    "level": project.level_name(e.level),
                })
            })
        };
        let list: Vec<Value> = found
            .iter()
            .map(|i| json!({"a": describe(i.a), "b": describe(i.b), "min": i.min.to_array(), "max": i.max.to_array()}))
            .collect();
        Ok(json!({ "count": list.len(), "interferences": list }))
    }
}
