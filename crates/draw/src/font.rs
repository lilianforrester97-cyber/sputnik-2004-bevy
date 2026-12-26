//! Буквы контурами: ширина строки и путь для заливки и обводки.
use crate::canvas::Path;
use std::sync::Mutex;
use swash::{
    FontRef,
    scale::ScaleContext,
    shape::ShapeContext,
    text::Script,
    zeno::{PathData, Transform},
};

pub struct Face {
    data: Vec<u8>,
    work: Mutex<(ShapeContext, ScaleContext)>,
}

pub struct Line {
    /// Базовая линия на y = 0, y вниз.
    pub path: Path,
    pub w: f32,
    /// Куда опустить базовую линию, чтобы середина строки попала в нужную точку.
    pub mid: f32,
}

impl Face {
    /// `None`, если это не шрифт.
    pub fn new(data: Vec<u8>) -> Option<Face> {
        FontRef::from_index(&data, 0)?;
        Some(Face { data, work: Mutex::default() })
    }
    pub fn has(&self, c: char) -> bool {
        self.font().charmap().map(c) != 0
    }
    fn font(&self) -> FontRef<'_> {
        FontRef::from_index(&self.data, 0).expect("шрифт проверен при загрузке")
    }

    /// Цифры одинаковой ширины; толщина действует у переменных шрифтов.
    pub fn line(&self, s: &str, px: f32, weight: f32, slant: bool) -> Line {
        let font = self.font();
        let mut work = self.work.lock().unwrap_or_else(|e| e.into_inner());
        let (shape, scale) = &mut *work;
        let script = if s.chars().any(|c| ('\u{400}'..'\u{500}').contains(&c)) { Script::Cyrillic } else { Script::Latin };
        let axes = [("wght", weight)];
        let mut shaper = shape.builder(font).script(script).size(px).features(&[("tnum", 1u16)]).variations(&axes).build();
        shaper.add_str(s);
        let (mut glyphs, mut x) = (Vec::new(), 0.0);
        shaper.shape_with(|c| {
            for g in c.glyphs {
                glyphs.push((g.id, x + g.x, g.y));
                x += g.advance;
            }
        });
        let mut pen = scale.builder(font).size(px).hint(false).variations(&axes).build();
        let mut path = Path::new();
        for (id, gx, gy) in glyphs {
            if let Some(o) = pen.scale_outline(id) {
                let t = Transform::new(1.0, 0.0, if slant { 0.21 } else { 0.0 }, -1.0, gx, -gy);
                path.extend(o.path().commands().map(|c| c.transform(&t)));
            }
        }
        let m = font.metrics(&[]);
        let up = px * m.ascent / (m.ascent + m.descent).max(1.0);
        Line { path, w: x, mid: up - px / 2.0 }
    }
    pub fn width(&self, s: &str, px: f32, weight: f32) -> f32 {
        self.line(s, px, weight, false).w
    }
}
