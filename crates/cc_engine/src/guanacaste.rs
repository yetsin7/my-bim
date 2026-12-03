//! Fixed mesh import from Guanacaste 3D family containers.

use crate::error::{EngineError, Result};
use crate::import_material::{ImportedMaterial, UvScale, texture_image, textured, to_srgb};
use crate::skp::{Converted, SkpType};
use crate::t;
use cc_core::material::{Finish, MAX_TEXTURE_BYTES, MAX_TEXTURE_SIZE, MIN_TEXTURE_SIZE, MaterialClass};
use cc_core::raster::{RasterFormat, RasterImage, base64_decode};
use cc_core::{ComponentDef, ComponentItem, ComponentShape, Material, Project};
use flate2::bufread::GzDecoder;
use glam::{DVec2, DVec3};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const HEADER_SIZE: usize = 81;
const MAX_PAYLOAD: usize = 128 << 20;
const MAX_TRIANGLES: usize = 1_500_000;
const MAX_VERTICES: usize = 1 << 20;
const NO_TEXTURE: u8 = 255;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Family<'a> {
    #[serde(borrow)]
    name: Cow<'a, str>,
    schema_version: u32,
    #[serde(borrow)]
    mesh: Option<Mesh<'a>>,
}

// The .NET writer may JSON-escape '+' inside packed base64 strings.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Mesh<'a> {
    #[serde(borrow)]
    positions: Cow<'a, str>,
    #[serde(borrow)]
    indices: Cow<'a, str>,
    #[serde(borrow)]
    kinds: Cow<'a, str>,
    #[serde(borrow)]
    uvs: Option<Cow<'a, str>>,
    #[serde(borrow)]
    triangle_textures: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    textures: Vec<Texture<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Texture<'a> {
    name: String,
    width: u32,
    height: u32,
    #[serde(borrow)]
    rgba: Cow<'a, str>,
}

fn invalid() -> EngineError {
    EngineError::rejected(t!("err-guanacaste-family"))
}

fn array<const N: usize>(text: &str, max: usize, what: impl Fn([u8; N]) -> bool) -> Result<Vec<[u8; N]>> {
    if text.len() > (N * max).div_ceil(3) * 4 {
        return Err(invalid());
    }
    let bytes = base64_decode(text).ok_or_else(invalid)?;
    let (chunks, tail) = bytes.as_chunks::<N>();
    if !tail.is_empty() || chunks.len() > max || !chunks.iter().copied().all(what) {
        return Err(invalid());
    }
    Ok(chunks.to_vec())
}

fn numbers<const N: usize, const M: usize>(bytes: [u8; N]) -> [f64; M] {
    let (values, _) = bytes.as_chunks::<4>();
    std::array::from_fn(|i| f64::from(f32::from_le_bytes(values[i])))
}

fn payload(path: &Path) -> Result<(u32, Vec<u8>)> {
    let mut file = File::open(path)?;
    let mut header = [0; HEADER_SIZE];
    file.read_exact(&mut header)?;
    if &header[..13] != b"G3DNATV1\x01\x00\x00\x00\x02" {
        return Err(invalid());
    }
    let schema = u32::from_le_bytes(header[13..17].try_into().map_err(|_| invalid())?);
    let (size, zipped) = (
        u64::from_le_bytes(header[33..41].try_into().map_err(|_| invalid())?),
        u64::from_le_bytes(header[41..49].try_into().map_err(|_| invalid())?),
    );
    if size == 0
        || size > MAX_PAYLOAD as u64
        || zipped > MAX_PAYLOAD as u64
        || file.metadata()?.len() != HEADER_SIZE as u64 + zipped
    {
        return Err(invalid());
    }
    let mut packed = Vec::new();
    file.take(zipped + 1).read_to_end(&mut packed)?;
    let mut reader = GzDecoder::new(packed.as_slice());
    let mut contents = Vec::new();
    reader.by_ref().take(size + 1).read_to_end(&mut contents).map_err(|_| invalid())?;
    if contents.len() as u64 != size || !reader.get_ref().is_empty() || Sha256::digest(&contents)[..] != header[49..81]
    {
        return Err(invalid());
    }
    Ok((schema, contents))
}

