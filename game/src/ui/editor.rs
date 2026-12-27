//! Панель редактора карты: кнопки, ползунки, список моделей. Правит не сама, а просит: `Editor::todo`.
//! Размеры в точках окна, а не в `u`: рабочая панель одинакова на любом экране.
use super::{
    Fonts, Screen, Ui,
    kit::{AMBER, Caption, INK, On, Page, Paint, RED, Run, dark, run},
    map::Sights,
};
use crate::{
    Baked, Mode,
    camera::Rig,
    edit::{Asked, Do, Editor, Slider, Wish, sizes},
    drive::Land,
    light::Skies,
};
use bevy::{
    input::{ButtonState, keyboard::{Key, KeyboardInput}, mouse::AccumulatedMouseScroll},
    prelude::*,
    text::{FontFeatureTag, LineHeight},
    ui::{CalculatedClip, ScrollPosition, UiGlobalTransform},
};
use serde_json::Value;
use sputnik_core::{
    editor::What,
    fauna::KINDS,
    fleet::ORDER,
    models::{Model, label},
};
use sputnik_draw::{Ink, hex, sun};

pub struct PanelPlugin;
impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Panel>()
            .add_systems(Startup, build)
            .add_systems(Update, (press, chosen, list, levels).chain().run_if(crate::drive::in_mode(Mode::Edit)).in_set(Asked).before(crate::camera::Shoot));
    }
}

const WIDE: f32 = 312.0;
const FIELD: Ink = hex(0x2c2733);
/// Галочка снята.
const TICK: Ink = Ink(INK.0, 0.24);

/// Раздел списка.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Tab {
    #[default]
    All,
    /// Вид моделей из описания: house, prop, plant, stone, land.
    Kind(&'static str),
    Cars,
    Herds,
    /// «Перелететь к».
    Places,
}
const TABS: [(&str, Tab); 9] = [("Все модели", Tab::All), ("Дома", Tab::Kind("house")), ("Предметы", Tab::Kind("prop")), ("Растения", Tab::Kind("plant")), ("Камни", Tab::Kind("stone")), ("Прочее", Tab::Kind("land")), ("Машины", Tab::Cars), ("Животные", Tab::Herds), ("Перелететь к", Tab::Places)];

#[derive(Resource, Default)]
struct Panel {
    tab: Tab,
    find: String,
    /// Что показано в списке и в разделе выбранного: меняется, и они собираются заново.
    listed: Option<(Tab, String)>,
    shown: Option<Vec<String>>,
    held: Option<Entity>,
    /// До какого времени «Сбросить всё» ждёт второго щелчка.
    sure: f32,
}

/// Что делает кнопка.
#[derive(Component, Clone, PartialEq, Debug)]
enum Push {
    Ask(Do),
    Tab(Tab),
    Find,
    Reset,
    /// Полоса ползунка.
    Bar(Slider),
}
/// Кнопка горит, пока верно.
#[derive(Component, Clone, Copy, PartialEq)]
enum Lit {
    Wipe(bool),
    Deep(bool),
    Tab(Tab),
    Always,
    Never,
    /// Строка списка: без своего фона.
    Row,
}
#[derive(Component)]
struct Thumb(Slider);
/// Квадрат галочки «Ровная земля».
#[derive(Component)]
struct Tick;
/// Подписи, которые меняются сами.
#[derive(Component, Clone, Copy, PartialEq)]
enum Word {
    Stat,
    Find,
    Reset,
    /// Ширина, длина и высота выбранной модели.
    Sizes,
    Level(Slider),
}
/// Скорость полёта вверху слева.
#[derive(Component)]
struct Speed;
#[derive(Component, Clone, Copy, PartialEq)]
enum Box {
    Pane,
    Chosen,
    List,
}

