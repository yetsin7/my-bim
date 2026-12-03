//! Model estimate: unit prices, quantities and review scope.

#![allow(clippy::unwrap_used, clippy::panic)]
use cc_engine::Session;
use serde_json::{Value, json};

fn run(session: &mut Session, name: &str, args: Value) -> Value {
    session.execute(name, args).unwrap_or_else(|err| panic!("{name}: {err}"))
}

#[test]
fn estimate_counts_instances_by_type_and_does_not_hide_missing_prices() {
    let mut s = Session::default();
    let ty = s.project().default_type(cc_core::Category::Wall).unwrap().0;
    let other = run(&mut s, "type_duplicate", json!({"type":ty,"name":"Unpriced wall"}))["id"].clone();
    let levels: Vec<_> = s.project().levels.iter().map(|l| l.id.0).collect();
    run(&mut s, "type_set", json!({"type":ty, "name":"Priced wall","info":{"cost":12.345}}));
    run(&mut s, "wall_create", json!({"type":ty,"start":[0,0],"end":[3,0],"level":levels[0]}));
    run(&mut s, "wall_create", json!({"type":ty,"start":[0,2],"end":[6,2],"level":levels[1]}));
    run(&mut s, "wall_create", json!({"type":other,"start":[0,4],"end":[4,4],"level":levels[0]}));

    let report = run(&mut s, "model_cost_estimate", json!({}));
    assert_eq!(report["priced_subtotal"], 24.70);
    assert_eq!(report["unpriced_elements"], 1);
    assert_eq!(report["rows"][0]["quantity"], 2);
    assert_eq!(report["rows"][0]["unit_price"], 12.35);
    assert!(report["rows"][1]["subtotal"].is_null());

    let level = run(&mut s, "model_cost_estimate", json!({"level":levels[1],"categories":["wall"]}));
    assert_eq!(level["priced_subtotal"], 12.35);
    assert_eq!(level["unpriced_elements"], 0);
    assert_eq!(level["rows"].as_array().unwrap().len(), 1);

    run(&mut s, "type_set", json!({"type":other,"info":{"cost":0}}));
    let report = run(&mut s, "model_cost_estimate", json!({}));
    assert_eq!(report["unpriced_elements"], 0);
    assert_eq!(report["rows"][1]["subtotal"], 0.0);
}
