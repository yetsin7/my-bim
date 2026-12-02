//! The interference check window (`interference_check`): the pairs of
//! elements whose bodies overlap; picking one selects both.

use crate::dialog::Dialog;
use crate::state::AppState;
use crate::t;
use crate::theme::{self, PALETTE};
use cc_core::ElementId;
use cc_engine::commands::interference::InterferenceCheck;
use egui::{Context, RichText, Ui};
use serde_json::Value;

pub fn show(ctx: &Context, state: &mut AppState) {
    if !state.dialogs.interference {
        return;
    }
    let revision = state.session.doc.revision();
    if state.dialogs.interference_result.as_ref().is_none_or(|(r, _)| *r != revision) {
        let Ok(out) = state.session.run(InterferenceCheck::default()) else {
            state.dialogs.interference = false;
            return;
        };
        state.dialogs.interference_result = Some((revision, out));
    }
    let out = state.dialogs.interference_result.as_ref().map(|r| r.1.clone()).unwrap_or_default();
    let mut picked = None;
    let response = Dialog::new("interference", t!("dlg-interference")).width(520.0).show(
        ctx,
        |ui| picked = body(ui, &out),
        |f| {
            f.primary(t!("action-close"));
        },
    );
    if let Some(pair) = picked {
        state.selection = pair.into_iter().collect();
    }
    if picked.is_some() || response.clicked.is_some() || response.dismissed {
        state.dialogs.interference = false;
        state.dialogs.interference_result = None;
    }
}

/// An element of a pair as the list names it.
fn name(side: &Value) -> String {
    let category = side["category"].as_str().unwrap_or_default();
    let label = crate::plugin_form::category_label(category);
    let kind = side["type"].as_str().unwrap_or_default();
    format!("{label} · {kind} · {} (#{})", side["level"].as_str().unwrap_or_default(), side["id"])
}

/// The list; returns the pair whose button was pressed.
fn body(ui: &mut Ui, out: &Value) -> Option<[ElementId; 2]> {
    let pairs = out["interferences"].as_array().map(Vec::as_slice).unwrap_or_default();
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
