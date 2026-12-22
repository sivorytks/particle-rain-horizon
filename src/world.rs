//! World reads, cached: every one of them leaves the sandbox, so each is asked for once.

use crate::config::{Config, Whitelist};
use crate::math::Rng;
use mod_api::{
    BlockKey, BlockState, ChunkRef, ClientHost, EnvironmentValue, Heightmap, LevelRef, LightLayer,
};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// A map by position. These are read for every particle of every frame, and the standard
/// map's hashing is built to resist attacks, not to be quick.
type Cells<K, V> = HashMap<K, V, BuildHasherDefault<Mix>>;

#[derive(Default)]
struct Mix(u64);

impl Mix {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

/// Cached block states, light and heights live this many ticks.
const BLOCK_TICKS: i64 = 4;
const LIGHT_TICKS: i64 = 20;
const HEIGHT_TICKS: i64 = 20;

#[derive(Clone)]
pub struct Biome {
    pub id: String,
    pub temperature: f32,
    pub has_precipitation: bool,
    pub water: u32,
    pub fog: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Precipitation {
    None,
    Rain,
    Snow,
}

impl Precipitation {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Rain => "RAIN",
            Self::Snow => "SNOW",
        }
    }
}

#[derive(Default)]
pub struct World {
    pub level: Option<LevelRef>,
    pub time: i64,
    states: Cells<[i32; 3], Option<BlockState>>,
    shapes: Cells<[i32; 3], Vec<[f64; 6]>>,
    states_from: i64,
    /// A chunk's heights and the tick to read them again: chunks take turns.
    heights: Cells<[i32; 2], (i64, Option<Vec<i16>>)>,
    /// A column's height below the ignored blocks, for the top it was found from.
    ignored_heights: Cells<[i32; 2], (i32, i32)>,
    light_from: i64,
    /// By cells of 4 blocks, the size biomes come in.
    biome_cells: Cells<[i32; 3], Biome>,
    light: Cells<[i32; 3], (u8, u8)>,
    lightmap: Lightmap,
    biomes: HashMap<String, Biome>,
    tags: HashMap<(BlockKey, String), bool>,
    biome_tags: HashMap<(String, String), bool>,
    keys: HashMap<BlockKey, String>,
}

impl World {
    pub fn begin_tick(&mut self, level: LevelRef, time: i64) {
        if self.level != Some(level) {
            *self = Self::default();
            self.level = Some(level);
        }
        self.time = time;
        if time - self.states_from >= BLOCK_TICKS {
            self.states.clear();
            self.shapes.clear();
            self.states_from = time;
        }
        if time - self.light_from >= LIGHT_TICKS {
            self.light.clear();
            self.light_from = time;
        }
        if self.biome_cells.len() > 20_000 {
            self.biome_cells.clear();
        }
        if self.ignored_heights.len() > 60_000 {
            self.ignored_heights.clear();
        }
    }

