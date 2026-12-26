//! Приборы, карта вокруг машины, часы и погода, кадры в секунду, сообщения и подсказки.
use super::{
    Fonts, Hint, Marks, Say, Screen, Settings, Ui, Unit,
    kit::{Caption, INK, Run, color, picture, run},
    map::Sights,
};
use crate::{
    camera::Rig,
    car::Panel as Levers,
    drive::{Controls, Land, Player},
    light::Skies,
};
use bevy::prelude::*;
use sputnik_draw::{
    chart::{self, Chart},
    dash::{self, Dash, Panel},
    hex, sun,
};

/// Подвижные части поверх игры.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Dash,
    Chart,
    /// «07:12 Ясно»
    Now,
    Fps,
    Toast,
    Hint,
    /// Скорость полёта.
    Flight,
}

/// Отступы от краёв в единицах приборов.
#[derive(Component, Clone, Copy)]
pub struct Way {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}
impl Default for Way {
    fn default() -> Self {
        Way { left: f32::NAN, right: f32::NAN, top: f32::NAN, bottom: f32::NAN }
    }
}

/// Подключён ли геймпад.
#[derive(Component)]
pub struct PadNote;

/// Узлы поверх всех экранов.
#[derive(Resource)]
pub struct Links {
    pub say: Entity,
    pub toast: Entity,
    pub hint: Entity,
    pub black: Entity,
}

/// Холсты приборов и сглаженные стрелки.
#[derive(Resource, Default)]
pub struct Hud {
    panel: Option<Panel>,
    chart: Option<Chart>,
    /// Что нарисовано сейчас.
    key: Option<[i32; 11]>,
    spot: Option<[f64; 5]>,
    speed: f64,
    rpm: f64,
    fuel: f64,
    ready: bool,
    wait: f32,
    frames: (u32, f32),
}

