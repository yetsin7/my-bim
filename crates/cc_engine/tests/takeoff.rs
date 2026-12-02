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