#[derive(Default)]
struct Faces {
    ids: HashMap<usize, u32>,
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<u32>>,
    uv_scale: UvScale,
}

impl Faces {
    fn add(&mut self, indices: [usize; 3], points: [DVec3; 3], uvs: Option<[DVec2; 3]>) {
        if (points[1] - points[0]).cross(points[2] - points[0]).length_squared() <= 1e-18 {
            return;
        }
        let face = indices.into_iter().zip(points).map(|(source, point)| {
            *self.ids.entry(source).or_insert_with(|| {
                let next = self.vertices.len() as u32;
                self.vertices.push(point.to_array());
                next
            })
        });
        self.faces.push(face.collect());
        if let Some(uvs) = uvs {
            self.uv_scale.add(points, uvs);
        }
    }
}

impl Texture<'_> {
    fn image(&self) -> Result<RasterImage> {
        if !(1..=2048).contains(&self.width) || !(1..=2048).contains(&self.height) {
            return Err(invalid());
        }
        let size = self.width as usize * self.height as usize * 4;
        if self.rgba.len() != size.div_ceil(3) * 4 {
            return Err(invalid());
        }
        let pixels = base64_decode(&self.rgba).filter(|p| p.len() == size).ok_or_else(invalid)?;
        let mut data = Vec::new();
        PngEncoder::new(&mut data)
            .write_image(&pixels, self.width, self.height, ExtendedColorType::Rgba8)
            .map_err(|_| invalid())?;
        Ok(RasterImage { format: RasterFormat::Png, width: self.width, height: self.height, data })
    }
}

fn kind_style(kind: u8) -> (&'static str, [u8; 3]) {
    let (name, linear) = match kind {
        2 => ("Glass", [0.50, 0.68, 0.75]),
        7 => ("Foliage", [0.085, 0.17, 0.045]),
        8 => ("Bark", [0.20, 0.16, 0.12]),
        11 => ("Leaf", [0.10, 0.20, 0.045]),
        13 => ("Metal", [0.62, 0.62, 0.63]),
        34 => ("Car paint", [0.018, 0.024, 0.045]),
        35 => ("Silver paint", [0.72, 0.73, 0.74]),
        36 => ("Rubber", [0.025; 3]),
        38 => ("Tinted glass", [0.006, 0.008, 0.010]),
        40 => ("Rock", [0.34, 0.32, 0.29]),
        _ => ("Surface", [0.47, 0.46, 0.43]),
    };
    (name, linear.map(to_srgb))
}

