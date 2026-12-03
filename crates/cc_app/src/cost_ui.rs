//! Cost estimate based on the model's type prices.

use crate::dialog::Dialog;
use crate::review_filters::{self, Filters};
use crate::state::AppState;
use crate::t;
use crate::theme;
use cc_core::{Category, ElementTypeId, ViewId};
use cc_engine::commands::cost_estimate::{CostEstimate, CostRow, ModelCostEstimate};
use egui::{Context, RichText};

#[derive(Default)]
pub struct CostDialog {
    filters: Filters,
    selected: Option<ElementTypeId>,
    report: Option<(u64, Option<ViewId>, Result<CostEstimate, String>)>,
}

fn header() -> [String; 5] {
    [t!("prop-category"), t!("type-type"), t!("cost-quantity"), t!("cost-unit"), t!("cost-line-total")]
}

fn row_text(row: &CostRow) -> [String; 5] {
    [
        crate::plugin_form::category_label(&row.category),
        row.name.clone(),
        row.quantity.to_string(),
        row.unit_price.map_or_else(|| "—".to_string(), |p| cc_views::format::number(p, 2)),
        row.subtotal.map_or_else(|| "—".to_string(), |p| cc_views::format::number(p, 2)),
    ]
}

fn tsv(report: &CostEstimate) -> String {
    std::iter::once(header())
        .chain(report.rows.iter().map(row_text))
        .map(|row| row.iter().map(|text| review_filters::clipboard_cell(text)).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn show(ctx: &Context, state: &mut AppState) {
    let Some(mut window) = state.dialogs.cost_estimate.take() else { return };
    let revision = state.session.doc.revision();
    let view = review_filters::model_view(state.project(), state.active_view);
    let mut filters = window.filters;
    filters.normalize(state.project(), view);
    let scope_view = view.filter(|_| filters.use_view);
    if filters != window.filters || window.report.as_ref().is_none_or(|(r, v, _)| (*r, *v) != (revision, scope_view)) {
        let cmd = ModelCostEstimate {
            categories: review_filters::categories(filters.category),
            level: filters.level_ref(),
            view: filters.view_ref(view),
        };
        let report = state
            .session
            .run(cmd)
            .map_err(|err| err.message)
            .and_then(|value| serde_json::from_value(value).map_err(|err| err.to_string()));
        window.report = Some((revision, scope_view, report));
    }
    let result = window.report.as_ref().map(|(_, _, result)| result);
    let report = result.and_then(|result| result.as_ref().ok());
    let mut selected =
        window.selected.filter(|id| report.is_some_and(|r| r.rows.iter().any(|row| row.type_id == id.0)));
    let (mut close, mut edit, mut copy) = (0, 0, 0);
    let response = Dialog::new("cost-estimate", t!("dlg-cost-estimate")).width(690.0).show(
        ctx,
        |ui| {
            filters.show_level_and_view(ui, state.project(), view);
            review_filters::show_category(ui, "cost-category", t!("prop-category"), &mut filters.category, |c| {
                Category::MODEL.contains(&c)
            });
            ui.label(theme::muted(t!("cost-basis")));
            ui.separator();
            if let Some(report) = report.filter(|r| !r.rows.is_empty()) {
                ui.horizontal_wrapped(|ui| {
                    let amount = cc_views::format::number(report.priced_subtotal, 2);
                    ui.label(RichText::new(t!("cost-priced-total", "value" => amount)).strong());
                    ui.label(theme::muted(t!("cost-unpriced", "count" => report.unpriced_elements)));
                });
                egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                    egui::Grid::new("cost-rows").num_columns(5).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                        for col in header() {
                            ui.label(RichText::new(col).strong());
                        }
                        ui.end_row();
                        for row in &report.rows {
                            let [category, name, quantity, unit_price, subtotal] = row_text(row);
                            ui.label(category);
                            ui.selectable_value(&mut selected, Some(ElementTypeId(row.type_id)), name);
                            ui.label(quantity);
                            ui.label(unit_price);
                            ui.label(subtotal);
                            ui.end_row();
                        }
                    });
                });
            } else if let Some(Err(error)) = result {
                ui.colored_label(theme::PALETTE.danger, error);
            } else {
                ui.label(t!("cost-no-elements"));
            }
        },
        |f| {
            close = f.primary(t!("action-close"));
            edit = f.extra(t!("props-edit-type"));
            copy = f.extra(t!("takeoff-copy"));
            if window.selected.is_none() {
                f.disable(edit);
            }
            if report.is_none_or(|r| r.rows.is_empty()) {
                f.disable(copy);
            }
        },
    );
    if response.dismissed || response.clicked == Some(close) {
        return;
    }
    if response.clicked == Some(copy)
        && let Some(report) = report
    {
        ctx.copy_text(tsv(report));
    }
    if response.clicked == Some(edit)
        && let Some(id) = selected
    {
        state.dialogs.type_editor = Some(id);
    }
    if window.selected != selected {
        window.selected = selected;
        ctx.request_repaint();
    }
    if filters != window.filters {
        window.filters = filters;
        window.report = None;
        ctx.request_repaint();
    }
    state.dialogs.cost_estimate = Some(window);
}
