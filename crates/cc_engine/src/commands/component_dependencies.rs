//! Read-only dependency report for the family editor.

use crate::error::{EngineError, Result};
use crate::registry::{Command, CommandKind};
use crate::session::Session;
use crate::{Ref, t};
use cc_core::title_block::{FieldPart, SheetShape, field_parts};
use cc_core::{ComponentDef, TypeData, expr};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Graph = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, Serialize, Deserialize)]
pub struct ParameterLink {
    pub name: String,
    /// Number of links along the shortest path. A direct use is one link.
    pub steps: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FamilyUseKind {
    Piece,
    Plane,
    Line,
    Dimension,
    Connector,
    Opening,
    Mesh,
    SheetPiece,
}

impl FamilyUseKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Piece => "comp-env-piece",
            Self::Plane => "comp-env-ref-plane",
            Self::Line => "family-dependency-line",
            Self::Dimension => "comp-env-dimension",
            Self::Connector => "comp-env-connector",
            Self::Opening => "family-dependency-opening",
            Self::Mesh => "family-dependency-mesh",
            Self::SheetPiece => "family-dependency-sheet-piece",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FamilyUse {
    pub kind: FamilyUseKind,
    pub name: String,
    /// The affected parameter or plane names read by this object.
    pub reads: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FamilyDependencies {
    pub parameter: String,
    pub expression: Option<String>,
    pub inputs: Vec<ParameterLink>,
    pub outputs: Vec<ParameterLink>,
    pub uses: Vec<FamilyUse>,
    pub scripted: bool,
}

fn names(text: &str) -> Vec<String> {
    if text.len() <= expr::MAX_LEN { expr::names(text) } else { Vec::new() }
}

fn reverse(graph: &Graph) -> Graph {
    let mut out = Graph::new();
    for (target, sources) in graph {
        for source in sources {
            out.entry(source.clone()).or_default().insert(target.clone());
        }
    }
    out
}

fn distances(graph: &Graph, root: &str) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::from([(root.to_string(), 0)]);
    let mut pending = VecDeque::from([(root.to_string(), 0)]);
    while let Some((key, distance)) = pending.pop_front() {
        for name in graph.get(&key).into_iter().flatten() {
            if !result.contains_key(name) {
                result.insert(name.clone(), distance + 1);
                pending.push_back((name.clone(), distance + 1));
            }
        }
    }
    result
}

fn links(distance: BTreeMap<String, usize>) -> Vec<ParameterLink> {
    let mut links: Vec<_> = distance
        .into_iter()
        .filter(|(_, steps)| *steps != 0)
        .map(|(name, steps)| ParameterLink { name, steps })
        .collect();
    links.sort_by(|a, b| a.steps.cmp(&b.steps).then_with(|| a.name.cmp(&b.name)));
    links
}

/// Expressions in numeric fields and parameter substitutions in sheet text.
fn sheet_names(shape: &SheetShape) -> Vec<String> {
    let expressions: Vec<&str> = match shape {
        SheetShape::Stroke { points, weight, .. } => {
            let mut expressions: Vec<&str> =
                points.iter().flat_map(|p| p.expressions()).map(|(_, e)| e.as_str()).collect();
            expressions.push(weight);
            expressions
        }
        SheetShape::Text { x, y, size, rotation, .. } => vec![x, y, size, rotation],
        SheetShape::Image { x, y, width, height, .. } => vec![x, y, width, height],
        SheetShape::Nested { x, y, rotation, scale, .. } => vec![x, y, rotation, scale],
    };
    let mut reads: Vec<_> = expressions.into_iter().flat_map(names).collect();
    if let SheetShape::Text { text, .. } = shape {
        field_parts(text, |part| {
            if let FieldPart::Field { key, .. } = part
                && let Some(name) = key.trim().strip_prefix("param:")
            {
                reads.push(name.trim().to_string());
            }
        });
    }
    reads
}

fn uses(def: &ComponentDef, affected: &BTreeMap<String, usize>) -> Vec<FamilyUse> {
    let mut uses = Vec::new();
    let mut add = |kind, name: &str, reads: Vec<String>| {
        let reads: BTreeSet<_> = reads.into_iter().filter(|key| affected.contains_key(key)).collect();
        if !reads.is_empty() {
            uses.push(FamilyUse { kind, name: name.into(), reads: reads.into_iter().collect() });
        }
    };
    let read = |expressions: &[&str]| expressions.iter().copied().flat_map(names).collect();
    for p in &def.ref_planes {
        add(FamilyUseKind::Plane, &p.name, names(&p.at));
    }
    for line in &def.ref_lines {
        add(
            FamilyUseKind::Line,
            &line.name,
            read(&[&line.offset, &line.start.0, &line.start.1, &line.end.0, &line.end.1]),
        );
    }
    for (index, dim) in def.dimensions.iter().enumerate() {
        let reads = [&dim.from, &dim.to].into_iter().chain(dim.label.iter()).cloned().collect();
        add(FamilyUseKind::Dimension, &(index + 1).to_string(), reads);
    }
    for item in &def.items {
        let reads = item.shape.expressions().into_iter().flat_map(|(_, expression)| names(expression)).collect();
        add(FamilyUseKind::Piece, &item.name, reads);
    }
    for piece in &def.sheet {
        add(FamilyUseKind::SheetPiece, &piece.name, sheet_names(&piece.shape));
    }
    for connector in &def.connectors {
        add(
            FamilyUseKind::Connector,
            &connector.name,
            read(&[&connector.x, &connector.y, &connector.z, &connector.diameter]),
        );
    }
    if let Some(opening) = &def.opening {
        add(FamilyUseKind::Opening, "", read(&[&opening.width, &opening.height, &opening.sill, &opening.depth]));
    }
    if let Some(mesh) = &def.mesh_sizing {
        add(FamilyUseKind::Mesh, "", mesh.parameters.iter().flatten().cloned().collect());
    }
    uses
}

/// Trace a family parameter through other formulas, reference planes and
/// geometry. Draft formulas are inspected without evaluating or saving them.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentParameterDependencies {
    /// Component type id or name.
    #[serde(rename = "type")]
    pub type_ref: Ref,
    /// Parameter to inspect.
    pub parameter: String,
    /// Draft expressions by name. An empty expression removes that link.
    #[serde(default)]
    pub formulas: BTreeMap<String, String>,
}

