//! Shared rules for selecting the model elements included in review reports.

use crate::error::{EngineError, Result};
use crate::refs::{self, Ref};
use cc_core::{ElementId, LevelId, Project, ViewKind};
use cc_geom::ModelGeometry;
use std::collections::BTreeSet;

pub(super) fn level(project: &Project, level: Option<&Ref>) -> Result<Option<LevelId>> {
    level.map(|level| refs::level(project, level)).transpose()
}

/// Permanent view visibility, independent of its crop, cut plane or temporary hide/isolate.
pub(super) fn visible(
    project: &Project,
    geometry: &ModelGeometry,
    reference: Option<&Ref>,
) -> Result<Option<BTreeSet<ElementId>>> {
    let Some(reference) = reference else { return Ok(None) };
    let id = refs::view(project, reference)?;
    let view = project.view(id).ok_or_else(|| EngineError::not_found("view"))?;
    if !view.kind.is_phased() || matches!(view.kind, ViewKind::Schedule { .. }) {
        return Err(EngineError::invalid(crate::t!("review-model-view-required")));
    }
    let mut resolver = cc_views::graphics::Resolver::new(project, geometry, view, None);
    Ok(Some(project.elements.keys().copied().filter(|id| resolver.style(*id).is_some()).collect()))
}