/// Приборы и карта вокруг машины: не чаще раза в 21 мс и только если что-то изменилось.
#[allow(clippy::too_many_arguments)]
pub fn dials(
    time: Res<Time<Real>>,
    (ui, settings, unit, fonts): (Res<Ui>, Res<Settings>, Res<Unit>, Res<Fonts>),
    (land, sights, marks): (Res<Land>, Res<Sights>, Res<Marks>),
    (player, controls, levers, skies): (Res<Player>, Res<Controls>, Res<Levers>, Res<Skies>),
    mut hud: ResMut<Hud>,
    mut images: ResMut<Assets<Image>>,
    mut placed: Query<(&Way, &mut Node, Option<&Part>, Option<&mut ImageNode>)>,
) {
    let hud = &mut *hud;
    let car = &player.car;
    let dt = time.delta_secs().min(0.25) as f64;
    let kmh = car.speed() * 3.6;
    if !hud.ready {
        (hud.speed, hud.rpm, hud.fuel, hud.ready) = (kmh, car.rpm, car.fuel, true);
    }
    let ease = |k: f64| 1.0 - (-dt * k).exp();
    hud.speed += (kmh - hud.speed) * ease(9.0);
    hud.rpm += (car.rpm - hud.rpm) * ease(14.0);
    hud.fuel += (car.fuel - hud.fuel) * ease(1.5);

    // размеры и места по единице приборов
    let u = unit.hud;
    let k = u * unit.dpr;
    let dots = |w: f32, h: f32| [(w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32];
    if unit.is_changed() || hud.panel.is_none() {
        let [w, h] = dots(dash::W, dash::H);
        hud.panel = Some(Panel::new(w, h, k));
        let [w, h] = dots(chart::W, chart::H);
        hud.chart = Some(Chart::new(&land.map, &sights.places, w, h, k));
        (hud.key, hud.spot) = (None, None);
        for (way, mut node, part, _) in &mut placed {
            let at = |v: f32, old: Val| if v.is_nan() { old } else { px(v * u) };
            (node.left, node.right, node.top, node.bottom) = (at(way.left, node.left), at(way.right, node.right), at(way.top, node.top), at(way.bottom, node.bottom));
            let size = match part {
                Some(Part::Dash) => dots(dash::W, dash::H),
                Some(Part::Chart) => dots(chart::W, chart::H),
                _ => continue,
            };
            // точка в точку, иначе цифры размоются
            (node.width, node.height) = (px(size[0] as f32 / unit.dpr), px(size[1] as f32 / unit.dpr));
        }
    }
    hud.wait += time.delta_secs();
    if !ui.dials(&settings) || hud.wait < 0.021 {
        return;
    }
    hud.wait = 0.0;
    let blink = levers.turns();
    let now = Dash {
        speed: hud.speed,
        rpm: hud.rpm,
        fuel: hud.fuel,
        night: skies.sky.env.night,
        km: car.km,
        gear: car.gear,
        auto: settings.auto,
        lights: levers.lights,
        hand: controls.input.hand,
        left: blink.0,
        right: blink.1,
    };
    let (p, f) = (player.pose.p, player.car.f);
    let angle = f.z.atan2(f.x);
    let other = marks.other.unwrap_or([1e5; 2]);
    let spot = [p.x, p.z, angle, other[0], other[1]];
    // четверть единицы это 1,6 м; направление 0,03 рад
    let still = hud.spot.is_some_and(|s| ((s[0] - p.x).abs() + (s[1] - p.z).abs() + (s[3] - other[0]).abs() + (s[4] - other[1]).abs()) * 0.155 < 0.25 && (s[2] - angle).abs() < 0.03);
    for (_, _, part, image) in &mut placed {
        let (Some(part), Some(mut image)) = (part, image) else { continue };
        if *part == Part::Dash
            && hud.key != Some(now.key())
            && let Some(panel) = &mut hud.panel
        {
            hud.key = Some(now.key());
            swap(&mut images, &mut image, picture(&panel.draw(&fonts.face, &now)));
        }
        if *part == Part::Chart
            && !still
            && let Some(chart) = &hud.chart
        {
            hud.spot = Some(spot);
            swap(&mut images, &mut image, picture(&chart.around([p.x, p.z], [f.x, f.z], marks.other)));
        }
    }
}

/// Новая картинка на место прежней: текстура того же размера на видеокарте остаётся.
fn swap(images: &mut Assets<Image>, node: &mut ImageNode, new: Image) {
    if images.get(&node.image).is_some_and(|old| old.size() == new.size() && old.data.is_some()) {
        let _ = images.insert(&node.image, new);
    } else {
        node.image = images.add(new);
    }
}

/// Что видно на дороге: имена дорог и мест.
#[derive(Default)]
pub struct Names {
    road: Option<usize>,
    on: f32,
    place: String,
    look: f32,
    /// Пауза между именами.
    rest: f32,
}

#[derive(Default)]
pub struct Shown {
    /// Сколько ещё держать сообщение.
    toast: f32,
    toast_alpha: f32,
    hint_alpha: f32,
}

fn put(all: &mut Query<(&Part, &mut Caption)>, e: Entity, runs: Vec<Run>) {
    if let Ok((_, mut c)) = all.get_mut(e)
        && c.runs != runs
    {
        c.runs = runs;
    }
}

/// Часы, погода, кадры, сообщения, подсказки, чернота после перестановки.
#[allow(clippy::too_many_arguments)]
pub fn words(
    time: Res<Time<Real>>,
    (ui, settings, links, hint): (Res<Ui>, Res<Settings>, Res<Links>, Res<Hint>),
    (land, sights, player, skies, rig): (Res<Land>, Res<Sights>, Res<Player>, Res<Skies>, Res<Rig>),
    mut hud: ResMut<Hud>,
    mut says: MessageReader<Say>,
    mut captions: Query<(&Part, &mut Caption)>,
    mut pictures: Query<&mut ImageNode, With<Caption>>,
    mut black: Query<&mut BackgroundColor>,
    mut seen: Query<&mut Visibility>,
    (mut names, mut shown): (Local<Names>, Local<Shown>),
) {
    let dt = time.delta_secs().min(0.25);
    let env = &skies.sky.env;
    let dials = ui.dials(&settings);
    for (part, mut c) in &mut captions {
        let runs = match part {
            Part::Now if dials => vec![Run(sun::clock(env.time), INK, 14.0), run(env.weather.name())],
            Part::Flight if ui.screen == Screen::Fly => vec![run(format!("Свободный полёт, {:.0} км/ч", rig.speed * 3.6))],
            // раз в полсекунды
            Part::Fps => {
                hud.frames = (hud.frames.0 + 1, hud.frames.1 + time.delta_secs());
                if !settings.fps {
                    Vec::new()
                } else if hud.frames.1 >= 0.5 || c.runs.is_empty() {
                    let (n, t) = std::mem::take(&mut hud.frames);
                    vec![run(format!("{:.0} к/с · кадр {:.1} мс", n as f32 / t.max(1e-3), t * 1000.0 / n.max(1) as f32))]
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        if c.runs != runs {
            c.runs = runs;
        }
    }

    // имя новой дороги и места рядом, не чаще раза в три секунды
    let mut news = None;
    names.rest -= dt;
    if ui.screen == Screen::Drive {
        let p = player.car.p;
        let near = land.map.road(p.x, p.z, None, None).filter(|q| q.e < 0.0).map(|q| q.road);
        if near.is_some() && near != names.road {
            names.on += dt;
            if names.on > 0.9 {
                names.on = 0.0;
                if names.road.is_some() && names.rest <= 0.0 {
                    news = near.map(|r| land.map.roads[r].name.clone());
                }
                names.road = near;
            }
        } else {
            names.on = 0.0;
        }
        names.look -= dt;
        if names.look < 0.0 {
            names.look = 0.4;
            let far = |q: &sputnik_draw::world::Place| {
                let k = match q.kind.as_str() {
                    "lake" => 0.45,
                    "village" => 0.7,
                    _ => 1.0,
                };
                (q.x - p.x).hypot(q.z - p.z) * k
            };
            let best = sights.places.iter().filter(|q| q.kind != "grove").map(|q| (far(q), q)).filter(|q| q.0 < 80.0).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, q)) = best
                && q.name != names.place
                && names.rest <= 0.0
                && news.is_none()
            {
                names.place = q.name.clone();
                news = Some(q.name.clone());
            }
        }
    }
    if news.is_some() {
        names.rest = 3.0;
    }

    // последнее сообщение заменяет прежнее; просьбы игрока главнее имён
    if let Some(s) = says.read().last().map(|s| s.0.clone()).or(news).filter(|_| !ui.still) {
        put(&mut captions, links.toast, vec![run(s)]);
        shown.toast = 2.8;
    }
    let tip = if player.hint.is_empty() { hint.0.as_str() } else { &*player.hint };
    let tip_on = dials && !tip.is_empty();
    if tip_on {
        put(&mut captions, links.hint, vec![run(tip)]);
    }
    shown.toast -= dt;
    let step = dt / 0.25;
    for (e, on, alpha) in [(links.toast, shown.toast > 0.0, 0), (links.hint, tip_on, 1)] {
        let a = if alpha == 0 { &mut shown.toast_alpha } else { &mut shown.hint_alpha };
        let to = (*a + if on { step } else { -step }).clamp(0.0, 1.0);
        if *a != to {
            *a = to;
            if let Ok(mut i) = pictures.get_mut(e) {
                i.color = Color::linear_rgba(1.0, 1.0, 1.0, to);
            }
        }
    }
    if let Ok(mut b) = black.get_mut(links.black) {
        let c = if ui.dark > 0.0 && !ui.blank { color(hex(0x0b090d), ui.dark) } else { Color::NONE };
        if b.0 != c {
            b.0 = c;
        }
    }
    if let Ok(mut v) = seen.get_mut(links.say) {
        v.set_if_neq(if ui.blank { Visibility::Hidden } else { Visibility::Inherited });
    }
}
