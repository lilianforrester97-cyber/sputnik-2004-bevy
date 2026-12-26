//! Экраны: узлы создаются один раз при запуске, дальше меняются только цвета и подписи.
use super::{
    Fonts, Screen,
    control::{Act, Choice, Clock, Fill, Item, Kind, Knob, Level, SkyPicture, Tune, Warm},
    hud::{Links, PadNote, Part, Way},
    kit::{AMBER, Caption, INK, On, Page, Paint, RED, Run, Shade, dark, run},
    map::BigPicture,
};
use crate::{camera::View, drive::Land};
use bevy::{
    prelude::*,
    text::{FontFeatureTag, LetterSpacing, LineHeight},
};
use sputnik_core::{
    save::{Grass, Quality, Trees},
    sky::{ORDER, Wonder},
};
use sputnik_draw::{Ink, sun};

/// Машины гаража: (ключ паспорта, имя).
type Rides = [(&'static str, &'static [(&'static str, &'static str)]); 4];
const CARS: Rides = [
    (
        "Легковые",
        &[
            ("bmw-e34-touring", "BMW E34"),
            ("vaz-2107", "ВАЗ-2107"),
            ("niva", "Нива"),
            ("uaz469", "УАЗ-469"),
            ("volga", "Волга"),
            ("vaz2109", "ВАЗ-2109"),
            ("mosk2141", "Москвич"),
            ("oka", "Ока"),
            ("mark2", "Mark II"),
        ],
    ),
    ("Фургоны", &[("buhanka", "Буханка"), ("gazelle", "ГАЗель")]),
    ("Грузовые", &[("zil130", "ЗИЛ-130"), ("ural4320", "Урал, лесовоз"), ("kamaz5410", "КАМАЗ-5410"), ("paz3205", "ПАЗ-3205")]),
    ("Мото, трактор", &[("uralmoto", "Урал с коляской"), ("izh", "ИЖ Планета-5"), ("mtz82", "МТЗ-82")]),
];
/// Цвета: (ключ, имя, краска).
pub const COLORS: [(&str, &str, Option<u32>); 11] = [
    ("stock", "Заводской", None),
    ("white", "Белый", Some(0xd6d5d0)),
    ("silver", "Серебро", Some(0xa0a4a8)),
    ("graphite", "Графит", Some(0x45484c)),
    ("black", "Чёрный", Some(0x18191c)),
    ("blue", "Синий", Some(0x1c429a)),
    ("cherry", "Вишня", Some(0x6d1422)),
    ("red", "Красный", Some(0xa81a12)),
    ("green", "Зелёный", Some(0x25523a)),
    ("sand", "Песок", Some(0xb99a68)),
    ("yellow", "Жёлтый", Some(0xd89c20)),
];
type Keys = [(&'static str, &'static [(&'static str, &'static str)]); 3];
/// Управление. Замера (F8) здесь пока нет.
const KEYS: Keys = [
    ("Езда", &[("W A S D", "газ, тормоз, руль"), ("Стрелки", "то же самое"), ("Пробел", "ручник"), ("Z  V", "передача ниже, выше"), ("R", "вернуться на дорогу")]),
    (
        "Машина",
        &[
            ("L", "фары"),
            ("Q  E", "поворотники"),
            ("X", "аварийка"),
            ("F", "дворники"),
            ("H", "сигнал"),
            ("N", "радио"),
            ("Enter", "пересесть в машину рядом"),
            ("B", "прицепить, отцепить"),
            ("U", "продвинутая графика"),
            ("O", "дальняя трава и размытие"),
            ("J", "деревья: основные, самые лёгкие, полные"),
            ("K", "трава: обычная, густая"),
            ("Y", "гараж"),
        ],
    ),
    ("Вокруг", &[("M", "карта"), ("C", "камера"), ("T", "время вперёд"), ("G", "другая погода"), ("P", "фоторежим"), ("I", "свободный полёт"), ("F2, Tab", "редактор карты"), ("Esc", "пауза")]),
];

