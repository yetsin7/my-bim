//! The pinned Guanacaste 3D shelf in the component library.

use crate::library::Entry;
use crate::{i18n::tr, t};
use cc_engine::{EngineError, Result, Session, commands::io::ComponentLoad};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SITE: &str = "https://github.com/yetsin7/guanacaste-3d";
const REVISION: &str = "8691bd4c42fe726cc4b0b4cbfd3d27535f1090dd";
const MAX_DOWNLOAD: u64 = 64 << 20;

const FAMILIES: &[(&str, &str, &str)] = &[
    ("anthurium", "lib-guanacaste-anthurium", "plant"),
    ("calathea", "lib-guanacaste-calathea", "plant"),
    ("coupe-car-silver", "lib-guanacaste-coupe", "vehicle"),
    ("fern", "lib-guanacaste-fern", "plant"),
    ("grass-tuft", "lib-guanacaste-grass", "plant"),
    ("island-tree-a", "lib-guanacaste-island-a", "plant"),
    ("island-tree-b", "lib-guanacaste-island-b", "plant"),
    ("jacaranda-tree", "lib-guanacaste-jacaranda", "plant"),
    ("pachira", "lib-guanacaste-pachira", "plant"),
    ("rock-flat", "lib-guanacaste-rock-flat", "rock"),
    ("rock-large", "lib-guanacaste-rock-large", "rock"),
    ("rock-medium", "lib-guanacaste-rock-medium", "rock"),
    ("rock-small", "lib-guanacaste-rock-small", "rock"),
    ("searsia", "lib-guanacaste-searsia", "plant"),
    ("sedan-car", "lib-guanacaste-sedan", "vehicle"),
    ("shrub-dense-a", "lib-guanacaste-shrub-a", "plant"),
    ("shrub-dense-b", "lib-guanacaste-shrub-b", "plant"),
    ("small-tree", "lib-guanacaste-small-tree", "plant"),
];

pub fn entries() -> Vec<Entry> {
    FAMILIES
        .iter()
        .map(|(id, label, kind)| {
            let name = tr(label);
            Entry {
                path: PathBuf::from(id),
                component: name.clone(),
                kind: format!("lib-guanacaste-kind-{kind}"),
                author: t!("lib-source-guanacaste"),
                types: vec![(name, String::new())],
                ..Default::default()
            }
        })
        .collect()
}

fn cache_path(id: &str) -> Option<PathBuf> {
    let dir = crate::recovery::data_dir()?.join("guanacaste-3d").join(REVISION);
    Some(dir.join(format!("{id}.g3df")))
}

pub fn cached(key: &Path) -> Option<PathBuf> {
    let id = key.to_str().filter(|key| FAMILIES.iter().any(|(id, _, _)| id == key))?;
    cache_path(id).filter(|p| p.is_file())
}

/// Heavy scanned trees get a thumbnail when selected. Cached thumbnails
/// still show in the grid without reloading the source mesh.
pub fn thumbnail_file(key: &Path, selected: bool) -> Option<PathBuf> {
    let path = cached(key)?;
    if selected
        || std::fs::metadata(&path).ok()?.len() <= 8 << 20
        || crate::thumbnails::component_file(&path).is_some_and(|p| p.is_file())
    {
        Some(path)
    } else {
        None
    }
}

fn download_error(detail: impl std::fmt::Display) -> EngineError {
    EngineError::io(t!("err-guanacaste-download", "detail" => detail.to_string()))
}

/// Run the same local family-load command for a cached or newly fetched file.
pub fn load(session: &mut Session, key: &Path) -> Result<serde_json::Value> {
    let Some(id) = key.to_str().filter(|key| FAMILIES.iter().any(|(id, _, _)| id == key)) else {
        return Err(EngineError::rejected(t!("err-guanacaste-family")));
    };
    let path = cache_path(id).ok_or_else(|| download_error(t!("err-guanacaste-cache")))?;
    if path.is_file() {
        return session.run(ComponentLoad { path });
    }
    if cfg!(test) || crate::update::disabled_by_env() {
        return Err(download_error(t!("err-guanacaste-offline")));
    }

    let url = format!(
        "https://raw.githubusercontent.com/yetsin7/guanacaste-3d/{REVISION}/src/Guanacaste3D.Desktop/resources/families/{id}.g3df"
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(std::time::Duration::from_secs(300)))
        .build()
        .into();
    let mut response = agent.get(&url).call().map_err(download_error)?;
    let bytes = response.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(download_error)?;

    let dir = path.parent().ok_or_else(|| download_error(t!("err-guanacaste-cache")))?;
    std::fs::create_dir_all(dir)?;
    let staged = dir.join(format!(".{id}.{}.g3df", cc_core::Uid::generate()));
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&staged)?;
    // Only a successfully parsed family is kept. A concurrent load may have completed first.
    let written = file.write_all(&bytes);
    drop(file);
    let result = written.map_err(EngineError::from).and_then(|()| session.run(ComponentLoad { path: staged.clone() }));
    if result.is_ok() && std::fs::rename(&staged, &path).is_ok() {
        return result;
    }
    let _ = std::fs::remove_file(&staged);
    result
}
