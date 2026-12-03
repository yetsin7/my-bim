//! Staged editing of family variants and their default parameter values.

use crate::dialog::Dialog;
use crate::properties::{self, ParamEdit};
use crate::state::AppState;
use crate::t;
use crate::theme::{self, PALETTE};
use cc_core::{ComponentDef, ElementType, ElementTypeId, TypeData};
use cc_engine::Ref;
use cc_engine::commands::component_dependencies::{ComponentParameterDependencies, FamilyDependencies, ParameterLink};
use cc_engine::commands::component_family::{
    ComponentMeshDimensions, ComponentTypeEdit, ComponentTypePreview, FamilyTypePreview, can_size_mesh,
};
use cc_views::format;
use egui::{Context, Pos2, RichText, Stroke, Ui, Vec2};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum EditorPane {
    #[default]
    Parameters,
    Formulas,
    Dependencies,
}

pub struct Draft {
    source: ElementTypeId,
    name: String,
    values: BTreeMap<String, Value>,
    formulas: BTreeMap<String, String>,
    pane: EditorPane,
    search: String,
    parameter: String,
    inspected: Option<(String, Result<FamilyDependencies, String>)>,
    create: bool,
    focus_name: bool,
    assign: bool,
    preview: Option<FamilyTypePreview>,
    error: Option<String>,
}

impl Draft {
    fn from_type(ty: &ElementType) -> Self {
        Self {
            source: ty.id,
            name: ty.name.clone(),
            values: BTreeMap::new(),
            formulas: BTreeMap::new(),
            pane: EditorPane::Parameters,
            search: String::new(),
            parameter: String::new(),
            inspected: None,
            create: false,
            focus_name: false,
            assign: false,
            preview: None,
            error: None,
        }
    }

    fn reset_for(&mut self, ty: &ElementType) {
        let previous = std::mem::replace(self, Self::from_type(ty));
        self.pane = previous.pane;
        self.search = previous.search;
        self.parameter = previous.parameter;
    }

    fn dirty(&self, ty: &ElementType) -> bool {
        self.create || self.assign || self.name != ty.name || !self.values.is_empty() || !self.formulas.is_empty()
    }

    fn new_variant(&mut self, state: &AppState, ty: &ElementType) {
        let base = t!("family-type-variant-name", "name" => &ty.name);
        self.name = base.clone();
        let mut n = 2;
        while state.project().types_of(ty.category()).any(|t| t.name.trim().eq_ignore_ascii_case(&self.name)) {
            self.name = format!("{base} {n}");
            n += 1;
        }
        self.create = true;
        self.focus_name = true;
        self.error = None;
    }

    fn refresh(&mut self, state: &mut AppState) {
        self.preview = None;
        self.error = None;
        let cmd = ComponentTypePreview {
            type_ref: Ref::Id(self.source.0),
            values: self.values.clone(),
            formulas: self.formulas.clone(),
        };
        match state.session.run(cmd) {
            Ok(value) => match serde_json::from_value(value) {
                Ok(preview) => self.preview = Some(preview),
                Err(err) => self.error = Some(err.to_string()),
            },
            Err(err) => self.error = Some(err.message),
        }
    }

    fn apply(&mut self, state: &mut AppState, ty: &ElementType, targets: Vec<u64>) -> bool {
        if !self.dirty(ty) {
            return true;
        }
        let cmd = ComponentTypeEdit {
            type_ref: Ref::Id(self.source.0),
            name: Some(self.name.clone()),
            create: self.create,
            values: self.values.clone(),
            formulas: self.formulas.clone(),
            elements: if self.assign { targets } else { Vec::new() },
        };
        match state.session.run(cmd) {
            Ok(value) => {
                let Some(id) = value["id"].as_u64().map(ElementTypeId) else { return false };
                if state.component_env.is_some() {
                    crate::component_env::show_type(state, id);
                } else if self.create && state.tool.type_id() == Some(self.source) {
                    state.tool = state.tool.with_type(id);
                }
                if state.dialogs.type_editor == Some(self.source) {
                    state.dialogs.type_editor = Some(id);
                }
                let Some(ty) = state.project().element_type(id) else { return false };
                self.reset_for(ty);
                self.refresh(state);
                true
            }
            Err(err) => {
                self.error = Some(err.message);
                false
            }
        }
    }
}

