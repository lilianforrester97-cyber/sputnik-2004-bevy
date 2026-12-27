//! Рельеф под новые ровные площадки. Перенос `game/src/relief.js` для готовой карты: сетка делится заново вся, а строятся только те клетки,
//! которые от этого поменялись. Остальные треугольники из `terrain.glb` остаются как выгружены.
use crate::{
    edits::floor_at,
    kit::{clamp, clamp01, fbm, noise, smooth},
    land::{shore, water_at},
    map::{EXT, Map, Pad, ROOT, SIZE, Surface},
};
use std::collections::{BTreeSet, HashMap};

/// Клетка квадродерева: уровень и место. Сторона 512 м на уровне 0, 2 м на уровне 8.
pub type Cell = (i32, i32, i32);
const FINEST: i32 = 8;

fn size((l, ..): Cell) -> f64 {
    ROOT / f64::from(1 << l)
}
fn origin(c: Cell) -> [f64; 2] {
    [-EXT + f64::from(c.1) * size(c), -EXT + f64::from(c.2) * size(c)]
}
/// Клетка уровня `l`, в которой лежит точка.
fn cell_at(l: i32, x: f64, z: f64) -> Cell {
    let s = ROOT / f64::from(1 << l);
    (l, ((x + EXT) / s).floor() as i32, ((z + EXT) / s).floor() as i32)
}
/// Соседи клетки в порядке битов сторон.
fn sides((l, i, j): Cell) -> impl Iterator<Item = (u8, Cell)> {
    let lim = (2.0 * EXT / ROOT) as i32 * (1 << l);
    [(1, 0, -1), (2, 1, 0), (4, 0, 1), (8, -1, 0)].into_iter().map(move |(bit, a, b)| (bit, (l, i + a, j + b))).filter(move |(_, c)| c.1 >= 0 && c.2 >= 0 && c.1 < lim && c.2 < lim)
}
/// Из какой клетки какая плитка `terrain.glb`: вблизи 512 м, вдали 1024.
fn tile_of(c: Cell) -> (bool, i32, i32) {
    let [x, z] = origin(c);
    let near = x.abs() < 2304.0 && z.abs() < 1536.0;
    let t = if near { 512.0 } else { 1024.0 };
    (near, (x / t).floor() as i32, (z / t).floor() as i32)
}

/// Что поменялось в сетке рельефа.
#[derive(Clone, Default, Debug)]
pub struct Relief {
    /// Клетки, чьи треугольники выбрасываются.
    old: BTreeSet<Cell>,
    /// Клетки на их месте и какие стороны у них разбиты.
    pub new: Vec<(Cell, u8)>,
    /// Где изменилась высота земли: x, z, радиус.
    reach: Vec<[f64; 3]>,
}

/// Плитка рельефа: из чего собирается её сетка.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Tile {
    pub pos: Vec<[f32; 3]>,
    pub color: Vec<[u8; 4]>,
    /// Вид поверхности, грунт, затенение, натоптанность.
    pub ax: Vec<[u8; 4]>,
    /// Гладкая нормаль и доля сглаживания.
    pub an: Vec<[i8; 4]>,
    pub index: Vec<u32>,
}
impl Tile {
    fn put(&mut self, v: Vertex) -> u32 {
        self.pos.push(v.pos);
        self.color.push(v.color);
        self.ax.push(v.ax);
        self.an.push(v.an);
        self.pos.len() as u32 - 1
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub color: [u8; 4],
    pub ax: [u8; 4],
    pub an: [i8; 4],
}

impl Map {
    /// Клетка сетки, в которой лежит точка.
    fn leaf(&self, x: f64, z: f64) -> Option<Cell> {
        (0..=FINEST).rev().map(|l| cell_at(l, x, z)).find(|c| self.leaves.contains_key(c))
    }