pub(crate) fn load(path: &Path) -> Result<Converted> {
    let (schema, contents) = payload(path)?;
    let family: Family<'_> = serde_json::from_slice(&contents).map_err(|_| invalid())?;
    if schema != family.schema_version || schema != 1 || family.name.trim().is_empty() {
        return Err(invalid());
    }
    let mesh = family.mesh.ok_or_else(|| EngineError::rejected(t!("err-guanacaste-no-mesh")))?;
    let points: Vec<DVec3> =
        array::<12>(&mesh.positions, MAX_VERTICES, |b| numbers::<12, 3>(b).into_iter().all(|v| v.abs() <= 1e6))?
            .into_iter()
            .map(|b| DVec3::from_array(numbers(b)))
            .collect();
    let triangles = array::<12>(&mesh.indices, MAX_TRIANGLES, |_| true)?;
    let kinds = array::<1>(&mesh.kinds, MAX_TRIANGLES, |_| true)?;
    let texture_ids = mesh.triangle_textures.as_deref().map(|s| array::<1>(s, MAX_TRIANGLES, |_| true)).transpose()?;
    let uvs: Option<Vec<DVec2>> = mesh
        .uvs
        .as_deref()
        .map(|s| {
            array::<8>(s, MAX_VERTICES, |b| numbers::<8, 2>(b).into_iter().all(f64::is_finite))
                .map(|data| data.into_iter().map(|b| DVec2::from_array(numbers(b))).collect())
        })
        .transpose()?;
    if mesh.textures.len() > 16
        || triangles.is_empty()
        || kinds.len() != triangles.len()
        || texture_ids.is_some() != uvs.is_some()
        || uvs.as_ref().is_some_and(|a| a.len() != points.len())
        || texture_ids.as_ref().is_some_and(|a| a.len() != triangles.len())
    {
        return Err(invalid());
    }
    let mut groups = BTreeMap::<(Option<usize>, u8), Faces>::new();
    for (i, (triangle, [kind])) in triangles.into_iter().zip(kinds).enumerate() {
        let (a, b, c) = indices(triangle);
        if a >= points.len() || b >= points.len() || c >= points.len() {
            return Err(invalid());
        }
        let texture = texture_ids.as_ref().map_or(NO_TEXTURE, |ts| ts[i][0]);
        if texture != NO_TEXTURE && usize::from(texture) >= mesh.textures.len() {
            return Err(invalid());
        }
        let key = if texture == NO_TEXTURE { (None, kind) } else { (Some(usize::from(texture)), 0) };
        let uv = uvs.as_ref().map(|uv| [uv[a], uv[b], uv[c]]);
        groups.entry(key).or_default().add([a, b, c], [points[a], points[b], points[c]], uv);
    }
    let mut materials = Vec::new();
    let mut items = Vec::new();
    let mut count = 0;
    for ((texture, kind), faces) in groups {
        if faces.faces.is_empty() {
            continue;
        }
        let material = if let Some(i) = texture {
            let source = &mesh.textures[i];
            let name = format!("Guanacaste 3D · {} · {} ({})", family.name, source.name, i + 1);
            textured(name, [1.0; 3], 1.0, Some(source.image()?), faces.uv_scale.repeat())
        } else {
            let (label, color) = kind_style(kind);
            let name = format!("Guanacaste 3D · {label} {kind}");
            ImportedMaterial { name, color, opacity: 1.0, texture: None }
        };
        count += faces.faces.len();
        items.push(ComponentItem {
            name: material.name.clone(),
            material: material.name.clone(),
            shape: ComponentShape::Mesh { vertices: faces.vertices.into(), faces: faces.faces.into() },
            in_plan: true,
            void: false,
            plan_only: false,
            detail: Default::default(),
        });
        materials.push(material);
    }
    if items.is_empty() {
        return Err(invalid());
    }
    let types =
        vec![SkpType { name: family.name.trim().to_string(), def: ComponentDef { items, ..Default::default() } }];
    Ok(Converted { types, materials, faces: count, ..Default::default() })
}

fn indices(bytes: [u8; 12]) -> (usize, usize, usize) {
    let [a, b, c, d, e, f, g, h, i, j, k, l] = bytes;
    (
        u32::from_le_bytes([a, b, c, d]) as usize,
        u32::from_le_bytes([e, f, g, h]) as usize,
        u32::from_le_bytes([i, j, k, l]) as usize,
    )
}

#[derive(Deserialize)]
struct Preset {
    id: String,
    name: String,
    cls: MaterialClass,
    color: Option<[f64; 3]>,
    roughness: f64,
    texture: Option<String>,
    repeat: Option<f64>,
}

const MATERIALS: &str = include_str!("../../../assets/guanacaste/materials.json");

fn texture_bytes(key: &str) -> Option<&'static [u8]> {
    macro_rules! maps {
        ($($key:literal),* $(,)?) => {
            match key {
                $($key => Some(include_bytes!(concat!("../../../assets/guanacaste/textures/", $key, ".jpg"))),)*
                _ => None,
            }
        };
    }
    maps!(
        "bricks105",
        "bricks113a",
        "concrete034",
        "concrete046",
        "fabric085",
        "ground108",
        "marble012",
        "plaster001",
        "tiles107",
        "tiles141",
        "wood051",
        "wood092",
        "wood096",
    )
}

