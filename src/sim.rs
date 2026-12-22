//! The original's `CustomParticle`, `StreakParticle`, `WindManager` and `ParticleSpawner`.

use mod_api::{SoundAttenuation, SoundPlay, SoundSource};
use crate::config::{Config, Fade, ParticleData, Rotation, SpawnPos, Style, Tint, Weather};
use crate::math::{self, Rng, V3};
use crate::world::{Biome, Precipitation, World};
use mod_api::{
    BlockFace, ClientHost, ClipBlock, ClipFluid, HostBlockStates, ParticleKey, ParticleOptions,
    Registrar,
};
use std::sync::Mutex;

/// The game's particles the effects spawn, asked for while the game loads.
static KEYS: Mutex<Vec<(String, ParticleKey)>> = Mutex::new(Vec::new());

/// The game's particles that take no options: any of them can be an effect's particle.
const PARTICLES: &[&str] = &[
    "angry_villager", "ash", "bubble", "bubble_column_up", "bubble_pop", "campfire_cosy_smoke",
    "campfire_signal_smoke", "cherry_leaves", "cloud", "composter", "copper_fire_flame",
    "crimson_spore", "crit", "current_down", "damage_indicator", "dolphin",
    "dripping_dripstone_lava", "dripping_dripstone_water", "dripping_honey", "dripping_lava",
    "dripping_obsidian_tear", "dripping_water", "dust_plume", "egg_crack", "electric_spark",
    "enchant", "enchanted_hit", "end_rod", "explosion", "falling_dripstone_lava",
    "falling_dripstone_water", "falling_honey", "falling_lava", "falling_nectar",
    "falling_obsidian_tear", "falling_spore_blossom", "falling_water", "firefly", "firework",
    "fishing", "flame", "glow", "glow_squid_ink", "gust", "happy_villager", "heart", "infested",
    "landing_honey", "landing_lava", "landing_obsidian_tear", "large_smoke", "lava", "mycelium",
    "nautilus", "note", "ominous_spawning", "orange_poplar_leaves", "pale_oak_leaves", "poof",
    "portal", "rain", "raid_omen", "red_poplar_leaves", "reverse_portal", "scrape", "sculk_charge_pop",
    "sculk_soul", "small_flame", "small_gust", "smoke", "sneeze", "snowflake", "sonic_boom",
    "soul", "soul_fire_flame", "spit", "splash", "spore_blossom_air", "squid_ink", "sweep_attack",
    "totem_of_undying", "trial_omen", "trial_spawner_detection",
    "trial_spawner_detection_ominous", "underwater", "vault_connection", "warped_spore",
    "wax_off", "wax_on", "white_ash", "white_smoke", "witch", "yellow_poplar_leaves",
];

/// Which of the game's particles this is, if the mod draws it.
pub fn caught(key: ParticleKey) -> Option<Caught> {
    let keys = KEYS.lock().ok()?;
    let id = &keys.iter().find(|k| k.1 == key)?.0;
    let drip = |falling, dripstone| Some(Caught::Drip { falling, dripstone });
    match id.strip_prefix("minecraft:")? {
        "rain" => Some(Caught::RainSplash),
        "splash" => Some(Caught::Splash),
        "dripping_water" => drip(false, false),
        "falling_water" => drip(true, false),
        "dripping_dripstone_water" => drip(false, true),
        "falling_dripstone_water" => drip(true, true),
        _ => None,
    }
}

pub fn register_particles(r: &mut dyn Registrar) {
    let keys = PARTICLES
        .iter()
        .map(|name| format!("minecraft:{name}"))
        .map(|id| (id.clone(), r.particle_key(&id)))
        .collect();
    if let Ok(mut stored) = KEYS.lock() {
        *stored = keys;
    }
}

/// What every particle of a tick is told about the frame's weather and camera.
#[derive(Clone, Copy, Default)]
pub struct Sky {
    pub camera: V3,
    pub camera_velocity: V3,
    pub rain: f32,
    /// Whether the server says it rains; `rain` only eases towards this.
    pub raining: bool,
    pub thunder: f32,
    pub thundering: bool,
    pub fov: f32,
    /// The height nothing spawns above, when that is limited.
    pub height_limit: Option<f32>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    /// A trickle down a wall; the number is the face it hangs on, as `BlockFace`'s direction.
    Streak([i32; 3]),
    /// Vanilla's rain splash, which the original spawns by its registered id.
    Splash,
    /// A dead bush.
    Shrub,
    /// Vanilla's `SmokeParticle`, drawn here so the wind reaches it.
    Smoke,
    /// Vanilla's water drip, drawn here in the biome's water colour: hanging, then falling.
    Drip { falling: bool, dripstone: bool },
}

/// A particle of the game's the mod draws itself, as `client_particle_added` saw it.
#[derive(Clone, Copy)]
pub enum Caught {
    /// `minecraft:rain`, where rain hits the ground.
    RainSplash,
    /// `minecraft:splash`.
    Splash,
    Drip { falling: bool, dripstone: bool },
}

impl Particle {
    /// Whether the particle counts towards the mod's limit: the game's own do not.
    pub fn counts(&self) -> bool {
        matches!(self.kind, Kind::Normal | Kind::Streak(_) | Kind::Shrub)
    }
}

