//! Material takeoff: volumes by material agree with the elements' volumes.

// Test helpers outside #[test] functions may fail loudly.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cc_engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Value {
    s.execute(command, args).unwrap_or_else(|e| panic!("{command}: {e:?}"))
}

fn total(takeoff: &Value) -> f64 {
    takeoff["materials"].as_array().unwrap().iter().map(|m| m["volume"].as_f64().unwrap()).sum()
}

#[test]
fn an_empty_model_has_no_materials() {
    let mut s = Session::default();
    assert_eq!(run(&mut s, "material_takeoff", json!({}))["materials"], json!([]));
}

#[test]
fn the_materials_of_a_wall_add_up_to_its_volume() {
    let mut s = Session::default();
    run(&mut s, "wall_create", json!({"start": [0.0, 0.0], "end": [5.0, 0.0]}));
    let walls = run(&mut s, "material_takeoff", json!({"categories": ["wall"]}));
    let (_, geometry) = s.project_and_geometry();
    let volume: f64 = geometry.walls.keys().map(|id| geometry.volume(*id)).sum();
    assert!(volume > 0.0);
    assert!((total(&walls) - volume).abs() < 1e-6, "{walls} against {volume}");
    assert_eq!(walls["materials"][0]["elements"], 1);
    assert_eq!(total(&run(&mut s, "material_takeoff", json!({"categories": ["floor"]}))), 0.0);
}

#[test]
fn an_unknown_category_is_refused() {
    let mut s = Session::default();
    assert!(s.execute("material_takeoff", json!({"categories": ["nothing"]})).is_err());
}

#[test]
fn takeoff_combines_base_level_with_permanent_view_visibility() {
    let mut s = Session::default();
    let ground = run(&mut s, "levels_list", json!({}))[0]["id"].clone();
    let upper = run(&mut s, "level_create", json!({"name": "Upper", "elevation": 12.0}))["id"].clone();
    for level in [&ground, &upper] {
        run(&mut s, "wall_create", json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "height": 2.0, "level": level}));
    }
    let all = run(&mut s, "material_takeoff", json!({}));
    let scoped = run(&mut s, "material_takeoff", json!({"level": "Upper"}));
    assert!(total(&scoped) > 0.0);
    assert!((total(&all) - 2.0 * total(&scoped)).abs() < 1e-6);
    for material in all["materials"].as_array().unwrap() {
        assert_eq!(material["elements"], 2);
        assert_eq!(material["category_elements"]["wall"], 2);
    }
    let plan = run(&mut s, "views_list", json!({"category": "floor_plan"}))[0]["id"].clone();
    let visible = run(&mut s, "material_takeoff", json!({"view": plan, "level": upper}));
    assert_eq!(visible, scoped, "view graphics filter the model, regardless of its cut plane");
    run(&mut s, "view_graphics_set", json!({"view": plan, "category": "wall", "visible": false}));
    assert_eq!(total(&run(&mut s, "material_takeoff", json!({"view": plan, "level": upper}))), 0.0);
}

#[test]
fn takeoff_prices_material_volumes_and_keeps_missing_rates_visible() {
    let mut s = Session::default();
    for name in ["Priced concrete", "Unpriced finish"] {
        run(&mut s, "material_create", json!({"name":name}));
    }
    let wall_type = s.project().default_type(cc_core::Category::Wall).unwrap().0;
    run(
        &mut s,
        "type_set",
        json!({"type":wall_type,"params":{"layers":[
            {"material":"Priced concrete","thickness":0.2,"function":"Structure"},
            {"material":"Unpriced finish","thickness":0.02,"function":"Finish"}
        ]}}),
    );
    run(&mut s, "wall_create", json!({"type":wall_type,"start":[0,0],"end":[5,0],"height":3}));
    run(
        &mut s,
        "material_set",
        json!({"material":"Priced concrete","values":{"identity":{"cost_per_cubic_meter":85.25}}}),
    );
    let normal = run(&mut s, "material_takeoff", json!({}));
    assert!(normal.get("estimate").is_none());
    let priced = run(&mut s, "material_takeoff", json!({"estimate_by_volume":true}));
    assert_eq!(priced["materials"][0]["material"], "Priced concrete");
    assert_eq!(priced["materials"][0]["cost_per_cubic_meter"], 85.25);
    assert_eq!(priced["materials"][0]["estimated_cost"], 255.75);
    assert!(priced["materials"][1]["estimated_cost"].is_null());
    assert_eq!(priced["estimate"]["priced_subtotal"], 255.75);
    assert_eq!(priced["estimate"]["unpriced_materials"], 1);
    assert!((priced["estimate"]["unpriced_volume"].as_f64().unwrap() - 0.3).abs() < 1e-9);

    run(
        &mut s,
        "material_set",
        json!({"material":"Unpriced finish","values":{"identity":{"cost_per_cubic_meter":0.0}}}),
    );
    let priced = run(&mut s, "material_takeoff", json!({"estimate_by_volume":true}));
    assert_eq!(priced["materials"][1]["estimated_cost"], 0.0);
    assert_eq!(priced["estimate"]["unpriced_materials"], 0);
    assert_eq!(priced["estimate"]["priced_subtotal"], 255.75);
}
