//! Рельеф, дороги, вода и 60 тысяч предметов из запечённых GLB.
use crate::Baked;
use bevy::{asset::UntypedHandle, camera::visibility::{NoCpuCulling, VisibilityRange}, gltf::{GltfAssetLabel, GltfLoaderSettings}, light::NotShadowCaster, mesh::{MeshAttributeCompressionFlags, MeshCompressionArgs}, prelude::*};
use serde::Deserialize;
use sputnik_core::data::{Kind, Place};
use std::collections::HashMap;

pub struct PropsPlugin;
impl Plugin for PropsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wanted>().add_systems(Startup, (land, props)).add_systems(Update, paint_land);
    }
}

/// Всё, что попросили загрузить: по нему видно, что мир готов.
#[derive(Resource, Default)]
pub struct Wanted(pub Vec<UntypedHandle>);

/// Последние метры ступени она растворяется в следующую.
const FADE: f32 = 16.0;

#[derive(Deserialize)]
struct Model {
    file: String,
    /// Из чего состоит каждая ступень: "prop" или "pic:картинка", в порядке частей GLB.
    parts: Vec<Vec<String>>,
}

/// Матовая поверхность без блеска: ближе всего к материалу нынешней игры.
pub fn matte(base_color: Color) -> StandardMaterial {
    StandardMaterial { base_color, perceptual_roughness: 1.0, reflectance: 0.1, cull_mode: None, double_sided: true, ..default() }
}

fn land(mut commands: Commands, server: Res<AssetServer>, mut wanted: ResMut<Wanted>) {
    for f in ["terrain", "roads", "water", "bridges", "far"] {
        // место у карты не сжимается: у соседних плиток разное округление, на стыках были бы щели
        let args = MeshCompressionArgs { compress_attributes: MeshAttributeCompressionFlags::all() - MeshAttributeCompressionFlags::COMPRESS_POSITION, ..MeshCompressionArgs::regular() };
        let h: Handle<WorldAsset> = server.load_builder().with_settings(move |s: &mut GltfLoaderSettings| s.mesh_compression = Some(args.clone())).load(GltfAssetLabel::Scene(0).from_asset(format!("world/{f}.glb")));
        wanted.0.push(h.clone().untyped());
        commands.spawn((Name::new(f), WorldAssetRoot(h)));
    }
}

/// В GLB у дорог и воды нет материала, его место займут свои шейдеры. Пока ровный цвет.
fn paint_land(
    new: Query<(Entity, &ChildOf), Added<Mesh3d>>,
    names: Query<&Name>,
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cache: Local<HashMap<&'static str, Handle<StandardMaterial>>>,
) {
    let looks = [
        ("asphalt", Color::srgb(0.36, 0.34, 0.36)),
        ("side", Color::srgb(0.56, 0.46, 0.38)),
        ("river", Color::srgb(0.22, 0.52, 0.54)),
        ("lake", Color::srgb(0.20, 0.46, 0.50)),
        ("falls", Color::srgb(0.85, 0.90, 0.93)),
    ];
    // земля, вода и даль теней не бросают, как в игре: иначе вся карта рисуется ещё дважды
    let flat = ["tile", "asphalt", "side", "river", "lake", "falls", "far"];
    for (e, parent) in &new {
        let Ok(name) = names.get(parent.parent()) else { continue };
        if flat.iter().any(|k| name.starts_with(k)) {
            commands.entity(e).insert(NotShadowCaster);
        }
        let Some((key, color)) = looks.into_iter().find(|(k, _)| name.starts_with(k)) else { continue };
        let m = cache.entry(key).or_insert_with(|| materials.add(matte(color)));
        commands.entity(e).insert(MeshMaterial3d(m.clone()));
    }
}

/// (ступень, от, до) в метрах. У деревьев правила из world.js: основная модель до 150 м, дальше вдвое легче.
/// Портретов ещё нет, поэтому вторая ступень тянется дальше, чем в игре.
fn ranges(kind: &Kind, lods: usize) -> Vec<(usize, f32, f32)> {
    let [a, b, c] = kind.lod;
    match (kind.cls.as_str(), lods) {
        // сухая сосна и лиственница с лентами: облегчённых копий у них нет
        ("tree", 1) => vec![(0, 0.0, 1200.0)],
        ("tree", _) => vec![(1, 0.0, 150.0), (2, 150.0, 1200.0)],
        ("big", _) => vec![(0, 0.0, a), (1, a, b), (2, b, 5000.0)],
        _ => vec![(0, 0.0, a), (1, a, b), (2, b, c)],
    }
}

fn transform(p: &Place) -> Transform {
    Transform { translation: p.pos.into(), rotation: Quat::from_rotation_y(p.yaw) * Quat::from_rotation_z(p.pitch), scale: p.scale.into() }
}

fn props(mut commands: Commands, server: Res<AssetServer>, world: Res<Baked>, mut materials: ResMut<Assets<StandardMaterial>>, mut wanted: ResMut<Wanted>) {
    let centre = Vec3::from_array(world.start.pos.map(|v| v as f32));
    let index: Vec<Model> = serde_json::from_slice(&std::fs::read(world.assets.join("models/index.json")).expect("нет models/index.json")).expect("models/index.json испорчен");
    let models: HashMap<&str, &Model> = index.iter().map(|m| (m.file.as_str(), m)).collect();
    // цвет лежит в вершинах, один материал на всё
    let plain = materials.add(matte(Color::WHITE));
    let (mut placed, mut entities) = (0, 0);
    for kind in &world.layout.kinds {
        let near: Vec<Place> = world.layout.places(kind).filter(|p| Vec3::from_array(p.pos).distance(centre) < world.radius).collect();
        if near.is_empty() {
            continue;
        }
        let model = models[kind.file.as_str()];
        placed += near.len();
        let path = format!("models/{}", kind.file);
        // лица знаков и вывесок: своя картинка у каждого
        let mut faces = HashMap::new();
        for face in model.parts.iter().flatten().filter_map(|p| p.strip_prefix("pic:")) {
            faces.entry(face).or_insert_with(|| {
                let picture = server.load(format!("textures/signs/{}-{face}.png", kind.file.trim_end_matches(".glb")));
                materials.add(StandardMaterial { base_color_texture: Some(picture), ..matte(Color::WHITE) })
            });
        }
        for (lod, from, to) in ranges(kind, model.parts.len()) {
            let range = VisibilityRange { start_margin: if from > 0.0 { from - FADE..from } else { 0.0..0.0 }, end_margin: to - FADE..to, use_aabb: false };
            for (primitive, part) in model.parts[lod].iter().enumerate() {
                let material = part.strip_prefix("pic:").map_or(&plain, |face| &faces[face]);
                let mesh: Handle<Mesh> = server.load(GltfAssetLabel::Primitive { mesh: lod, primitive }.from_asset(path.clone()));
                wanted.0.push(mesh.clone().untyped());
                entities += near.len();
                commands.spawn_batch(near.iter().map(|p| (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), transform(p), range.clone(), NoCpuCulling)).collect::<Vec<_>>());
            }
        }
    }
    info!("предметов в радиусе {} м: {placed}, сущностей {entities}", world.radius);
}
