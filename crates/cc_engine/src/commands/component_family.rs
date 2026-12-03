//! Family-type defaults, variant creation and sizing of imported mesh families.

use super::component::edit_def;
use super::component_script::{NewValue, check_mesh_value, new_value};
use super::{edit, types::validate};
use crate::error::{EngineError, Result};
use crate::refs::{self, Ref};
use crate::registry::{Command, CommandKind};
use crate::session::Session;
use crate::t;
use cc_core::component::{ComponentShape, MeshSizing, WALL_THICKNESS};
use cc_core::{ComponentDef, ComponentKind, ComponentParam, ElementType, ElementTypeId, ParamKind, Project, TypeData};
use cc_views::component_view::ComponentViewKind;
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PREVIEW_WALL: f64 = 0.15;
const MAX_PREVIEW_CORNERS: usize = 8_000;

pub(super) fn component_type(project: &Project, type_ref: &Ref) -> Result<ElementType> {
    let id = refs::element_type(project, type_ref)?;
    let ty = project.element_type(id).ok_or_else(|| EngineError::not_found("type"))?;
    if !matches!(ty.data, TypeData::Component { .. }) {
        return Err(EngineError::invalid(t!("why-select-component")));
    }
    Ok(ty.clone())
}

pub(super) fn require_manual(def: &ComponentDef, name: &str) -> Result<()> {
    if def.formulas.contains_key(name) {
        return Err(EngineError::rejected(t!("err-family-formula-readonly", "name" => name)));
    }
    Ok(())
}

pub(super) fn validate_formulas(def: &ComponentDef) -> Result<()> {
    if let Some((name, detail)) = def.resolve_formulas().1.into_iter().next() {
        return Err(EngineError::invalid(t!("err-family-formula-invalid", "name" => name, "detail" => detail)));
    }
    Ok(())
}

fn apply_formulas(def: &mut ComponentDef, changes: &BTreeMap<String, String>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let (previous, _) = def.resolve_formulas();
    for (name, expression) in changes {
        let expression = expression.trim();
        if expression.is_empty() {
            def.formulas.remove(name);
            if let Some(value) = previous.get(name)
                && let Some(param) = def.params.iter_mut().find(|p| &p.name == name)
            {
                param.value = *value;
            }
        } else {
            if !def.can_use_formula(name) {
                return Err(EngineError::invalid(t!("err-family-formula-target", "name" => name)));
            }
            def.formulas.insert(name.clone(), expression.into());
        }
    }
    Ok(())
}

fn apply_values(project: &Project, def: &mut ComponentDef, values: &BTreeMap<String, Value>) -> Result<()> {
    for (name, value) in values {
        require_manual(def, name)?;
        let param = def.param(name).ok_or_else(|| EngineError::not_found(format!("no parameter '{name}'")))?;
        let value = new_value(project, param, value)?;
        check_mesh_value(def, name, &value)?;
        if let Some(param) = def.params.iter_mut().find(|p| p.name == *name) {
            match value {
                NewValue::Number(v) => param.value = v,
                NewValue::Text(text) => param.text = text,
            }
        }
    }
    Ok(())
}

fn all_meshes(def: &ComponentDef) -> bool {
    !def.items.is_empty() && def.items.iter().all(|item| matches!(item.shape, ComponentShape::Mesh { .. }))
}