pub fn target(state: &AppState) -> Option<ElementTypeId> {
    if state.sketch.is_some() || crate::title_block_env::is_open(state) {
        return None;
    }
    if let Some(env) = &state.component_env {
        return Some(env.type_id);
    }
    let project = state.project();
    if state.selection.is_empty() {
        let id = state.tool.type_id()?;
        return matches!(project.element_type(id)?.data, TypeData::Component { .. }).then_some(id);
    }
    let first = project.element(*state.selection.first()?)?;
    let ty = project.element_type(first.type_id)?;
    let TypeData::Component { component, .. } = &ty.data else { return None };
    state
        .selection
        .iter()
        .all(|&id| {
            project.element(id).and_then(|e| project.element_type(e.type_id)).is_some_and(|other| {
                other.category() == ty.category()
                    && matches!(&other.data, TypeData::Component { component: family, .. } if family == component)
            })
        })
        .then_some(ty.id)
}

pub fn open(state: &mut AppState, id: ElementTypeId, create: bool) {
    let Some(ty) = state.project().element_type(id).filter(|ty| matches!(ty.data, TypeData::Component { .. })) else {
        return;
    };
    let mut draft = Draft::from_type(ty);
    if create {
        draft.new_variant(state, ty);
    }
    draft.refresh(state);
    state.dialogs.family_types = Some(draft);
}

fn assignment_targets(state: &AppState, ty: &ElementType, family: &str) -> Vec<u64> {
    if state.component_env.is_some() {
        return Vec::new();
    }
    let project = state.project();
    state
        .selection
        .iter()
        .copied()
        .filter(|&id| {
            !project.is_pinned(id)
                && project.element(id).and_then(|e| project.element_type(e.type_id)).is_some_and(|candidate| {
                    ty.category() == candidate.category()
                        && matches!(&candidate.data, TypeData::Component { component, .. } if component == family)
                })
        })
        .map(|id| id.0)
        .collect()
}