/// New materials from the pinned Guanacaste catalog, with embedded color maps.
pub(crate) fn missing_materials(project: &Project) -> Result<Vec<Material>> {
    let presets: Vec<Preset> =
        serde_json::from_str(MATERIALS).map_err(|_| EngineError::rejected(t!("err-guanacaste-materials")))?;
    let mut additions = Vec::new();
    for p in presets {
        let model = format!("Guanacaste 3D/{}", p.id);
        let name = format!("{} · Guanacaste 3D", p.name);
        if project.material(&name).is_some() || project.materials.iter().any(|m| m.identity.model == model) {
            continue;
        }
        let color = p.color.unwrap_or([1.0; 3]);
        let mut material = if let Some(texture) = &p.texture {
            let image = texture_bytes(texture)
                .and_then(|bytes| texture_image(bytes.to_vec()))
                .ok_or_else(|| EngineError::rejected(t!("err-guanacaste-materials")))?;
            let repeat = p.repeat.map(|r| (r, r));
            textured(name, color, 1.0, Some(image), repeat).to_material()
        } else {
            Material::new(name, color.map(to_srgb))
        };
        material.identity.class = p.cls;
        material.identity.model = model;
        material.identity.keywords = "Guanacaste 3D".into();
        material.identity.url = "https://github.com/yetsin7/guanacaste-3d".into();
        material.appearance.finish = finish(p.roughness);
        additions.push(material);
    }
    Ok(additions)
}

fn finish(roughness: f64) -> Finish {
    match roughness {
        r if r < 0.18 => Finish::Polished,
        r if r < 0.38 => Finish::Glossy,
        r if r < 0.68 => Finish::Satin,
        _ => Finish::Matte,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MaterialPackage {
    version: u32,
    name: String,
    albedo: String,
    roughness: Option<f64>,
    texture_size: Option<f64>,
    #[serde(default)]
    category: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    tags: Vec<String>,
}

fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(EngineError::rejected(t!("err-image-too-large")));
    }
    Ok(bytes)
}

/// Embed the package's color map and real-world repeat into a project material.
pub(crate) fn load_material(s: &crate::Session, path: &Path) -> Result<Material> {
    use std::path::Component;
    let invalid = || EngineError::rejected(t!("err-guanacaste-package"));
    let unsafe_path = || EngineError::rejected(t!("err-guanacaste-albedo-path"));
    s.require_read("path", path)?;
    let manifest = path.canonicalize()?;
    let root = manifest.parent().ok_or_else(unsafe_path)?;
    let data = read_bounded(&manifest, 1 << 20)?;
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data);
    let package: MaterialPackage = serde_json::from_slice(data).map_err(|_| invalid())?;
    let repeat = package.texture_size.unwrap_or(1.0);
    let roughness = package.roughness.unwrap_or(0.8);
    if package.version != 1
        || package.name.trim().is_empty()
        || !(0.02..=1.0).contains(&roughness)
        || !(MIN_TEXTURE_SIZE..=MAX_TEXTURE_SIZE).contains(&repeat)
    {
        return Err(invalid());
    }
    // Both separators appear in packages authored on Windows.
    let path_text = package.albedo.replace('\\', "/");
    let relative = Path::new(&path_text);
    if path_text.is_empty()
        || path_text.contains(':')
        || relative.components().any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(unsafe_path());
    }
    let image = root.join(relative).canonicalize()?;
    if !image.starts_with(root) {
        return Err(unsafe_path());
    }
    s.require_read("albedo", &image)?;
    let bytes = read_bounded(&image, MAX_TEXTURE_BYTES)?;
    let image = texture_image(bytes).ok_or_else(|| EngineError::rejected(t!("err-guanacaste-albedo")))?;
    let mut material =
        textured(package.name.trim().into(), [1.0; 3], 1.0, Some(image), Some((repeat, repeat))).to_material();
    material.appearance.finish = finish(roughness);
    material.identity.description = package.description;
    material.identity.comments = [package.author, package.license]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    material.identity.keywords = std::iter::once(package.category)
        .chain(package.tags)
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    Ok(material)
}
