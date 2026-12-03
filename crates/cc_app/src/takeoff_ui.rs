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
        };
        state.dialogs.takeoff_result = crate::actions::run_command(state, cmd).map(|out| (revision, scope_view, out));
    }
    let out = state.dialogs.takeoff_result.as_ref().map(|r| &r.2);
    let mut breakdown = state.dialogs.takeoff_breakdown;
    let mut rows = Vec::new();
    let mut copy = None;
    let response = Dialog::new("takeoff", t!("dlg-takeoff")).width(550.0).show(
        ctx,
        |ui| {
            filters.show_level_and_view(ui, state.project(), view);
            review_filters::show_category(ui, "takeoff-category", t!("prop-category"), &mut filters.category, |c| {
                Category::MODEL.contains(&c) && !matches!(c, Category::Topography | Category::Niche)
            });
            ui.checkbox(&mut breakdown, t!("review-category-breakdown"));
            ui.separator();
            rows = report_rows(out, breakdown);
            body(ui, &rows, breakdown, filters.use_view);
        },
        |f| {
            f.primary(t!("action-close"));
            copy = Some(f.extra(t!("takeoff-copy")));
        },
    );
    let copied = response.clicked.is_some() && response.clicked == copy;
    if copied {
        ctx.copy_text(table_text(&rows, breakdown));
    }
    state.dialogs.takeoff_breakdown = breakdown;
    if filters != state.dialogs.takeoff_filters {
        state.dialogs.takeoff_filters = filters;
        state.dialogs.takeoff_result = None;
        ctx.request_repaint();
    }
    if (response.clicked.is_some() && !copied) || response.dismissed {
        state.dialogs.takeoff = false;
        state.dialogs.takeoff_result = None;
    }
}

/// Material, optional category, count and volume of each row, as shown.
fn report_rows(out: Option<&Value>, breakdown: bool) -> Vec<Vec<String>> {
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
            rows.push(vec![
                name,
                m["elements"].to_string(),
                cc_views::format::volume(m["volume"].as_f64().unwrap_or_default()),
            ]);
        }
    }
    rows
}

fn header(breakdown: bool) -> Vec<String> {
    let mut titles = vec![t!("takeoff-material")];
    if breakdown {
        titles.push(t!("prop-category"));
    }
    titles.extend([t!("takeoff-elements"), t!("takeoff-volume")]);
    titles
}

/// The table as tab-separated lines, which spreadsheets paste into cells.
fn table_text(rows: &[Vec<String>], breakdown: bool) -> String {
    std::iter::once(&header(breakdown))
        .chain(rows)
        .map(|r| r.iter().map(|cell| review_filters::clipboard_cell(cell)).collect::<Vec<_>>().join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn body(ui: &mut Ui, rows: &[Vec<String>], breakdown: bool, scoped_view: bool) {
    if rows.is_empty() {
        ui.label(t!("takeoff-none"));
    } else {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            let titles = header(breakdown);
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