pub fn show(ctx: &Context, state: &mut AppState) {
    let Some(mut draft) = state.dialogs.family_types.take() else { return };
    let Some(ty) = state.project().element_type(draft.source).cloned() else { return };
    let TypeData::Component { component, def } = &ty.data else { return };
    let project = state.project();
    let mut types: Vec<_> = project
        .types_of(ty.category())
        .filter(|other| matches!(&other.data, TypeData::Component { component: family, .. } if family == component))
        .map(|other| (other.id, other.name.clone()))
        .collect();
    types.sort_by_cached_key(|item| item.1.to_lowercase());
    let materials = project.materials.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let targets = assignment_targets(state, &ty, component);

    let mut chosen = draft.source;
    let (mut ok, mut apply) = (0, 0);
    let (mut refresh, mut enable) = (false, false);
    let height = (ctx.content_rect().height() - 340.0).clamp(156.0, 340.0);
    let response = Dialog::new("family-types", t!("action-family-types")).width(770.0).show(
        ctx,
        |ui| {
            ui.label(theme::title(component));
            ui.horizontal(|ui| {
                let enabled = !draft.dirty(&ty);
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt("family-type-source")
                        .selected_text(&ty.name)
                        .width(250.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for (id, name) in &types {
                                ui.selectable_value(&mut chosen, *id, name);
                            }
                        });
                })
                .response
                .on_disabled_hover_text(t!("family-type-switch-tip"));
                if ui.add_enabled(!draft.create, egui::Button::new(t!("action-family-new-type"))).clicked() {
                    draft.new_variant(state, &ty);
                }
            });
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                let name_label = ui.label(theme::muted(t!("family-type-name")));
                let name = ui
                    .add(egui::TextEdit::singleline(&mut draft.name).desired_width(f32::INFINITY))
                    .labelled_by(name_label.id);
                if std::mem::take(&mut draft.focus_name) {
                    name.request_focus();
                }
                if name.changed() {
                    draft.error = None;
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut draft.pane, EditorPane::Parameters, t!("type-parameters"));
                    ui.selectable_value(&mut draft.pane, EditorPane::Formulas, t!("family-formulas"));
                    ui.selectable_value(&mut draft.pane, EditorPane::Dependencies, t!("family-dependencies"));
                });
                if draft.pane != EditorPane::Dependencies && !def.params.is_empty() {
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.search)
                            .hint_text(t!("family-parameter-search"))
                            .desired_width(f32::INFINITY),
                    );
                }
                egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                    match draft.pane {
                        EditorPane::Parameters => parameter_rows(ui, def, &materials, &mut draft),
                        EditorPane::Formulas => formula_rows(ui, def, &mut draft),
                        EditorPane::Dependencies => dependencies(ui, def, state, &mut draft),
                    }
                });
                if can_size_mesh(def) {
                    let can_enable = !draft.dirty(&ty);
                    enable = ui
                        .add_enabled(can_enable, egui::Button::new(t!("action-family-mesh-dimensions")))
                        .on_hover_text(t!("family-type-mesh-tip"))
                        .on_disabled_hover_text(t!("family-type-switch-tip"))
                        .clicked();
                }
                if !targets.is_empty() {
                    ui.add_space(4.0);
                    ui.checkbox(&mut draft.assign, t!("family-type-assign", "count" => targets.len()));
                }
                let ui = &mut cols[1];
                draw_preview(ui, draft.preview.as_ref(), height.min(245.0));
                if ui.add_enabled(draft.preview.is_none(), egui::Button::new(t!("action-family-preview"))).clicked() {
                    refresh = true;
                }
            });
            if let Some(error) = &draft.error {
                ui.label(RichText::new(error).color(PALETTE.danger));
            }
        },
        |f| {
            ok = f.primary(t!("action-ok"));
            apply = f.secondary(t!("action-apply"));
            f.secondary(t!("action-cancel"));
        },
    );

    if response.dismissed || response.clicked.is_some_and(|i| i != ok && i != apply) {
        return;
    }
    if chosen != draft.source
        && let Some(ty) = state.project().element_type(chosen)
    {
        draft.reset_for(ty);
        draft.refresh(state);
        state.dialogs.family_types = Some(draft);
        return;
    }
    if enable {
        match state.session.run(ComponentMeshDimensions { type_ref: Ref::Id(draft.source.0) }) {
            Ok(_) => draft.refresh(state),
            Err(err) => draft.error = Some(err.message),
        }
    } else if refresh {
        draft.refresh(state);
    } else if response.clicked.is_some() {
        let accepted = draft.apply(state, &ty, targets);
        if accepted && response.clicked == Some(ok) {
            return;
        }
    }
    state.dialogs.family_types = Some(draft);
}

fn parameter_label(def: &ComponentDef, param: &cc_core::ComponentParam) -> String {
    def.mesh_sizing
        .as_ref()
        .and_then(|mesh| mesh.parameters.iter().position(|name| name.as_deref() == Some(&param.name)))
        .map_or_else(|| param.display().to_string(), |axis| dimensions_labels()[axis].clone())
}

fn parameter_matches(def: &ComponentDef, param: &cc_core::ComponentParam, search: &str) -> bool {
    search.is_empty()
        || param.name.to_lowercase().contains(search)
        || parameter_label(def, param).to_lowercase().contains(search)
}

