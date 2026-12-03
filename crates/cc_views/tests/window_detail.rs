//! Fine architectural plans derive window profiles from the BIM model.
#![allow(clippy::unwrap_used)]

use cc_core::{Category, DetailLevel, Element, ElementId, ElementKind, Hosted, Project, VisualStyle, Wall};
use cc_geom::ModelGeometry;
use cc_views::{Drawing2D, LineStyle, Prim};
use glam::DVec2;

fn fixture() -> (Project, ElementId) {
    let mut project = Project::from_template();
    let level = project.levels[0].id;
    let wall = ElementId(project.alloc_id());
    let window = ElementId(project.alloc_id());
    for (id, category, kind) in [
        (
            wall,
            Category::Wall,
            ElementKind::Wall(Wall {
                start: DVec2::ZERO,
                end: DVec2::new(5.0, 0.0),
                height: 3.0,
                ..Default::default()
            }),
        ),
        (
            window,
            Category::Window,
            ElementKind::Window(Hosted {
                host: wall,
                offset: 2.5,
                sill_height: 0.9,
                flip_facing: false,
                flip_hand: false,
            }),
        ),
    ] {
        project.elements.insert(
            id,
            Element {
                id,
                level,
                type_id: project.default_type(category).unwrap(),
                kind,
                mark: String::new(),
                comments: String::new(),
                uid: Default::default(),
                phase_created: Default::default(),
                phase_demolished: None,
                design_option: None,
                paints: Vec::new(),
                plugin_data: Default::default(),
            },
        );
    }
    (project, window)
}

fn drawing(project: &Project, detail: DetailLevel, cut: f64, ceiling: bool) -> Drawing2D {
    cc_views::plan_of(
        project,
        &ModelGeometry::build(project),
        project.levels[0].id,
        cut,
        (ceiling, false),
        50,
        (detail, VisualStyle::HiddenLine),
    )
}

fn lines(d: &Drawing2D, id: ElementId) -> Vec<Prim> {
    d.prims.iter().filter(|p| matches!(p, Prim::Line { element: Some(e), .. } if *e == id)).cloned().collect()
}

#[test]
fn fine_windows_show_actual_frame_and_glazing_sections() {
    let (project, window) = fixture();
    let fine = drawing(&project, DetailLevel::Fine, 1.2, false);
    let medium = drawing(&project, DetailLevel::Medium, 1.2, false);
    let cut: Vec<_> =
        lines(&fine, window).into_iter().filter(|p| matches!(p, Prim::Line { style: LineStyle::Cut, .. })).collect();
    assert!(cut.len() >= 8, "frame and glazing must have section outlines");
    assert!(!lines(&medium, window).iter().any(|p| matches!(p, Prim::Line { style: LineStyle::Cut, .. })));
    // Every cut endpoint lies on an actual prism profile, not a nominal glazing line.
    let geometry = ModelGeometry::build(&project);
    let profiles: Vec<_> = geometry.opening_fills[&window]
        .iter()
        .filter(|p| p.z0 < 1.2 && p.z1 > 1.2)
        .flat_map(|p| &p.footprint)
        .collect();
    for prim in cut {
        if let Prim::Line { a, b, .. } = prim {
            for point in [a, b] {
                assert!(profiles.iter().any(|p| p.distance(point) < 1e-8));
            }
        }
    }
}

#[test]
fn overhead_and_ceiling_window_symbols_remain_schematic() {
    let (project, window) = fixture();
    for (cut, ceiling) in [(0.5, false), (1.2, true)] {
        let fine = lines(&drawing(&project, DetailLevel::Fine, cut, ceiling), window);
        let medium = lines(&drawing(&project, DetailLevel::Medium, cut, ceiling), window);
        assert!(!fine.is_empty());
        assert_eq!(fine, medium);
        if !ceiling {
            assert!(fine.iter().all(|p| matches!(p, Prim::Line { style: LineStyle::Hidden, .. })));
        }
    }
}

#[test]
fn all_template_window_types_support_fine_plans_and_flips() {
    let (mut project, window) = fixture();
    let types: Vec<_> = project.types.values().filter(|t| t.category() == Category::Window).map(|t| t.id).collect();
    assert!(!types.is_empty());
    for ty in types {
        for (hand, facing) in [(false, false), (true, false), (false, true), (true, true)] {
            let element = project.elements.get_mut(&window).unwrap();
            element.type_id = ty;
            if let ElementKind::Window(host) = &mut element.kind {
                host.flip_hand = hand;
                host.flip_facing = facing;
            }
            let d = drawing(&project, DetailLevel::Fine, 1.2, false);
            let window_lines = lines(&d, window);
            assert!(window_lines.iter().any(|p| matches!(p, Prim::Line { style: LineStyle::Cut, .. })), "type {ty:?}");
            assert!(
                window_lines.iter().all(|p| matches!(p, Prim::Line { a, b, .. } if a.is_finite() && b.is_finite()))
            );
        }
    }
}

#[test]
fn fine_window_plan_exports_at_paper_scale() {
    let (project, window) = fixture();
    for (name, detail) in [("medium", DetailLevel::Medium), ("fine", DetailLevel::Fine)] {
        let mut d = drawing(&project, detail, 1.2, false);
        // Isolate the window to inspect its linework at architectural detail scale.
        d.prims = lines(&d, window);
        let (paper_drawing, paper) = cc_views::export::view_on_paper(&d, 10, 10.0);
        assert!(paper.is_finite() && paper.min_element() > 0.0);
        let svg = cc_views::export::to_svg(&paper_drawing, paper);
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
        let png = cc_views::export::to_png(&paper_drawing, paper, 144.0).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let pdf = cc_views::export::to_pdf(&paper_drawing, paper);
        assert!(pdf.starts_with(b"%PDF-"));
        // Optional visual review artifacts, analogous to UI snapshot output.
        if let Some(folder) = std::env::var_os("CC_WINDOW_PREVIEW_DIR") {
            let folder = std::path::PathBuf::from(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("window-{name}.png")), png).unwrap();
            std::fs::write(folder.join(format!("window-{name}.svg")), svg).unwrap();
            std::fs::write(folder.join(format!("window-{name}.pdf")), pdf).unwrap();
        }
    }
}