/// Собирает узлы панели.
struct Make<'a, 'w, 's> {
    c: &'a mut Commands<'w, 's>,
    fonts: &'a Fonts,
}
impl Make<'_, '_, '_> {
    fn paint(ink: Ink, on: On) -> Paint {
        Paint { page: Screen::Edit, ink, k: 1.0, on }
    }
    fn node(&mut self, to: Entity, n: Node) -> Entity {
        self.c.spawn((n, ChildOf(to))).id()
    }
    fn text(&mut self, to: Entity, s: &str, px: f32, ink: Ink) -> Entity {
        let font = TextFont { font: self.fonts.handle.clone().into(), font_size: FontSize::Px(px), weight: FontWeight(400), font_features: [FontFeatureTag::TABULAR_FIGURES].into(), ..default() };
        self.c.spawn((Text::new(s), font, LineHeight::RelativeToFont(1.25), Make::paint(ink, On::Text), ChildOf(to))).id()
    }
    fn dim(&mut self, to: Entity, s: &str) -> Entity {
        self.text(to, s, 14.0, Ink(INK.0, 0.72))
    }
    /// Ряд кнопок с переносом.
    fn row(&mut self, to: Entity) -> Entity {
        self.node(to, Node { flex_wrap: FlexWrap::Wrap, column_gap: px(6), row_gap: px(6), flex_shrink: 0.0, ..default() })
    }
    fn button(&mut self, to: Entity, s: &str, push: Push, lit: Lit) -> Entity {
        let node = Node { padding: UiRect::axes(px(9), px(5)), border_radius: BorderRadius::all(px(3)), ..default() };
        let e = self.c.spawn((push, lit, node, Make::paint(Ink(INK.0, 0.10), On::Back), ChildOf(to))).id();
        self.text(e, s, 14.0, INK);
        e
    }
    fn ask(&mut self, to: Entity, s: &str, d: Do) -> Entity {
        self.button(to, s, Push::Ask(d), Lit::Never)
    }
    /// Раздел с чертой сверху.
    fn part(&mut self, to: Entity) -> Entity {
        let n = Node { flex_direction: FlexDirection::Column, row_gap: px(7), padding: UiRect::top(px(10)), flex_shrink: 0.0, ..default() };
        let e = self.node(to, n);
        self.line(e);
        e
    }
    fn line(&mut self, to: Entity) {
        let line = Node { position_type: PositionType::Absolute, top: px(0), left: px(0), right: px(0), height: px(1), ..default() };
        self.c.spawn((line, Make::paint(Ink(INK.0, 0.18), On::Back), ChildOf(to)));
    }
    fn slider(&mut self, to: Entity, name: &str, s: Slider) {
        let row = self.node(to, Node { align_items: AlignItems::Center, column_gap: px(8), ..default() });
        let cell = self.node(row, Node { width: px(88), flex_shrink: 0.0, ..default() });
        self.text(cell, name, 14.0, INK);
        let bar = self.c.spawn((Push::Bar(s), Lit::Never, Node { flex_grow: 1.0, height: px(20), ..default() }, ChildOf(row))).id();
        let mid = |n: Node| Node { position_type: PositionType::Absolute, top: percent(50), ..n };
        self.c.spawn((mid(Node { left: px(0), right: px(0), height: px(3), margin: UiRect::top(px(-1.5)), ..default() }), Make::paint(Ink(INK.0, 0.36), On::Back), ChildOf(bar)));
        self.c.spawn((Thumb(s), mid(Node { width: px(8), height: px(16), margin: UiRect::new(px(-4), px(0), px(-8), px(0)), border_radius: BorderRadius::all(px(2)), ..default() }), Make::paint(RED, On::Back), ChildOf(bar)));
        let cell = self.node(row, Node { width: px(46), flex_shrink: 0.0, justify_content: JustifyContent::FlexEnd, ..default() });
        let e = self.text(cell, "", 14.0, INK);
        self.c.entity(e).insert(Word::Level(s));
    }
}

