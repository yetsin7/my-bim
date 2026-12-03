//! The material takeoff window (`material_takeoff`): the volume of each
//! material, copied as a table for a spreadsheet.

use crate::dialog::Dialog;
use crate::review_filters;
use crate::state::AppState;
use crate::t;
use crate::theme;
use cc_core::Category;
use cc_engine::commands::takeoff::MaterialTakeoff;
use egui::{Context, Ui};
use serde_json::Value;

pub fn show(ctx: &Context, state: &mut AppState) {
    if !state.dialogs.takeoff {
        return;
    }
    let revision = state.session.doc.revision();
    let view = review_filters::model_view(state.project(), state.active_view);
    let mut filters = state.dialogs.takeoff_filters;
    filters.normalize(state.project(), view);
    let scope_view = view.filter(|_| filters.use_view);
    if filters != state.dialogs.takeoff_filters
        || state.dialogs.takeoff_result.as_ref().is_none_or(|(r, v, _)| (*r, *v) != (revision, scope_view))
    {
        let cmd = MaterialTakeoff {
            categories: review_filters::categories(filters.category),
            level: filters.level_ref(),
            view: filters.view_ref(view),
            estimate_by_volume: state.dialogs.takeoff_estimate,
        };
        let result = state.session.run(cmd).map_err(|err| err.message);
        state.dialogs.takeoff_result = Some((revision, scope_view, result));
    }
    let result = state.dialogs.takeoff_result.as_ref().map(|r| &r.2);
    let out = result.and_then(|result| result.as_ref().ok());
    let estimate = state.dialogs.takeoff_estimate;
    let mut show_estimate = estimate;
    let mut breakdown = state.dialogs.takeoff_breakdown;
    let show_breakdown = breakdown && !estimate;
    let rows = report_rows(out, show_breakdown, estimate);
    let titles = header(show_breakdown, estimate);
    let mut copy = None;
    let width = if estimate { 690.0 } else { 550.0 };
    let response = Dialog::new("takeoff", t!("dlg-takeoff")).width(width).show(
        ctx,
        |ui| {
            filters.show_level_and_view(ui, state.project(), view);
            review_filters::show_category(ui, "takeoff-category", t!("prop-category"), &mut filters.category, |c| {
                Category::MODEL.contains(&c) && !matches!(c, Category::Topography | Category::Niche)
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut show_estimate, t!("takeoff-estimate"));
                ui.add_enabled_ui(!show_estimate, |ui| ui.checkbox(&mut breakdown, t!("review-category-breakdown")));
            });
            ui.separator();
            if let Some(Err(error)) = result {
                ui.colored_label(theme::PALETTE.danger, error);
            } else {
                if let Some(estimate) = out.and_then(|out| out.get("estimate")) {
                    estimate_summary(ui, estimate);
                }
                body(ui, &titles, &rows, show_breakdown, filters.use_view);
            }
        },
        |f| {
            f.primary(t!("action-close"));
            copy = Some(f.extra(t!("takeoff-copy")));
        },
    );
    let copied = response.clicked.is_some() && response.clicked == copy;
    if copied {
        ctx.copy_text(table_text(&titles, &rows));
    }
    state.dialogs.takeoff_breakdown = breakdown;
    if filters != state.dialogs.takeoff_filters || show_estimate != estimate {
        state.dialogs.takeoff_filters = filters;
        state.dialogs.takeoff_estimate = show_estimate;
        state.dialogs.takeoff_result = None;
        ctx.request_repaint();
    } else if breakdown != show_breakdown && !estimate {
        ctx.request_repaint();
    }
    if (response.clicked.is_some() && !copied) || response.dismissed {
        state.dialogs.takeoff = false;
        state.dialogs.takeoff_result = None;
    }
}

/// Material, optional category, count and volume of each row, as shown.
fn report_rows(out: Option<&Value>, breakdown: bool, estimate: bool) -> Vec<Vec<String>> {
    let list = out.and_then(|o| o["materials"].as_array()).map(Vec::as_slice).unwrap_or_default();
    let mut rows = Vec::new();
    for m in list {
        let name = m["material"].as_str().filter(|n| !n.is_empty());
        let name = name.map_or_else(|| t!("takeoff-no-material"), str::to_string);
        if breakdown {
            if let Some(categories) = m["categories"].as_object() {
                for (category, volume) in categories {
                    rows.push(vec![
                        name.clone(),
                        crate::plugin_form::category_label(category),
                        m["category_elements"][category].to_string(),
                        cc_views::format::volume(volume.as_f64().unwrap_or_default()),
                    ]);
                }
            }
        } else {
            let volume = m["volume"].as_f64().unwrap_or_default();
            let mut row = vec![name, m["elements"].to_string()];
            if estimate {
                row.push(cc_views::format::number(volume, 3));
                row.push(optional_amount(&m["cost_per_cubic_meter"], 6));
                row.push(optional_amount(&m["estimated_cost"], 2));
            } else {
                row.push(cc_views::format::volume(volume));
            }
            rows.push(row);
        }
    }
    rows
}

fn optional_amount(value: &Value, decimals: usize) -> String {
    value.as_f64().map_or_else(|| "—".to_string(), |value| cc_views::format::number(value, decimals))
}

fn header(breakdown: bool, estimate: bool) -> Vec<String> {
    let mut titles = vec![t!("takeoff-material")];
    if breakdown {
        titles.push(t!("prop-category"));
    }
    titles.push(t!("takeoff-elements"));
    if estimate {
        titles.extend([t!("takeoff-volume-m3"), t!("material-cost-per-volume"), t!("cost-line-total")]);
    } else {
        titles.push(t!("takeoff-volume"));
    }
    titles
}

/// The table as tab-separated lines, which spreadsheets paste into cells.
fn table_text(titles: &[String], rows: &[Vec<String>]) -> String {
    std::iter::once(titles)
        .chain(rows.iter().map(Vec::as_slice))
        .map(|r| r.iter().map(|cell| review_filters::clipboard_cell(cell)).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn estimate_summary(ui: &mut Ui, estimate: &Value) {
    let subtotal = cc_views::format::money(estimate["priced_subtotal"].as_f64().unwrap_or_default());
    let count = estimate["unpriced_materials"].as_u64().unwrap_or_default();
    let volume = cc_views::format::number(estimate["unpriced_volume"].as_f64().unwrap_or_default(), 3);
    ui.horizontal_wrapped(|ui| {
        ui.strong(t!("cost-priced-total", "value" => subtotal));
        ui.label(theme::muted(t!("takeoff-unpriced", "count" => count, "volume" => volume)));
    });
}

fn body(ui: &mut Ui, titles: &[String], rows: &[Vec<String>], breakdown: bool, scoped_view: bool) {
    if rows.is_empty() {
        ui.label(t!("takeoff-none"));
    } else {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            egui::Grid::new("takeoff-grid").striped(true).num_columns(titles.len()).spacing([18.0, 6.0]).show(
                ui,
                |ui| {
                    for title in titles {
                        ui.strong(title);
                    }
                    ui.end_row();
                    for row in rows {
                        for (column, cell) in row.iter().enumerate() {
                            if column == 0 || (column == 1 && breakdown) {
                                ui.add_sized(
                                    [if column == 0 { 150.0 } else { 125.0 }, 16.0],
                                    egui::Label::new(cell).truncate(),
                                );
                            } else {
                                ui.label(cell);
                            }
                        }
                        ui.end_row();
                    }
                },
            );
        });
    }
    ui.add_space(6.0);
    if !scoped_view {
        ui.label(theme::caption(t!("takeoff-note")));
    }
}
