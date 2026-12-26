# Спутник 2004 на Rust и Bevy

Перенос игры с three.js. План, описание и данные мира лежат в Dock, пространство «Спутник 2004: перенос на Bevy».

Программа для Windows собирается сама после каждого изменения: вкладка Actions, последняя сборка, файл `sputnik-windows`. Рядом с ней нужна папка `assets` из `sputnik-bevy-assets.7z`.

```
cargo run --release -p sputnik -- --radius 900
```
