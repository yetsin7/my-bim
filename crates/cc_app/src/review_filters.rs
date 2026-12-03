//! Shared controls and clipboard formatting for the BIM review reports.

use crate::{actions::t_category, t};
use cc_core::{Category, LevelId, Project, ViewId, ViewKind};
use cc_engine::Ref;
use egui::{ComboBox, Ui};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Filters {
    pub level: Option<LevelId>,
    pub category: Option<Category>,
    pub use_view: bool,
}

pub fn model_view(project: &Project, id: Option<ViewId>) -> Option<ViewId> {
    id.filter(|id| {
        project.view(*id).is_some_and(|v| v.kind.is_phased() && !matches!(v.kind, ViewKind::Schedule { .. }))
    })
}

pub fn categories(value: Option<Category>) -> Vec<String> {
    value.into_iter().map(cc_engine::category_name).collect()
}

impl Filters {
    pub fn normalize(&mut self, project: &Project, view: Option<ViewId>) {
        self.level = self.level.filter(|id| project.level(*id).is_some());
        self.use_view &= view.is_some();
    }

    pub fn level_ref(self) -> Option<Ref> {
        self.level.map(|id| Ref::Id(id.0))
    }

    pub fn view_ref(self, view: Option<ViewId>) -> Option<Ref> {
        view.filter(|_| self.use_view).map(|id| Ref::Id(id.0))
    }

    pub fn show_level_and_view(&mut self, ui: &mut Ui, project: &Project, view: Option<ViewId>) {
        ui.horizontal(|ui| {
            ui.label(t!("prop-level"));
            let label = self.level.map_or_else(|| t!("review-all-levels"), |id| project.level_name(id).to_string());
            ComboBox::from_id_salt("review-level").selected_text(label).width(170.0).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut self.level, None, t!("review-all-levels"));
                for level in &project.levels {
                    ui.selectable_value(&mut self.level, Some(level.id), &level.name);
                }
            });
        });
        ui.add_enabled_ui(view.is_some(), |ui| ui.checkbox(&mut self.use_view, t!("review-active-visibility")));
    }
}

pub fn show_category(
    ui: &mut Ui,
    id: &'static str,
    title: String,
    value: &mut Option<Category>,
    supported: impl Fn(Category) -> bool,
) {
    ui.horizontal(|ui| {
        ui.label(title);
        let label = value.map_or_else(|| t!("review-all-categories"), t_category);
        ComboBox::from_id_salt(id).selected_text(label).width(170.0).truncate().show_ui(ui, |ui| {
            ui.selectable_value(value, None, t!("review-all-categories"));
            for category in Category::ALL.into_iter().filter(|c| supported(*c)) {
                ui.selectable_value(value, Some(category), t_category(category));
            }
        });
    });
}

/// Keep user-defined material/type/level names in one cell and treat formulas as text.
pub fn clipboard_cell(value: &str) -> String {
    let value = value.replace(['\t', '\r', '\n'], " ");
    if value.trim_start().starts_with(['=', '+', '-', '@']) { format!("'{value}") } else { value }
}