const SIDE: &[(f32, f32)] = &[(0.0, 0.80), (0.36, 0.71), (0.55, 0.54), (0.84, 0.0)];
const WIDE: &[(f32, f32)] = &[(0.0, 0.82), (0.62, 0.76), (1.0, 0.40)];

/// Сборщик одного экрана: помнит порядок пунктов и номер ряда.
struct Sheet<'a, 'w, 's> {
    c: &'a mut Commands<'w, 's>,
    fonts: &'a Fonts,
    page: Screen,
    order: u16,
    row: u16,
}

fn col() -> Node {
    Node { flex_direction: FlexDirection::Column, ..default() }
}

impl Sheet<'_, '_, '_> {
    fn root(&mut self, shade: Option<(&'static [(f32, f32)], f32, f32)>) -> Entity {
        let node = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), display: Display::None, ..default() };
        // приборы под остальными экранами
        let mut e = self.c.spawn((Page { at: self.page, alpha: 0.0 }, node, GlobalZIndex(i32::from(self.page != Screen::Drive))));
        if let Some((stops, angle, len)) = shade {
            e.insert((Shade { page: self.page, stops, angle, len }, BackgroundGradient::default()));
        }
        e.id()
    }
    /// Столбец меню слева.
    fn column(&mut self, wide: bool) -> Entity {
        let root = self.root(Some((if wide { WIDE } else { SIDE }, LinearGradient::TO_RIGHT, 0.0)));
        self.node(root, Node { position_type: PositionType::Absolute, left: rem(84), top: rem(64), bottom: rem(56), width: rem(760), ..col() })
    }
    fn node(&mut self, to: Entity, n: Node) -> Entity {
        self.c.spawn((n, ChildOf(to))).id()
    }
    fn paint(&self, ink: Ink, k: f32, on: On) -> Paint {
        Paint { page: self.page, ink, k, on }
    }
    fn font(&self, size: f32, weight: u16) -> TextFont {
        TextFont { font: self.fonts.handle.clone().into(), font_size: FontSize::Rem(size), weight: FontWeight(weight), font_features: [FontFeatureTag::TABULAR_FIGURES].into(), ..default() }
    }
    /// Строка текста: размер, толщина, непрозрачность, высота строки.
    fn text(&mut self, to: Entity, s: &str, size: f32, weight: u16, ink: Ink, line: f32) -> Entity {
        let look = (Text::new(s), self.font(size, weight), LineHeight::RelativeToFont(line), TextLayout::no_wrap(), self.paint(ink, 1.0, On::Text));
        self.c.spawn((look, ChildOf(to))).id()
    }
    fn plain(&mut self, to: Entity, s: &str) -> Entity {
        self.text(to, s, 19.0, 400, INK, 1.35)
    }
    fn title(&mut self, to: Entity) {
        let e = self.text(to, "СПУТНИК ", 104.0, 300, INK, 1.0);
        self.c.entity(e).insert(LetterSpacing::Rem(1.25));
        let span = (TextSpan::new("2004"), self.font(104.0, 300), LineHeight::RelativeToFont(1.0), LetterSpacing::Rem(1.25), self.paint(Ink(INK.0, 0.74), 1.0, On::Text));
        self.c.spawn((span, ChildOf(e)));
    }
    fn head(&mut self, to: Entity, s: &str) {
        self.text(to, s, 56.0, 300, INK, 1.05);
    }
    fn sub(&mut self, to: Entity, s: &str, top: f32) -> Entity {
        let e = self.text(to, s, 21.0, 400, Ink(INK.0, 0.82), 1.35);
        self.c.entity(e).insert(Node { margin: UiRect::top(rem(top)), ..default() });
        e
    }
    fn item(&mut self, kind: Kind, act: Act) -> Item {
        self.order += 1;
        Item { page: self.page, order: self.order, row: self.row, kind, act }
    }

    /* ---------- пункты меню ---------- */
    fn nav(&mut self, to: Entity) -> Entity {
        self.node(to, Node { align_items: AlignItems::FlexStart, margin: UiRect::top(rem(44)), ..col() })
    }
    fn button(&mut self, to: Entity, s: &str, act: Act) {
        self.big(to, s, act, 27.0, 1.25, 0.0);
    }
    /// Главный пункт.
    fn go(&mut self, to: Entity, s: &str, act: Act) {
        self.big(to, s, act, 46.0, 1.15, 10.0);
    }
    fn big(&mut self, to: Entity, s: &str, act: Act, size: f32, line: f32, below: f32) {
        self.row += 1;
        let node = Node { padding: UiRect { left: px(0), right: rem(18), top: rem(6), bottom: rem(6) }, margin: UiRect::bottom(rem(below)), align_items: AlignItems::Center, ..default() };
        // стрелка вырастает слева
        let arrow = Node { position_type: PositionType::Absolute, left: px(0), top: percent(50), margin: UiRect::top(rem(-2)), width: px(0), height: rem(4), ..default() };
        let arrow = self.c.spawn((arrow, ImageNode::default().with_mode(NodeImageMode::Stretch), self.paint(RED, 1.0, On::Image), super::control::Arrow)).id();
        let item = self.item(Kind::Nav, act);
        let e = self.c.spawn((item, node, Warm { t: 0.0, part: arrow, text: Entity::PLACEHOLDER }, ChildOf(to))).id();
        self.c.entity(arrow).insert(ChildOf(e));
        let text = self.text(e, s, size, 400, INK, line);
        self.c.entity(e).insert(Warm { t: 0.0, part: arrow, text });
    }

    /* ---------- ряды ---------- */
    /// Ряд: подпись слева, справа место для вариантов.
    fn line(&mut self, to: Entity, label: &str, wide: bool) -> Entity {
        self.row += 1;
        let (left, tall, align) = if wide { (260, 50, AlignItems::Center) } else { (150, 42, AlignItems::Baseline) };
        let row = self.node(to, Node { min_height: rem(tall), align_items: align, ..default() });
        let cell = self.node(row, Node { width: rem(left), flex_shrink: 0.0, ..default() });
        let e = self.text(cell, label, 19.0, 400, Ink(INK.0, 0.78), 1.35);
        self.c.entity(e).insert(TextLayout::default());
        self.node(row, Node { flex_wrap: FlexWrap::Wrap, column_gap: rem(24), flex_grow: 1.0, flex_basis: px(0), align_items: AlignItems::Center, ..default() })
    }
    fn option(&mut self, to: Entity, s: &str, kind: Kind, act: Act) {
        let line = Node { position_type: PositionType::Absolute, left: px(0), bottom: rem(4), width: px(0), height: rem(2.5), min_height: px(2), ..default() };
        let line = self.c.spawn((line, self.paint(AMBER, 1.0, On::Back))).id();
        let item = self.item(kind, act);
        let e = self.c.spawn((item, Node { padding: UiRect::vertical(rem(7)), ..default() }, frame(5.0), ChildOf(to))).id();
        self.c.entity(line).insert(ChildOf(e));
        let text = self.plain(e, s);
        self.c.entity(e).insert(Warm { t: 0.0, part: line, text });
    }
    fn radio<'x>(&mut self, to: Entity, label: &str, wide: bool, all: impl IntoIterator<Item = (&'x str, Act)>) {
        let row = self.line(to, label, wide);
        for (s, act) in all {
            self.option(row, s, Kind::Radio, act);
        }
    }
    fn yes_no(&mut self, to: Entity, label: &str, make: fn(bool) -> Choice) {
        self.radio(to, label, true, [("Да", Act::Set(make(true))), ("Нет", Act::Set(make(false)))]);
    }
    fn slider(&mut self, to: Entity, label: &str, knob: Knob) {
        let row = self.line(to, label, true);
        let item = self.item(Kind::Slider, Act::Slide(knob));
        let bar = self.c.spawn((item, Node { width: rem(330), height: rem(34), margin: UiRect::right(rem(-2)), ..default() }, frame(4.0), ChildOf(row))).id();
        let mid = |n: Node| Node { position_type: PositionType::Absolute, left: px(0), top: percent(50), ..n };
        self.c.spawn((mid(Node { width: percent(100), height: px(3), margin: UiRect::top(px(-1.5)), ..default() }), self.paint(Ink(INK.0, 0.36), 1.0, On::Back), ChildOf(bar)));
        self.c.spawn((mid(Node { height: px(3), margin: UiRect::top(px(-1.5)), ..default() }), self.paint(INK, 1.0, On::Back), Fill(knob, false), ChildOf(bar)));
        let thumb = Node { width: rem(7), height: rem(26), margin: UiRect::top(rem(-13)), border_radius: BorderRadius::all(px(1)), ..default() };
        self.c.spawn((mid(thumb), self.paint(RED, 1.0, On::Back), Fill(knob, true), ChildOf(bar)));
        let value = self.plain(row, "");
        self.c.entity(value).insert(Level(knob));
    }

    /// Часы и дуга солнца.
    fn sky(&mut self, to: Entity) {
        self.row += 1;
        let e = self.text(to, "00:00", 34.0, 300, INK, 1.1);
        self.c.entity(e).insert(Clock);
        let item = self.item(Kind::Sky, Act::Time);
        let bar = self.c.spawn((item, Node { width: rem(sun::W), height: rem(sun::H), margin: UiRect::bottom(rem(10)), ..default() }, ChildOf(to))).id();
        let at = Node { position_type: PositionType::Absolute, left: rem(-sun::PAD), top: px(0), width: rem(sun::W + sun::PAD * 2.0), height: rem(sun::H), ..default() };
        self.c.spawn((SkyPicture(self.page), at, ImageNode::default().with_mode(NodeImageMode::Stretch), self.paint(INK, 1.0, On::Image), ChildOf(bar)));
    }
    fn weather(&mut self, to: Entity) {
        let all = [("Меняется сама", Act::Weather(None))].into_iter().chain(ORDER.map(|w| (w.name(), Act::Weather(Some(w)))));
        self.radio(to, "Погода", false, all);
    }
    /// Доля грязи («Смыть пыль, 40%») появится вместе с самой грязью.
    fn wash(&mut self, to: Entity, wide: bool) {
        let row = self.line(to, "Мойка", wide);
        self.option(row, "Помыть машину", Kind::Plain, Act::Wash(true, true));
        for (s, dust) in [("Смыть пыль", true), ("Смыть грязь", false)] {
            self.option(row, s, Kind::Plain, Act::Wash(dust, !dust));
        }
    }
    fn foot(&mut self, to: Entity) -> Entity {
        self.node(to, Node { margin: UiRect::top(auto()), ..col() })
    }
    /// Надпись с обводкой: пары «клавиша, что делает».
    fn tips(&mut self, to: Entity, all: &[(&str, &str)], hud: bool) {
        for (k, what) in all {
            let c = Caption { runs: vec![Run(k.to_string(), AMBER, 9.0), run(*what)], px: 19.0, hud };
            self.c.spawn((c, ImageNode::default(), self.paint(INK, 1.0, On::Image), ChildOf(to)));
        }
    }
}