    /// Убрать площадки `gone` (номера в `pads`) и положить новые: у каждой высота земли, какой она была без них.
    /// Сетка делится заново, как в игре при запуске; возвращается только то, что от этого поменялось.
    pub fn flatten(&mut self, gone: &[usize], new: Vec<Pad>) -> Relief {
        let mut out = Relief::default();
        if gone.is_empty() && new.is_empty() {
            return out;
        }
        out.reach = gone.iter().map(|i| &self.pads[*i]).chain(&new).map(|p| [p.x, p.z, p.r + p.w]).collect();
        let mut n = 0;
        self.pads.retain(|_| {
            n += 1;
            !gone.contains(&(n - 1))
        });
        // в игре высоту площадки спрашивают до того, как построена сетка
        let old = std::mem::take(&mut self.leaves);
        let new: Vec<Pad> = new.into_iter().map(|p| Pad { y: floor_at(self, p.x, p.z), ..p }).collect();
        self.pads.extend(new);
        self.leaves = self.divide();
        self.corners.write().unwrap().clear();
        // клетка другая, или у неё могла измениться высота угла
        let moved = |c: Cell| {
            let (s, [x, z]) = (size(c), origin(c));
            out.reach.iter().any(|r| (r[0] - r[0].clamp(x, x + s)).hypot(r[1] - r[1].clamp(z, z + s)) <= r[2])
        };
        let differ = |a: &HashMap<Cell, u8>, b: &HashMap<Cell, u8>| -> BTreeSet<(Cell, u8)> { a.iter().filter(|(c, e)| b.get(c) != Some(e) || moved(**c)).map(|(c, e)| (*c, *e)).collect() };
        let (was, now) = (differ(&old, &self.leaves), differ(&self.leaves, &old));
        out.old = was.into_iter().map(|c| c.0).collect();
        out.new = now.into_iter().collect();
        out
    }

    /// `leavesOf`: крупные клетки вдали, мелкие у дороги, воды и под площадками; соседние отличаются не больше чем вдвое.
    fn divide(&self) -> HashMap<Cell, u8> {
        let away = self.away();
        // какой стороны клетка нужна здесь
        let want = |x: f64, z: f64, half: f64| {
            let near = self.road(x, z, None, None);
            let (a, r) = ((near.map_or(130.0, |q| q.e) - half).max(0.0), (shore(x, z) - half).max(0.0));
            let lane = near.is_some_and(|q| self.roads[q.road].kind.rank > 2);
            let steps = if lane { [3.4, 13.0, 48.0] } else { [9.6, 36.0, 92.0] };
            let mut w: f64 = [2.0, 4.0, 8.0, 16.0][steps.iter().take_while(|s| a >= **s).count()];
            if away(x, z) - half > 380.0 {
                w = 32.0;
            }
            if x.abs() < 2100.0 {
                w = w.min(if r < 14.0 { 4.0 } else if r < 40.0 { 8.0 } else { 64.0 });
            }
            if w > 4.0 {
                let under = self.pads.iter().find(|p| p.f.is_some() && (x - p.x).abs() < p.r + p.w + half && (z - p.z).abs() < p.r + p.w + half);
                w = under.and_then(|p| p.f).unwrap_or(w);
            }
            if (x.abs() - SIZE[0]).max(z.abs() - SIZE[1]) > 200.0 { w.max(64.0) } else { w }
        };
        let lim = (2.0 * EXT / ROOT) as i32;
        let mut leaves: HashMap<Cell, u8> = HashMap::new();
        let mut todo: Vec<Cell> = (0..lim).flat_map(|i| (0..lim).map(move |j| (0, i, j))).collect();
        while let Some(c) = todo.pop() {
            let (s, [x, z]) = (size(c), origin(c));
            if c.0 < FINEST && s > want(x + s / 2.0, z + s / 2.0, s * 0.7) { todo.extend(kids(c)) } else { _ = leaves.insert(c, 0) }
        }
        let mut todo: Vec<Cell> = leaves.keys().filter(|c| c.0 > 1).copied().collect();
        while let Some(c) = todo.pop() {
            if !leaves.contains_key(&c) {
                continue;
            }
            for (_, n) in sides(c) {
                while let Some(big) = over(&leaves, n).filter(|f| f.0 < c.0 - 1) {
                    leaves.remove(&big);
                    for k in kids(big) {
                        leaves.insert(k, 0);
                        todo.push(k);
                    }
                }
            }
        }
        // стороны, где сосед разбит
        let all: Vec<(Cell, u8)> = leaves.keys().map(|c| (*c, sides(*c).filter(|(_, n)| over(&leaves, *n).is_none()).map(|s| s.0).sum())).collect();
        leaves.extend(all);
        leaves
    }
    /// `M.away`: примерно метры до любой дороги по клеткам 32 м.
    fn away(&self) -> impl Fn(f64, f64) -> f64 + use<> {
        const D: f64 = 32.0;
        let [nx, nz] = SIZE.map(|s| (2.0 * s / D).ceil() as usize + 1);
        let at = move |x: f64, z: f64| {
            let (a, b) = (((x + SIZE[0]) / D + 0.5).floor(), ((z + SIZE[1]) / D + 0.5).floor());
            (a >= 0.0 && b >= 0.0 && a < nx as f64 && b < nz as f64).then(|| b as usize * nx + a as usize)
        };
        let mut far = vec![1e6f32; nx * nz];
        for r in &self.roads {
            for i in (0..r.n).step_by(6) {
                if let Some(k) = at(f64::from(r.x[i]), f64::from(r.z[i])) {
                    far[k] = 0.0;
                }
            }
        }
        // туда и обратно: каждая клетка смотрит на уже пройденных соседей
        let (all, slant) = (nx * nz, D * std::f64::consts::SQRT_2);
        for back in [false, true] {
            for k in 0..all {
                // во втором проходе всё зеркально
                let id = |k: usize| if back { all - 1 - k } else { k };
                let (a, b) = (k % nx, k / nx);
                let mut step = |on: bool, n: usize, d: f64| {
                    if on {
                        far[id(k)] = f64::from(far[id(k)]).min(f64::from(far[id(k - n)]) + d) as f32;
                    }
                };
                step(a > 0, 1, D);
                step(b > 0, nx, D);
                step(a > 0 && b > 0, nx + 1, slant);
                step(a < nx - 1 && b > 0, nx - 1, slant);
            }
        }
        move |x, z| at(x, z).map_or(900.0, |k| f64::from(far[k]))
    }

