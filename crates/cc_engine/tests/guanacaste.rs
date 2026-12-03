use cc_core::{ComponentShape, ElementTypeId, TypeData, is_project_path};
use cc_engine::{FileAccess, Grants, Session};
use serde_json::{Value, json};
use std::path::PathBuf;

const ROCK: &[u8] = include_bytes!("../../../assets/guanacaste/fixtures/rock-small.g3df");
const ALBEDO: &[u8] = include_bytes!("../../../assets/guanacaste/textures/concrete046.jpg");

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-guanacaste-{}", cc_core::Uid::generate()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(s: &mut Session, command: &str, args: Value) -> Value {
    s.execute(command, args).unwrap_or_else(|e| panic!("{command}: {e}"))
}

#[test]
fn guanacaste_rock_places_and_survives_both_project_extensions() {
    let dir = scratch();
    let source = dir.join("rock.G3DF");
    std::fs::write(&source, ROCK).unwrap();
    let mut s = Session::default();
    let load = run(&mut s, "component_load", json!({ "path": source }));
    let type_id = load["types"][0].as_u64().unwrap();
    assert_eq!(load["faces"], 528);
    let ty = s.project().element_type(ElementTypeId(type_id)).unwrap();
    let TypeData::Component { def, .. } = &ty.data else { panic!("expected component") };
    assert_eq!(def.items.len(), 1);
    assert!(matches!(&def.items[0].shape, ComponentShape::Mesh { faces, .. } if faces.len() == 528));

    let first = run(&mut s, "component_place", json!({ "type": type_id, "position": [3.0, 4.0] }));
    assert!(first["id"].is_u64());
    assert!(s.geometry().bounds().is_some());
    std::fs::remove_file(&source).unwrap();
    let mut legacy_bytes = None;
    for ext in ["ccad", "misp"] {
        let path = dir.join(format!("landscape.{ext}"));
        assert!(is_project_path(&path));
        run(&mut s, "project_save", json!({ "path": path }));
        let bytes = std::fs::read(&path).unwrap();
        if let Some(legacy) = legacy_bytes.replace(bytes.clone()) {
            assert_eq!(legacy, bytes, "the filename leaves the project payload unchanged");
        }
        let mut opened = Session::default();
        run(&mut opened, "project_open", json!({ "path": path }));
        assert!(opened.project().element_type(ElementTypeId(type_id)).is_some());
        assert!(opened.geometry().bounds().is_some());
    }
    assert!(is_project_path(&dir.join("landscape.MISP")));
    assert!(!is_project_path(&dir.join("landscape.misp.bak")));
}

#[test]
fn guanacaste_corrupt_family_does_not_change_the_project() {
    let dir = scratch();
    let source = dir.join("damaged.g3df");
    let mut bad = ROCK.to_vec();
    bad[49] ^= 1;
    std::fs::write(&source, bad).unwrap();
    let mut s = Session::default();
    let before = (s.project().types.len(), s.project().materials.len(), s.doc.undo_depth());
    assert!(s.execute("component_load", json!({ "path": source })).is_err());
    assert_eq!((s.project().types.len(), s.project().materials.len(), s.doc.undo_depth()), before);
}

#[test]
fn guanacaste_catalog_has_embedded_maps_and_is_one_undo_step() {
    let mut s = Session::default();
    let before = s.doc.undo_depth();
    let catalog = run(&mut s, "material_guanacaste_load", json!({}));
    assert_eq!(catalog["added"], 33);
    let texture_name = "Concreto visto liso · Guanacaste 3D";
    let texture = s.project().material(texture_name).unwrap().appearance.texture.as_ref().unwrap();
    assert_eq!((texture.width, texture.height), (2.4, 2.4));
    assert!(texture.image_ok());
    assert_eq!(s.doc.undo_depth(), before + 1);
    let again = run(&mut s, "material_guanacaste_load", json!({}));
    assert_eq!(again["added"], 0);
    assert_eq!(s.doc.undo_depth(), before + 1);
    s.undo_to(before);
    assert!(s.project().material(texture_name).is_none());
}

#[test]
fn guanacaste_material_package_embeds_albedo_and_keeps_metadata() {
    let dir = scratch();
    std::fs::create_dir(dir.join("maps")).unwrap();
    let albedo = dir.join("maps/concrete.jpg");
    std::fs::write(&albedo, ALBEDO).unwrap();
    let manifest = dir.join("materia.g3dm");
    let package = json!({
        "version": 1, "name": "Concreto de prueba", "albedo": "maps\\concrete.jpg",
        "textureSize": 0.4, "roughness": 0.26, "category": "Concreto",
        "author": "Equipo", "license": "CC0", "tags": ["interior"]
    });
    std::fs::write(&manifest, package.to_string()).unwrap();
    let mut s = Session::default();
    let out = run(&mut s, "material_guanacaste_import", json!({ "path": manifest }));
    let name = out["name"].as_str().unwrap();
    let m = s.project().material(name).unwrap();
    assert_eq!(m.appearance.finish, cc_core::material::Finish::Glossy);
    assert_eq!(m.identity.keywords, "Concreto, interior");
    assert_eq!(m.identity.comments, "Equipo · CC0");
    let texture = m.appearance.texture.as_ref().unwrap();
    assert_eq!((texture.width, texture.height), (0.4, 0.4));
    assert_eq!(texture.image.data, ALBEDO);
    std::fs::remove_file(albedo).unwrap();
    let saved = dir.join("material.misp");
    run(&mut s, "project_save", json!({ "path": saved }));
    assert!(Session::open(&saved).unwrap().0.project().material(name).unwrap().appearance.texture.is_some());
}

