//! Звук в игре: свой поток держит устройство и микшер, а игра раз в кадр рассказывает, что происходит. Сам звук считает sputnik_mixer.
//!
//! Игра и звук связаны очередью на 256 посылок: ни одна сторона не ждёт другую. Нет устройства: одно предупреждение, и игра молчит.
use crate::{
    Baked, Mode,
    camera::{Eye, Rig, Shoot, View},
    car::Panel,
    drive::{Land, Player, in_mode},
    light::Skies,
    ui::{Beep, Say},
};
use bevy::{prelude::*, window::WindowOccluded};
use cpal::{
    Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use sputnik_core::{
    data::Layout,
    kit::{clamp01, lerp, smooth},
    land::{river_d, river_w, water_y},
};
use sputnik_mixer::{Air, Bank, Car, Ear, Mixer, Msg, Near, Other, State, Ui, Volume, Wheel, car_index, radio::STATIONS};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};

pub struct AudioPlugin;
impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        let (tx, rx) = sync_channel(256);
        let rx = Mutex::new(Some(rx));
        let start = move |world: Res<Baked>, mut commands: Commands| {
            commands.insert_resource(Around::new(&world.layout));
            if let Some(rx) = rx.lock().ok().and_then(|mut r| r.take()) {
                let dir = world.assets.join("audio");
                if let Err(e) = thread::Builder::new().name("звук".into()).spawn(move || keep(&dir, rx)) {
                    warn!("Звука не будет: {e}");
                }
            }
        };
        app.insert_resource(Sound { tx, volume: Volume::default(), station: 0, on: true, horn: 0.0 })
            .init_resource::<Passing>()
            .init_resource::<Feel>()
            .add_systems(Startup, start)
            .add_systems(FixedPostUpdate, feel.run_if(in_mode(Mode::Drive)))
            .add_systems(Update, (keys, tell).chain().after(Shoot));
    }
}

/// Пульт звука: ползунки, радио, щелчки кнопок.
#[derive(Resource)]
pub struct Sound {
    tx: SyncSender<Msg>,
    pub volume: Volume,
    station: usize,
    on: bool,
    /// Сколько секунд ещё гудеть.
    horn: f32,
}

impl Sound {
    /// Звук кнопки, меню, затвора.
    pub fn ui(&self, u: Ui) {
        let _ = self.tx.try_send(Msg::Ui(u));
    }
    /// Следующая станция; выключенное радио включается на прежней. Возвращает название.
    pub fn next(&mut self) -> &'static str {
        if self.on {
            self.station = (self.station + 1) % STATIONS.len();
        }
        self.on = true;
        self.station()
    }
    /// Включить или выключить радио.
    pub fn radio(&mut self, on: bool) {
        self.on = on;
    }
    /// Название станции, пусто при выключенном радио.
    pub fn station(&self) -> &'static str {
        if self.on { STATIONS[self.station] } else { "" }
    }
}

/// Ближайшая чужая машина. Заполняет трафик (`fleet.near`), пока пусто: чужих не слышно.
#[derive(Resource, Default)]
pub struct Passing(pub Option<Other>);

/// Удары собираются по шагам физики: кадр может попасть между ними, и громкость не должна зависеть от частоты кадров.
#[derive(Resource, Default)]
struct Feel {
    hit: f64,
    jolt: f64,
    vy: f64,
    odd: bool,
}

fn feel(player: Res<Player>, mut f: ResMut<Feel>) {
    let c = &player.car;
    f.hit = f.hit.max(c.hit);
    f.odd = !f.odd;
    // два шага по 1/120 с: столько же, сколько кадр браузерной игры
    if f.odd {
        f.jolt = f.jolt.max((c.v.y - f.vy).abs());
        f.vy = c.v.y;
    }
}

/// Лес и ручей вокруг.
#[derive(Resource)]
struct Around {
    /// Деревьев в клетке 48 м.
    trees: HashMap<(i32, i32), u32>,
    brook: Option<[f64; 2]>,
}

fn cell(x: f64, z: f64) -> (i32, i32) {
    ((x / 48.0).floor() as i32, (z / 48.0).floor() as i32)
}

impl Around {
    fn new(l: &Layout) -> Around {
        let mut trees = HashMap::new();
        for p in l.kinds.iter().filter(|k| k.cls == "tree").flat_map(|k| l.places(k)) {
            *trees.entry(cell(p.pos[0] as f64, p.pos[2] as f64)).or_insert(0) += 1;
        }
        let brook = l.kinds.iter().find(|k| k.id == "rock_cascade").and_then(|k| l.places(k).next()).map(|p| [p.pos[0] as f64, p.pos[2] as f64]);
        Around { trees, brook }
    }
}

