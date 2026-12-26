//! Живое вдали и мелкая жизнь новых мест: журавли, параплан, провода ЛЭП, ручей, тросы парома, рыба. Перенос far.js и brook.js.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    glb::{AF, Glb, squeeze},
    light::Skies,
    look::{Form, Looks, Water, WaterLook, WireLook},
    props::{POS, PROP, tag},
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{NoAutoAabb, NoFrustumCulling},
    light::NotShadowCaster,
    mesh::{Indices, MeshTag, PrimitiveTopology},
    prelude::*,
};
use serde::Deserialize;
use sputnik_core::{kit::Rand, vec::V3};
use std::path::Path;

pub struct FarPlugin;
impl Plugin for FarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cranes>().add_systems(Startup, build).add_systems(Update, (fly, glide, jump).after(Shoot));
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Life {
    pub jumps: Vec<[f32; 3]>,
    /// середина ручья: x, z
    pub brook: Option<[f64; 2]>,
    /// место, сила, 1 у фонаря
    pub lights: Vec<[f32; 5]>,
    pub glider: [f32; 3],
}

pub fn about(assets: &Path) -> Life {
    std::fs::read(assets.join("world/life.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Клин журавлей: 19 птиц, пролёт 85 с, потом пауза.
#[derive(Resource)]
pub struct Cranes {
    pub fly: bool,
    pub p: V3,
    pub dir: [f64; 2],
    left: f64,
    rnd: Rand,
}
impl Default for Cranes {
    fn default() -> Self {
        Cranes { fly: false, p: V3::ZERO, dir: [1.0, 0.0], left: 25.0, rnd: Rand::new("cranes") }
    }
}

/// Птица из двенадцати треугольников, повторённая 19 раз; номер лежит в y.
pub fn wedge() -> Mesh {
    const BIRD: [[f32; 2]; 14] = [[0.0, 0.95], [0.09, -0.1], [-0.09, -0.1], [0.0, -0.75], [0.08, 0.16], [0.10, -0.16], [0.62, 0.10], [0.60, -0.18], [1.18, -0.10], [-0.08, 0.16], [-0.10, -0.16], [-0.62, 0.10], [-0.60, -0.18], [-1.18, -0.10]];
    const FACES: [u16; 24] = [0, 1, 2, 2, 1, 3, 4, 6, 5, 5, 6, 7, 6, 8, 7, 9, 10, 11, 10, 12, 11, 11, 12, 13];
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, (0..19).flat_map(|n| BIRD.map(|[x, z]| [x, n as f32, z])).collect::<Vec<_>>());
    m.insert_indices(Indices::U16((0..19).flat_map(|n| FACES.map(|i| i + n * 14)).collect()));
    m
}

/// Провода деревни: сетка меняется, когда в редакторе двигают столб.
#[derive(Resource)]
pub struct Wires(pub Handle<Mesh>);

/// Сетка из отрезков. Пустую рисовать нельзя, поэтому без столбов остаётся одна точка.
pub fn lines(mut p: Vec<[f32; 3]>) -> Mesh {
    if p.is_empty() {
        p = vec![[0.0; 3]; 2];
    }
    Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD).with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, p)
}

#[derive(Component)]
struct Glider(Vec3);
#[derive(Component)]
struct Fish {
    at: Vec3,
    n: f32,
    t: f32,
}