/// Рамка выбора клавишами; пока не выбрано, прозрачна.
fn frame(gap: f32) -> Outline {
    Outline { width: px(2), offset: rem(gap), color: Color::NONE }
}

pub fn build(mut commands: Commands, fonts: Res<Fonts>, land: Res<Land>) {
    let mut s = Sheet { c: &mut commands, fonts: &fonts, page: Screen::Drive, order: 0, row: 0 };
    dials(&mut s);

    s.page = Screen::Menu;
    let c = s.column(false);
    s.title(c);
    let km = land.map.roads.iter().map(|r| r.len).sum::<f64>() / 1000.0;
    s.sub(c, &format!("Алтай, {km:.0} км дорог"), 14.0);
    let n = s.nav(c);
    s.go(n, "Поехали", Act::Start);
    s.button(n, "Гараж", Act::Open(Screen::Garage));
    s.button(n, "Свободный полёт", Act::Fly);
    s.button(n, "Редактор карты", Act::Edit);
    s.button(n, "Настройки", Act::Open(Screen::Settings));
    s.button(n, "Управление", Act::Open(Screen::Controls));
    let f = s.foot(c);
    s.sky(f);
    s.weather(f);

    s.page = Screen::Pause;
    let c = s.column(false);
    s.head(c, "Пауза");
    let n = s.nav(c);
    for (t, act) in [
        ("Продолжить", Act::Resume),
        ("Гараж", Act::Open(Screen::Garage)),
        ("Карта", Act::Map),
        ("Фоторежим", Act::Photo),
        ("Свободный полёт", Act::Fly),
        ("Редактор карты", Act::Edit),
        ("Настройки", Act::Open(Screen::Settings)),
        ("Управление", Act::Open(Screen::Controls)),
        ("Вернуться на дорогу", Act::ToRoad),
        ("Начать заново", Act::Restart),
    ] {
        s.button(n, t, act);
    }
    let f = s.foot(c);
    s.sky(f);
    s.weather(f);
    s.radio(f, "Камера", false, [("Сзади", View::Chase), ("Дальше", View::Far), ("Капот", View::Hood), ("Сбоку", View::Side)].map(|(t, v)| (t, Act::View(v))));
    s.wash(f, false);
    let row = s.line(f, "Увидеть сейчас", false);
    for (t, w) in [("Радугу", Wonder::Bow), ("Звездопад", Wonder::Stars), ("Сияние", Wonder::Aurora)] {
        s.option(row, t, Kind::Plain, Act::Wonder(w));
    }
    let row = s.line(f, "Радио", false);
    for (t, o) in [("Включить", Tune::On), ("Другая станция", Tune::Next), ("Выключить", Tune::Off)] {
        s.option(row, t, Kind::Plain, Act::Radio(o));
    }

    s.page = Screen::Settings;
    let c = s.column(true);
    s.head(c, "Настройки");
    let set = s.node(c, Node { margin: UiRect::top(rem(30)), ..col() });
    s.radio(set, "Графика", true, Quality::ALL.iter().map(|q| (q.label(), Act::Set(Choice::Quality(*q)))));
    s.radio(set, "Коробка передач", true, [("Автомат", Act::Set(Choice::Auto(true))), ("Ручная", Act::Set(Choice::Auto(false)))]);
    for (t, k) in [("Сутки длятся", Knob::Day), ("Чувствительность", Knob::Sens), ("Громкость", Knob::Master), ("Мотор", Knob::Engine), ("Природа и дорога", Knob::Nature), ("Радио", Knob::Radio)] {
        s.slider(set, t, k);
    }
    s.yes_no(set, "Приборы и карта", Choice::Hud);
    s.yes_no(set, "Продвинутая графика", Choice::Adv);
    s.radio(set, "Деревья", true, Trees::ALL.iter().map(|q| (q.label(), Act::Set(Choice::Trees(*q)))));
    s.radio(set, "Трава", true, Grass::ALL.iter().filter(|q| **q != Grass::Full).map(|q| (q.label(), Act::Set(Choice::Grass(*q)))));
    s.yes_no(set, "Трава до 200 метров, даль размыта", Choice::Vista);
    s.slider(set, "Сила размытия", Knob::Blur);
    s.yes_no(set, "Кадры в секунду", Choice::Fps);
    let n = s.nav(c);
    s.button(n, "Назад", Act::Back);

    s.page = Screen::Garage;
    let c = s.column(false);
    s.head(c, "Гараж");
    s.sub(c, "На карте можно пересесть в любую стоящую машину: подъедьте и нажмите Enter", 14.0);
    let set = s.node(c, Node { margin: UiRect::top(rem(30)), ..col() });
    for (t, all) in CARS {
        s.radio(set, t, true, all.iter().map(|(id, name)| (*name, Act::Car(id))));
    }
    s.radio(set, "Цвет", true, COLORS.iter().map(|(id, name, _)| (*name, Act::Color(id))));
    s.radio(set, "Прицеп", true, [("Нет", -1), ("Пустой", 0), ("Полог", 1), ("Тент", 2), ("Дрова", 3)].map(|(t, k)| (t, Act::Trailer(k))));
    s.wash(set, true);
    let n = s.nav(c);
    s.go(n, "Поехали", Act::Ride);
    s.button(n, "Назад", Act::Back);

    s.page = Screen::Controls;
    let c = s.column(true);
    s.head(c, "Управление");
    let three = s.node(c, Node { column_gap: rem(64), margin: UiRect::top(rem(38)), ..default() });
    for (t, all) in KEYS {
        let one = s.node(three, Node { flex_shrink: 0.0, ..col() });
        let head = s.text(one, t, 27.0, 400, INK, 1.35);
        s.c.entity(head).insert(Node { margin: UiRect::bottom(rem(14)), ..default() });
        let table = s.node(one, Node { column_gap: rem(20), ..default() });
        let [left, right] = [0, 1].map(|_| s.node(table, Node { row_gap: rem(11), flex_shrink: 0.0, ..col() }));
        for (k, what) in all {
            s.text(left, k, 19.0, 400, AMBER, 1.35);
            s.plain(right, what);
        }
    }
    let note = s.sub(c, "", 40.0);
    s.c.entity(note).insert(PadNote);
    let n = s.nav(c);
    s.button(n, "Назад", Act::Back);

    // фоторежим: подсказки внизу и кнопка «Снимок» с красной чертой
    s.page = Screen::Photo;
    let root = s.root(Some((&[(0.0, 0.74), (1.0, 0.0)], LinearGradient::TO_TOP, 170.0)));
    let bar = s.node(root, Node { position_type: PositionType::Absolute, left: rem(84), right: rem(84), bottom: rem(30), align_items: AlignItems::Baseline, column_gap: rem(30), ..default() });
    s.tips(bar, &[("Мышь", "взгляд"), ("W A S D", "полёт"), ("Enter", "снимок"), ("Esc", "назад")], false);
    let item = s.item(Kind::Shot, Act::Shot);
    let shot = Node { margin: UiRect::left(auto()), padding: UiRect::bottom(rem(3)), ..default() };
    let shot = s.c.spawn((item, shot, frame(5.0), ChildOf(bar))).id();
    let line = Node { position_type: PositionType::Absolute, left: px(0), right: px(0), bottom: px(0), height: rem(3), ..default() };
    s.c.spawn((line, s.paint(RED, 1.0, On::Back), ChildOf(shot)));
    s.c.spawn((Caption { runs: vec![run("Снимок")], px: 30.0, hud: false }, ImageNode::default(), s.paint(INK, 1.0, On::Image), ChildOf(shot)));

    // свободный полёт
    s.page = Screen::Fly;
    let root = s.root(None);
    let at = Node { position_type: PositionType::Absolute, left: rem(22), top: rem(18), ..default() };
    let speed = s.node(root, at);
    s.c.spawn((Part::Flight, Caption { runs: vec![run("Свободный полёт")], px: 19.0, hud: false }, ImageNode::default(), s.paint(INK, 1.0, On::Image), ChildOf(speed)));
    let bar = s.node(root, Node { position_type: PositionType::Absolute, left: rem(22), right: rem(22), bottom: rem(18), flex_wrap: FlexWrap::Wrap, column_gap: rem(24), row_gap: rem(3), ..default() });
    s.tips(bar, &[("W A S D", "лететь"), ("Мышь", "зажать и смотреть"), ("E Q", "выше, ниже"), ("Shift", "быстрее"), ("Колесо", "скорость"), ("T", "время"), ("Enter", "поставить машину сюда"), ("Tab", "редактор"), ("Esc", "выйти")], false);

    // большая карта и полоса подсказок под ней
    s.page = Screen::Map;
    let root = s.root(None);
    let back = s.paint(sputnik_draw::hex(0x8a7f5a), 1.0, On::Back);
    s.c.entity(root).insert(back);
    let full = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    s.c.spawn((BigPicture, full, ImageNode::default().with_mode(NodeImageMode::Stretch), s.paint(INK, 1.0, On::Image), ChildOf(root)));
    let bar = Node { position_type: PositionType::Absolute, left: px(0), right: px(0), bottom: px(0), padding: UiRect::axes(rem(30), rem(13)), column_gap: rem(34), justify_content: JustifyContent::FlexEnd, ..default() };
    let bar = s.c.spawn((bar, s.paint(dark(0.78), 1.0, On::Back), ChildOf(root))).id();
    for (k, what) in [("Щелчок по месту", "переехать туда"), ("Белые точки", "машины, в них можно пересесть"), ("Жёлтые", "прицепы"), ("M", "закрыть")] {
        let one = s.node(bar, Node { column_gap: rem(9), ..default() });
        s.text(one, k, 19.0, 400, AMBER, 1.35);
        s.plain(one, what);
    }

    // сообщения и чернота поверх всего
    let say = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let say = commands.spawn((say, GlobalZIndex(10))).id();
    let mut line = |part: Part, way: Way| {
        let at = commands.spawn((way, Node { position_type: PositionType::Absolute, left: px(0), right: px(0), justify_content: JustifyContent::Center, ..default() }, ChildOf(say))).id();
        commands.spawn((part, Caption { runs: Vec::new(), px: 24.0, hud: true }, ImageNode { color: Color::NONE, ..default() }, ChildOf(at))).id()
    };
    let (toast, hint) = (line(Part::Toast, Way { bottom: 64.0 + 24.0 * 1.35, ..Way::default() }), line(Part::Hint, Way { bottom: 64.0, ..Way::default() }));
    let black = Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() };
    let black = commands.spawn((black, BackgroundColor(Color::NONE), GlobalZIndex(20))).id();
    commands.insert_resource(Links { say, toast, hint, black });
}

/// Приборы, карта вокруг машины, часы, кадры. Места по единице приборов ставит hud.rs.
fn dials(s: &mut Sheet) {
    let root = s.root(None);
    for (part, way) in [(Part::Dash, Way { right: 26.0, bottom: 24.0, ..Way::default() }), (Part::Chart, Way { left: 26.0, bottom: 24.0, ..Way::default() })] {
        let node = Node { position_type: PositionType::Absolute, ..default() };
        s.c.spawn((part, way, node, ImageNode::default().with_mode(NodeImageMode::Stretch), s.paint(INK, 1.0, On::Image), ChildOf(root)));
    }
    for (part, way, px) in [(Part::Now, Way { left: 36.0, top: 26.0, ..Way::default() }, 23.0), (Part::Fps, Way { right: 36.0, top: 26.0, ..Way::default() }, 18.0)] {
        let at = s.c.spawn((way, Node { position_type: PositionType::Absolute, ..default() }, ChildOf(root))).id();
        s.c.spawn((part, Caption { runs: Vec::new(), px, hud: true }, ImageNode::default(), s.paint(INK, 1.0, On::Image), ChildOf(at)));
    }
}
