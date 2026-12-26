//! Небесный купол, облака-модели, облачные шапки и дальние гряды.
use crate::{
    Baked,
    camera::{Eye, Shoot},
    glb::{COLOR8, Glb},
    light::Skies,
    look::{DomeLook, FarLook, Looks},
};
use bevy::{
    camera::visibility::{NoAutoAabb, NoFrustumCulling},
    light::NotShadowCaster,
    prelude::*,
};
use sputnik_core::sky::{Cap, caps};

pub struct DomePlugin;
impl Plugin for DomePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build).add_systems(Update, sail.after(Shoot));
    }
}

#[derive(Component)]
struct Dome;
#[derive(Component)]
struct CloudAt(usize);
#[derive(Component)]
struct CapAt(usize, Cap);

fn build(mut commands: Commands, world: Res<Baked>, looks: Res<Looks>, skies: Res<Skies>, mut meshes: ResMut<Assets<Mesh>>, mut domes: ResMut<Assets<DomeLook>>, mut fars: ResMut<Assets<FarLook>>) {
    let far = |m: Handle<Mesh>| (Mesh3d(m), NoFrustumCulling, NoAutoAabb, NotShadowCaster);
    let mut ball = Mesh::from(Sphere::new(1.0).mesh().uv(40, 24));
    ball.remove_attribute(Mesh::ATTRIBUTE_NORMAL);
    ball.remove_attribute(Mesh::ATTRIBUTE_UV_0);
    commands.spawn((Dome, far(meshes.add(ball)), MeshMaterial3d(domes.add(DomeLook { world: looks.world.clone() })), Transform::default()));

    let file = match Glb::open(&world.assets.join("world/sky.glb")) {
        Ok(f) => f,
        Err(e) => return error!("нет облаков и гор: {e}"),
    };
    let pos = ("POSITION", Mesh::ATTRIBUTE_POSITION);
    let cloud = fars.add(FarLook { world: looks.world.clone(), kind: Vec4::ZERO, ranges: false });
    for (i, m) in file.meshes().iter().enumerate() {
        let q = &m.primitives[0];
        if m.name.starts_with("range") {
            let node = file.node(i).unwrap();
            let t = node.extras.get("tint").and_then(|v| serde_json::from_value::<[f32; 4]>(v.clone()).ok()).unwrap_or([1.0, 1.0, 1.0, 0.0]);
            let Some(mesh) = file.mesh(q, &[pos, ("COLOR_0", COLOR8), ("NORMAL", Mesh::ATTRIBUTE_NORMAL)]) else { continue };
            let place = Transform { translation: node.translation.into(), rotation: Quat::from_array(node.rotation), scale: node.scale.into() };
            commands.spawn((far(meshes.add(mesh)), MeshMaterial3d(fars.add(FarLook { world: looks.world.clone(), kind: t.into(), ranges: true })), place));
            continue;
        }
        let (Some(mesh), Some(points)) = (file.mesh(q, &[pos]), file.floats::<3>(q, "POSITION")) else { continue };
        let mesh = meshes.add(mesh);
        if m.name == "cap" {
            let (lo, hi) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
            for (n, c) in caps((hi - lo) as f64).into_iter().enumerate() {
                commands.spawn((CapAt(n, c), far(mesh.clone()), MeshMaterial3d(cloud.clone()), Transform::default()));
            }
        } else {
            for (n, _) in skies.sky.clouds.iter().enumerate().filter(|(_, c)| c.kind == i) {
                commands.spawn((CloudAt(n), far(mesh.clone()), MeshMaterial3d(cloud.clone()), Transform::default()));
            }
        }
    }
}

type Moving<'w, 's, T> = Query<'w, 's, (&'static T, &'static mut Transform, &'static mut Visibility), (Without<Eye>, Without<Dome>)>;

/// Облака плывут, шапки дышат, купол ходит за камерой.
fn sail(skies: Res<Skies>, eye: Single<&Transform, With<Eye>>, mut dome: Single<&mut Transform, (With<Dome>, Without<Eye>)>, mut sets: ParamSet<(Moving<CloudAt>, Moving<CapAt>)>) {
    dome.translation = eye.translation;
    let sky = &skies.sky;
    let show = |v: &mut Mut<Visibility>, on: bool| {
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if **v != want {
            **v = want;
        }
    };
    for (c, mut t, mut v) in &mut sets.p0() {
        let c = &sky.clouds[c.0];
        let g = sky.cloud_size(c);
        show(&mut v, g >= 0.02);
        let s = c.scale as f32;
        *t = Transform { translation: Vec3::new(c.x as f32, c.y as f32, c.z as f32), rotation: Quat::from_rotation_y(c.ry as f32), scale: Vec3::new(s, s * g.max(0.001) as f32, s) };
    }
    for (CapAt(i, c), mut t, mut v) in &mut sets.p1() {
        let br = sky.cap_size(*i);
        show(&mut v, br >= 0.05);
        let k = c.k * br;
        *t = Transform { translation: Vec3::new(c.x as f32, c.y as f32, c.z as f32), rotation: Quat::from_rotation_y(c.ry as f32), scale: Vec3::new(k as f32, (k * c.f) as f32, (k * 0.8) as f32) };
    }
}