fn build(mut commands: Commands, fonts: Res<Fonts>, ed: Res<Editor>) {
    let mut m = Make { c: &mut commands, fonts: &fonts };
    let full = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), display: Display::None, ..default() };
    let root = m.c.spawn((Page { at: Screen::Edit, alpha: 0.0 }, full, GlobalZIndex(1))).id();

    // подсказки и скорость поверх игры
    let at = m.node(root, Node { position_type: PositionType::Absolute, left: px(22), top: px(18), ..default() });
    m.c.spawn((Speed, Caption { runs: vec![run("Скорость полёта")], px: 19.0, hud: true }, ImageNode::default(), Make::paint(INK, On::Image), ChildOf(at)));
    let bar = m.node(root, Node { position_type: PositionType::Absolute, left: px(22), right: px(WIDE + 26.0), bottom: px(18), flex_wrap: FlexWrap::Wrap, column_gap: px(18), row_gap: px(3), ..default() });
    let tips = [
        ("W A S D E Q", "лететь"),
        ("Правая кнопка", "смотреть"),
        ("Колесо", "скорость"),
        ("Щелчок", "выбрать, потянуть"),
        ("Shift+щелчок", "выбрать несколько"),
        ("Z X", "повернуть"),
        ("R F", "поднять, опустить"),
        ("+ −", "размер"),
        ("C", "копия"),
        ("V", "другой вариант"),
        ("Delete", "удалить"),
        ("B", "убирать лес"),
        ("Ctrl+Z", "отменить"),
        ("Tab", "полёт"),
        ("Esc", "выйти"),
    ];
    for (k, what) in tips {
        m.c.spawn((Caption { runs: vec![Run(k.into(), AMBER, 7.0), run(what)], px: 17.0, hud: true }, ImageNode::default(), Make::paint(INK, On::Image), ChildOf(bar)));
    }

    let pane = Node { position_type: PositionType::Absolute, right: px(0), top: px(0), bottom: px(0), width: px(WIDE), padding: UiRect::new(px(18), px(18), px(16), px(14)), flex_direction: FlexDirection::Column, row_gap: px(10), overflow: Overflow::scroll_y(), ..default() };
    let pane = m.c.spawn((Box::Pane, pane, ScrollPosition::default(), Make::paint(dark(0.86), On::Back), ChildOf(root))).id();
    let head = m.node(pane, Node { flex_direction: FlexDirection::Column, flex_shrink: 0.0, ..default() });
    m.text(head, "Редактор карты", 26.0, INK);
    let e = m.dim(head, "");
    m.c.entity(e).insert(Word::Stat);
    let r = m.row(pane);
    m.button(r, "Двигать", Push::Ask(Do::Wipe(false)), Lit::Wipe(false));
    m.button(r, "Убирать лес", Push::Ask(Do::Wipe(true)), Lit::Wipe(true));
    m.ask(r, "Отменить", Do::Undo);
    m.ask(r, "Вернуть", Do::Redo);
    let chosen = m.part(pane);
    m.c.entity(chosen).insert(Box::Chosen);

    let new = m.part(pane);
    m.text(new, "Поставить новое", 17.0, INK);
    let r = m.row(new);
    for (s, t) in TABS {
        m.button(r, s, Push::Tab(t), Lit::Tab(t));
    }
    let find = Node { padding: UiRect::axes(px(8), px(5)), border_radius: BorderRadius::all(px(3)), ..default() };
    let find = m.c.spawn((Push::Find, Lit::Never, find, Make::paint(FIELD, On::Back), ChildOf(new))).id();
    let e = m.text(find, "Найти", 14.0, INK);
    m.c.entity(e).insert(Word::Find);
    // список прокручивается сам, а в низком окне вместе с панелью
    let list = Node { height: px(230), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), ..default() };
    m.c.spawn((Box::List, list, ScrollPosition::default(), Make::paint(Ink(INK.0, 0.05), On::Back), ChildOf(new)));

    let more = m.part(pane);
    m.slider(more, "Время суток", Slider::Hour);
    let foot = m.part(pane);
    let r = m.row(foot);
    m.button(r, "Сохранить", Push::Ask(Do::Save), Lit::Always);
    let e = m.button(r, "", Push::Reset, Lit::Never);
    m.c.entity(e).despawn_children();
    let t = m.text(e, "Сбросить всё", 14.0, INK);
    m.c.entity(t).insert(Word::Reset);
    m.ask(r, "Перезапустить: выровнять землю и траву", Do::Restart);
    m.ask(r, "Полёт без панели", Do::Leave(Wish::Fly));
    m.ask(r, "Выйти", Do::Leave(Wish::Leave));
    let place = ed.file.as_ref().map_or("Проверочный запуск: правки не записываются".into(), |f| format!("Файл карты: {}", f.display()));
    m.text(foot, &place, 12.0, Ink(INK.0, 0.55));
}

