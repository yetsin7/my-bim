//! Direct manipulation of selected architectural objects. Model edits use engine commands.
use crate::{paint::Xf, state::AppState, t, tools::Tool};
use cc_core::{Element, ElementId, ElementKind, WallTop};
use egui::{Painter, Pos2, Rect, Response, Shape, Stroke, Ui, Vec2};

pub fn similar_source(state: &AppState) -> Option<&Element> {
    if state.selection.len() != 1 || state.component_env.is_some() || state.sketch.is_some() {
        return None;
    }
    let element = state.project().element(*state.selection.first()?)?;
    let tool = similar_tool(state, element)?;
    tool.type_id().map(|_| element)
}

fn similar_tool(state: &AppState, source: &Element) -> Option<Tool> {
    let type_id = source.type_id;
    match &source.kind {
        ElementKind::Foundation(f) => Some(match f.shape {
            cc_core::FoundationShape::Slab { .. } => Tool::Sketch { category: cc_core::Category::Foundation, type_id },
            _ => Tool::Footing { type_id },
        }),
        ElementKind::Dimension(d) => {
            use crate::tools::DimensionMode as M;
            use cc_core::DimensionKind as K;
            let mode = match d.kind {
                K::Aligned => M::Aligned,
                K::Linear { .. } => M::Linear,
                K::Ordinate { .. } => M::Ordinate,
                K::Angular { .. } => M::Angular,
                K::Radial => M::Radial,
                K::Diameter => M::Diameter,
            };
            Some(Tool::Dimension { type_id, mode })
        }
        _ => Tool::for_category(state.project(), source.category()).map(|tool| tool.with_type(type_id)),
    }
}

/// Reuse the type and supported placement parameters, never the source's id or host.
pub fn create_similar(state: &mut AppState) {
    let Some(mut source) = similar_source(state).cloned() else { return };
    crate::actions::activate_category_tool(state, source.category());
    let Some(tool) = similar_tool(state, &source) else { return };
    state.set_tool(tool);
    if matches!(source.kind, ElementKind::Wall(_))
        && let Some(level) = state.active_level()
    {
        state.project().move_top_with_base(&mut source, level);
    }
    match &source.kind {
        ElementKind::Wall(w) => {
            use crate::tools::WallMode;
            state.wall_mode = if w.spline.is_some() {
                WallMode::Spline
            } else if w.arc().is_some() {
                WallMode::Arc
            } else {
                WallMode::Line
            };
            state.wall_height = w.height;
            state.wall_base_offset = w.base_offset;
            state.wall_location_line = w.location_line;
            state.wall_structural = Some(w.structural);
            let (level, offset) = match w.top {
                WallTop::Unconnected => (None, 0.0),
                WallTop::Level { level, offset } => (Some(level), offset),
            };
            state.wall_top_level = level;
            state.wall_top_offset = offset;
        }
        ElementKind::Door(h) | ElementKind::Window(h) | ElementKind::Niche(h) => {
            state.hosted_sill = Some(h.sill_height);
            state.interaction.flip_hand = h.flip_hand;
        }
        _ => {}
    }
    state.selection.clear();
}

/// Component definitions open in their modeling environment; sketchable objects
/// open their boundary, and other objects open the existing type parameters.
pub fn edit_selected(state: &mut AppState) {
    if state.selection.len() != 1 || state.sketch.is_some() || state.component_env.is_some() {
        return;
    }
    let Some(id) = state.selection.first().copied() else { return };
    if state.project().is_pinned(id) {
        return;
    }
    if let Some(ty) = crate::component_env::target_type(state) {
        crate::component_env::open(state, ty);
    } else if crate::sketch_mode::boundary_target(state).is_some() {
        crate::sketch_mode::edit_boundary(state);
    } else if let Some(element) = state.project().element(id) {
        state.dialogs.type_editor = Some(element.type_id);
    }
}

pub fn flip_opening(state: &mut AppState, id: ElementId, hand: bool) {
    if state.project().is_pinned(id) {
        return;
    }
    crate::engine_edit::element(state, id, None, |element| {
        if let ElementKind::Door(h) | ElementKind::Window(h) = &mut element.kind {
            if hand {
                h.flip_hand = !h.flip_hand;
            } else {
                h.flip_facing = !h.flip_facing;
            }
        }
    });
}

