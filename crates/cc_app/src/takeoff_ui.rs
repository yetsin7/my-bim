//! Material volumes and painted finishes with optional unit prices.

use crate::dialog::Dialog;
use crate::review_filters;
use crate::state::AppState;
use crate::t;
use crate::theme;
use cc_core::Category;
use cc_engine::commands::takeoff::{MaterialTakeoff, PaintedFinishTakeoff};
use egui::{Context, Ui};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Quantities,
    VolumeCosts,
    PaintedFinishes,
}

pub fn show(ctx: &Context, state: &mut AppState) {
    if !state.dialogs.takeoff {
        return;
    }
    let revision = state.session.doc.revision();
    let view = review_filters::model_view(state.project(), state.active_view);
    let mut filters = state.dialogs.takeoff_filters;
    filters.normalize(state.project(), view);
    let scope_view = view.filter(|_| filters.use_view);
    let mode = state.dialogs.takeoff_mode;
    if filters != state.dialogs.takeoff_filters
        || state.dialogs.takeoff_result.as_ref().is_none_or(|(r, v, _)| (*r, *v) != (revision, scope_view))
    {
        let categories = review_filters::categories(filters.category);
        let level = filters.level_ref();
        let view = filters.view_ref(view);
        let result = match mode {
            Mode::PaintedFinishes => state.session.run(PaintedFinishTakeoff { categories, level, view }),
            Mode::Quantities | Mode::VolumeCosts => state.session.run(MaterialTakeoff {
                categories,
                level,
                view,
                estimate_by_volume: mode == Mode::VolumeCosts,
            }),
        };
        state.dialogs.takeoff_result = Some((revision, scope_view, result.map_err(|err| err.message)));
    }
    let result = state.dialogs.takeoff_result.as_ref().map(|r| &r.2);
    let out = result.and_then(|result| result.as_ref().ok());
    let mut next_mode = mode;
    let mut breakdown = state.dialogs.takeoff_breakdown;
    let show_breakdown = breakdown && mode == Mode::Quantities;
    let rows = report_rows(out, show_breakdown, mode);
    let titles = header(show_breakdown, mode);
    let mut copy = None;
    let width = if mode == Mode::Quantities { 550.0 } else { 690.0 };
    let response = Dialog::new("takeoff", t!("dlg-takeoff")).width(width).show(
        ctx,
        |ui| {
            filters.show_level_and_view(ui, state.project(), view);
            review_filters::show_category(ui, "takeoff-category", t!("prop-category"), &mut filters.category, |c| {
                Category::MODEL.contains(&c) && !matches!(c, Category::Topography | Category::Niche)
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut next_mode, Mode::Quantities, t!("takeoff-quantities"));
                ui.selectable_value(&mut next_mode, Mode::VolumeCosts, t!("takeoff-estimate"));
                ui.selectable_value(&mut next_mode, Mode::PaintedFinishes, t!("takeoff-painted-finishes"));
            });
            if next_mode == Mode::Quantities {
                ui.checkbox(&mut breakdown, t!("review-category-breakdown"));
            }
            ui.separator();
            if let Some(Err(error)) = result {
                ui.colored_label(theme::PALETTE.danger, error);
            } else {
                if let Some(estimate) = out.and_then(|out| out.get("estimate"))
                    && !rows.is_empty()
                {
                    estimate_summary(ui, estimate, mode);
                }
                body(ui, &titles, &rows, show_breakdown, filters.use_view, mode);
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
    if filters != state.dialogs.takeoff_filters || next_mode != mode {
        state.dialogs.takeoff_filters = filters;
        state.dialogs.takeoff_mode = next_mode;
        state.dialogs.takeoff_result = None;
        ctx.request_repaint();
    } else if breakdown != show_breakdown && mode == Mode::Quantities {
        ctx.request_repaint();
    }
    if (response.clicked.is_some() && !copied) || response.dismissed {
        state.dialogs.takeoff = false;
        state.dialogs.takeoff_result = None;
    }
}

/// Material, optional category, count and volume of each row, as shown.
fn report_rows(out: Option<&Value>, breakdown: bool, mode: Mode) -> Vec<Vec<String>> {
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
            match mode {
                Mode::Quantities => row.push(cc_views::format::volume(volume)),
                Mode::VolumeCosts => row.extend([
                    cc_views::format::number(volume, 3),
                    rate_text(&m["cost_per_cubic_meter"]),
                    optional_amount(&m["estimated_cost"], 2),
                ]),
                Mode::PaintedFinishes => row.extend([
                    optional_amount(&m["area"], 3),
                    rate_text(&m["cost_per_square_meter"]),
                    optional_amount(&m["estimated_cost"], 2),
                ]),
            }
            rows.push(row);
        }
    }
    rows
}

fn optional_amount(value: &Value, decimals: usize) -> String {
    value.as_f64().map_or_else(|| "—".to_string(), |value| cc_views::format::number(value, decimals))
}

fn rate_text(value: &Value) -> String {
    value.as_f64().map_or_else(|| "—".to_string(), |rate| cc_views::format::trimmed(rate, 6))
}

fn header(breakdown: bool, mode: Mode) -> Vec<String> {
    let mut titles = vec![t!("takeoff-material")];
    if breakdown {
        titles.push(t!("prop-category"));
    }
    titles.push(t!("takeoff-elements"));
    match mode {
        Mode::Quantities => titles.push(t!("takeoff-volume")),
        Mode::VolumeCosts => {
            titles.extend([t!("takeoff-volume-m3"), t!("material-cost-per-volume"), t!("cost-line-total")])
        }
        Mode::PaintedFinishes => {
            titles.extend([t!("takeoff-area-m2"), t!("material-cost-per-area"), t!("cost-line-total")])
        }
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

fn estimate_summary(ui: &mut Ui, estimate: &Value, mode: Mode) {
    let subtotal = cc_views::format::money(estimate["priced_subtotal"].as_f64().unwrap_or_default());
    let count = estimate["unpriced_materials"].as_u64().unwrap_or_default();
    let unpriced = if mode == Mode::PaintedFinishes {
        let area = optional_amount(&estimate["unpriced_area"], 3);
        t!("takeoff-unpriced-area", "count" => count, "area" => area)
    } else {
        let volume = optional_amount(&estimate["unpriced_volume"], 3);
        t!("takeoff-unpriced", "count" => count, "volume" => volume)
    };
    ui.horizontal_wrapped(|ui| {
        ui.strong(t!("cost-priced-total", "value" => subtotal));
        ui.label(theme::muted(unpriced));
    });
}

fn body(ui: &mut Ui, titles: &[String], rows: &[Vec<String>], breakdown: bool, scoped_view: bool, mode: Mode) {
    if rows.is_empty() {
        let empty = if mode == Mode::PaintedFinishes { t!("takeoff-no-painted-finishes") } else { t!("takeoff-none") };
        ui.label(empty);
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
