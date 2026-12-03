//! Interference check: crossing and overlapping elements are listed, joined
//! and touching ones are not.

// Test helpers outside #[test] functions may fail loudly.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cc_engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Value {
    s.execute(command, args).unwrap_or_else(|e| panic!("{command}: {e:?}"))
}

fn wall(s: &mut Session, start: [f64; 2], end: [f64; 2]) -> u64 {
    let out = run(s, "wall_create", json!({"start": start, "end": end}));
    out["id"].as_u64().or_else(|| out["created"][0].as_u64()).unwrap_or_else(|| panic!("{out}"))
}

fn count(s: &mut Session, args: Value) -> u64 {
    run(s, "interference_check", args)["count"].as_u64().unwrap()
}

#[test]
fn a_closed_room_with_a_door_and_a_window_has_no_interference() {
    let mut s = Session::default();
    let out = run(&mut s, "wall_rectangle_create", json!({"corner": [0.0, 0.0], "opposite": [6.0, 4.0]}));
    let host = out["created"][0].as_u64().unwrap();
    run(&mut s, "door_create", json!({"wall": host, "offset": 1.5}));
    run(&mut s, "window_create", json!({"wall": host, "offset": 4.0}));
    let found = run(&mut s, "interference_check", json!({}));
    assert_eq!(found["count"], 0, "{found}");
}

#[test]
fn a_t_junction_is_joined_not_clashing() {
    let mut s = Session::default();
    wall(&mut s, [0.0, 0.0], [6.0, 0.0]);
    wall(&mut s, [3.0, 0.0], [3.0, 4.0]);
    assert_eq!(count(&mut s, json!({})), 0);
}

#[test]
fn duplicated_walls_clash_and_the_categories_filter_them() {
    let mut s = Session::default();
    let a = wall(&mut s, [0.0, 0.0], [6.0, 0.0]);
    let b = wall(&mut s, [2.0, 0.05], [8.0, 0.05]);
    let out = run(&mut s, "interference_check", json!({}));
    assert_eq!(out["count"], 1, "{out}");
    assert_eq!(out["interferences"][0]["a"]["id"], a);
    assert_eq!(out["interferences"][0]["b"]["id"], b);
    assert_eq!(count(&mut s, json!({"categories": ["wall"], "against": ["wall"]})), 1);
    assert_eq!(count(&mut s, json!({"categories": ["floor"]})), 0);
}

#[test]
fn bad_input_is_refused() {
    let mut s = Session::default();
    assert!(s.execute("interference_check", json!({"tolerance": -1.0})).is_err());
    assert!(s.execute("interference_check", json!({"categories": ["nothing"]})).is_err());
    assert!(s.execute("interference_check", json!({"level": 0})).is_err());
    let schedule = run(&mut s, "views_list", json!({"category": "schedule"}))[0]["id"].clone();
    assert!(s.execute("interference_check", json!({"view": schedule})).is_err());
}

#[test]
fn a_level_scope_keeps_clashes_that_cross_levels() {
    let mut s = Session::default();
    let mezzanine = run(&mut s, "level_create", json!({"name": "Mezzanine", "elevation": 1.0}));
    let unused = run(&mut s, "level_create", json!({"name": "Unmodeled", "elevation": 10.0}));
    let ground = run(&mut s, "levels_list", json!({}))[0]["id"].clone();
    run(&mut s, "wall_create", json!({"start": [0.0, 0.0], "end": [6.0, 0.0], "level": ground, "height": 4.0}));
    run(&mut s, "wall_create", json!({"start": [2.0, 0.05], "end": [8.0, 0.05], "level": mezzanine["id"]}));
    assert_eq!(count(&mut s, json!({"level": ground})), 1);
    assert_eq!(count(&mut s, json!({"level": "Mezzanine"})), 1);
    assert_eq!(count(&mut s, json!({"level": unused["id"]})), 0);
}

#[test]
fn view_visibility_excludes_hidden_categories_from_clashes() {
    let mut s = Session::default();
    wall(&mut s, [0.0, 0.0], [6.0, 0.0]);
    wall(&mut s, [2.0, 0.05], [8.0, 0.05]);
    let plan = run(&mut s, "views_list", json!({"category": "floor_plan"}))[0]["id"].clone();
    assert_eq!(count(&mut s, json!({"view": plan})), 1);
    run(&mut s, "view_graphics_set", json!({"view": plan, "category": "wall", "visible": false}));
    assert_eq!(count(&mut s, json!({"view": plan})), 0);
    assert_eq!(count(&mut s, json!({})), 1);
}