/// Screen-sized controls remain usable while zooming and follow the host's axes.
pub fn flip_controls(
    ui: &Ui,
    canvas: &Response,
    painter: &Painter,
    state: &mut AppState,
    xf: &Xf,
    drawing: &cc_views::Drawing2D,
) -> bool {
    if state.tool != Tool::Select || state.selection.len() != 1 || state.interaction.drag.is_some() {
        return false;
    }
    let Some(id) = state.selection.first().copied() else { return false };
    if state.project().is_pinned(id) {
        return false;
    }
    let Some(element) = state.project().element(id) else { return false };
    let opening = matches!(element.kind, ElementKind::Door(_) | ElementKind::Window(_));
    let (host, offset) = match &element.kind {
        ElementKind::Door(h) | ElementKind::Window(h) => (h.host, Some(h.offset)),
        ElementKind::Wall(_) => (id, None),
        _ => return false,
    };
    let Some(wall) = state.session.geometry().walls.get(&host) else { return false };
    let u = offset.unwrap_or(wall.length * 0.5);
    let center = xf.to_screen(wall.world(u, 0.0));
    let dir = (xf.to_screen(wall.world(u, 0.0) + wall.frame_at(u).1) - center).normalized();
    let normal = (xf.to_screen(wall.world(u, 1.0)) - center).normalized();
    let half_width =
        wall.openings.iter().find(|o| o.element == id).map(|o| ((o.u1 - o.u0) * xf.scale * 0.5) as f32).unwrap_or(0.0);
    let gap = (wall.half * xf.scale) as f32 + 20.0;
    let mut occupied: Vec<Rect> = drawing
        .tags
        .iter()
        .map(|tag| {
            let corners = tag.corners_at(tag.center).map(|p| xf.to_screen(p));
            Rect::from_points(&corners).expand(4.0)
        })
        .collect();
    occupied.extend(crate::dim_edit::temps(state, drawing).iter().map(|dimension| {
        let (center, size, angle) = crate::tools::temp_measure_layout(painter, xf, dimension.from, dimension.to);
        dimension_clearance(center, size, angle)
    }));
    let mut consumed = false;
    for hand in [true, false] {
        if hand && !opening {
            continue;
        }
        let axis = if hand { dir } else { normal };
        // Place controls outside the jambs, with clearance from tags and grips.
        // Their locations do not jump when hand/facing changes.
        let along = if opening { (half_width + 18.0) * if hand { -1.0 } else { 1.0 } } else { 0.0 };
        let Some(rect) = control_rect(center + dir * along, normal, gap, canvas.rect, &occupied) else { continue };
        occupied.push(rect.expand(4.0));
        let at = rect.center();
        let label = if !opening {
            t!("tool-flip-walls")
        } else if hand {
            t!("action-flip-hand")
        } else {
            t!("action-flip-facing")
        };
        let response = ui.interact(rect, ui.id().with(("object-flip", id.0, hand)), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect, 5.0, crate::theme::LIGHT.accent_soft);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_flip_arrows(painter, at, axis);
        if response.clicked() {
            if opening {
                flip_opening(state, id, hand);
            } else {
                crate::modify::flip_walls(state);
            }
        }
        consumed |= response.hovered() || response.clicked();
        response.on_hover_text(label);
    }
    consumed
}

/// Axis-aligned bounds enclosing the rotated editable label and its hit padding.
fn dimension_clearance(center: Pos2, size: Vec2, angle: f32) -> Rect {
    let half = size * 0.5 + Vec2::splat(6.0);
    let rotation = egui::emath::Rot2::from_angle(angle);
    let corners = [egui::vec2(-half.x, -half.y), egui::vec2(half.x, -half.y), half, egui::vec2(-half.x, half.y)]
        .map(|point| center + rotation * point);
    Rect::from_points(&corners)
}

/// Search a bounded set of positions without covering annotation hit boxes.
fn control_rect(anchor: Pos2, normal: Vec2, gap: f32, canvas: Rect, occupied: &[Rect]) -> Option<Rect> {
    for extra in [0.0, 28.0, 56.0, 84.0] {
        for side in [1.0, -1.0] {
            let at = anchor + normal * (gap + extra) * side;
            let rect = Rect::from_center_size(at, egui::vec2(28.0, 28.0));
            if canvas.contains_rect(rect) && !occupied.iter().any(|other| rect.intersects(*other)) {
                return Some(rect);
            }
        }
    }
    None
}