    /// `None` for an unloaded position.
    pub fn state(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> Option<BlockState> {
        let level = self.level?;
        *self
            .states
            .entry(pos)
            .or_insert_with(|| level.block_state(host, pos))
    }

    pub fn key(&mut self, host: &dyn ClientHost, block: BlockKey) -> &str {
        self.keys
            .entry(block)
            .or_insert_with(|| block.id(host))
    }

    /// Whether `block` is one of `entries`, each an id or a `#tag`.
    /// Whether the weather passes through `block`: `Whitelist.contains`, where an empty list
    /// holds everything.
    pub fn ignores(&mut self, host: &dyn ClientHost, block: BlockKey, list: &crate::config::Whitelist) -> bool {
        list.entries.is_empty() || self.block_listed(host, block, &list.entries) == list.is_whitelist
    }

    pub fn block_listed(&mut self, host: &dyn ClientHost, block: BlockKey, entries: &[String]) -> bool {
        entries.iter().any(|entry| match entry.strip_prefix('#') {
            Some(tag) => {
                if let Some(known) = self.tags.get(&(block, tag.to_owned())) {
                    return *known;
                }
                let listed = host.block_in_tag(block, tag).unwrap_or(false)
                    || crate::tags::block(tag, self.key(host, block));
                self.tags.insert((block, tag.to_owned()), listed);
                listed
            }
            None => self.key(host, block) == entry,
        })
    }

    pub fn allows_block(&mut self, host: &dyn ClientHost, block: BlockKey, list: &Whitelist) -> bool {
        list.entries.is_empty() || self.block_listed(host, block, &list.entries) == list.is_whitelist
    }

    pub fn allows_biome(&mut self, host: &dyn ClientHost, biome: &str, list: &Whitelist) -> bool {
        let Some(level) = self.level else {
            return false;
        };
        let listed = list.entries.iter().any(|entry| match entry.strip_prefix('#') {
            Some(tag) => *self
                .biome_tags
                .entry((biome.to_owned(), tag.to_owned()))
                .or_insert_with(|| {
                    level
                        .biome_in_tag(host, biome, crate::tags::biome_alias(tag))
                        .unwrap_or(false)
                        || crate::tags::biome(tag, biome)
                }),
            None => biome == entry,
        });
        list.entries.is_empty() || listed == list.is_whitelist
    }

    pub fn biome(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> Option<Biome> {
        let cell = pos.map(|c| c >> 2);
        if let Some(biome) = self.biome_cells.get(&cell) {
            return Some(biome.clone());
        }
        let biome = self.read_biome(host, pos)?;
        self.biome_cells.insert(cell, biome.clone());
        Some(biome)
    }

    fn read_biome(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> Option<Biome> {
        let level = self.level?;
        let id = level.client_biome(host, pos)?;
        if let Some(biome) = self.biomes.get(&id) {
            return Some(biome.clone());
        }
        let properties = level.biome_properties(host, &id)?;
        let effects = level.biome_effects(host, &id)?;
        let biome = Biome {
            id: id.clone(),
            temperature: properties.temperature,
            has_precipitation: properties.has_precipitation,
            water: effects.water,
            fog: effects.fog.unwrap_or(0x00C0_D8FF),
        };
        self.biomes.insert(id, biome.clone());
        Some(biome)
    }

    /// Vanilla's `getPrecipitationAt`, without the noise on the snow line.
    pub fn precipitation(biome: &Biome, [x, y, z]: [i32; 3]) -> Precipitation {
        if !biome.has_precipitation {
            return Precipitation::None;
        }
        const SNOW_LINE: i32 = 63 + 17;
        let mut temperature = biome.temperature;
        if y > SNOW_LINE {
            temperature -= (crate::noise::snow_line(x, z) + (y - SNOW_LINE) as f32) * 0.05 / 40.0;
        }
        if temperature < 0.15 {
            Precipitation::Snow
        } else {
            Precipitation::Rain
        }
    }

    /// The block's collision boxes, in its own space. The level's `block_shape` answers only
    /// on a server.
    pub fn shape(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> Vec<[f64; 6]> {
        let Some(state) = self.state(host, pos) else {
            return Vec::new();
        };
        if self.key(host, state.block()) == "minecraft:air" {
            return Vec::new();
        }
        self.shapes
            .entry(pos)
            .or_insert_with(|| host.block_collision(pos))
            .clone()
    }

    /// Whether the block holds a fluid: `(a source, its height in the block)`. Read from the
    /// block state, which a client knows; the level's fluid reads answer nothing there.
    pub fn has_fluid(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> Option<(bool, f32)> {
        let state = self.state(host, pos)?;
        let fluid = host.state_fluid_state(state)?;
        if fluid.amount == 0 {
            return None;
        }
        Some((fluid.source, f32::from(fluid.amount.min(8)) / 9.0))
    }

    /// The `MOTION_BLOCKING` height of a column; `None` while its chunk is not loaded.
    pub fn surface(&mut self, host: &dyn ClientHost, x: i32, z: i32) -> Option<i32> {
        let level = self.level?;
        let chunk = [x >> 4, z >> 4];
        if self.heights.get(&chunk).is_none_or(|h| self.time >= h.0) {
            let read = ChunkRef::new(level, chunk).heightmap(host, Heightmap::MotionBlocking);
            let turn = i64::from((chunk[0] * 7 + chunk[1] * 13).rem_euclid(HEIGHT_TICKS as i32));
            self.heights.insert(chunk, (self.time + HEIGHT_TICKS + turn, read));
        }
        self.heights
            .get(&chunk)?
            .1
            .as_ref()?
            .get(((z & 15) * 16 + (x & 15)) as usize)
            .map(|y| i32::from(*y))
    }

    /// Whether nothing at `pos` or over it blocks motion or holds a fluid. False when unknown.
    pub fn above_ground(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> bool {
        self.surface(host, pos[0], pos[2]).is_some_and(|top| pos[1] >= top)
    }

    /// The surface the weather reaches: down through the blocks it ignores.
    pub fn height(&mut self, host: &dyn ClientHost, config: &Config, x: i32, z: i32) -> Option<i32> {
        let top = self.surface(host, x, z)?;
        if config.weather_ignore_blocks.entries.is_empty() {
            return Some(top);
        }
        if let Some((from, y)) = self.ignored_heights.get(&[x, z])
            && *from == top
        {
            return Some(*y);
        }
        // Nothing at the height itself blocks motion or holds a fluid.
        let mut y = top - 1;
        for _ in 0..64 {
            let pos = [x, y, z];
            let Some(state) = self.state(host, pos) else {
                break;
            };
            if self.has_fluid(host, pos).is_some() {
                break;
            }
            let ignored = self.ignores(host, state.block(), &config.weather_ignore_blocks);
            if !ignored && !self.shape(host, pos).is_empty() {
                break;
            }
            y -= 1;
        }
        self.ignored_heights.insert([x, z], (top, y + 1));
        Some(y + 1)
    }

    /// The lightmap's colour at `pos`, as the game lights its particles.
    pub fn light(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> [f32; 3] {
        if self.level.is_none() {
            return [1.0; 3];
        }
        let (sky, block) = self.levels(host, pos);
        self.lightmap.at(sky, block)
    }

    /// The sky and block light at `pos`.
    pub fn levels(&mut self, host: &dyn ClientHost, pos: [i32; 3]) -> (u8, u8) {
        let Some(level) = self.level else { return (15, 0) };
        let open = self.above_ground(host, pos);
        *self.light.entry(pos).or_insert_with(|| {
            let read = |layer, none| {
                level.brightness(host, layer, pos).unwrap_or(none).clamp(0, 15) as u8
            };
            let sky = if open { 15 } else { read(LightLayer::Sky, 15) };
            (sky, read(LightLayer::Block, 0))
        })
    }

    /// A tick of `GameRenderer`'s world darkening under a boss bar that asks for it.
    pub fn darken_under_boss(&mut self, darkens: bool) {
        let step = if darkens { 0.05 } else { -0.0125 };
        self.lightmap.boss = (self.lightmap.boss + step).clamp(0.0, 1.0);
    }

    /// Computes the tick's lightmap, as `LightmapRenderStateExtractor` and `lightmap.fsh` do.
    pub fn update_lightmap(&mut self, host: &dyn ClientHost, at: [f64; 3], rng: &mut Rng) {
        let Some(level) = self.level else { return };
        let color = |name: &str, none: [f32; 3]| match level.environment_value(host, name, at) {
            Some(EnvironmentValue::Rgb(c)) => c,
            Some(EnvironmentValue::Rgba([r, g, b, _])) => [r, g, b],
            _ => none,
        };
        let map = &mut self.lightmap;
        map.flicker += (rng.f32() - rng.f32()) * rng.f32() * rng.f32() * 0.1;
        map.flicker *= 0.9;
        let player = host.local_player().and_then(|p| host.living(p.into()));
        let effect = |id: &str| {
            let key = host.effect_key(id)?;
            player?.effects(host)?.into_iter().find(|e| e.id == key).map(|e| e.duration)
        };
        let night_vision = effect("minecraft:night_vision").map_or(0.0, |left| {
            if (0..200).contains(&left) {
                0.7 + (left as f32 * std::f32::consts::PI * 0.2).sin() * 0.3
            } else {
                1.0
            }
        });
        // `MobEffectInstance.BlendState`: 22 ticks in, and out as the effect runs out.
        let dark = effect("minecraft:darkness").is_some_and(|left| !(0..=22).contains(&left));
        map.darkness = (map.darkness + if dark { 1.0 } else { -1.0 } / 22.0).clamp(0.0, 1.0);
        let darkness = map.darkness;
        let pulse = (self.time as f32 * std::f32::consts::PI * 0.025).cos() * 0.45 * darkness;
        map.build(&Light {
            sky_factor: level.environment_float(host, "visual/sky_light_factor", at).unwrap_or(1.0),
            block_factor: map.flicker + 1.4,
            block_tint: color("visual/block_light_tint", [1.0; 3]),
            sky_color: color("visual/sky_light_color", [1.0; 3]),
            ambient: color("visual/ambient_light_color", [0.0; 3]),
            night_vision: color("visual/night_vision_color", [1.0; 3]).map(|c| c * night_vision),
            darkness: pulse.max(0.0),
            brightness: (host.graphics_options().brightness - darkness).max(0.0),
            boss: map.boss,
        });
    }
}

/// The uniforms of the game's `lightmap.fsh`.
struct Light {
    sky_factor: f32,
    block_factor: f32,
    block_tint: [f32; 3],
    sky_color: [f32; 3],
    ambient: [f32; 3],
    night_vision: [f32; 3],
    darkness: f32,
    brightness: f32,
    /// `BossOverlayWorldDarkening`.
    boss: f32,
}

#[derive(Default)]
struct Lightmap {
    /// `sky * 16 + block`; empty until the first tick.
    colors: Vec<[f32; 3]>,
    flicker: f32,
    darkness: f32,
    /// `GameRenderer.bossOverlayWorldDarkening`.
    boss: f32,
}

impl Lightmap {
    fn at(&self, sky: u8, block: u8) -> [f32; 3] {
        let index = usize::from(sky) * 16 + usize::from(block);
        self.colors.get(index).copied().unwrap_or([1.0; 3])
    }

    fn build(&mut self, light: &Light) {
        let curve = |level: f32| level / (4.0 - 3.0 * level);
        self.colors.clear();
        for i in 0..256 {
            let (sky, block) = ((i / 16) as f32 / 15.0, (i % 16) as f32 / 15.0);
            let white = 0.9 * (2.0 * block - 1.0).powi(2);
            let mut color = [0, 1, 2].map(|c| {
                let tint = light.block_tint[c] + (1.0 - light.block_tint[c]) * white;
                let sum = light.ambient[c].max(light.night_vision[c])
                    + light.sky_color[c] * curve(sky) * light.sky_factor
                    + tint * curve(block) * light.block_factor;
                (sum - light.darkness).clamp(0.0, 1.0)
            });
            color = [0, 1, 2].map(|c| color[c] * (1.0 - light.boss * [0.3, 0.4, 0.4][c]));
            let max = color.iter().copied().fold(0.0, f32::max);
            if max > 0.0 {
                let lifted = (1.0 - (1.0 - max).powi(4)) / max;
                color = color.map(|c| c + (c * lifted - c) * light.brightness);
            }
            self.colors.push(color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lightmap_follows_the_shader() {
        let mut map = Lightmap::default();
        let mut light = Light {
            sky_factor: 1.0,
            block_factor: 1.4,
            block_tint: [1.0, 0.8, 0.6],
            sky_color: [1.0; 3],
            ambient: [0.05; 3],
            night_vision: [0.0; 3],
            darkness: 0.0,
            brightness: 0.0,
            boss: 0.0,
        };
        map.build(&light);
        assert_eq!(map.at(15, 0), [1.0; 3]);
        assert_eq!(map.at(0, 0), [0.05; 3]);
        let torch = map.at(0, 7);
        assert!(torch[0] > torch[2], "a dim torch is warm: {torch:?}");
        light.brightness = 1.0;
        map.build(&light);
        assert!(map.at(0, 0)[0] > 0.15);
    }
}