fn dependencies(ui: &mut Ui, def: &ComponentDef, state: &mut AppState, draft: &mut Draft) {
    let Some(first) = def.params.first() else {
        ui.label(theme::muted(t!("family-type-no-params")));
        return;
    };
    if def.param(&draft.parameter).is_none() {
        draft.parameter.clone_from(&first.name);
    }
    let caption = ui.label(theme::muted(t!("family-dependency-parameter")));
    egui::ComboBox::from_id_salt("family-dependency-parameter")
        .selected_text(&draft.parameter)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for param in &def.params {
                ui.selectable_value(&mut draft.parameter, param.name.clone(), &param.name);
            }
        })
        .response
        .labelled_by(caption.id);
    if draft.inspected.as_ref().is_none_or(|(name, _)| name != &draft.parameter) {
        let result = state
            .session
            .run(ComponentParameterDependencies {
                type_ref: Ref::Id(draft.source.0),
                parameter: draft.parameter.clone(),
                formulas: draft.formulas.clone(),
            })
            .map_err(|err| err.message)
            .and_then(|value| serde_json::from_value(value).map_err(|err| err.to_string()));
        draft.inspected = Some((draft.parameter.clone(), result));
    }
    let Some((_, result)) = &draft.inspected else { return };
    let report = match result {
        Ok(report) => report,
        Err(error) => {
            ui.label(RichText::new(error).color(PALETTE.danger));
            return;
        }
    };
    if let Some(expression) = &report.expression {
        ui.label(RichText::new(format!("{} = {expression}", report.parameter)).monospace());
    }
    links_ui(ui, def, &mut draft.parameter, &t!("family-dependency-inputs"), &report.inputs);
    links_ui(ui, def, &mut draft.parameter, &t!("family-dependency-outputs"), &report.outputs);
    if !report.uses.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(t!("family-dependency-uses")).strong());
        for entry in &report.uses {
            let label = crate::i18n::tr(entry.kind.key());
            let title = if entry.name.is_empty() { label } else { format!("{label} · {}", entry.name) };
            if entry.reads.iter().any(|name| name != &report.parameter) {
                ui.label(title);
                ui.label(theme::muted(t!("family-dependency-reads", "names" => entry.reads.join(", "))));
            } else {
                ui.label(title);
            }
        }
    }
    if report.inputs.is_empty() && report.outputs.is_empty() && report.uses.is_empty() {
        ui.label(theme::muted(t!("family-dependency-empty")));
    }
    if report.scripted {
        ui.label(theme::muted(t!("family-dependency-scripted")));
    }
}

fn links_ui(ui: &mut Ui, def: &ComponentDef, selected: &mut String, title: &str, links: &[ParameterLink]) {
    if links.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong());
    for link in links {
        ui.horizontal_wrapped(|ui| {
            if def.param(&link.name).is_some() {
                if ui.small_button(&link.name).clicked() {
                    selected.clone_from(&link.name);
                }
            } else {
                ui.label(&link.name).on_hover_text(t!("family-dependency-unknown", "name" => &link.name));
            }
            ui.label(theme::muted(if link.steps > 1 {
                t!("family-dependency-indirect")
            } else {
                t!("family-dependency-direct")
            }));
        });
    }
}

fn formula_rows(ui: &mut Ui, def: &ComponentDef, draft: &mut Draft) {
    ui.label(theme::muted(t!("family-formula-help")));
    let search = draft.search.trim().to_lowercase();
    let params: Vec<_> =
        def.params.iter().filter(|p| def.can_use_formula(&p.name) && parameter_matches(def, p, &search)).collect();
    egui::Grid::new("family-type-formulas").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        for param in &params {
            let name = &param.name;
            let label = ui.label(name);
            let current = def.formulas.get(name).map_or("", String::as_str);
            let mut expression = draft.formulas.get(name).map_or(current, String::as_str).to_string();
            let field = ui
                .push_id(name, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut expression).desired_width(205.0)).labelled_by(label.id)
                })
                .inner;
            if field.changed() {
                if expression == current {
                    draft.formulas.remove(name);
                } else {
                    if !expression.trim().is_empty() {
                        draft.values.remove(name);
                    }
                    draft.formulas.insert(name.clone(), expression);
                }
                draft.preview = None;
                draft.inspected = None;
                draft.error = None;
            }
            ui.end_row();
        }
    });
    if params.is_empty() {
        ui.label(theme::muted(if search.is_empty() {
            t!("family-formula-empty")
        } else {
            t!("family-parameter-no-results")
        }));
    }
}