    /// Клетки сетки в прямоугольнике: место и разбитые стороны.
    pub fn grid(&self, lo: [f64; 2], hi: [f64; 2]) -> Vec<(Cell, u8)> {
        let inside = |c: &Cell| {
            let (s, [x, z]) = (size(*c), origin(*c));
            x + s > lo[0] && x < hi[0] && z + s > lo[1] && z < hi[1]
        };
        let mut l: Vec<_> = self.leaves.iter().filter(|(c, _)| inside(c)).map(|(c, e)| (*c, *e)).collect();
        l.sort_unstable();
        l
    }

    /// Вершина сетки: высота, краска, натоптанность и гладкая нормаль. Места вершин на целых метрах.
    pub fn vertex(&self, x: f64, z: f64) -> Vertex {
        let h = |x: f64, z: f64| self.corner([x, z]);
        let near = self.road(x, z, None, None);
        let (tread, soil) = self.trodden(x, z);
        let sm = 0.5 + 0.5 * smooth(20.0, 70.0, near.map_or(130.0, |q| q.e));
        let y = h(x, z);
        let slope = |a: f64, b: f64, w: f64| {
            let l = (a * a + w * w + b * b).sqrt();
            [a / l, w / l, b / l]
        };
        let b0 = stride(x, z, sm);
        let mut n = slope(h(x - b0, z) - h(x + b0, z), h(x, z - b0) - h(x, z + b0), 2.0 * b0);
        let (c, kind) = self.paint(x, y, z, n[1], near.map_or(1e9, |q| q.e + 5.4));
        let w = 1.0 + 0.05 * noise(x * 0.11, 3.0, z * 0.11, 8);
        if tread > -1.0 {
            const E: f64 = 1.5;
            let g = |x: f64, z: f64| self.ground(x, z);
            n = slope(g(x - E, z) - g(x + E, z), g(x, z - E) - g(x, z + E), 2.0 * E);
        }
        let round = |v: f64| (v + 0.5).floor();
        let [r, g, b] = c.map(|v| round(255.0 * clamp01(v * w)) as u8);
        let [nx, ny, nz] = n.map(|v| round(v * 127.0) as i8);
        Vertex { pos: [x as f32, y as f32, z as f32], color: [r, g, b, 255], ax: [kind, if soil { 255 } else { 0 }, 255, round((tread + 1.0) * 85.0) as u8], an: [nx, ny, nz, round(sm * 127.0) as i8] }
    }