pub struct Particle {
    pub def: usize,
    pub kind: Kind,
    pub pos: V3,
    pub prev: V3,
    pub vel: V3,
    pub roll: f32,
    pub prev_roll: f32,
    spin: f32,
    pub age: i32,
    pub lifetime: i32,
    pub size: f32,
    pub prev_size: f32,
    base_size: f32,
    pub alpha: f32,
    pub color: [f32; 3],
    /// Index in the definition's sprite list.
    pub sprite: usize,
    dying: Option<f32>,
    bounces: u8,
    base_temperature: f32,
    block: [i32; 3],
    gravity: f32,
    removed: bool,
}

/// `ParticleEngine.MAX_PARTICLES_PER_LAYER`.
const ENGINE_LIMIT: usize = 16_384;

#[derive(Default)]
pub struct Sim {
    pub particles: Vec<Particle>,
    /// How many of them count towards the limit, as of this tick's spawns.
    counted: usize,
    pub after_weather: i32,
    was_raining: bool,
    pub block_idle: i32,
    pub surface_idle: i32,
    pub sky_idle: i32,
    /// The game's own particles to spawn after this tick: id and position.
    vanilla: Vec<(String, V3)>,
}

fn weather_is(weather: Weather, sky: &Sky, after: i32) -> bool {
    match weather {
        Weather::DuringWeather => sky.rain > 0.0,
        Weather::OnlyDuringNormalWeather => sky.rain > 0.0 && sky.thunder <= 0.0,
        Weather::OnlyDuringStormyWeather => sky.thunder > 0.0 && sky.rain > 0.9,
        Weather::AfterWeather => after > 0,
        Weather::Clear => sky.rain <= 0.0,
        Weather::Always => true,
    }
}

fn weather_level(weather: Weather, sky: &Sky) -> f32 {
    match weather {
        Weather::DuringWeather | Weather::OnlyDuringNormalWeather => sky.rain,
        Weather::OnlyDuringStormyWeather => sky.thunder,
        _ => 1.0,
    }
}

fn render_distance(config: &Config, data: &ParticleData) -> f64 {
    if data.spawn_pos == SpawnPos::WorldSurface {
        config.surface_range
    } else {
        config.particle_distance
    }
}

fn gust(position: f32, frequency: f32, time: f32, max: f32) -> f32 {
    -((position * frequency + time).sin() * (position * frequency * 0.5 + time * 0.5).sin() * max + max)
}

pub fn wind(config: &Config, time: i64, at: V3) -> (f64, f64) {
    if config.wind_strength == 0.0 {
        return (0.0, 0.0);
    }
    // The original multiplies by 0 when the height adjustment is off; keep that.
    let height = if config.y_level_adjustment {
        (((at[1] - 50.0) / 40.0) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let shift = time as f32 * config.modulation_speed;
    let one = |p: f64| f64::from(gust(p as f32, config.gust_frequency, shift, config.wind_strength) * height);
    (one(at[0]), one(at[2]))
}

fn rgb(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xFF) as f32 / 255.0)
}

/// The colour `tint` gives a particle at `pos`, or `None` to leave it white.
fn tint(
    host: &dyn ClientHost,
    world: &mut World,
    config: &Config,
    data: &ParticleData,
    sky: &Sky,
    pos: [i32; 3],
    rng: &mut Rng,
) -> Option<[f32; 3]> {
    match data.tint_type {
        Tint::Water => {
            let biome = world.biome(host, pos)?;
            let (water, fog) = (rgb(biome.water), rgb(biome.fog));
            Some([0, 1, 2].map(|i| math::lerp(water[i], fog[i], config.tint_mix)))
        }
        Tint::Fog => {
            let biome = world.biome(host, pos)?;
            let mul = 0.7 + (1.0 - sky.rain) * 0.2;
            Some(rgb(biome.fog).map(|c| c * mul))
        }
        Tint::Map => {
            // The top block of the column, as the original reads it, in its normal shade.
            let top = world.surface(host, pos[0], pos[2])?;
            let state = world.state(host, [pos[0], top - 1, pos[2]])?;
            let color = host.block_states().map_color(state)?;
            // No map colour is black in the original.
            let [r, g, b, _] = host.block_states().map_color_rgba(color * 4 + 1)?;
            let variance = rng.f32() * 0.2 + 0.8;
            Some([r, g, b].map(|c| f32::from(c) / 255.0 * variance))
        }
        Tint::Custom => Some(rgb(data.custom_tint)),
        Tint::None => None,
    }
}

impl Sim {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[allow(clippy::too_many_arguments)]
    /// Draws a particle of the game's as the original tints it: in the rain's colour.
    #[allow(clippy::too_many_arguments)]
    pub fn catch(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
        what: Caught,
        at: V3,
        velocity: V3,
    ) {
        let Some(rain) = config.particles.iter().position(|d| d.id == "rain") else { return };
        let kind = match what {
            Caught::RainSplash | Caught::Splash => Kind::Splash,
            Caught::Drip { falling, dripstone } => Kind::Drip { falling, dripstone },
        };
        self.make(host, world, config, sky, rng, rain, kind, at);
        let (Caught::Splash, Some(p)) = (what, self.particles.last_mut()) else { return };
        // `SplashParticle`: lighter, and thrown sideways when it is given a sideways speed.
        p.gravity = 0.04;
        if velocity[1] == 0.0 && (velocity[0] != 0.0 || velocity[2] != 0.0) {
            p.vel = [velocity[0], 0.1, velocity[2]];
        }
    }

