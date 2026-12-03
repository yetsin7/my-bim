//! Two-corner rectangular wall drawing with unit-aware width and depth input.

use crate::{paint::Xf, state::AppState, t, tools};
use cc_core::{ElementId, ElementTypeId, LevelId};
use cc_engine::{
    Ref,
    commands::wall_rectangle::{WallRectangleCreate, corners},
};
use egui::{Key, Painter, Response, Stroke, Ui};
use glam::DVec2;

/// Interpret the two typed lengths independently, retaining the quadrant chosen
/// by the pointer. An invalid nonempty field prevents placement instead of being ignored.
fn typed_corner(anchor: DVec2, pointer: DVec2, typed: &tools::TypedInput) -> Option<DVec2> {
    let width = typed.length_value();
    let depth = typed.second_length();
    if (!typed.length.is_empty() && width.is_none()) || (!typed.angle.is_empty() && depth.is_none()) {
        return None;
    }
    let delta = pointer - anchor;
    let signed = |amount: f64, direction: f64| if direction < 0.0 { -amount } else { amount };
    Some(
        anchor
            + DVec2::new(width.map_or(delta.x, |w| signed(w, delta.x)), depth.map_or(delta.y, |d| signed(d, delta.y))),
    )
}

/// Preview and create a rectangular enclosure in a plan using the wall tool's
/// existing type, top constraint, location line and Space-to-flip settings.
pub fn draw(
    ui: &Ui,
    response: &Response,
    painter: &Painter,
    state: &mut AppState,
    level: LevelId,
    type_id: ElementTypeId,
    xf: &Xf,
) {
    let Some(pointer) = response.hover_pos().map(|position| xf.to_world(position)) else { return };
    // A rectangular enclosure needs both coordinates; orthogonal angle locking
    // against its first corner would collapse one dimension to zero.
    let snap = tools::snap_at(state, Some(level), pointer, None, &[], xf.scale, false);
    tools::draw_snap(painter, xf, snap);
    let Some(anchor) = state.interaction.anchor else {
        if response.clicked() {
            state.interaction.anchor = Some(snap.point);
        }
        return;
    };
    let Some(opposite) = typed_corner(anchor, snap.point, &state.typed) else {
        tools::label(painter, xf.to_screen(snap.point), t!("wall-rectangle-invalid"));
        return;
    };
    let vertices = corners(anchor.to_array(), opposite.to_array());
    if let Ok(vertices) = &vertices {
        preview(painter, xf, state, type_id, vertices);
        let lower = vertices[0];
        let upper = vertices[2];
        tools::dimension_line(painter, xf, vertices[1], lower, &state.typed.length, !state.typed.angle_active, 0.0);
        tools::dimension_line(painter, xf, vertices[3], lower, &state.typed.angle, state.typed.angle_active, 0.0);
        tools::label(painter, xf.to_screen(upper), t!("hint-wall-rectangle"));
    }
    let enter = ui.input(|input| input.key_pressed(Key::Enter)) && !state.typed.is_empty();
    if response.clicked() || enter {
        if vertices.is_err() {
            state.message = t!("wall-rectangle-invalid");
            return;
        }
        let command = command(state, level, type_id, anchor, opposite);
        if let Some(result) = crate::actions::run_command(state, command) {
            state.selection = result["created"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|value| value.as_u64().map(ElementId))
                .collect();
            state.interaction.anchor = None;
            state.interaction.prev_dir = None;
            state.typed.clear();
        }
    }
}

/// Translate drawing settings to the same command exposed by CLI and MCP.
fn command(
    state: &AppState,
    level: LevelId,
    type_id: ElementTypeId,
    first: DVec2,
    opposite: DVec2,
) -> WallRectangleCreate {
    WallRectangleCreate {
        corner: first.to_array(),
        opposite: opposite.to_array(),
        level: Some(Ref::Id(level.0)),
        type_ref: Some(Ref::Id(type_id.0)),
        height: Some(state.wall_height),
        top_level: state.wall_top_level.map(|id| Ref::Id(id.0)),
        base_offset: Some(state.wall_base_offset),
        top_offset: Some(state.wall_top_offset),
        location_line: serde_json::to_value(state.wall_location_line)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned)),
        flip: state.interaction.wall_flip,
        structural: state.wall_structural,
    }
}

/// Draw location lines and both wall faces without constructing or editing model elements.
fn preview(painter: &Painter, xf: &Xf, state: &AppState, type_id: ElementTypeId, vertices: &[DVec2; 4]) {
    let Some(wall_type) = state.project().element_type(type_id) else { return };
    let half = wall_type.thickness() * 0.5;
    let offset = -wall_type.location_offset(state.wall_location_line);
    let center = if state.interaction.wall_flip { -offset } else { offset };
    for index in 0..4 {
        let (start, end) = (vertices[index], vertices[(index + 1) % 4]);
        let normal = (end - start).normalize_or_zero().perp();
        for distance in [0.0, center - half, center + half] {
            painter.line_segment(
                [xf.to_screen(start + normal * distance), xf.to_screen(end + normal * distance)],
                Stroke::new(1.2, crate::paint::PREVIEW),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Explicit dimensions follow the cursor quadrant; malformed values never become a cursor estimate.
    #[test]
    fn rectangular_wall_typed_dimensions() {
        let typed = tools::TypedInput { length: "4".into(), angle: "6".into(), angle_active: true };
        assert_eq!(typed_corner(DVec2::new(2.0, 3.0), DVec2::ZERO, &typed), Some(DVec2::new(-2.0, -3.0)));
        assert!(
            typed_corner(DVec2::ZERO, DVec2::ONE, &tools::TypedInput { length: "0".into(), ..Default::default() })
                .is_none()
        );
    }

    /// Rectangle creation retains both vertical offsets from the drawing options.
    #[test]
    fn rectangular_wall_command_preserves_constraints() {
        let mut state = AppState::new(cc_core::Document::new(cc_core::Project::from_template()));
        state.wall_base_offset = 0.3;
        state.wall_top_offset = -0.2;
        let level = state.project().levels[0].id;
        let type_id = state.project().types_of(cc_core::Category::Wall).next().unwrap().id;
        let request = command(&state, level, type_id, DVec2::ZERO, DVec2::new(6.0, 4.0));
        assert_eq!(request.base_offset, Some(0.3));
        assert_eq!(request.top_offset, Some(-0.2));
    }
}