/// Raw extents from the imported geometry. This avoids triangulating a tree
/// twice simply to show the dimensions before a resize.
fn mesh_bounds(def: &ComponentDef) -> Option<(DVec3, DVec3)> {
    let mut bounds: Option<(DVec3, DVec3)> = None;
    for item in &def.items {
        if let ComponentShape::Mesh { vertices, .. } = &item.shape {
            for &p in vertices.iter() {
                let p = DVec3::from_array(p);
                if p.is_finite() {
                    bounds = Some(bounds.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
                }
            }
        }
    }
    bounds
}

pub(super) fn check_defaults(def: &ComponentDef) -> Result<()> {
    if all_meshes(def) && def.kind == ComponentKind::Generic {
        // Validate sizing and references without resolving the unchanged mesh faces.
        let mut definition = def.clone();
        definition.items.clear();
        validate(&definition)
    } else {
        validate(def)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FamilyTypePreview {
    pub size: Option<[f64; 3]>,
    pub edges: Vec<[[f64; 2]; 2]>,
    pub envelope: bool,
    pub calculated: BTreeMap<String, f64>,
}

fn axon_edge(a: DVec3, b: DVec3) -> [[f64; 2]; 2] {
    let project = |p| ComponentViewKind::ThreeD.project(p).truncate().to_array();
    [project(a), project(b)]
}

fn envelope_edges(lo: DVec3, hi: DVec3) -> Vec<[[f64; 2]; 2]> {
    let points: [DVec3; 8] = std::array::from_fn(|i| {
        DVec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    });
    (0..8)
        .flat_map(|i| [1, 2, 4].into_iter().filter(move |axis| i & axis == 0).map(move |axis| (i, i | axis)))
        .map(|(a, b)| axon_edge(points[a], points[b]))
        .collect()
}

fn preview(def: &ComponentDef) -> Result<FamilyTypePreview> {
    let (calculated, _) = def.resolve_formulas();
    if all_meshes(def) {
        let scale = def.default_mesh_scale().map_err(|e| EngineError::invalid(e.to_string()))?;
        let raw = def
            .mesh_sizing
            .as_ref()
            .map_or_else(|| mesh_bounds(def), |s| Some((DVec3::from_array(s.base_min), DVec3::from_array(s.base_max))));
        let bounds = raw.map(|(lo, hi)| (lo * scale, hi * scale));
        let size = bounds.map(|(lo, hi)| (hi - lo).to_array());
        let edges = bounds.map_or_else(Vec::new, |(lo, hi)| envelope_edges(lo, hi));
        return Ok(FamilyTypePreview { size, edges, envelope: true, calculated });
    }
    let extra = [(WALL_THICKNESS, PREVIEW_WALL)];
    let parts = cc_geom::resolve_component_in(def, &BTreeMap::new(), &extra);
    let mut bounds: Option<(DVec3, DVec3)> = None;
    for part in parts.iter().filter(|part| !part.void && !part.plan_only) {
        for p in &part.footprint {
            bounds = Some(bounds.map_or((p.extend(part.z0), p.extend(part.z1)), |(lo, hi)| {
                (lo.min(p.extend(part.z0)), hi.max(p.extend(part.z1)))
            }));
        }
    }
    let corners: usize = parts
        .iter()
        .map(|part| {
            if part.faces.is_empty() {
                part.footprint.len().saturating_mul(6)
            } else {
                part.faces.iter().map(Vec::len).sum()
            }
        })
        .sum();
    let envelope = corners > MAX_PREVIEW_CORNERS;
    let edges = if envelope {
        bounds.map_or_else(Vec::new, |(lo, hi)| envelope_edges(lo, hi))
    } else {
        let faces: Vec<_> = parts
            .iter()
            .filter(|part| !part.void && !part.plan_only)
            .flat_map(cc_geom::component::faces_of)
            .map(|mut face| {
                for point in &mut face {
                    *point = ComponentViewKind::ThreeD.project(*point);
                }
                face
            })
            .collect();
        cc_geom::plan_edges(&faces)
            .into_iter()
            .map(|(a, b)| [a.truncate().to_array(), b.truncate().to_array()])
            .collect()
    };
    Ok(FamilyTypePreview { size: bounds.map(|(lo, hi)| (hi - lo).to_array()), edges, envelope, calculated })
}

/// Preview a component type with draft values. Returns an axonometric wire
/// and its overall size in meters. Mesh families use a lightweight envelope.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentTypePreview {
    /// Component type id or name.
    #[serde(rename = "type")]
    pub type_ref: Ref,
    /// Draft parameter values by name.
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    /// Draft formulas by parameter name. An empty expression removes a formula.
    #[serde(default)]
    pub formulas: BTreeMap<String, String>,
}

impl Command for ComponentTypePreview {
    const NAME: &'static str = "component_type_preview";
    const KIND: CommandKind = CommandKind::Query;
    fn run(self, s: &mut Session) -> Result<Value> {
        let project = s.project();
        let ty = component_type(project, &self.type_ref)?;
        let TypeData::Component { mut def, .. } = ty.data else {
            return Err(EngineError::invalid(t!("why-select-component")));
        };
        apply_formulas(&mut def, &self.formulas)?;
        apply_values(project, &mut def, &self.values)?;
        if !self.values.is_empty() || !self.formulas.is_empty() {
            check_defaults(&def)?;
        }
        Ok(json!(preview(&def)?))
    }
}

/// Apply several default parameter values and a name to one family type, or
/// create a new variant from it. Other types keep their values. Optionally
/// assign the result to selected elements of this family in the same undo step.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentTypeEdit {
    /// Source component type id or name.
    #[serde(rename = "type")]
    pub type_ref: Ref,
    /// New name (required when creating a variant).
    #[serde(default)]
    pub name: Option<String>,
    /// Make a variant of the source type.
    #[serde(default)]
    pub create: bool,
    /// New default values by parameter name.
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    /// Formulas shared by every type of the family. An empty expression removes a formula.
    #[serde(default)]
    pub formulas: BTreeMap<String, String>,
    /// Existing unpinned elements of this family to assign to the resulting type.
    #[serde(default)]
    pub elements: Vec<u64>,
}

impl Command for ComponentTypeEdit {
    const NAME: &'static str = "component_type_edit";
    const KIND: CommandKind = CommandKind::Edit;
    fn run(self, s: &mut Session) -> Result<Value> {
        let project = s.project();
        let mut ty = component_type(project, &self.type_ref)?;
        let category = ty.category();
        let TypeData::Component { component, def } = &mut ty.data else {
            return Err(EngineError::invalid(t!("why-select-component")));
        };
        let name = self.name.as_deref().map(str::trim).unwrap_or_else(|| if self.create { "" } else { &ty.name });
        let renaming = self.create || name != ty.name;
        if renaming
            && (name.is_empty()
                || project
                    .types_of(category)
                    .any(|t| (self.create || t.id != ty.id) && t.name.trim().eq_ignore_ascii_case(name)))
        {
            return Err(EngineError::invalid(t!("err-family-type-name", "name" => name)));
        }
        let name = name.to_string();
        let family = component.clone();
        let mut elements = BTreeSet::new();
        for raw in self.elements {
            let id = refs::element(project, raw)?;
            let valid = project.element(id).and_then(|e| project.element_type(e.type_id)).is_some_and(|t| {
                t.category() == category
                    && matches!(&t.data, TypeData::Component { component, .. } if component == &family)
            }) && !project.is_pinned(id);
            if !valid {
                return Err(EngineError::rejected(t!("err-family-type-target", "id" => raw)));
            }
            elements.insert(id);
        }
        let mut other_types = Vec::new();
        if !self.formulas.is_empty() {
            for sibling in project.types_of(category) {
                let TypeData::Component { component, def } = &sibling.data else { continue };
                if component != &family || (!self.create && sibling.id == ty.id) {
                    continue;
                }
                let mut changed = def.clone();
                apply_formulas(&mut changed, &self.formulas)?;
                check_defaults(&changed).map_err(|error| {
                    EngineError::invalid(t!(
                        "err-family-formula-type", "name" => &sibling.name, "detail" => error.message
                    ))
                })?;
                other_types.push((sibling.id, changed));
            }
            apply_formulas(def, &self.formulas)?;
        }
        if !self.values.is_empty() || self.create || !self.formulas.is_empty() {
            apply_values(project, def, &self.values)?;
            check_defaults(def)?;
        }
        ty.name.clone_from(&name);
        let transaction = if self.create { t!("action-family-new-type") } else { t!("tx-modify-type") };
        let id = edit(s, transaction, |e| {
            for (id, changed) in other_types {
                if let Some(TypeData::Component { def, .. }) = e.type_mut(id).map(|t| &mut t.data) {
                    *def = changed;
                }
            }
            let id = if self.create {
                ty.id = ElementTypeId(e.alloc_id());
                ty.uid = Default::default();
                e.add_type(ty)
            } else {
                let id = ty.id;
                let current = e.type_mut(id).ok_or_else(|| EngineError::not_found("type"))?;
                *current = ty;
                id
            };
            for el in &elements {
                if let Some(element) = e.element_mut(*el) {
                    element.type_id = id;
                }
            }
            Ok(id)
        })?;
        Ok(json!({ "id": id, "name": name, "family": family, "assigned": elements.len() }))
    }
}

pub fn can_size_mesh(def: &ComponentDef) -> bool {
    def.kind == ComponentKind::Generic && def.mesh_sizing.is_none() && def.connectors.is_empty() && all_meshes(def)
}

/// Add editable size parameters to a generic family made of imported mesh
/// pieces. Flat axes are kept at their original size. Resizing keeps the
/// insertion origin and the source mesh, and applies to every placed type.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentMeshDimensions {
    /// Type of the imported mesh family.
    #[serde(rename = "type")]
    pub type_ref: Ref,
}