/// Two distinct opposing arrows, in model axes, drawn on paper in either theme.
/// The white halo keeps thin strokes legible without an opaque button over the model.
fn paint_flip_arrows(painter: &Painter, center: Pos2, axis: Vec2) {
    let cross = egui::vec2(-axis.y, axis.x);
    for sign in [-1.0, 1.0] {
        let direction = axis * sign;
        let lane = center + cross * (3.0 * sign);
        let tip = lane + direction * 8.0;
        let tail = lane - direction * 7.0;
        let head = [tip - direction * 4.0 + cross * 3.0, tip, tip - direction * 4.0 - cross * 3.0];
        for (width, color) in [(4.0, crate::theme::LIGHT.paper), (1.6, crate::paint::HIGHLIGHT)] {
            let stroke = Stroke::new(width, color);
            painter.line_segment([tail, tip], stroke);
            painter.add(Shape::line(head.to_vec(), stroke));
        }
    }
}

pub fn context_menu(response: &Response, ctx: &egui::Context, state: &mut AppState) {
    if state.tool != Tool::Select || state.selection.is_empty() {
        return;
    }
    response.context_menu(|ui| {
        if state.selection.len() == 1
            && let Some(id) = state.selection.first().copied()
            && state
                .project()
                .element(id)
                .is_some_and(|e| matches!(e.kind, ElementKind::Door(_) | ElementKind::Window(_)))
        {
            let enabled = !state.project().is_pinned(id);
            for hand in [true, false] {
                let label = if hand { t!("action-flip-hand") } else { t!("action-flip-facing") };
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    flip_opening(state, id, hand);
                    ui.close();
                }
            }
            ui.separator();
        }
        use crate::commands::UiCommand;
        for command in [UiCommand::FilterSelection, UiCommand::ZoomSelection] {
            if ui.add_enabled(command.unavailable(state).is_none(), egui::Button::new(command.label(state))).clicked() {
                crate::commands::run(state, ctx, command);
                ui.close();
            }
        }
        if UiCommand::FamilyTypes.unavailable(state).is_none()
            && ui.button(UiCommand::FamilyTypes.label(state)).clicked()
        {
            crate::commands::run(state, ctx, UiCommand::FamilyTypes);
            ui.close();
        }
        for (label, commands) in [
            (t!("action-select-instances-menu"), &[UiCommand::SelectInstances, UiCommand::SelectProjectInstances][..]),
            (t!("group-temporary"), &[UiCommand::TempIsolate, UiCommand::TempHide, UiCommand::TempReset][..]),
        ] {
            ui.menu_button(label, |ui| {
                for &command in commands {
                    if ui
                        .add_enabled(command.unavailable(state).is_none(), egui::Button::new(command.label(state)))
                        .clicked()
                    {
                        crate::commands::run(state, ctx, command);
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let command = UiCommand::CreateSimilar;
        if ui
            .add_enabled(
                command.unavailable(state).is_none(),
                egui::Button::new(format!("{}  CS", command.label(state))),
            )
            .clicked()
        {
            crate::commands::run(state, ctx, command);
            ui.close();
        }
        if ui.add_enabled(state.selection.len() == 1, egui::Button::new(t!("action-edit-object"))).clicked() {
            edit_selected(state);
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use cc_core::{Category, Document};

    #[test]
    fn flip_target_avoids_rotated_temporary_dimension() {
        let canvas = Rect::from_min_max(Pos2::ZERO, egui::pos2(600.0, 400.0));
        let anchor = canvas.center();
        for angle in [0.0, 0.7, std::f32::consts::FRAC_PI_2] {
            let label = dimension_clearance(anchor + Vec2::Y * 24.0, egui::vec2(60.0, 14.0), angle);
            let target = control_rect(anchor, Vec2::Y, 24.0, canvas, &[label]).unwrap();
            assert!(!target.intersects(label));
            assert!(canvas.contains_rect(target));
        }
    }

    fn state() -> AppState {
        let mut state = AppState::new(Document::new(crate::home::sample_project("casa_simples").unwrap()));
        state.project_open = true;
        state.show_home = false;
        state
    }

    #[test]
    fn flip_controls_clear_tags_and_remain_clickable_on_rotated_hosts() {
        let canvas = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(600.0, 400.0));
        let center = canvas.center();
        for angle in [0.0_f32, 0.7, std::f32::consts::FRAC_PI_2, 2.4, std::f32::consts::PI] {
            let dir = Vec2::angled(angle);
            let normal = egui::vec2(-dir.y, dir.x);
            for half_width in [2.0, 32.0, 100.0] {
                let first = center - dir * (half_width + 18.0);
                let tag = Rect::from_center_size(first + normal * 24.0, egui::vec2(30.0, 20.0));
                let hand = control_rect(first, normal, 24.0, canvas, &[tag]).unwrap();
                let facing =
                    control_rect(center + dir * (half_width + 18.0), normal, 24.0, canvas, &[tag, hand]).unwrap();
                assert!(!hand.intersects(tag) && !facing.intersects(tag));
                assert!(!hand.intersects(facing));
                assert!(canvas.contains_rect(hand) && canvas.contains_rect(facing));
                assert!(hand.width() >= 24.0 && facing.height() >= 24.0);
            }
        }
        assert!(control_rect(center, Vec2::Y, 24.0, canvas, &[canvas]).is_none());
    }

    fn select(state: &mut AppState, category: Category) -> Element {
        let element = state.project().elements.values().find(|e| e.category() == category).unwrap().clone();
        state.selection = [element.id].into_iter().collect();
        element
    }

    #[test]
    fn similar_keeps_type_without_copying_or_editing_source() {
        for category in [Category::Wall, Category::Door, Category::Window, Category::Column, Category::Component] {
            let mut state = state();
            let source = select(&mut state, category);
            let count = state.project().elements.len();
            let depth = state.session.doc.undo_depth();
            create_similar(&mut state);
            assert_eq!(state.tool.type_id(), Some(source.type_id));
            assert!(state.selection.is_empty());
            assert_eq!(state.project().elements.len(), count);
            assert_eq!(state.project().element(source.id), Some(&source));
            assert_eq!(state.session.doc.undo_depth(), depth);
            if let Some(h) = source.as_hosted() {
                assert_eq!(state.hosted_sill, Some(h.sill_height));
            }
        }
    }

    #[test]
    fn similar_wall_preserves_vertical_constraints() {
        let mut state = state();
        let source = select(&mut state, Category::Wall);
        crate::engine_edit::element(&mut state, source.id, None, |e| {
            if let ElementKind::Wall(w) = &mut e.kind {
                w.height = 4.1;
                w.base_offset = -0.2;
            }
        });
        create_similar(&mut state);
        assert_eq!(state.wall_height, 4.1);
        assert_eq!(state.wall_base_offset, -0.2);
    }

    #[test]
    fn opening_arrows_are_independent_undoable_and_respect_pins() {
        for category in [Category::Door, Category::Window] {
            let mut state = state();
            let source = select(&mut state, category);
            let before = source.as_hosted().unwrap().clone();
            flip_opening(&mut state, source.id, true);
            let after = state.project().element(source.id).unwrap().as_hosted().unwrap();
            assert_eq!(after.flip_hand, !before.flip_hand);
            assert_eq!(after.flip_facing, before.flip_facing);
            assert_eq!((after.host, after.offset), (before.host, before.offset));
            state.session.execute("undo", serde_json::json!({})).unwrap();
            assert_eq!(state.project().element(source.id).unwrap().as_hosted(), Some(&before));
            flip_opening(&mut state, source.id, false);
            let after = state.project().element(source.id).unwrap().as_hosted().unwrap().clone();
            assert_eq!(after.flip_facing, !before.flip_facing);
            assert_eq!(after.flip_hand, before.flip_hand);
            state.session.execute("elements_pin", serde_json::json!({"ids":[source.id.0],"pinned":true})).unwrap();
            flip_opening(&mut state, source.id, true);
            assert_eq!(state.project().element(source.id).unwrap().as_hosted(), Some(&after));
        }
    }

    #[test]
    fn editing_dispatches_to_component_sketch_and_type_editors() {
        let mut wall_state = state();
        let wall = select(&mut wall_state, Category::Wall);
        edit_selected(&mut wall_state);
        assert_eq!(wall_state.dialogs.type_editor, Some(wall.type_id));
        let mut door_state = state();
        select(&mut door_state, Category::Door);
        edit_selected(&mut door_state);
        assert!(door_state.component_env.is_some());
        let mut floor_state = state();
        let floor = select(&mut floor_state, Category::Floor);
        edit_selected(&mut floor_state);
        assert!(
            matches!(floor_state.sketch.as_ref().map(|s| s.target), Some(crate::sketch_mode::Target::Edit { id }) if id == floor.id)
        );
    }
}