type Nodes<'w, 's, C> = Query<'w, 's, (Entity, &'static C, &'static ComputedNode, &'static UiGlobalTransform, Option<&'static CalculatedClip>)>;

/// Мышь над панелью, щелчки, ползунки, колесо и строка поиска.
#[allow(clippy::too_many_arguments)]
fn press(
    (mouse, wheel): (Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseScroll>),
    time: Res<Time<Real>>,
    window: Option<Single<&Window>>,
    mut typed: MessageReader<KeyboardInput>,
    mut ed: ResMut<Editor>,
    mut p: ResMut<Panel>,
    pushes: Nodes<Push>,
    boxes: Nodes<Box>,
    mut scrolls: Query<&mut ScrollPosition>,
    mut looks: Query<(Entity, &Lit, &Push, &mut Paint)>,
    ui: Res<Ui>,
) {
    let p = &mut *p;
    ed.deaf = ed.typing;
    let at = window.as_ref().and_then(|w| w.physical_cursor_position()).filter(|_| !ui.still);
    let inside = |node: &ComputedNode, place: &UiGlobalTransform, clip: Option<&CalculatedClip>| at.is_some_and(|c| node.contains_point(*place, c) && clip.is_none_or(|k| k.contains_point(c)));
    let under = |b: Box| boxes.iter().find(|q| *q.1 == b && inside(q.2, q.3, q.4)).map(|q| q.0);
    ed.over = under(Box::Pane).is_some();
    let hot = pushes.iter().find(|q| inside(q.2, q.3, q.4)).map(|q| q.0).filter(|_| ed.over);

    if mouse.just_pressed(MouseButton::Left) {
        ed.typing = false;
        p.held = hot;
        match hot.and_then(|e| pushes.get(e).ok()).map(|q| q.1.clone()) {
            Some(Push::Ask(d)) => ed.todo.push(d),
            Some(Push::Tab(t)) => p.tab = t,
            Some(Push::Find) => ed.typing = true,
            // второй щелчок в течение четырёх секунд
            Some(Push::Reset) if p.sure > time.elapsed_secs() => ed.todo.push(Do::Reset),
            Some(Push::Reset) => p.sure = time.elapsed_secs() + 4.0,
            Some(Push::Bar(_)) | None => {}
        }
    }
    if let Some((_, Push::Bar(s), node, place, _)) = p.held.and_then(|e| pushes.get(e).ok()) {
        if mouse.pressed(MouseButton::Left) {
            if let Some(x) = at.and_then(|c| node.normalize_point(*place, c)) {
                let [a, b, step] = s.range();
                let v = a + (b - a) * (x.x as f64 + 0.5).clamp(0.0, 1.0);
                ed.todo.push(Do::Slide(*s, (a + ((v - a) / step).round() * step).clamp(a, b)));
            }
        } else {
            ed.todo.push(Do::Settle);
        }
    }
    if !mouse.pressed(MouseButton::Left) {
        p.held = None;
    }
    if wheel.delta.y != 0.0 && ed.over {
        // список едет сам, вся панель под остальным
        if let Some((mut s, node)) = under(Box::List).or(under(Box::Pane)).and_then(|e| Some((scrolls.get_mut(e).ok()?, boxes.get(e).ok()?.2))) {
            // узел знает, где прокрутка на самом деле остановилась
            s.0.y = (node.scroll_position.y * node.inverse_scale_factor - wheel.delta.y.signum() * 60.0).max(0.0);
        }
    }

    for k in typed.read().filter(|k| k.state == ButtonState::Pressed) {
        if !ed.typing {
            continue;
        }
        match (&k.logical_key, &k.text) {
            (Key::Escape | Key::Enter, _) => ed.typing = false,
            (Key::Backspace, _) => _ = p.find.pop(),
            (_, Some(t)) => p.find.extend(t.chars().filter(|c| !c.is_control())),
            _ => {}
        }
    }

    ed.deaf |= ed.typing;

    for (e, lit, push, mut paint) in &mut looks {
        let on = match lit {
            Lit::Wipe(v) => ed.desk.wipe == *v,
            Lit::Deep(v) => ed.desk.deep == *v,
            Lit::Tab(t) => p.tab == *t,
            Lit::Always => true,
            Lit::Never | Lit::Row => false,
        };
        let ink = match push {
            Push::Bar(_) => continue,
            Push::Find => Ink(FIELD.0, if ed.typing { 1.0 } else { 0.8 }),
            _ if on => Ink([194.0, 53.0, 23.0], if hot == Some(e) { 1.0 } else { 0.9 }),
            _ if *lit == Lit::Row => Ink(INK.0, if hot == Some(e) { 0.16 } else { 0.0 }),
            _ => Ink(INK.0, if hot == Some(e) { 0.22 } else { 0.10 }),
        };
        if paint.ink != ink {
            paint.ink = ink;
        }
    }
}