    /// `trodden`: сколько здесь гравия или голой земли, −1..2, и земля ли это.
    fn trodden(&self, x: f64, z: f64) -> (f64, bool) {
        const W: [f64; 5] = [2.6, 2.6, 2.2, 1.5, 1.4];
        let (mut w, mut soil) = (-1.0, false);
        if let Some(q) = self.road(x, z, None, None).filter(|q| !q.bridge && q.e < 9.0) {
            let rank = self.roads[q.road].kind.rank;
            (w, soil) = (1.0 - q.e / W[rank as usize], rank > 2);
        }
        for t in self.yards.iter().filter(|t| t.vis > 0 && (x - t.x).abs() <= t.r + 4.0 && (z - t.z).abs() <= t.r + 4.0) {
            let v = 0.5 + (t.r - 0.2 - (x - t.x).hypot(z - t.z)) / 2.4;
            if v > w {
                (w, soil) = (v, t.kind == Surface::Dirt);
            }
        }
        (clamp(w, -1.0, 2.0), soil)
    }

    /// `groundColor`: линейный цвет земли и вид поверхности. a: метров до дороги.
    fn paint(&self, x: f64, y: f64, z: f64, ny: f64, a: f64) -> ([f64; 3], u8) {
        // краски набора: K.dark() и K.mix() от палитры, посчитаны один раз
        const GRASS: [f64; 3] = [0.39469901025563925, 0.3592968794600333, 0.05724327496452481];
        const DRY: [f64; 3] = [0.5684653444600533, 0.38443573184925184, 0.11048381599591116];
        const SOIL: [f64; 3] = [0.5092879437616565, 0.3331514264734865, 0.10640875027599155];
        const LITTER: [f64; 3] = [0.5332765853210208, 0.29668027855409596, 0.10315162062356213];
        const ROCK: [f64; 3] = [0.3867819207702157, 0.26562544478179523, 0.2656645679650426];
        const GRAVEL: [f64; 3] = [0.4975160925982614, 0.33986227297255356, 0.30944196301732624];
        const WET: [f64; 3] = [0.32338546018886993, 0.22091047743215983, 0.2095850415516351];
        const SNOW: [f64; 3] = [0.78, 0.8, 0.86];
        const GROUND: u8 = 10;
        const STONES: u8 = 2;
        let mix = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
        let d = shore(x, z);
        let hw = if d < 60.0 { y - water_at(x, z) } else { 99.0 };
        let (n, n2) = (noise(x / 23.0, 1.0, z / 23.0, 3), noise(x / 6.0, 2.0, z / 6.0, 4));
        if hw < 0.12 {
            return (WET, STONES);
        }
        if d < 12.0 && hw < 2.4 {
            return (mix(GRAVEL, GRASS, clamp01(hw * 0.35 - 0.3 + n * 0.3)), STONES);
        }
        let st = (ny + n2 * 0.04).max(0.72);
        let mut c = mix(GRASS, DRY, clamp01(0.42 + n * 0.75 + n2 * 0.16));
        let forest = smooth(-0.32, 0.30, fbm(x / 150.0, 2.0, z / 150.0, 41, 3));
        c = mix(c, LITTER, clamp01(forest * 0.85 - 0.1 - 0.35 * (1.0 - smooth(8.0, 24.0, a))));
        c = mix(c, SOIL, clamp01((0.86 - st) * 4.0 + 0.18 * smooth(0.42, 0.82, n2)));
        if y > 430.0 {
            c = mix(c, ROCK, smooth(430.0, 530.0, y + n * 30.0));
        }
        if y > 520.0 {
            c = mix(c, SNOW, smooth(520.0, 600.0, y + n * 40.0));
        }
        (c, GROUND)
    }
}

/// Лист, который накрывает клетку. Пусто: она сама разбита.
fn over(leaves: &HashMap<Cell, u8>, (l, i, j): Cell) -> Option<Cell> {
    (0..=l).map(|k| (l - k, i >> k, j >> k)).find(|c| leaves.contains_key(c))
}

fn kids((l, i, j): Cell) -> impl Iterator<Item = Cell> {
    [(0, 0), (0, 1), (1, 0), (1, 1)].into_iter().map(move |(a, b)| (l + 1, i * 2 + a, j * 2 + b))
}

/// На сколько метров в стороны берётся гладкая нормаль: чем крупнее клетки вокруг вершины, тем дальше.
fn stride(x: f64, z: f64, sm: f64) -> f64 {
    let v = x as i32 | z as i32;
    let low = v & v.wrapping_neg();
    f64::from(if low == 0 { 64 } else { low }).max(if sm > 0.5 { 8.0 } else { 4.0 }).min(64.0)
}

/// Треугольники клетки: два, а если сосед с какой-то стороны мельче, то веер из середины.
fn faces(c: Cell, e: u8) -> Vec<[[f64; 2]; 3]> {
    let (s, [x, z]) = (size(c), origin(c));
    let (a, b, d, f, h) = ([x, z], [x + s, z], [x + s, z + s], [x, z + s], s / 2.0);
    let mut out = if e == 0 {
        if (c.1 + c.2) & 1 != 0 { vec![[a, d, b], [a, f, d]] } else { vec![[a, f, b], [b, f, d]] }
    } else {
        let mut ring = Vec::new();
        for (bit, corner, mid) in [(1, a, [x + h, z]), (2, b, [x + s, z + h]), (4, d, [x + h, z + s]), (8, f, [x, z + h])] {
            ring.push(corner);
            if e & bit != 0 {
                ring.push(mid);
            }
        }
        (0..ring.len()).map(|k| [[x + h, z + h], ring[(k + 1) % ring.len()], ring[k]]).collect()
    };
    // лицом вверх
    for t in &mut out {
        let ([ux, uz], [vx, vz]) = ([t[1][0] - t[0][0], t[1][1] - t[0][1]], [t[2][0] - t[0][0], t[2][1] - t[0][1]]);
        if uz * vx - ux * vz < 0.0 {
            t.swap(1, 2);
        }
    }
    out
}

impl Relief {
    pub fn is_empty(&self) -> bool {
        self.old.is_empty() && self.reach.is_empty()
    }
    /// Лежит ли точка в перестроенной клетке.
    pub fn covers(&self, x: f64, z: f64) -> bool {
        (0..=FINEST).any(|l| self.old.contains(&cell_at(l, x, z)))
    }
    fn near(&self, x: f64, z: f64, more: f64) -> bool {
        self.reach.iter().any(|r| (x - r[0]).abs() < r[2] + more && (z - r[1]).abs() < r[2] + more)
    }