    fn make(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
        def: usize,
        kind: Kind,
        pos: V3,
    ) {
        let data = &config.particles[def];
        let block = math::floor(pos);
        let mut vel = [0.0; 3];
        vel[1] = f64::from(if data.spawn_pos == SpawnPos::Sky {
            -data.gravity
        } else {
            data.bounciness
        });
        let strength = if sky.thundering { data.storm_wind_strength } else { data.wind_strength };
        if strength != 0.0 {
            let (x, z) = wind(config, world.time, pos);
            vel[0] += x * f64::from(strength) * 10.0;
            vel[2] += z * f64::from(strength) * 10.0;
        }
        let mut size = data.size;
        let mut lifetime = data.lifetime;
        let mut gravity = data.gravity;
        let mut alpha = 0.0;
        match kind {
            Kind::Splash => {
                size = 0.1 * (rng.f32() * 0.5 + 0.5);
                lifetime = (8.0 / (rng.f32() * 0.8 + 0.2)) as i32;
                gravity = 0.06;
                alpha = 1.0;
                vel = [
                    f64::from(rng.f32() - 0.5) * 0.12,
                    f64::from(rng.f32() * 0.2 + 0.1),
                    f64::from(rng.f32() - 0.5) * 0.12,
                ];
            }
            Kind::Streak(_) => {
                vel[1] = -0.1;
                alpha = data.opacity;
            }
            Kind::Smoke => {
                // `Particle`'s own scatter, a tenth of it kept, and `BaseAshSmokeParticle`'s numbers.
                let scatter = [0; 3].map(|_| f64::from(rng.f32() * 2.0 - 1.0) * 0.4);
                let speed = f64::from(rng.f32() + rng.f32() + 1.0) * 0.15;
                let length = math::len(scatter).max(1e-6);
                let mut base = scatter.map(|c| c / length * speed * 0.4);
                base[1] += 0.1;
                vel = math::add(math::mul(base, 0.1), [vel[0], 0.0, vel[2]]);
                size = 0.1 * (rng.f32() * 0.5 + 0.5) * 2.0 * 0.75;
                lifetime = ((8.0 / (rng.f32() * 0.8 + 0.2)) as i32).max(1);
                gravity = -0.1;
                alpha = 1.0;
            }
            Kind::Drip { falling, .. } => {
                vel = [0.0; 3];
                size = 0.1 * (rng.f32() * 0.5 + 0.5) * 2.0;
                lifetime = if falling { (64.0 / (rng.f32() * 0.8 + 0.2)) as i32 } else { 40 };
                gravity = if falling { 0.06 } else { 0.06 * 0.02 };
                alpha = 1.0;
            }
            _ => {}
        }
        let spin = if kind == Kind::Shrub {
            data.rotation_amount
        } else {
            data.rotation_amount * (rng.f32() - 0.5) * 2.0
        };
        let biome = world.biome(host, block);
        let white = !config.water_tint
            && data.tint_type == Tint::Water
            && data.sprite_locations.iter().any(|s| s.contains("rain_"));
        let color = if kind == Kind::Smoke {
            [rng.f32() * 0.3; 3]
        } else if white || kind == Kind::Shrub {
            [1.0; 3]
        } else if matches!(kind, Kind::Splash | Kind::Drip { .. }) {
            // Vanilla's splashes are tinted like the rain.
            config
                .particles
                .iter()
                .find(|d| d.id == "rain")
                .filter(|_| config.water_tint)
                .and_then(|rain| tint(host, world, config, rain, sky, block, rng))
                .unwrap_or([1.0; 3])
        } else {
            tint(host, world, config, data, sky, block, rng).unwrap_or([1.0; 3])
        };
        let roll = if data.rotation_type == Rotation::Horizontal {
            std::f32::consts::FRAC_PI_2 * rng.below(4) as f32
        } else {
            0.0
        };
        let sprite = rng.below(data.sprite_locations.len());
        let mut particle = Particle {
            def,
            kind,
            pos,
            prev: pos,
            vel,
            roll,
            prev_roll: roll,
            spin,
            age: 0,
            lifetime,
            size,
            prev_size: size,
            base_size: size,
            alpha,
            color,
            sprite,
            dying: None,
            bounces: 0,
            base_temperature: biome.map_or(0.0, |b| b.temperature),
            block,
            gravity,
            removed: false,
        };
        if data.distance_scaling != 0.0 {
            particle.size = distance_size(&particle, data, sky);
            particle.prev_size = particle.size;
        }
        // The game's own particle engine holds no more of one sort than this, whatever the
        // mod's limit, which is only looked at once a tick.
        if self.particles.len() >= ENGINE_LIMIT {
            return;
        }
        self.counted += usize::from(particle.counts());
        self.particles.push(particle);
    }