impl Command for ComponentMeshDimensions {
    const NAME: &'static str = "component_mesh_dimensions";
    const KIND: CommandKind = CommandKind::Edit;
    fn run(self, s: &mut Session) -> Result<Value> {
        let sizing = edit_def(s, &self.type_ref, &[], |def| {
            if !can_size_mesh(def) {
                return Err(EngineError::rejected(t!("err-family-mesh-dimensions")));
            }
            let Some((lo, hi)) = mesh_bounds(def) else {
                return Err(EngineError::rejected(t!("err-family-mesh-dimensions")));
            };
            let size = hi - lo;
            let mut parameters = [None, None, None];
            for (axis, base) in ["MeshWidth", "MeshDepth", "MeshHeight"].into_iter().enumerate() {
                if !size[axis].is_finite() || size[axis] <= 1e-6 {
                    continue;
                }
                let mut name = base.to_string();
                let mut n = 2;
                while def.name_taken(&name) {
                    name = format!("{base}{n}");
                    n += 1;
                }
                def.params.push(ComponentParam::number(&name, size[axis], ParamKind::Length));
                parameters[axis] = Some(name);
            }
            if parameters.iter().all(Option::is_none) {
                return Err(EngineError::rejected(t!("err-family-mesh-dimensions")));
            }
            let sizing = MeshSizing { base_min: lo.to_array(), base_max: hi.to_array(), parameters };
            def.mesh_sizing = Some(sizing.clone());
            Ok(sizing)
        })?;
        let size = (DVec3::from_array(sizing.base_max) - DVec3::from_array(sizing.base_min)).to_array();
        Ok(json!({ "parameters": sizing.parameters, "size": size }))
    }
}