fn build(mut commands: Commands, editor: Res<crate::edit::Editor>, world: Res<Baked>, looks: Res<Looks>, mut meshes: ResMut<Assets<Mesh>>, mut waters: ResMut<Assets<WaterLook>>, mut wires: ResMut<Assets<WireLook>>) {
    let life = about(&world.assets);
    let still = (NoAutoAabb, NoFrustumCulling, NotShadowCaster);
    let wire = wires.add(WireLook { world: looks.world.clone() });
    // метка 1: провода деревни вдали не тают, как в игре
    let village = meshes.add(lines(editor.desk.goods.wires()));
    commands.spawn((Mesh3d(village.clone()), MeshMaterial3d(wire.clone()), MeshTag::new(1), Transform::default(), still.clone()));
    commands.insert_resource(Wires(village));
    let solid = MeshMaterial3d(looks.props[Form::Solid as usize].clone());
    if let Ok(file) = Glb::open(&world.assets.join("world/life.glb")) {
        for m in file.meshes() {
            let q = &m.primitives[0];
            match m.name.as_str() {
                "wires" | "cables" => {
                    let Some(p) = file.floats::<3>(q, "POSITION") else { continue };
                    commands.spawn((Mesh3d(meshes.add(lines(p))), MeshMaterial3d(wire.clone()), Transform::default(), still.clone()));
                }
                "brook" => {
                    let Some(mesh) = file.mesh(q, &[POS, ("_AF", AF)]) else { continue };
                    commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(waters.add(WaterLook { world: looks.world.clone(), kind: Water::Brook })), Transform::default(), still.clone()));
                }
                "fish" => {
                    let Some(mut mesh) = file.mesh(q, &PROP) else { continue };
                    squeeze(&mut mesh);
                    let mesh = meshes.add(mesh);
                    for (i, j) in life.jumps.iter().enumerate() {
                        commands.spawn((Fish { at: Vec3::from_array(*j), n: i as f32, t: -3.0 - i as f32 * 4.0 }, Mesh3d(mesh.clone()), solid.clone(), tag(1.0), Transform::default(), Visibility::Hidden, still.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    // параплан лежит в общем файле дали последним
    if let Ok(file) = Glb::open(&world.assets.join("world/far.glb"))
        && let Some(m) = file.meshes().iter().find(|m| m.name == "far6")
        && let Some(mut mesh) = file.mesh(&m.primitives[0], &PROP)
    {
        squeeze(&mut mesh);
        commands.spawn((Glider(Vec3::from_array(life.glider)), Mesh3d(meshes.add(mesh)), solid, tag(1.0), Transform::default(), Visibility::Hidden, still));
    }
}

pub fn fly(time: Res<Time>, skies: Res<Skies>, eye: Single<&Transform, With<Eye>>, mut c: ResMut<Cranes>) {
    let c = &mut *c;
    let e = &skies.sky.env;
    let dt = if skies.still { 0.0 } else { time.delta_secs_f64().min(0.05) };
    let fine = e.night < 0.35 && e.rain < 0.15 && e.snow < 0.15 && e.fog < 0.4;
    c.left -= dt;
    if c.left <= 0.0 && fine {
        c.fly = !c.fly;
        if c.fly {
            c.left = 85.0;
            let a = c.rnd.f(0.0, std::f64::consts::TAU);
            let side = c.rnd.f(-130.0, 130.0);
            let at = eye.translation.as_dvec3();
            c.dir = [a.cos(), a.sin()];
            c.p = V3 { x: at.x - c.dir[0] * 620.0 - c.dir[1] * side, y: (at.y + 95.0).max(150.0), z: at.z - c.dir[1] * 620.0 + c.dir[0] * side };
        } else {
            c.left = c.rnd.f(60.0, 180.0);
        }
    }
    if c.fly {
        c.p.x += c.dir[0] * 15.0 * dt;
        c.p.z += c.dir[1] * 15.0 * dt;
    }
}

fn glide(skies: Res<Skies>, mut g: Query<(&Glider, &mut Transform, &mut Visibility)>) {
    let e = &skies.sky.env;
    let on = e.sun_el > 6.0 && e.rain < 0.15 && e.snow < 0.15 && e.fog < 0.4 && e.wind < 0.75;
    let t = e.t as f32;
    for (Glider(at), mut tr, mut v) in &mut g {
        *v = if on { Visibility::Inherited } else { Visibility::Hidden };
        let a = t * 0.085;
        let r = 105.0 + 40.0 * (t * 0.021).sin();
        *tr = Transform { translation: *at + Vec3::new(a.cos() * r, 14.0 * (t * 0.05).sin(), a.sin() * r * 0.6), rotation: Quat::from_euler(EulerRot::YXZ, -a, 0.0, 0.28 + 0.06 * (t * 0.7).sin()), scale: Vec3::splat(1.5) };
    }
}

/// Хариус выпрыгивает раз в 5–14 секунд.
fn jump(time: Res<Time>, eye: Single<&Transform, (With<Eye>, Without<Fish>)>, mut fish: Query<(&mut Fish, &mut Transform, &mut Visibility)>) {
    for (mut f, mut t, mut v) in &mut fish {
        f.t += time.delta_secs().min(0.05);
        let k = f.t / 0.85;
        if k > 1.0 {
            f.n += 1.0;
            f.t = -5.0 - 9.0 * (f.n * 12.9).sin().abs();
        }
        let near = Vec2::new(eye.translation.x - f.at.x, eye.translation.z - f.at.z).length() < 160.0;
        let on = (0.0..=1.0).contains(&k) && near;
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
        if on {
            let a = f.n * 2.4;
            let l = (k - 0.5) * 1.3;
            t.scale = Vec3::splat(1.25);
            t.translation = f.at + Vec3::new((f.n * 5.0).sin() * 4.0 + a.cos() * l, -0.12 + 0.75 * 4.0 * k * (1.0 - k), (f.n * 7.0).cos() * 3.0 - a.sin() * l);
            t.rotation = Quat::from_euler(EulerRot::YZX, a + std::f32::consts::PI, (k - 0.5) * 1.9, 0.0);
        }
    }
}
