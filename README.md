<p align="center">
  <img src="icon.png" width="128" alt="">
</p>

<h1 align="center">Particle Rain for Horizon</h1>

<p align="center">
  Rain, snow and sandstorms made of real particles, instead of the flat weather curtains.<br>
  An unofficial port of <a href="https://modrinth.com/mod/particle-rain">Particle Rain</a> by PigCart to
  <a href="https://playhorizon.dev">Horizon</a>.
</p>

<p align="center">
  <a href="https://github.com/sivorytks/particle-rain-horizon/releases/latest"><b>Download</b></a> ·
  <a href="#по-русски">По-русски</a>
</p>

<p align="center">
  <img src="docs/screenshots/night-rain.webp" alt="A thunderstorm over a hill at night">
</p>

## Screenshots

![A sandstorm in motion](docs/screenshots/sandstorm-motion.webp)

![A sandstorm in a desert village](docs/screenshots/sandstorm.webp)

| Tumbleweeds | Snow at night |
|---|---|
| ![Dry bushes rolling across the desert](docs/screenshots/tumbleweeds.webp) | ![Snow falling over a valley at night](docs/screenshots/snow-night.webp) |

| Village at night | Downpour by day |
|---|---|
| ![Rain over a village at night](docs/screenshots/village-night.webp) | ![Heavy rain by a torch in a village](docs/screenshots/village-day.webp) |

Rain seen through a window:

![Rain falling outside, seen through a glass window](docs/screenshots/window.webp)

## What you get

- All 16 effects of Particle Rain 4.0.5: rain, heavy rain, snow, blizzard, dust, sandstorm haze, ripples,
  splashes, streaks on walls, mist, tumbleweeds and more.
- Wind, gusts, and the snow and sandstorm sounds.
- The original's settings screens: `/particlerain` opens them. Switch, tune, add and reset effects.
- English and Russian.
- Client side only: it works on any server.

## Install

1. Download `particlerain.hmod` from the [latest release](https://github.com/sivorytks/particle-rain-horizon/releases/latest).
2. In Horizon Launcher, add it to your instance as a mod from a file (it goes into the instance's `horizon-mods` folder).
3. Start the game, wait for rain, or type `/weather thunder`.

Built against the Horizon nightly of 2026-12-20. Other versions may need a rebuild.

## Performance

At the default settings the frame rate in rain is about the same as without the mod. Measured on a
Ryzen 5 7640HS laptop (integrated graphics), render distance 8:

| Scene | Frames per second |
|---|---|
| Rain, without the mod | 636 |
| Rain, default settings | 636 |
| Sandstorm, default settings | 761 |
| Rain, 4000 particles | 764 |

Single runs in one spot each; your numbers will differ. The Java original was not measured, so no
claim is made about which is faster.

## Differences from the original

- "Render default rain" and "Render default snow" bring back both together.
- A "block model" effect you add yourself is drawn as two crossed planes of the block's texture:
  right for plants, not for full blocks. The built-in tumbleweed uses the real model.
- The End's flashes do not light the particles.
- The "sync registries" and "do not tint with shaders" options are left out.
- Iris, WindLink, Rain Shield and Mod Menu support is not ported. Shader packs are untested.

## Building

With the Rust toolchain 1.99.1 and Horizon's `cargo horizon-mod`:

```
cargo horizon-mod build --wasm
```

The mod is written to `target/horizon-mod/particlerain.hmod`. On Windows without Visual Studio's C++
tools, install the GNU toolchain and run `.\build.ps1` instead.

Your effect changes are saved to `config/particlerain-particles.json`. A resource pack can change
effects with `assets/particlerain/particles.json`, as in the original.

## По-русски

Неофициальный порт мода **Particle Rain** (автор PigCart) на Horizon. Дождь, снег и песчаные бури из
настоящих частиц вместо плоских «занавесок».

- Все 16 эффектов версии 4.0.5, ветер и звуки.
- Экраны настроек как в оригинале: команда `/particlerain`.
- Только клиент, работает на любом сервере.

**Установка:** скачайте `particlerain.hmod` из [последнего релиза](https://github.com/sivorytks/particle-rain-horizon/releases/latest)
и добавьте в свой инстанс в Horizon Launcher как мод из файла.

## Credits and licence

The design, textures, sounds, translations and effect definitions come from
[Particle Rain](https://github.com/PigCart/particle-rain) by PigCart, under the MIT licence.
The port is by sivorytks, written with Claude. It is not affiliated with or endorsed by PigCart or
Horizon. The `c:` tag members in `src/common_tags.json` are those of Fabric API's convention tags.
MIT licence, see [LICENSE](LICENSE).