/// N следующая станция, H или правый стик гудок.
fn keys(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, time: Res<Time<Real>>, mode: Res<Mode>, mut sound: ResMut<Sound>, mut say: MessageWriter<Say>, mut beep: MessageReader<Beep>) {
    if keys.just_pressed(KeyCode::KeyN) && matches!(*mode, Mode::Drive | Mode::Fly) {
        say.write(Say(sound.next().into()));
    }
    for b in beep.read() {
        sound.ui(match b {
            Beep::Hover => Ui::Hover,
            Beep::Click => Ui::Click,
            Beep::Open => Ui::Open,
            Beep::Shutter => Ui::Shutter,
        });
    }
    if keys.just_pressed(KeyCode::KeyL) && *mode == Mode::Drive {
        sound.ui(Ui::Click);
    }
    sound.horn = (sound.horn - time.delta_secs()).max(0.0);
    if *mode != Mode::Drive {
        return;
    }
    if pads.iter().any(|p| p.pressed(GamepadButton::RightThumb)) {
        sound.horn = 0.2;
    }
    if keys.pressed(KeyCode::KeyH) {
        sound.horn = 0.12;
    }
}

/// Меню и пауза приглушают мотор: когда появятся в `Mode`, дописать сюда.
fn mood(m: Mode) -> sputnik_mixer::Mode {
    match m {
        Mode::Menu => sputnik_mixer::Mode::Menu,
        Mode::Pause | Mode::Map => sputnik_mixer::Mode::Pause,
        Mode::Photo => sputnik_mixer::Mode::Photo,
        Mode::Drive | Mode::Fly | Mode::Edit => sputnik_mixer::Mode::Drive,
    }
}

/// Кадр игры для микшера.
#[allow(clippy::too_many_arguments)]
fn tell(
    (time, mode, land, around): (Res<Time<Real>>, Res<Mode>, Res<Land>, Res<Around>),
    (player, panel, skies, rig, passing): (Res<Player>, Res<Panel>, Res<Skies>, Res<Rig>, Res<Passing>),
    eye: Single<&Transform, With<Eye>>,
    windows: Query<&Window>,
    mut covered: MessageReader<WindowOccluded>,
    mut hidden: Local<bool>,
    mut forest: Local<f64>,
    mut feel: ResMut<Feel>,
    sound: Res<Sound>,
) {
    if let Some(e) = covered.read().last() {
        *hidden = e.occluded;
    }
    let off = *hidden || windows.iter().any(|w| w.physical_width() == 0);
    let dt = time.delta_secs_f64();
    let (car, pose, pass) = (&player.car, &player.pose, &player.car.pass);
    let e = eye.translation.as_dvec3();
    let f = eye.forward().as_dvec3();
    let speed = car.speed();
    let gear = match car.gear {
        0 => -1,
        _ if speed < 0.4 && car.throttle < 0.05 && car.auto => 0,
        g => g as i8,
    };
    let mut wheels = State::default().car.wheels;
    for (w, c) in wheels.iter_mut().zip(&car.wheels) {
        *w = Wheel { ground: c.ground, slip: c.slip, surface: c.surface };
    }
    // лес берётся под машиной и меняется плавно, река и ручей от камеры
    let here = around.trees.get(&cell(car.p.x, car.p.z)).copied().unwrap_or(0) as f64;
    *forest = lerp(*forest, clamp01(here / 16.0), (dt * 1.5).min(1.0));
    let river = smooth(95.0, 18.0, river_d(e.x, e.z).abs() - river_w(e.x) + (e.y - water_y(e.x) - 6.0).max(0.0) * 0.6);
    let brook = around.brook.map_or(0.0, |b| 1.0 - (e.x - b[0]).hypot(e.z - b[1]) / 55.0);
    let v = &land.map.village;
    let village = 1.0 - smooth(0.85, 1.35, ((car.p.x - v.x) / 300.0).hypot((car.p.z - v.z) / 130.0));
    let sky = &skies.sky.env;
    let Feel { hit, jolt, .. } = *feel;
    (feel.hit, feel.jolt) = (0.0, 0.0);
    let state = State {
        dt,
        mode: mood(*mode),
        off,
        volume: sound.volume,
        radio: sound.on.then_some(sound.station as u8),
        ear: Ear { pos: e.to_array(), dir: f.to_array(), hood: *mode == Mode::Drive && rig.view == View::Hood },
        car: Car {
            voice: car_index(&player.id),
            pos: [pose.p.x, pose.p.y - pass.h, pose.p.z],
            vel: pose.v.arr(),
            kmh: speed * 3.6,
            rpm: car.rpm,
            red: pass.red,
            gear,
            throttle: car.throttle,
            slip: car.slip,
            hit,
            jolt,
            engine: true,
            horn: sound.horn > 0.0,
            blink: panel.blink(),
            wipers: panel.wipers,
            wheels,
        },
        other: passing.0,
        air: Air { time: sky.time, night: sky.night, rain: sky.rain, snow: sky.snow, wet: sky.wet, snow_cover: sky.snow_cover, wind: sky.wind, thunder_in: sky.thunder_in },
        near: Near { river: river.max(brook), village, forest: *forest },
    };
    // очередь полна, только когда звук никто не играет: тогда и терять нечего
    let _ = sound.tx.try_send(Msg::State(state));
}