/// Раздел выбранного: собирается заново, когда выбрали другое или сменили вариант.
fn chosen(mut commands: Commands, fonts: Res<Fonts>, world: Res<Baked>, ed: Res<Editor>, mut p: ResMut<Panel>, boxes: Query<(Entity, &Box)>) {
    let d = &ed.desk;
    let first = d.sel.first().map(|i| &d.recs[*i]);
    let mut key: Vec<String> = d.sel.iter().map(|i| i.to_string()).collect();
    key.push(format!("{} {} {:?}", d.wipe, d.ghost.is_empty(), first.map(|r| &r.now.look)));
    if p.shown.as_ref() == Some(&key) {
        return;
    }
    p.shown = Some(key);
    let Some((to, _)) = boxes.iter().find(|b| *b.1 == Box::Chosen) else { return };
    commands.entity(to).despawn_related::<Children>();
    let mut m = Make { c: &mut commands, fonts: &fonts };
    m.line(to);
    if d.wipe {
        m.dim(to, "Зажмите левую кнопку и ведите по земле. Колесо меняет размер кисти");
        m.slider(to, "Кисть", Slider::Brush);
        let r = m.row(to);
        m.button(r, "Деревья и кусты", Push::Ask(Do::Deep(false)), Lit::Deep(false));
        m.button(r, "И камни с мелочью", Push::Ask(Do::Deep(true)), Lit::Deep(true));
        m.dim(to, "Модели кистью не трогаются, только лес");
        return;
    }
    let Some(r) = first else {
        m.dim(to, "Щёлкните по модели, машине или животному");
        return;
    };
    let one = d.sel.len() == 1;
    let title = if one { r.name.clone() } else { format!("Выбрано: {}", d.sel.len()) };
    m.text(to, &title, 17.0, AMBER);
    let model = r.what == What::Model;
    if model && one {
        let e = m.dim(to, "");
        m.c.entity(e).insert(Word::Sizes);
    }
    if r.what != What::Herd {
        m.slider(to, "Поворот", Slider::Turn);
    }
    if model {
        m.slider(to, "Размер", Slider::Size);
        m.slider(to, "Высота", Slider::Height);
        m.slider(to, "Наклон", Slider::Pitch);
    }
    if r.what == What::Herd && one {
        m.slider(to, "Голов", Slider::Heads);
    }
    let row = m.row(to);
    m.ask(row, "Копия", Do::Copy);
    m.ask(row, "Удалить", Do::Kill);
    if model {
        m.ask(row, "На землю", Do::Flat);
        if world.models.next(&r.id, &r.now.look, &r.cls).is_some() {
            m.ask(row, "Другой вариант", Do::Other);
        }
        if d.ghost.is_empty() {
            m.ask(row, "Выбрать всё вокруг", Do::Around);
        }
    }
    if model && matches!(r.cls.as_str(), "big" | "prop") {
        let row = Node { column_gap: px(8), padding: UiRect::vertical(px(3)), ..default() };
        let row = m.c.spawn((Push::Ask(Do::Pad), Lit::Row, row, Make::paint(Ink(INK.0, 0.0), On::Back), ChildOf(to))).id();
        let tick = Node { width: px(14), height: px(14), margin: UiRect::top(px(2)), flex_shrink: 0.0, border_radius: BorderRadius::all(px(2)), ..default() };
        m.c.spawn((Tick, tick, Make::paint(TICK, On::Back), ChildOf(row)));
        m.text(row, "Ровная земля под моделью, после перезапуска", 14.0, INK);
    }
    // «Вид модели»: только то, из чего есть выбор среди готовых файлов
    if model && one {
        for (k, all) in world.models.choices(&r.id, &r.cls) {
            m.dim(to, label(&k));
            let row = m.row(to);
            for v in all {
                let on = r.now.look.over.get(&k).unwrap_or(&Value::Null) == &v;
                m.button(row, &word(&v), Push::Ask(Do::Choose(k.clone(), v)), if on { Lit::Always } else { Lit::Never });
            }
        }
    }
}

