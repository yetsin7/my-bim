//! The interference check window (`interference_check`): the pairs of
//! elements whose bodies overlap; picking one selects both.

use crate::dialog::Dialog;
use crate::review_filters;
use crate::state::AppState;
use crate::t;
use crate::theme::{self, PALETTE};
use cc_core::{Category, ElementId};
use cc_engine::commands::interference::InterferenceCheck;
use egui::{Context, RichText, Ui};
use serde_json::Value;

pub fn show(ctx: &Context, state: &mut AppState) {
    if !state.dialogs.interference {
        return;
    }
    let revision = state.session.doc.revision();
    let view = review_filters::model_view(state.project(), state.active_view);
    let mut filters = state.dialogs.interference_filters;
    filters.normalize(state.project(), view);
    let mut against = state.dialogs.interference_against;
    let scope_view = view.filter(|_| filters.use_view);
    if filters != state.dialogs.interference_filters
        || state.dialogs.interference_result.as_ref().is_none_or(|(r, v, _)| (*r, *v) != (revision, scope_view))
    {
        let cmd = InterferenceCheck {
            categories: review_filters::categories(filters.category),
            against: review_filters::categories(against),
            level: filters.level_ref(),
            view: filters.view_ref(view),
            ..Default::default()
        };
        state.dialogs.interference_result =
            crate::actions::run_command(state, cmd).map(|out| (revision, scope_view, out));
    }
    let out = state.dialogs.interference_result.as_ref().map(|r| &r.2);
    let pairs = out.and_then(|value| value["interferences"].as_array()).map(Vec::as_slice).unwrap_or_default();
    let mut picked = None;
    let mut copy = None;
    let response = Dialog::new("interference", t!("dlg-interference")).width(540.0).show(
        ctx,
        |ui| {
            filters.show_level_and_view(ui, state.project(), view);
            let supported = |category| Category::MODEL.contains(&category) && category != Category::Rebar;
            review_filters::show_category(
                ui,
                "interference-first",
                t!("prop-category"),
                &mut filters.category,
                supported,
            );
            review_filters::show_category(
                ui,
                "interference-against",
                t!("review-against-category"),
                &mut against,
                supported,
            );
            ui.separator();
            picked = body(ui, pairs);
        },
        |f| {
            f.primary(t!("action-close"));
            if !pairs.is_empty() {
                copy = Some(f.extra(t!("takeoff-copy")));
            }
        },
    );
    let copied = copy.is_some() && response.clicked == copy;
    if copied {
        ctx.copy_text(table_text(pairs));
    }
    if filters != state.dialogs.interference_filters || against != state.dialogs.interference_against {
        state.dialogs.interference_filters = filters;
        state.dialogs.interference_against = against;
        state.dialogs.interference_result = None;
        ctx.request_repaint();
    }
    if let Some(pair) = picked {
        state.selection = pair.into_iter().collect();
    }
    if picked.is_some() || (response.clicked.is_some() && !copied) || response.dismissed {
        state.dialogs.interference = false;
        state.dialogs.interference_result = None;
    }
}

fn table_text(pairs: &[Value]) -> String {
    let fields = ["id", "category", "type", "level"];
    let headers = ["ID".into(), t!("prop-category"), t!("prop-type"), t!("prop-level")];
    let header = ["A", "B"].into_iter().flat_map(|side| headers.iter().map(move |h| format!("{side} {h}")));
    let mut lines = vec![header.collect::<Vec<_>>().join("\t")];
    for pair in pairs {
        let cells = ["a", "b"].into_iter().flat_map(|side| {
            fields.map(|field| {
                let value = &pair[side][field];
                if field == "category" {
                    crate::plugin_form::category_label(value.as_str().unwrap_or_default())
                } else {
                    value.as_str().map_or_else(|| value.to_string(), review_filters::clipboard_cell)
                }
            })
        });
        lines.push(cells.collect::<Vec<_>>().join("\t"));
    }
    lines.join("\n")
}

/// An element of a pair as the list names it.
fn name(side: &Value) -> String {
    let category = side["category"].as_str().unwrap_or_default();
    let label = crate::plugin_form::category_label(category);
    let kind = side["type"].as_str().unwrap_or_default();
    format!("{label} · {kind} · {} (#{})", side["level"].as_str().unwrap_or_default(), side["id"])
}

/// The list; returns the pair whose button was pressed.
fn body(ui: &mut Ui, pairs: &[Value]) -> Option<[ElementId; 2]> {
    if pairs.is_empty() {
        ui.label(t!("interference-none"));
    } else {
        ui.label(RichText::new(t!("interference-count", "count" => pairs.len())).color(PALETTE.warning));
    }
    ui.add_space(6.0);
    let mut picked = None;
    let height = 30.0 * pairs.len().min(9) as f32;
    egui::ScrollArea::vertical().max_height(height.max(1.0)).auto_shrink([false, true]).show_rows(
        ui,
        36.0,
        pairs.len(),
        |ui, rows| {
            for (row, pair) in pairs.iter().enumerate().take(rows.end).skip(rows.start) {
                ui.horizontal(|ui| {
                    if ui.button(t!("interference-select", "number" => row + 1)).clicked()
                        && let (Some(a), Some(b)) = (pair["a"]["id"].as_u64(), pair["b"]["id"].as_u64())
                    {
                        picked = Some([ElementId(a), ElementId(b)]);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for side in ["a", "b"] {
                            ui.add(egui::Label::new(RichText::new(name(&pair[side])).size(11.5)).truncate());
                        }
                    });
                });
            }
        },
    );
    ui.add_space(6.0);
    ui.label(theme::caption(t!("interference-note")));
    picked
}