    /// Заменить в плитке треугольники перестроенных клеток. Ложь: плитки это не касается, она не тронута.
    pub fn patch(&self, map: &Map, t: &mut Tile) -> bool {
        let middle = |i: &[u32; 3]| {
            let p = i.map(|i| t.pos[i as usize]);
            [0, 2].map(|k| f64::from(p[0][k] + p[1][k] + p[2][k]) / 3.0)
        };
        let faces_of = t.index.as_chunks::<3>().0;
        let Some([x, z]) = faces_of.first().map(middle) else { return false };
        // чья это плитка, видно по любой её клетке
        let own = (0..=FINEST).map(|l| cell_at(l, x, z)).find(|c| self.old.contains(c)).or_else(|| map.leaf(x, z));
        let Some(tile) = own.map(tile_of) else { return false };
        if !self.old.iter().any(|c| tile_of(*c) == tile) && !t.pos.iter().any(|p| self.near(f64::from(p[0]), f64::from(p[2]), 64.0)) {
            return false;
        }
        let keep: Vec<[u32; 3]> = faces_of.iter().filter(|f| { let [x, z] = middle(f); !self.covers(x, z) }).copied().collect();
        // оставшиеся вершины; там, где гладкая нормаль задевает площадку, вершина считается заново
        let mut out = Tile::default();
        let mut at: HashMap<(i32, i32), u32> = HashMap::new();
        for f in keep {
            let f = f.map(|i| {
                let i = i as usize;
                let [x, _, z] = t.pos[i];
                *at.entry((x as i32, z as i32)).or_insert_with(|| {
                    let (x, z) = (f64::from(x), f64::from(z));
                    let old = Vertex { pos: t.pos[i], color: t.color[i], ax: t.ax[i], an: t.an[i] };
                    let hit = self.near(x, z, 64.0)
                        && [1.5, stride(x, z, 0.5), stride(x, z, 1.0)].into_iter().flat_map(|b| [(b, 0.0), (-b, 0.0), (0.0, b), (0.0, -b)]).any(|(a, b)| self.reach.iter().any(|r| (x + a - r[0]).hypot(z + b - r[1]) < r[2]));
                    out.put(if hit { Vertex { pos: old.pos, ..map.vertex(x, z) } } else { old })
                })
            });
            out.index.extend(f);
        }
        for (c, e) in self.new.iter().filter(|(c, _)| tile_of(*c) == tile) {
            for f in faces(*c, *e) {
                let f = f.map(|[x, z]| *at.entry((x as i32, z as i32)).or_insert_with(|| out.put(map.vertex(x, z))));
                out.index.extend(f);
            }
        }
        *t = out;
        true
    }
}