/// Значение черты словом.
fn word(v: &Value) -> String {
    match v {
        Value::Null => "как обычно".into(),
        Value::String(s) => s.clone(),
        v => v.to_string().replace('.', ","),
    }
}

/// Поверхности, звери и заготовки в списке не показываются.
fn offered(m: &Model) -> bool {
    !matches!(m.kind.as_str(), "surface" | "animal") && m.cls != "animal" && !["riverbank", "mountains", "clouds", "meadow", "drygrass", "mark-"].iter().any(|k| m.id.starts_with(k)) && m.id != "moss"
}

/// Список под строкой поиска.
#[allow(clippy::too_many_arguments)]
fn list(mut commands: Commands, fonts: Res<Fonts>, world: Res<Baked>, land: Res<Land>, sights: Res<Sights>, mut p: ResMut<Panel>, mut boxes: Query<(Entity, &Box, &mut ScrollPosition)>) {
    let key = (p.tab, p.find.trim().to_lowercase());
    if p.listed.as_ref() == Some(&key) && !sights.is_changed() {
        return;
    }
    let (tab, find) = key.clone();
    p.listed = Some(key);
    let Some((to, _, mut scroll)) = boxes.iter_mut().find(|b| *b.1 == Box::List) else { return };
    scroll.0.y = 0.0;
    commands.entity(to).despawn_related::<Children>();
    let mut all: Vec<(String, Do)> = Vec::new();
    let start = |what, id: &str| Do::Start(what, id.into());
    if matches!(tab, Tab::All | Tab::Kind(_)) {
        let mut seen = std::collections::HashSet::new();
        let fits = |m: &Model| if let Tab::Kind(k) = tab { m.kind == k } else { true };
        all.extend(world.models.all.iter().filter(|m| offered(m) && fits(m) && seen.insert(m.id.as_str())).map(|m| (if m.name.is_empty() { m.id.clone() } else { m.name.clone() }, start(What::Model, &m.id))));
    }
    if matches!(tab, Tab::All | Tab::Cars) {
        all.extend(ORDER.iter().filter_map(|id| land.cars.get(*id)).filter(|p| !p.trailer).map(|p| (p.name.clone(), start(What::Car, &p.id))));
    }
    if matches!(tab, Tab::All | Tab::Herds) {
        all.extend(KINDS.iter().filter_map(|k| world.models.all.iter().find(|m| m.id == k.id)).map(|m| (m.name.clone(), start(What::Herd, &m.id))));
    }
    if tab == Tab::Places {
        all.extend(sights.places.iter().enumerate().filter(|(_, p)| p.kind != "grove").map(|(i, p)| (p.name.clone(), Do::Go(i))));
    }
    all.retain(|q| q.0.to_lowercase().contains(&find));
    // «Ё» стоит рядом с «Е»
    all.sort_by_key(|q| q.0.to_lowercase().replace('ё', "е"));
    let mut m = Make { c: &mut commands, fonts: &fonts };
    for (name, d) in all {
        let node = Node { padding: UiRect::axes(px(9), px(3)), flex_shrink: 0.0, ..default() };
        let e = m.c.spawn((Push::Ask(d), Lit::Row, node, Make::paint(Ink(INK.0, 0.0), On::Back), ChildOf(to))).id();
        m.text(e, &name, 14.0, INK);
    }
}

