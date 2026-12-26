//! Звук игры без Bevy: записи, синтез, микшер. Перенос `game/mods/audio.js`, описание в docs/spec-audio.md.
//!
//! `Bank::load` читает записи и один раз считает остальные звуки. `Mixer::update` раз в кадр получает `State` и ставит цели,
//! `Mixer::render` отдаёт стерео. Оба работают без выделения памяти, их можно звать из потока звука.
pub mod bank;
pub mod cars;
mod fft;
pub mod mixer;
pub mod node;
pub mod radio;
mod rules;
pub mod state;
mod synth;

pub use bank::{Bank, Snd};
pub use cars::car_index;
pub use mixer::Mixer;
pub use state::{Air, Car, Ear, Mode, Msg, Near, Other, State, Ui, Volume, Wheel};