#[test]
fn guanacaste_material_package_rejects_external_paths_and_respects_file_scope() {
    let dir = scratch();
    let inner = dir.join("inside");
    std::fs::create_dir(&inner).unwrap();
    std::fs::write(dir.join("outside.jpg"), ALBEDO).unwrap();
    std::fs::write(inner.join("local.jpg"), ALBEDO).unwrap();
    let manifest = inner.join("material.g3dm");
    let mut s = Session::default();
    let before = s.doc.undo_depth();
    for relative in ["../outside.jpg", "/etc/passwd", "C:\\outside.jpg"] {
        let package = json!({ "version": 1, "name": "Outside", "albedo": relative });
        std::fs::write(&manifest, package.to_string()).unwrap();
        assert!(s.execute("material_guanacaste_import", json!({ "path": manifest })).is_err());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("outside.jpg"), inner.join("symlink.jpg")).unwrap();
        let package = json!({ "version": 1, "name": "Outside", "albedo": "symlink.jpg" });
        std::fs::write(&manifest, package.to_string()).unwrap();
        assert!(s.execute("material_guanacaste_import", json!({ "path": manifest })).is_err());
    }
    let package = json!({ "version": 1, "name": "Scoped", "albedo": "local.jpg" });
    std::fs::write(&manifest, package.to_string()).unwrap();
    let mut grants = Grants::new();
    grants.grant_read(&manifest).unwrap();
    let result = s.with_files(FileAccess::Granted(grants), |s| {
        s.execute("material_guanacaste_import", json!({ "path": manifest }))
    });
    assert!(result.is_err());
    assert_eq!(s.doc.undo_depth(), before);
}

#[test]
fn guanacaste_mesh_family_types_resize_actual_geometry_and_round_trip() {
    let dir = scratch();
    let source = dir.join("resizable.g3df");
    std::fs::write(&source, ROCK).unwrap();
    let mut s = Session::default();
    let root = run(&mut s, "component_load", json!({"path":source}))["types"][0].as_u64().unwrap();
    let first = run(&mut s, "component_type_preview", json!({"type":root}));
    assert_eq!(first["envelope"], true);
    let width = first["size"][0].as_f64().unwrap();
    let height = first["size"][2].as_f64().unwrap();
    let sibling =
        run(&mut s, "component_type_edit", json!({"type":root,"create":true,"name":"Rock XL"}))["id"].as_u64().unwrap();

    let dimensions = run(&mut s, "component_mesh_dimensions", json!({"type":root}));
    let w = dimensions["parameters"][0].as_str().unwrap();
    let h = dimensions["parameters"][2].as_str().unwrap();
    let depth = s.doc.undo_depth();
    let rejected = s.execute("component_type_edit", json!({"type":sibling,"values":{(w):0.0}}));
    assert!(rejected.is_err());
    assert_eq!(s.doc.undo_depth(), depth);
    run(&mut s, "component_type_edit", json!({"type":sibling,"values":{(w):width * 2.0,(h):height * 1.5}}));
    run(&mut s, "component_param_set", json!({"type":root,"name":w,"rename":"RockWidth"}));

    let get_geometry = |s: &Session, id| {
        let ty = s.project().element_type(ElementTypeId(id)).unwrap();
        let TypeData::Component { def, .. } = &ty.data else { panic!("expected component") };
        assert_eq!(def.mesh_sizing.as_ref().unwrap().parameters[0].as_deref(), Some("RockWidth"));
        let (parts, errors) = def.resolve(&Default::default());
        assert!(errors.is_empty());
        let [part] = parts.as_slice() else { panic!("expected one piece") };
        (part.faces.clone(), part.z1 - part.z0)
    };
    let (plain, plain_height) = get_geometry(&s, root);
    let (large, large_height) = get_geometry(&s, sibling);
    assert!((plain_height - height).abs() < 1e-9);
    assert!((large_height - height * 1.5).abs() < 1e-9);
    for (a, b) in plain.iter().flatten().zip(large.iter().flatten()) {
        assert!((b.x - a.x * 2.0).abs() < 1e-9);
        assert!((b.y - a.y).abs() < 1e-9);
        assert!((b.z - a.z * 1.5).abs() < 1e-9);
    }
    let placed = run(&mut s, "component_place", json!({"type":sibling,"position":[4,2]}))["id"].clone();
    run(&mut s, "component_param_set", json!({"type":sibling,"name":"RockWidth","instance":true}));
    let invalid = s.execute("element_set", json!({"id":placed,"params":{"overrides":{"RockWidth":-1.0}}}));
    assert!(invalid.is_err(), "the properties panel cannot set a negative mesh width");
    let project = dir.join("resizable.misp");
    run(&mut s, "project_save", json!({"path":project}));
    let mut opened = Session::default();
    run(&mut opened, "project_open", json!({"path":project}));
    assert_eq!(get_geometry(&opened, sibling), (large, large_height));
    let preview = run(&mut opened, "component_type_preview", json!({"type":sibling}));
    assert!((preview["size"][0].as_f64().unwrap() - width * 2.0).abs() < 1e-9);
    assert!((preview["size"][2].as_f64().unwrap() - height * 1.5).abs() < 1e-9);
}