    /// One game tick: spawning, then every particle's motion.
    pub fn tick(
        &mut self,
        host: &mut dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
        frozen: bool,
    ) {
        self.counted = self.particles.iter().filter(|p| p.counts()).count();
        let raining = sky.raining;
        if raining != self.was_raining {
            self.was_raining = raining;
            // "After weather" lasts up to five minutes.
            self.after_weather = if raining { 0 } else { rng.below(6000) as i32 };
        }
        if self.counted < config.particle_amount {
            self.tick_sky(host, world, config, sky, rng);
            self.tick_surface(host, world, config, sky, rng);
            if self.after_weather > 0 {
                self.after_weather -= 1;
            }
        }
        self.tick_blocks(host, world, config, sky, rng);
        let mut drips = Vec::new();
        let mut particles = std::mem::take(&mut self.particles);
        // As the original: a frozen world still spawns, and nothing moves.
        let mut landed = Vec::new();
        for p in particles.iter_mut().filter(|_| !frozen) {
            match p.kind {
                Kind::Smoke => tick_smoke(host, world, config, sky, p),
                Kind::Drip { .. } => tick_drip(host, world, p, &mut landed),
                _ => tick_particle(host, world, config, sky, rng, p, &mut drips),
            }
        }
        particles.retain(|p| !p.removed);
        self.particles = particles;
        for (what, at, dripstone) in landed {
            self.catch(host, world, config, sky, rng, what, at, [0.0; 3]);
            if dripstone && matches!(what, Caught::Splash) {
                drip_sound(host, rng, at);
            }
        }
        for (id, at) in std::mem::take(&mut self.vanilla) {
            game_particle(host, &id, at);
        }
        for at in drips {
            game_particle(host, "minecraft:dripping_water", at);
        }
    }

    /// How many places in the sky a tick tries.
    pub fn sky_density(&self, config: &Config, sky: &Sky) -> i32 {
        if self.sky_idle <= 0 {
            return 4;
        }
        let speed = math::len(sky.camera_velocity) as f32;
        let density = (config.particle_amount / 25) as f32;
        let density = math::lerp(density, density * config.storm_density, sky.thunder).floor();
        (density * (1.0 + speed * 2.0)) as i32
    }

