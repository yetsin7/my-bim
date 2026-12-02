//! The material takeoff window (`material_takeoff`): the volume of each
//! material, copied as a table for a spreadsheet.

use crate::dialog::Dialog;
use crate::state::AppState;
use crate::t;
use crate::theme;
use cc_engine::commands::takeoff::MaterialTakeoff;
use egui::{Context, Ui};
use serde_json::Value;

pub fn show(ctx: &Context, state: &mut AppState) {
    if !state.dialogs.takeoff {
        return;
    }
    let revision = state.session.doc.revision();
    if state.dialogs.takeoff_result.as_ref().is_none_or(|(r, _)| *r != revision) {
        let Ok(out) = state.session.run(MaterialTakeoff::default()) else {
            state.dialogs.takeoff = false;
            return;
        };
        state.dialogs.takeoff_result = Some((revision, out));
    }
    let rows = rows(state.dialogs.takeoff_result.as_ref().map(|r| &r.1));
    let mut copy = None;
    let response = Dialog::new("takeoff", t!("dlg-takeoff")).width(460.0).show(
        ctx,
        |ui| body(ui, &rows),
        |f| {
            f.primary(t!("action-close"));
            copy = Some(f.extra(t!("takeoff-copy")));
        },
    );
    let copied = response.clicked.is_some() && response.clicked == copy;
    if copied {
        ctx.copy_text(table_text(&rows));
    }
    if (response.clicked.is_some() && !copied) || response.dismissed {
        state.dialogs.takeoff = false;
        state.dialogs.takeoff_result = None;
    }
}

/// Material, element count and volume of each row, as shown.
fn rows(out: Option<&Value>) -> Vec<[String; 3]> {
    let list = out.and_then(|o| o["materials"].as_array()).map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .map(|m| {
            let name = m["material"].as_str().filter(|n| !n.is_empty());
            [
                name.map_or_else(|| t!("takeoff-no-material"), str::to_string),
                m["elements"].as_u64().unwrap_or_default().to_string(),
                cc_views::format::volume(m["volume"].as_f64().unwrap_or_default()),
            ]
        })
        .collect()
}

fn header() -> [String; 3] {
    [t!("takeoff-material"), t!("takeoff-elements"), t!("takeoff-volume")]
}

/// The table as tab-separated lines, which spreadsheets paste into cells.
fn table_text(rows: &[[String; 3]]) -> String {
    std::iter::once(&header()).chain(rows).map(|r| r.join("\t")).collect::<Vec<_>>().join("\n")
}

fn body(ui: &mut Ui, rows: &[[String; 3]]) {
    if rows.is_empty() {
        ui.label(t!("takeoff-none"));
    } else {
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            egui::Grid::new("takeoff-grid").striped(true).num_columns(3).spacing([18.0, 6.0]).show(ui, |ui| {
                for title in header() {
                    ui.strong(title);
                }
                ui.end_row();
                for row in rows {
                    ui.add_sized([220.0, 16.0], egui::Label::new(&row[0]).truncate());
                    ui.label(&row[1]);
                    ui.label(&row[2]);
                    ui.end_row();
                }
            });
        });
    }
    ui.add_space(6.0);
    ui.label(theme::caption(t!("takeoff-note")));
}
