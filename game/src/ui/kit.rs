//! Из чего собраны экраны: страницы с плавным появлением, краски, надписи с обводкой.
use super::{Fonts, SCREENS, Screen, Settings, Ui, Unit};
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use sputnik_draw::{
    Canvas, Ink, Face,
    canvas::{Align, Letter},
    glass, hex, rgba,
};

pub const INK: Ink = hex(0xf6efe6);
pub const AMBER: Ink = hex(0xffb04a);
pub const RED: Ink = hex(0xe8431f);
/// Тёмный фон с непрозрачностью.
pub const fn dark(a: f32) -> Ink {
    rgba(20.0, 17.0, 24.0, a)
}

/// Цвет для Bevy с поправкой на смешивание в линейном цвете, см. [`glass`].
pub fn color(c: Ink, k: f32) -> Color {
    let [r, g, b, a] = glass(Ink(c.0, c.1 * k));
    Color::linear_rgba(r, g, b, a)
}

/// Корень экрана.
#[derive(Component)]
pub struct Page {
    pub at: Screen,
    pub alpha: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum On {
    Text,
    Back,
    Image,
}

/// Краска узла: гаснет вместе со своим экраном.
#[derive(Component)]
pub struct Paint {
    pub page: Screen,
    pub ink: Ink,
    /// Добавка: у невыбранных вариантов 0,8.
    pub k: f32,
    pub on: On,
}

/// Подложка с градиентом: (доля пути, непрозрачность тёмного).
#[derive(Component)]
pub struct Shade {
    pub page: Screen,
    /// Куда идёт градиент, в радианах, как у `LinearGradient`.
    pub angle: f32,
    /// Длина в u; ноль: доли от всей стороны.
    pub len: f32,
    pub stops: &'static [(f32, f32)],
}

/// Появление экранов и их красок.
pub fn paint(
    ui: Res<Ui>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
    mut last: Local<[f32; SCREENS]>,
    mut pages: Query<(&mut Page, &mut Node, &mut Visibility)>,
    mut all: Query<(Ref<Paint>, Option<&mut TextColor>, Option<&mut BackgroundColor>, Option<&mut ImageNode>)>,
    mut shades: Query<(Ref<Shade>, &mut BackgroundGradient)>,
) {
    let mut alpha = [0.0; SCREENS];
    for (mut p, mut node, mut seen) in &mut pages {
        let on = if p.at == Screen::Drive { ui.dials(&settings) } else { p.at == ui.screen };
        let step = if ui.still { 1.0 } else { time.delta_secs() / if p.at == Screen::Drive { 0.35 } else { 0.28 } };
        let to = (p.alpha + if on { step } else { -step }).clamp(0.0, 1.0);
        if p.alpha != to {
            p.alpha = to;
        }
        let show = if to > 0.0 { Display::Flex } else { Display::None };
        if node.display != show {
            node.display = show;
        }
        seen.set_if_neq(if ui.blank { Visibility::Hidden } else { Visibility::Inherited });
        alpha[p.at as usize] = to;
    }
    let changed: [bool; SCREENS] = std::array::from_fn(|i| alpha[i] != last[i]);
    *last = alpha;
    for (p, text, back, image) in &mut all {
        if !changed[p.page as usize] && !p.is_changed() {
            continue;
        }
        let k = p.k * alpha[p.page as usize];
        match (p.on, text, back, image) {
            (On::Text, Some(mut t), _, _) => t.0 = color(p.ink, k),
            (On::Back, _, Some(mut b), _) => b.0 = color(p.ink, k),
            // краски уже в самой картинке
            (On::Image, _, _, Some(mut i)) => i.color = Color::linear_rgba(1.0, 1.0, 1.0, k),
            _ => {}
        }
    }
    for (s, mut g) in &mut shades {
        if changed[s.page as usize] || s.is_changed() {
            *g = gradient(&s, alpha[s.page as usize]);
        }
    }
}

/// Поправка непрозрачности кривая, поэтому между точками спецификации ставятся промежуточные.
fn gradient(s: &Shade, k: f32) -> BackgroundGradient {
    let mut stops = Vec::new();
    for pair in s.stops.windows(2) {
        let ((a, x), (b, y)) = (pair[0], pair[1]);
        for i in 0..5 {
            let t = i as f32 / 5.0;
            stops.push((a + (b - a) * t, x + (y - x) * t));
        }
    }
    stops.extend(s.stops.last());
    let at = |p: f32| if s.len > 0.0 { rem(p * s.len) } else { percent(p * 100.0) };
    LinearGradient { angle: s.angle, stops: stops.into_iter().map(|(p, a)| ColorStop::new(color(dark(a), k), at(p))).collect(), color_space: InterpolationColorSpace::LinearRgba }.into()
}

pub fn picture(c: &Canvas) -> Image {
    Image::new(Extent3d { width: c.w, height: c.h, depth_or_array_layers: 1 }, TextureDimension::D2, c.texture(), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default())
}

/// Кусок надписи: текст, краска, отступ после.
#[derive(Clone, PartialEq)]
pub struct Run(pub String, pub Ink, pub f32);
pub fn run(s: impl Into<String>) -> Run {
    Run(s.into(), INK, 0.0)
}

/// Надпись с тёмной обводкой поверх игры. У Bevy обводки букв нет, поэтому это картинка.
#[derive(Component, Clone, PartialEq)]
pub struct Caption {
    pub runs: Vec<Run>,
    pub px: f32,
    /// Размер считается по единице приборов, а не меню.
    pub hud: bool,
}

/// Поля картинки вокруг строки: место для обводки.
const PAD: f32 = 4.0;

pub fn captions(unit: Res<Unit>, fonts: Res<Fonts>, mut images: ResMut<Assets<Image>>, mut all: Query<(Ref<Caption>, &mut ImageNode, &mut Node)>) {
    for (c, mut image, mut node) in &mut all {
        if !c.is_changed() && !unit.is_changed() {
            continue;
        }
        let u = if c.hud { unit.hud } else { unit.menu };
        let drawn = label(&c, u * unit.dpr, &fonts.face);
        (node.width, node.height) = (px(drawn.w as f32 / unit.dpr), px(drawn.h as f32 / unit.dpr));
        node.margin = UiRect::all(px(-PAD * u));
        image.image = images.add(picture(&drawn));
    }
}

fn label(c: &Caption, k: f32, face: &Face) -> Canvas {
    let letter = |ink: Ink| Letter { px: c.px, weight: 400.0, slant: false, ink, halo: Some((4.5, dark(0.78))), align: Align::Left };
    let wide: Vec<f32> = c.runs.iter().map(|r| face.width(&r.0, c.px, 400.0) + r.2).collect();
    let (w, h) = (wide.iter().sum::<f32>() + PAD * 2.0, c.px * 1.35 + PAD * 2.0);
    let mut out = Canvas::scaled((w * k).ceil().max(1.0) as u32, (h * k).ceil().max(1.0) as u32, k);
    let mut x = PAD;
    for (r, w) in c.runs.iter().zip(wide) {
        out.text(face, &r.0, x, h / 2.0, letter(r.1));
        x += w;
    }
    out
}