    fn tick_sky(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
    ) {
        if !config.particles.iter().any(|d| {
            d.enabled && d.spawn_pos == SpawnPos::Sky && weather_is(d.weather, sky, self.after_weather)
        }) {
            return;
        }
        let speed = math::len(sky.camera_velocity) as f32;
        let density = self.sky_density(config, sky);
        self.sky_idle = (self.sky_idle - 1).max(0);
        let radius = config.particle_distance;
        for _ in 0..density {
            let height = if speed < 0.8 {
                // Center-weighted while slow, and the upper part of the sphere only.
                let h = -(rng.f32().powi(2) - rng.f32().powi(2)).abs() + 1.0;
                h * (0.4 + 0.6)
            } else {
                rng.f32()
            };
            let theta = f64::from(rng.f32()) * std::f64::consts::TAU;
            let phi = f64::from(2.0 * height - 1.0).clamp(-1.0, 1.0).acos();
            let mut at = math::add(
                sky.camera,
                [
                    radius * phi.sin() * theta.cos(),
                    radius * phi.cos(),
                    radius * phi.sin() * theta.sin(),
                ],
            );
            if let Some(limit) = sky.height_limit {
                at[1] = at[1].min(f64::from(limit));
            }
            let pos = math::floor(at);
            let Some(surface) = world.height(host, config, pos[0], pos[2]) else {
                continue;
            };
            if surface >= pos[1] {
                continue;
            }
            let ground = [pos[0], surface - 1, pos[2]];
            let (Some(state), Some(biome)) = (world.state(host, ground), world.biome(host, pos)) else {
                continue;
            };
            let y = if config.use_heightmap_temp { ground[1] } else { pos[1] };
            let precipitation = World::precipitation(&biome, [pos[0], y, pos[2]]);
            let chance = rng.f32();
            for def in 0..config.particles.len() {
                if self.matches(host, world, config, def, SpawnPos::Sky, sky, precipitation, &biome, state.block(), chance) {
                    self.spawn(host, world, config, sky, rng, def, at);
                    self.sky_idle = 100;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        def: usize,
        spawn_pos: SpawnPos,
        sky: &Sky,
        precipitation: Precipitation,
        biome: &Biome,
        block: mod_api::BlockKey,
        chance: f32,
    ) -> bool {
        let data = &config.particles[def];
        data.enabled
            && data.density > chance
            && data.spawn_pos == spawn_pos
            && weather_is(data.weather, sky, self.after_weather)
            && data.precipitation.iter().any(|p| p == precipitation.name())
            && world.allows_biome(host, &biome.id, &data.biome_list)
            && world.allows_block(host, block, &data.block_list)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
        def: usize,
        at: V3,
    ) {
        let data = &config.particles[def];
        let kind = match data.particle_style {
            Style::Custom => Kind::Normal,
            Style::BlockModel => Kind::Shrub,
            // The rain splash is drawn here, tinted; the others are the game's own.
            Style::Registered if data.registered_particle_id == "minecraft:rain" => Kind::Splash,
            Style::Registered if data.registered_particle_id == "minecraft:smoke" => Kind::Smoke,
            Style::Registered => {
                self.vanilla.push((data.registered_particle_id.clone(), at));
                return;
            }
        };
        self.make(host, world, config, sky, rng, def, kind, at);
    }

    fn tick_surface(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
    ) {
        if !config.particles.iter().any(|d| {
            d.enabled
                && d.spawn_pos == SpawnPos::WorldSurface
                && weather_is(d.weather, sky, self.after_weather)
        }) {
            return;
        }
        let density = if self.surface_idle <= 0 {
            1
        } else {
            self.surface_idle -= 1;
            config.particle_amount / 200
        };
        for _ in 0..density {
            let x = rng.triangle(sky.camera[0], config.surface_range);
            let z = rng.triangle(sky.camera[2], config.surface_range);
            let (bx, bz) = (x.floor() as i32, z.floor() as i32);
            let Some(y) = world.height(host, config, bx, bz) else {
                continue;
            };
            let ground = [bx, y - 1, bz];
            let (Some(state), Some(biome)) = (world.state(host, ground), world.biome(host, ground))
            else {
                continue;
            };
            let precipitation = World::precipitation(&biome, ground);
            let chance = rng.f32();
            for def in 0..config.particles.len() {
                if self.matches(host, world, config, def, SpawnPos::WorldSurface, sky, precipitation, &biome, state.block(), chance) {
                    let at = [x, f64::from(y) + f64::from(rng.f32()) + 0.1, z];
                    self.spawn(host, world, config, sky, rng, def, at);
                    self.surface_idle = 100;
                }
            }
        }
    }

    /// The original hooks `animateTick`, which samples random blocks around the player: 667
    /// within 16 blocks and 667 within 32, each tick. The same sampling, done here.
    fn tick_blocks(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
    ) {
        // No particle limit here: the original's holds back only the sky and surface effects.
        let block_fx = |d: &ParticleData| {
            d.enabled
                && matches!(d.spawn_pos, SpawnPos::BlockSides | SpawnPos::BlockBottom | SpawnPos::BlockTop)
                && weather_is(d.weather, sky, self.after_weather)
        };
        if !config.particles.iter().any(block_fx) {
            return;
        }
        // Where every effect needs the sky, only a place that sees it and has a block beside it
        // can take one: the heights tell without reading a block.
        let open_only = config.particles.iter().all(|d| !block_fx(d) || d.needs_sky_access);
        let player = math::floor(sky.camera);
        for range in [16usize, 32] {
            for _ in 0..667 {
                if self.block_idle <= 0 && rng.f32() < 0.9 {
                    continue;
                }
                self.block_idle -= 1;
                let at = [0, 1, 2].map(|i| player[i] + rng.below(range) as i32 - rng.below(range) as i32);
                if open_only && !beside_surface(host, world, config, at) {
                    continue;
                }
                self.tick_block(host, world, config, sky, rng, at);
            }
        }
    }

    fn tick_block(
        &mut self,
        host: &dyn ClientHost,
        world: &mut World,
        config: &Config,
        sky: &Sky,
        rng: &mut Rng,
        source: [i32; 3],
    ) {
        let Some(state) = world.state(host, source) else {
            return;
        };
        let ignored = world.ignores(host, state.block(), &config.weather_ignore_blocks);
        if !ignored && !world.shape(host, source).is_empty() {
            return;
        }
        let mut biome = None;
        for def in 0..config.particles.len() {
            let data = &config.particles[def];
            if !data.enabled || !weather_is(data.weather, sky, self.after_weather) {
                continue;
            }
            // The face of the neighbour the particle sits on, as a step from that neighbour.
            let direction: [i32; 3] = match data.spawn_pos {
                SpawnPos::BlockSides => [[0, 0, 1], [-1, 0, 0], [0, 0, -1], [1, 0, 0]][rng.below(4)],
                SpawnPos::BlockBottom => [0, -1, 0],
                SpawnPos::BlockTop => [0, 1, 0],
                _ => continue,
            };
            let pos = [0, 1, 2].map(|i| source[i] - direction[i]);
            let Some(block) = world.state(host, pos) else {
                continue;
            };
            let collision = world.shape(host, pos);
            let fluid = world.has_fluid(host, pos);
            if collision.is_empty() && fluid.is_none() {
                continue;
            }
            if biome.is_none() {
                biome = world.biome(host, source);
            }
            let Some(biome) = biome.as_ref() else { return };
            let precipitation = World::precipitation(biome, source);
            if !data.precipitation.iter().any(|p| p == precipitation.name())
                || data.density <= rng.f32()
                || !world.allows_biome(host, &biome.id, &data.biome_list)
            {
                continue;
            }
            let beyond = [0, 1, 2].map(|i| pos[i] + direction[i]);
            let beyond = world.state(host, beyond).map(|s| s.block());
            if !world.allows_block(host, block.block(), &data.block_list)
                && !beyond.is_some_and(|b| world.allows_block(host, b, &data.block_list))
            {
                continue;
            }
            if data.needs_sky_access
                && world
                    .height(host, config, source[0], source[2])
                    .is_none_or(|h| source[1] < h)
            {
                continue;
            }
            let axis = if direction[0] != 0 { 0 } else if direction[1] != 0 { 1 } else { 2 };
            let (p1, p2) = (f64::from(rng.f32()), f64::from(rng.f32()));
            let (u, v) = match axis {
                1 => (p2, p1),
                0 => (p1, p2),
                _ => (p2, p1),
            };
            let others: [usize; 2] = match axis {
                0 => [1, 2],
                1 => [0, 2],
                _ => [0, 1],
            };
            let covering = collision.iter().filter(|b| {
                [(others[0], u), (others[1], v)]
                    .iter()
                    .all(|(a, t)| *t >= b[*a] && *t <= b[*a + 3])
            });
            let positive = direction[axis] > 0;
            let mut face = if positive {
                covering.map(|b| b[axis + 3]).fold(f64::NEG_INFINITY, f64::max)
            } else {
                covering.map(|b| b[axis]).fold(f64::INFINITY, f64::min)
            };
            if positive && axis == 1 {
                if let Some((_, height)) = fluid {
                    face = face.max(f64::from(height));
                }
            }
            if !face.is_finite() {
                continue;
            }
            face += if positive { 0.01 } else { -0.01 };
            let mut at = pos.map(f64::from);
            at[axis] += face;
            at[others[0]] += u;
            at[others[1]] += v;
            match data.id.as_str() {
                "streak" => self.make(host, world, config, sky, rng, def, Kind::Streak(direction), at),
                // Smoke is the game's own particle.
                _ if data.particle_style == Style::Registered
                    && !matches!(data.registered_particle_id.as_str(), "minecraft:rain" | "minecraft:smoke") =>
                {
                    self.vanilla.push((data.registered_particle_id.clone(), at));
                }
                _ => self.spawn(host, world, config, sky, rng, def, at),
            }
            self.block_idle = 10000;
        }
    }
}

/// Whether `at` sees the sky and a block could be next to it.
fn beside_surface(host: &dyn ClientHost, world: &mut World, config: &Config, at: [i32; 3]) -> bool {
    let [x, y, z] = at;
    let Some(top) = world.surface(host, x, z) else { return false };
    if y < top && world.height(host, config, x, z).is_none_or(|h| y < h) {
        return false;
    }
    y <= top
        || [[1, 0], [-1, 0], [0, 1], [0, -1]]
            .iter()
            .any(|[dx, dz]| world.surface(host, x + dx, z + dz).is_some_and(|h| y < h))
}

fn game_particle(host: &mut dyn ClientHost, id: &str, at: V3) {
    let key = KEYS.lock().ok().and_then(|keys| keys.iter().find(|k| k.0 == id).map(|k| k.1));
    if let Some(key) = key {
        host.add_particle(&ParticleOptions::simple(key), at, [0.0; 3]);
    }
}

fn distance_size(p: &Particle, data: &ParticleData, sky: &Sky) -> f32 {
    let distance = math::len(math::sub(p.pos, sky.camera)) as f32;
    let size = p.base_size + p.base_size * distance * data.distance_scaling;
    if data.distance_scaling != 1.0 {
        return size;
    }
    size * sky.fov.min(70.0) / 70.0
}

/// `BaseAshSmokeParticle`'s tick, then the original's wind.
fn tick_smoke(host: &dyn ClientHost, world: &mut World, config: &Config, sky: &Sky, p: &mut Particle) {
    p.prev = p.pos;
    p.age += 1;
    if p.age > p.lifetime {
        p.removed = true;
        return;
    }
    p.vel[1] -= 0.04 * f64::from(p.gravity);
    let next = math::add(p.pos, p.vel);
    let blocked = solid_at(host, world, next);
    if !blocked {
        p.pos = next;
    } else {
        // Held from rising, it spreads out.
        p.vel = [p.vel[0] * 1.1, 0.0, p.vel[2] * 1.1];
        let aside = [next[0], p.pos[1], next[2]];
        if !solid_at(host, world, aside) {
            p.pos = aside;
        }
    }
    p.vel = math::mul(p.vel, 0.96);
    let data = &config.particles[p.def];
    let strength = if sky.thundering { data.storm_wind_strength } else { data.wind_strength };
    let (x, z) = wind(config, world.time, p.pos);
    p.vel[0] += x * f64::from(strength);
    p.vel[2] += z * f64::from(strength);
}

/// `DripParticle`'s tick: a hanging drop lets go, a falling one lands as a splash.
fn tick_drip(host: &dyn ClientHost, world: &mut World, p: &mut Particle, landed: &mut Vec<(Caught, V3, bool)>) {
    let Kind::Drip { falling, dripstone } = p.kind else { return };
    p.prev = p.pos;
    p.age += 1;
    if p.age > p.lifetime {
        p.removed = true;
        if !falling {
            landed.push((Caught::Drip { falling: true, dripstone }, p.pos, false));
        }
        return;
    }
    p.vel[1] -= f64::from(p.gravity);
    let next = math::add(p.pos, p.vel);
    if falling && solid_at(host, world, next) {
        p.removed = true;
        let ground = [next[0], next[1].floor() + 1.0, next[2]];
        landed.push((Caught::Splash, ground, dripstone));
        return;
    }
    p.pos = next;
    p.vel = math::mul(p.vel, if falling { 0.98 } else { 0.02 * 0.98 });
    let block = math::floor(p.pos);
    let within = p.pos[1] - f64::from(block[1]);
    if world.has_fluid(host, block).is_some_and(|(_, height)| within < f64::from(height)) {
        p.removed = true;
    }
}

/// Whether a block's shape or a fluid fills `at`.
fn solid_at(host: &dyn ClientHost, world: &mut World, at: V3) -> bool {
    let block = math::floor(at);
    let local = [0, 1, 2].map(|i| at[i] - f64::from(block[i]));
    world.shape(host, block).iter().any(|b| (0..3).all(|i| local[i] >= b[i] && local[i] <= b[i + 3]))
}

fn drip_sound(host: &mut dyn ClientHost, rng: &mut Rng, at: V3) {
    let mut play = SoundPlay::ui("minecraft:block.pointed_dripstone.drip_water");
    play.source = SoundSource::Ambient;
    play.volume = 0.3 + rng.f32() * 0.7;
    play.position = at;
    play.attenuation = SoundAttenuation::Linear;
    play.relative = false;
    host.play_local_sound(&play, 0);
}

fn tick_particle(
    host: &dyn ClientHost,
    world: &mut World,
    config: &Config,
    sky: &Sky,
    rng: &mut Rng,
    p: &mut Particle,
    drips: &mut Vec<V3>,
) {
    let data = &config.particles[p.def];
    p.prev = p.pos;
    p.prev_size = p.size;
    p.prev_roll = p.roll;
    p.age += 1;
    if p.age > p.lifetime {
        p.removed = true;
        return;
    }
    if p.kind == Kind::Splash {
        // `WaterDropParticle.tick`: the whole gravity every tick, gone under a block or water.
        p.vel[1] -= f64::from(p.gravity);
        p.pos = math::add(p.pos, p.vel);
        p.vel = math::mul(p.vel, 0.98);
        let block = math::floor(p.pos);
        let within = p.pos[1] - f64::from(block[1]);
        if world.shape(host, block).iter().any(|b| within < b[4])
            || world.has_fluid(host, block).is_some_and(|(_, height)| within < f64::from(height))
        {
            p.removed = true;
            return;
        }
        // The original's wind pushes the game's splashes too.
        let strength = if sky.thundering { data.storm_wind_strength } else { data.wind_strength };
        let (x, z) = wind(config, world.time, p.pos);
        p.vel[0] += x * f64::from(strength);
        p.vel[2] += z * f64::from(strength);
        return;
    }
    // `Particle.tick`: gravity, the move, then drag.
    p.vel[1] -= 0.04 * f64::from(p.gravity);
    p.pos = math::add(p.pos, p.vel);
    p.vel = math::mul(p.vel, 0.98);
    if let Kind::Streak(_) = p.kind {
        // Streaks have physics: they stop on what is under them.
        let under = math::floor(p.pos);
        let top = world
            .shape(host, under)
            .iter()
            .filter(|b| {
                let (x, z) = (p.pos[0] - f64::from(under[0]), p.pos[2] - f64::from(under[2]));
                x >= b[0] && x <= b[3] && z >= b[2] && z <= b[5]
            })
            .map(|b| f64::from(under[1]) + b[4])
            .fold(f64::NEG_INFINITY, f64::max);
        if p.pos[1] < top {
            p.pos[1] = top;
            p.dying.get_or_insert(1.0);
        }
    }
    let block = math::floor(p.pos);
    let distance = math::len(math::sub(p.pos, sky.camera));
    if distance > render_distance(config, data) + 0.5 {
        p.removed = true;
        return;
    }
    if block != p.block {
        p.block = block;
        if !matches!(p.kind, Kind::Streak(_)) {
            if !config.cross_biome_border
                && let Some(biome) = world.biome(host, block)
                && biome.temperature != p.base_temperature
                && !data
                    .precipitation
                    .iter()
                    .any(|n| n == World::precipitation(&biome, block).name())
            {
                p.dying.get_or_insert(1.0);
            }
            if !world.above_ground(host, block)
                && let Some(state) = world.state(host, block)
            {
                let ignored = world.ignores(host, state.block(), &config.weather_ignore_blocks);
                if (!ignored || world.has_fluid(host, block).is_some())
                    && world.shape(host, block).iter().any(|b| *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
                {
                    p.removed = true;
                    return;
                }
            }
        }
    }
    let speed = math::len(p.vel) as f32;

    if let Kind::Streak(_) = p.kind {
        p.alpha = data.opacity * p.dying.unwrap_or(1.0);
        if p.age % 10 == 0 {
            p.gravity = if rng.next() & 1 == 0 { rng.f32() / 10.0 } else { 0.0 };
        }
    } else {
        fade(p, data, config, sky, distance as f32);
    }
    if data.distance_scaling != 0.0 && p.dying.is_none() {
        p.size = distance_size(p, data, sky);
    }
    if data.rotation_amount != 0.0 {
        p.roll += p.spin * speed;
    }
    if data.animate_sprites && data.sprite_locations.len() > 1 {
        p.sprite = (p.age - 1) as usize % (data.sprite_locations.len() - 1);
    }
    let strength = if sky.thundering { data.storm_wind_strength } else { data.wind_strength };
    if strength != 0.0 {
        let (x, z) = wind(config, world.time, p.pos);
        p.vel[0] += x * f64::from(strength);
        p.vel[2] += z * f64::from(strength);
    }

    if let Kind::Streak(direction) = p.kind {
        // The wall behind it: gone means a drip falls off, another block means it stops.
        let behind = [0, 1, 2].map(|i| p.pos[i] - f64::from(direction[i]) * 0.06);
        let wall = math::floor(behind);
        let hit = world.shape(host, wall).iter().any(|b| {
            (0..3).all(|i| {
                let local = behind[i] - f64::from(wall[i]);
                local >= b[i] && local <= b[i + 3]
            })
        });
        match &mut p.dying {
            Some(progress) => {
                p.gravity = 0.0;
                p.vel[1] = 0.0;
                *progress -= 0.1;
                if *progress <= 0.0 {
                    p.removed = true;
                }
            }
            None if !hit => {
                drips.push([p.pos[0], p.pos[1] - 0.05, p.pos[2]]);
                p.dying = Some(1.0);
            }
            None => {
                let stops = world.has_fluid(host, block).is_some()
                    || !world
                        .state(host, wall)
                        .is_some_and(|s| world.allows_block(host, s.block(), &data.block_list));
                if stops {
                    p.dying = Some(1.0);
                }
            }
        }
        return;
    }

    if let Some(progress) = &mut p.dying {
        *progress -= speed;
        if data.rotation_type != Rotation::RelativeVelocity {
            p.size = (p.size - speed).max(0.0);
        }
        if *progress <= 0.0 {
            p.removed = true;
        }
        return;
    }
    collide(host, world, config, data, p, speed);
}

fn collide(
    host: &dyn ClientHost,
    world: &mut World,
    config: &Config,
    data: &ParticleData,
    p: &mut Particle,
    speed: f32,
) {
    if speed == 0.0 {
        return;
    }
    let reach = f64::from(p.size + speed);
    let end = math::add(p.pos, math::mul(p.vel, reach / f64::from(speed)));
    // The ray is only traced where a block could be in the way.
    let near = [0.5, 1.0].iter().any(|t| {
        let at = math::floor(math::lerp3(p.pos, end, *t));
        !world.above_ground(host, at)
            && world.state(host, at).is_some_and(|s| world.key(host, s.block()) != "minecraft:air")
    });
    if !near {
        return;
    }
    let Some(level) = world.level else { return };
    let Some(hit) = level.clip(host, p.pos, end, ClipBlock::Collider, ClipFluid::Any) else {
        return;
    };
    if hit.miss {
        return;
    }
    let state = world.state(host, hit.block);
    if let Some(state) = state
        && world.ignores(host, state.block(), &config.weather_ignore_blocks)
    {
        return;
    }
    let source = world.has_fluid(host, hit.block).is_some_and(|(source, _)| source);
    if !source && data.bounciness != 0.0 {
        let normal: V3 = match hit.face {
            BlockFace::Down => [0.0, -1.0, 0.0],
            BlockFace::Up => [0.0, 1.0, 0.0],
            BlockFace::North => [0.0, 0.0, -1.0],
            BlockFace::South => [0.0, 0.0, 1.0],
            BlockFace::West => [-1.0, 0.0, 0.0],
            _ => [1.0, 0.0, 0.0],
        };
        let bounciness = f64::from(data.bounciness * speed * 6.0);
        if normal[1] == 0.0 {
            if p.bounces >= 3 {
                p.dying = Some(1.0);
            }
            p.bounces += 1;
            p.vel[1] += 0.5 * bounciness;
        }
        p.vel = math::add(p.vel, math::mul(normal, bounciness));
    } else {
        p.dying = Some(1.0);
    }
}

fn fade(p: &mut Particle, data: &ParticleData, config: &Config, sky: &Sky, distance: f32) {
    let half = (p.lifetime / 2).max(1) as f32;
    match data.fade_type {
        Fade::InAndOut => {
            let age = p.age as f32;
            let up = if p.age < p.lifetime / 2 { age } else { p.lifetime as f32 - age };
            p.alpha = up / half * data.opacity;
        }
        Fade::Out => p.alpha = (p.lifetime - p.age) as f32 / half * data.opacity,
        Fade::Distance => {
            let reach = render_distance(config, data) as f32;
            let falloff = reach / 3.0;
            // The original's `Math.clamp(0, 1, delta)`.
            let delta = ((distance + falloff) / falloff - 3.0).clamp(0.0, 1.0);
            p.alpha = math::lerp(data.opacity, 0.0, delta);
        }
    }
    let offset = math::sub(p.pos, sky.camera);
    let pitch = offset[1].atan2(offset[0].hypot(offset[2])).abs() as f32;
    match data.rotation_type {
        Rotation::Vertical => {
            const QUARTER: f32 = std::f32::consts::FRAC_PI_4;
            p.alpha = p.alpha.min(1.0 - pitch.min(QUARTER) / QUARTER);
        }
        Rotation::Horizontal => p.alpha = p.alpha.min(pitch.min(0.4) / 0.4),
        _ => {}
    }
    p.alpha *= weather_level(data.weather, sky);
}
