//! Refine an existing model selection by category.

use crate::dialog::Dialog;
use crate::state::AppState;
use crate::{t, theme};
use cc_core::ElementId;
use cc_engine::commands::query::{ElementsFilterSelection, SelectionResult};
use egui::{Align, Context, Layout, RichText, TextEdit, Ui};

#[derive(Debug)]
struct Row {
    category: String,
    label: String,
    count: usize,
    keep: bool,
}

#[derive(Debug)]
pub struct FilterDialog {
    ids: Vec<u64>,
    rows: Vec<Row>,
    search: String,
}

pub fn open(state: &mut AppState) {
    let ids = state.selection.iter().map(|id| id.0).collect();
    let Some(result) = crate::actions::run_command(state, ElementsFilterSelection { ids, categories: None }) else {
        return;
    };
    let Ok(result) = serde_json::from_value::<SelectionResult>(result) else { return };
    if result.ids.is_empty() {
        return;
    }
    let mut rows: Vec<_> = result
        .categories
        .into_iter()
        .map(|entry| Row {
            label: crate::plugin_form::category_label(&entry.category),
            category: entry.category,
            count: entry.count,
            keep: true,
        })
        .collect();
    rows.sort_by_cached_key(|row| row.label.to_lowercase());
    state.dialogs.selection_filter = Some(FilterDialog { ids: result.ids, rows, search: String::new() });
}

pub fn show(ctx: &Context, state: &mut AppState) {
    let Some(mut filter) = state.dialogs.selection_filter.take() else { return };
    let mut apply = 0;
    let response = Dialog::new("selection-filter", t!("action-filter-selection")).width(440.0).show(
        ctx,
        |ui| body(ui, &mut filter),
        |footer| {
            apply = footer.primary(t!("action-apply"));
            footer.secondary(t!("action-cancel"));
        },
    );
    if response.clicked == Some(apply) {
        let ids = filter.ids.into_iter().filter(|id| state.project().element(ElementId(*id)).is_some()).collect();
        let categories = Some(filter.rows.into_iter().filter(|row| row.keep).map(|row| row.category).collect());
        if let Some(out) = crate::actions::run_command(state, ElementsFilterSelection { ids, categories })
            && let Ok(result) = serde_json::from_value::<SelectionResult>(out)
        {
            state.set_tool(crate::tools::Tool::Select);
            state.selection = result.ids.into_iter().map(ElementId).collect();
            state.message = t!("msg-selection-filtered", "count" => state.selection.len());
        }
    } else if response.clicked.is_none() && !response.dismissed {
        state.dialogs.selection_filter = Some(filter);
    }
}

fn body(ui: &mut Ui, filter: &mut FilterDialog) {
    ui.add(TextEdit::singleline(&mut filter.search).hint_text(t!("selection-search")).desired_width(f32::INFINITY));
    ui.horizontal(|ui| {
        let all = ui.button(t!("selection-mark-all")).clicked();
        let none = ui.button(t!("selection-mark-none")).clicked();
        if all || none {
            for row in &mut filter.rows {
                row.keep = all;
            }
        }
    });
    ui.separator();
    let query = filter.search.trim().to_lowercase();
    egui::ScrollArea::vertical().max_height(270.0).show(ui, |ui| {
        let mut found = false;
        for row in filter.rows.iter_mut().filter(|row| row.label.to_lowercase().contains(&query)) {
            found = true;
            ui.horizontal(|ui| {
                ui.checkbox(&mut row.keep, &row.label);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::muted(row.count.to_string()));
                });
            });
        }
        if !found {
            ui.label(theme::muted(t!("selection-no-match")));
        }
    });
    ui.separator();
    let count: usize = filter.rows.iter().filter(|row| row.keep).map(|row| row.count).sum();
    ui.label(RichText::new(t!("selection-kept-count", "count" => count, "total" => filter.ids.len())).strong());
}