/// Микшер и его конец очереди.
struct Desk {
    mixer: Mixer,
    rx: Receiver<Msg>,
}

/// Поток звука: читает записи, открывает устройство и открывает его снова, если оно пропало или сменилось.
fn keep(dir: &Path, rx: Receiver<Msg>) {
    // без устройства незачем и считать звуки
    let fs = match device() {
        Ok((_, _, c)) => c.sample_rate as f64,
        Err(e) => return warn!("Звука не будет, устройство не открылось: {e}"),
    };
    let bank = match Bank::load(dir) {
        Ok(b) => Arc::new(b),
        Err(e) => return warn!("Звука не будет, записи в {} не прочитаны: {e}", PathBuf::from(dir).display()),
    };
    let desk = Arc::new(Mutex::new(Desk { mixer: Mixer::new(bank.clone(), fs), rx }));
    let (mut worked, mut wait) = (false, 300);
    loop {
        // ошибка потока придёт сюда
        let (lost, trouble) = sync_channel(1);
        match open(&desk, &bank, lost) {
            Ok((stream, config)) => {
                info!("звук: {} Гц, каналов {}", config.sample_rate, config.channels);
                (worked, wait) = (true, 300);
                let _ = trouble.recv();
                drop(stream);
            }
            Err(e) if !worked => return warn!("Звука не будет, устройство не открылось: {e}"),
            Err(_) => {}
        }
        thread::sleep(Duration::from_millis(wait));
        wait = (wait * 2).min(10_000);
    }
}

/// Устройство по умолчанию и его настройки.
fn device() -> Result<(Device, SampleFormat, StreamConfig), String> {
    let d = cpal::default_host().default_output_device().ok_or("его нет")?;
    let c = d.default_output_config().map_err(|e| e.to_string())?;
    Ok((d, c.sample_format(), c.config()))
}

fn open(desk: &Arc<Mutex<Desk>>, bank: &Arc<Bank>, lost: SyncSender<()>) -> Result<(Stream, StreamConfig), String> {
    let (device, format, config) = device()?;
    {
        let mut d = desk.lock().map_err(|e| e.to_string())?;
        // у нового устройства может быть другая частота
        if d.mixer.fs != config.sample_rate as f64 {
            d.mixer = Mixer::new(bank.clone(), config.sample_rate as f64);
        }
        // кадры, накопленные без звука, устарели
        while d.rx.try_recv().is_ok() {}
    }
    let make = match format {
        SampleFormat::F32 => stream::<f32>,
        SampleFormat::I16 => stream::<i16>,
        SampleFormat::U16 => stream::<u16>,
        SampleFormat::I32 => stream::<i32>,
        SampleFormat::F64 => stream::<f64>,
        SampleFormat::U8 => stream::<u8>,
        f => return Err(format!("незнакомый вид отсчётов {f}")),
    };
    let s = make(&device, config, desk.clone(), lost).map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok((s, config))
}

fn stream<T: SizedSample + FromSample<f32>>(device: &Device, config: StreamConfig, desk: Arc<Mutex<Desk>>, lost: SyncSender<()>) -> Result<Stream, cpal::Error> {
    let n = config.channels as usize;
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| match desk.try_lock() {
            Ok(mut d) => d.fill(out, n),
            // замок берут ещё раз, только когда поток закрыт, так что сюда звук не попадает
            Err(_) => out.fill(T::EQUILIBRIUM),
        },
        move |e| match e.kind() {
            // поток жив
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            _ => {
                let _ = lost.try_send(());
            }
        },
        None,
    )
}

impl Desk {
    /// Зовёт поток устройства: память не выделяется, ждать некого.
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        while let Ok(m) = self.rx.try_recv() {
            self.mixer.take(m);
        }
        let mut x = [0.0f32; 512];
        for part in out.chunks_mut(channels.max(1) * 256) {
            let x = &mut x[..part.len() / channels.max(1) * 2];
            self.mixer.render(x);
            for (o, s) in part.chunks_mut(channels.max(1)).zip(x.chunks_exact(2)) {
                match o {
                    [one] => *one = T::from_sample((s[0] + s[1]) * 0.5),
                    [l, r, rest @ ..] => {
                        (*l, *r) = (T::from_sample(s[0]), T::from_sample(s[1]));
                        rest.fill(T::EQUILIBRIUM);
                    }
                    [] => {}
                }
            }
        }
    }
}