/// Бегунки, значения и число правок.
#[allow(clippy::too_many_arguments)]
fn levels(time: Res<Time<Real>>, world: Res<Baked>, ed: Res<Editor>, skies: Res<Skies>, rig: Res<Rig>, p: Res<Panel>, mut thumbs: Query<(&Thumb, &mut Node)>, mut words: Query<(&Word, &mut Text)>, mut speed: Query<&mut Caption, With<Speed>>, mut ticks: Query<&mut Paint, With<Tick>>) {
    let hour = skies.sky.env.time;
    for (Thumb(s), mut n) in &mut thumbs {
        let [a, b, _] = s.range();
        let left = percent(((ed.level(*s, hour) - a) / (b - a)).clamp(0.0, 1.0) as f32 * 100.0);
        if n.left != left {
            n.left = left;
        }
    }
    for (w, mut t) in &mut words {
        let s = match w {
            Word::Stat => format!("Изменений: {}. {}", ed.desk.changes(), if ed.desk.saved { "Сохранено" } else { "Сохраняю" }),
            Word::Find if ed.typing => format!("{}|", p.find),
            Word::Find if p.find.is_empty() => "Найти".into(),
            Word::Find => p.find.clone(),
            Word::Reset => if p.sure > time.elapsed_secs() { "Точно сбросить?" } else { "Сбросить всё" }.into(),
            Word::Sizes => {
                let r = ed.desk.sel.first().map(|i| &ed.desk.recs[*i]);
                let b = r.and_then(|r| Some((world.models.near(world.models.closest(&r.id, &r.now.look, &r.cls)?)?, r.now.s)));
                b.map_or(String::new(), |(b, s)| sizes(&b, s))
            }
            Word::Level(s) => {
                let v = ed.level(*s, hour);
                match s {
                    Slider::Turn | Slider::Pitch => format!("{v:.0}°"),
                    Slider::Size => format!("{v:.0}%"),
                    Slider::Height => format!("{v:.1} м").replace('.', ","),
                    Slider::Heads => format!("{v:.0}"),
                    Slider::Brush => format!("{v:.0} м"),
                    Slider::Hour => sun::clock(v),
                }
            }
        };
        if t.0 != s {
            t.0 = s;
        }
    }
    let level = ed.desk.sel.first().is_some_and(|i| ed.desk.recs[*i].now.pad);
    for mut p in &mut ticks {
        let ink = if level { RED } else { TICK };
        if p.ink != ink {
            p.ink = ink;
        }
    }
    for mut c in &mut speed {
        let runs = vec![run(format!("Скорость полёта {:.0} км/ч", rig.speed * 3.6))];
        if c.runs != runs {
            c.runs = runs;
        }
    }
}