fn parameter_rows(ui: &mut Ui, def: &ComponentDef, materials: &[String], draft: &mut Draft) {
    if def.params.is_empty() {
        ui.label(theme::muted(t!("family-type-no-params")));
    }
    let (previous, _) = def.resolve_formulas();
    let search = draft.search.trim().to_lowercase();
    let params: Vec<_> = def.params.iter().filter(|p| parameter_matches(def, p, &search)).collect();
    if params.is_empty() && !search.is_empty() {
        ui.label(theme::muted(t!("family-parameter-no-results")));
    }
    egui::Grid::new("family-type-values").num_columns(2).spacing([12.0, 6.0]).striped(true).show(ui, |ui| {
        for param in params {
            let label = parameter_label(def, param);
            let label = ui.label(label).on_hover_text(if param.instance {
                t!("comp-param-instance")
            } else {
                param.name.clone()
            });
            let formula = draft.formulas.get(&param.name).or_else(|| def.formulas.get(&param.name));
            if let Some(formula) = formula.filter(|f| !f.trim().is_empty()) {
                let result = draft.preview.as_ref().and_then(|p| p.calculated.get(&param.name)).copied();
                let text = result.map_or_else(|| "—".into(), |v| formula_value(param.kind, v));
                ui.label(RichText::new(text).strong()).on_hover_text(formula);
                ui.end_row();
                continue;
            }
            let fallback = previous.get(&param.name).copied().unwrap_or(param.value);
            let value = draft.values.get(&param.name);
            let n = value.and_then(Value::as_f64).unwrap_or(fallback);
            let text = value.and_then(Value::as_str).unwrap_or(&param.text);
            let (response, changed) =
                ui.push_id(&param.name, |ui| properties::param_editor(ui, param, n, text, materials)).inner;
            response.labelled_by(label.id);
            if let Some(value) = changed {
                let changed = match value {
                    ParamEdit::Number(n) if n != fallback => Some(json!(n)),
                    ParamEdit::Text(s) if s != param.text => Some(json!(s)),
                    _ => None,
                };
                if let Some(value) = changed {
                    draft.values.insert(param.name.clone(), value);
                } else {
                    draft.values.remove(&param.name);
                }
                draft.preview = None;
                draft.error = None;
            }
            ui.end_row();
        }
    });
}

pub(crate) fn formula_value(kind: cc_core::ParamKind, value: f64) -> String {
    match kind {
        cc_core::ParamKind::Length => format::length(value),
        cc_core::ParamKind::Angle => format::angle(value),
        _ => format::number(value, 3),
    }
}

fn dimensions_labels() -> [String; 3] {
    [t!("col-width"), t!("col-depth"), t!("prop-height")]
}

fn draw_preview(ui: &mut Ui, preview: Option<&FamilyTypePreview>, height: f32) {
    ui.label(theme::muted(t!("family-type-preview-title")));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, PALETTE.border.gamma_multiply(0.28));
    if let Some(preview) = preview {
        let mut min = Pos2::new(f32::INFINITY, f32::INFINITY);
        let mut max = Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let pos = |p: [f64; 2]| Pos2::new(p[0] as f32, -p[1] as f32);
        for point in preview.edges.iter().flatten().copied().map(pos) {
            min = min.min(point);
            max = max.max(point);
        }
        if !preview.edges.is_empty() {
            let size = max - min;
            let center = min + size * 0.5;
            let available = rect.shrink(24.0).size();
            let scale = (available.x / size.x.max(1e-6)).min(available.y / size.y.max(1e-6));
            for edge in &preview.edges {
                let points = edge.map(|p| rect.center() + (pos(p) - center) * scale);
                painter.line_segment(points, Stroke::new(1.35, PALETTE.accent));
            }
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                t!("family-type-no-geometry"),
                egui::FontId::proportional(13.0),
                PALETTE.text_muted,
            );
        }
    }
    let size = preview.and_then(|p| p.size);
    ui.columns(3, |columns| {
        for (axis, (ui, label)) in columns.iter_mut().zip(dimensions_labels()).enumerate() {
            ui.label(theme::muted(label));
            let value = size.map_or_else(|| "—".into(), |size| format::length(size[axis]));
            ui.label(RichText::new(value).strong().color(PALETTE.text));
        }
    });
    if preview.is_some_and(|p| p.envelope && p.size.is_some()) {
        ui.label(theme::muted(t!("family-type-mesh-envelope")));
    }
}