impl Command for ComponentParameterDependencies {
    const NAME: &'static str = "component_parameter_dependencies";
    const KIND: CommandKind = CommandKind::Query;

    fn run(self, s: &mut Session) -> Result<Value> {
        let ty = super::component_family::component_type(s.project(), &self.type_ref)?;
        let TypeData::Component { def, .. } = ty.data else {
            return Err(EngineError::invalid(t!("why-select-component")));
        };
        if def.param(&self.parameter).is_none() {
            return Err(EngineError::not_found(t!("family-dependency-unknown", "name" => &self.parameter)));
        }
        let mut formulas = def.formulas.clone();
        for (key, expression) in self.formulas {
            if def.param(&key).is_none() {
                return Err(EngineError::not_found(t!("family-dependency-unknown", "name" => key)));
            }
            let expression = expression.trim();
            if expression.is_empty() {
                formulas.remove(&key);
            } else {
                formulas.insert(key, expression.to_string());
            }
        }
        let formula_links: Graph = formulas
            .iter()
            .map(|(target, expression)| (target.clone(), names(expression).into_iter().collect()))
            .collect();
        let inputs = links(distances(&formula_links, &self.parameter));
        let mut graph = reverse(&formula_links);
        let outputs = links(distances(&graph, &self.parameter));
        for plane in &def.ref_planes {
            for input in names(&plane.at) {
                graph.entry(input).or_default().insert(plane.name.clone());
            }
        }
        let affected = distances(&graph, &self.parameter);
        let report = FamilyDependencies {
            expression: formulas.get(&self.parameter).cloned(),
            parameter: self.parameter,
            inputs,
            outputs,
            uses: uses(&def, &affected),
            scripted: def.has_script(),
        };
        Ok(json!(report))
    }
}
