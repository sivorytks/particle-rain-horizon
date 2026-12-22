//! Particle Rain (unofficial port): a port of Particle Rain by PigCart
//! (https://github.com/PigCart/particle-rain, MIT) to Horizon.
//!
//! The mod keeps its own particles and draws them with one pipeline of its own, so every
//! orientation the original has is here; the game's weather columns and splashes are cancelled.
//! `/particlerain` opens the effects editor.

mod config;
mod editor;
mod math;
mod noise;
mod render;
mod sim;
mod sprites;
mod tags;
mod world;

use crate::config::{Config, MOD_ID, Style};
use crate::editor::Editor;
use crate::math::{Rng, V3};
use crate::sim::{Caught, Sim, Sky};
use crate::sprites::Sheet;
use crate::world::{Precipitation, World};
use mod_api::{
    self, ClientHost, ClientPlayerLoggingOutEvent, ClientResourcesReloadedEvent,
    ClientTickPostEvent, Flow, Hooks, Identifier, PipelineBlend, Registrar, RegistrationContext,
    RegisterRenderPipelinesEvent, RenderPipeline, RenderPipelineRef, RenderWeatherEvent,
    SettingChangedEvent, SoundAttenuation, SoundPlay, SoundSource, SubmitCustomGeometryEvent,
    TickWeatherEffectsEvent, WorldDepth, Command, CommandEvent, RegisterClientCommandsEvent,
    RenderFogEvent, CustomizeBossEventProgressEvent, StandaloneModelsEvent, ClientParticleAddedEvent, LoopContext, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent, Text,
};
use mod_api::client::fog::FogData;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

const PIPELINE: &str = "particlerain:quads";

/// A boss bar drawn since the last tick darkens the world.
static BOSS: AtomicBool = AtomicBool::new(false);
/// The model file of a block whose model carries its name.
fn block_model(block: &str) -> String {
    let (namespace, name) = block.split_once(':').unwrap_or(("minecraft", block));
    format!("{namespace}:block/{name}")
}

/// The game's particles caught since the last tick, for the mod to draw.
static CAUGHT: Mutex<Vec<(Caught, V3, V3)>> = Mutex::new(Vec::new());
/// Whether water is tinted, which is what makes the mod draw the game's splashes and drips.
static TINTING: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The frame's fog, as the game is about to draw with it.
static FOG: Mutex<Option<FogData>> = Mutex::new(None);

#[derive(Default)]
struct State {
    config: Option<Config>,
    sheet: Option<Sheet>,
    /// The sprites still have to reach the pipeline's buffer.
    upload: bool,
    pipeline: Option<RenderPipelineRef>,
    world: World,
    sim: Sim,
    blocks: render::Blocks,
    sky: Sky,
    rng: Option<Rng>,
    last_camera: Option<V3>,
    rain_sound: i32,
    /// The fog the pipeline's buffer holds.
    fog: Vec<u8>,
    editor: Option<Editor>,
    /// Ticks left to open the editor in: the chat screen has to close first.
    opening: u8,
}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Weather eases in and out by a hundredth a tick, as the game's does.
fn ease(value: f32, on: bool) -> f32 {
    (value + if on { 0.01 } else { -0.01 }).clamp(0.0, 1.0)
}

impl State {
    fn tick(&mut self, host: &mut dyn ClientHost) {
        let (Some(level), Some(camera)) = (host.client_session().client_level(), host.camera()) else {
            self.sim.clear();
            return;
        };
        if host.is_paused() {
            return;
        }
        let time = level.game_time(host).unwrap_or(0);
        let joined = self.world.level != Some(level);
        if joined {
            self.sim.clear();
            self.last_camera = None;
        }
        // `/tick freeze`: particles hold still until a step moves the game time on.
        let frozen = !joined && time == self.world.time && host.tick_rate().is_some_and(|rate| rate.frozen);
        self.world.begin_tick(level, time);
        let config = self.config.get_or_insert_with(|| Config::load(host));
        if self.sheet.is_none() {
            self.sheet = Some(Sheet::load(host, config));
            self.upload = true;
        }
        let raining = level.is_raining(host).unwrap_or(false);
        let thundering = level.is_thundering(host).unwrap_or(false);
        let at = camera.position;
        let velocity = self.last_camera.map_or([0.0; 3], |last| math::sub(at, last));
        self.last_camera = Some(at);
        self.sky = Sky {
            camera: at,
            camera_velocity: velocity,
            // A world joined in the rain is already raining.
            rain: if joined { f32::from(raining) } else { ease(self.sky.rain, raining) },
            thunder: if joined { f32::from(thundering) } else { ease(self.sky.thunder, thundering) },
            raining,
            thundering,
            fov: camera.fov_degrees,
            height_limit: config.spawn_height_limit.then(|| match config.spawn_height {
                0 => level.environment_float(host, "visual/cloud_height", at).unwrap_or(192.0),
                height => height as f32,
            }),
        };
        let rng = self.rng.get_or_insert_with(|| Rng::new(time as u64 ^ 0x9E37_79B9_7F4A_7C15));
        self.world.darken_under_boss(BOSS.swap(false, Ordering::Relaxed));
        self.world.update_lightmap(host, at, rng);
        TINTING.store(config.water_tint, Ordering::Relaxed);
        let caught = std::mem::take(&mut *CAUGHT.lock().unwrap_or_else(|p| p.into_inner()));
        for (what, position, velocity) in caught {
            self.sim.catch(host, &mut self.world, config, &self.sky, rng, what, position, velocity);
        }
        self.sim.tick(host, &mut self.world, config, &self.sky, rng, frozen);
        self.sounds(host);
    }

    /// The game's rain sounds at the mod's volume, and its snow and sandstorm sounds.
    fn sounds(&mut self, host: &dyn ClientHost) {
        let (Some(config), Some(rng)) = (self.config.as_ref(), self.rng.as_mut()) else {
            return;
        };
        if self.sky.rain <= 0.0 {
            return;
        }
        let camera = math::floor(self.sky.camera);
        let mut found = None;
        for _ in 0..(8.0 * self.sky.rain * self.sky.rain).ceil() as i32 {
            let x = camera[0] + rng.below(21) as i32 - 10;
            let z = camera[2] + rng.below(21) as i32 - 10;
            let Some(y) = self.world.height(host, config, x, z) else {
                continue;
            };
            if y <= camera[1] + 10 && y >= camera[1] - 10 {
                found = Some([x, y, z]);
            }
        }
        let Some(pos) = found else { return };
        let wait = rng.below(3) as i32;
        let due = wait < self.rain_sound;
        self.rain_sound += 1;
        if !due {
            return;
        }
        self.rain_sound = 0;
        if self.sky.height_limit.is_some_and(|limit| pos[1] as f32 > limit) {
            return;
        }
        let above = pos[1] > camera[1] + 1
            && self
                .world
                .height(host, config, camera[0], camera[2])
                .is_some_and(|h| h > camera[1]);
        let Some(biome) = self.world.biome(host, pos) else { return };
        let pick = |plain: &'static str, over: &'static str| if above { over } else { plain };
        let (sound, volume) = match World::precipitation(&biome, pos) {
            // With the game's splashes on, the game plays its rain itself.
            Precipitation::Rain if config.do_default_splashing => return,
            Precipitation::Rain => (
                pick("minecraft:weather.rain", "minecraft:weather.rain.above"),
                config.rain_volume,
            ),
            Precipitation::Snow => (
                pick("particlerain:weather.snow", "particlerain:weather.snow.above"),
                config.snow_volume,
            ),
            Precipitation::None => {
                let list = config::Whitelist {
                    entries: vec!["#c:in_overworld".into()],
                    is_whitelist: true,
                };
                if biome.temperature <= 0.25 || !self.world.allows_biome(host, &biome.id, &list) {
                    return;
                }
                (
                    pick("particlerain:weather.sandstorm", "particlerain:weather.sandstorm.above"),
                    config.wind_volume,
                )
            }
        };
        if volume <= 0.0 {
            return;
        }
        let mut play = SoundPlay::ui(sound);
        play.source = SoundSource::Weather;
        play.volume = volume;
        play.pitch = if above { 0.5 } else { 1.0 };
        play.position = pos.map(|c| f64::from(c) + 0.5);
        play.attenuation = SoundAttenuation::Linear;
        play.relative = false;
        host.play_local_sound(&play, 0);
    }

    /// What the editor asked for since the last tick, done here as far as it is the mod's own.
    fn editor_requests(&mut self) -> editor::Requests {
        self.opening = self.opening.saturating_sub(1);
        let requests = self.editor.as_mut().map(|e| std::mem::take(&mut e.requests)).unwrap_or_default();
        if requests.sprites {
            self.sheet = None;
        }
        if requests.close {
            self.editor = None;
        }
        requests
    }

    /// The original's `/particlerain debug`.
    fn debug_lines(&mut self, host: &dyn ClientHost) -> Vec<String> {
        let (Some(level), Some(config)) = (self.world.level, self.config.as_ref()) else {
            return Vec::new();
        };
        let at = math::floor(self.sky.camera);
        let biome = self.world.biome(host, at);
        let precipitation = biome.as_ref().map(|b| World::precipitation(b, at).name());
        let height = |y: Option<i32>| y.map_or_else(|| "?".to_owned(), |y| y.to_string());
        let cloud = level.environment_float(host, "visual/cloud_height", self.sky.camera);
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for p in &self.sim.particles {
            let id = config.particles.get(p.def).map_or("?", |d| d.id.as_str());
            match counts.iter_mut().find(|c| c.0 == id) {
                Some(count) => count.1 += 1,
                None => counts.push((id, 1)),
            }
        }
        let counts: Vec<String> = counts.iter().map(|(id, n)| format!("{id} {n}")).collect();
        vec![
            format!("Tracked particles: {}/{}", self.sim.particles.len(), config.particle_amount),
            format!("By effect: {}", counts.join(", ")),
            format!("after Weather Ticks Left: {}", self.sim.after_weather),
            format!("spawn Attempts Until Block FX Idle: {}", self.sim.block_idle),
            format!("ticks Until Sky FX Idle: {}", self.sim.sky_idle),
            format!("ticks Until Surface FX Idle: {}", self.sim.surface_idle),
            format!("is Raining: {}", level.is_raining(host).unwrap_or(false)),
            format!("Biome Precipitation: {}", precipitation.unwrap_or("?")),
            format!("Wind multiplier: {}", ((self.sky.camera[1] - 50.0) / 40.0).clamp(0.0, 1.0)),
            format!("cloud height: {}", cloud.unwrap_or(0.0)),
            format!("surface height: {}", height(self.world.height(host, config, at[0], at[2]))),
            format!("default surface height: {}", height(self.world.surface(host, at[0], at[2]))),
            format!("speed: {:.3}", math::len(self.sky.camera_velocity)),
            format!("sky particle density: {}", self.sim.sky_density(config, &self.sky)),
            format!("Rain level: {:.2}", self.sky.rain),
            format!("Thunder level: {:.2}", self.sky.thunder),
        ]
    }

    /// The original's `/particlerain biometags`.
    fn biome_tags(&mut self, host: &dyn ClientHost) -> Vec<String> {
        let at = math::floor(self.sky.camera);
        let (Some(level), Some(biome)) = (self.world.level, self.world.biome(host, at)) else {
            return Vec::new();
        };
        let mut lines = vec![format!("{} has the following tags:", biome.id)];
        lines.extend(
            tags::biome_tags()
                .filter(|tag| {
                    level.biome_in_tag(host, &biome.id, tags::biome_alias(tag)) == Some(true)
                        || tags::biome(tag, &biome.id)
                })
                .map(|tag| format!("#{tag}")),
        );
        lines
    }

    fn draw(&mut self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let (Some(config), Some(sheet), Some(camera)) =
            (self.config.as_ref(), self.sheet.as_ref(), host.camera())
        else {
            return;
        };
        if self.sim.particles.is_empty() {
            return;
        }
        if self.pipeline.is_none() {
            let Ok(id) = Identifier::parse(PIPELINE) else { return };
            self.pipeline = host.render_assets().render_pipeline(&id).ok();
            self.upload = true;
            self.fog.clear();
            self.blocks.models.clear();
            for block in config.particles.iter().filter(|d| d.particle_style == Style::BlockModel) {
                let model = Identifier::parse(&block_model(&block.block_id));
                if let Some(model) = model.ok().and_then(|id| host.render_assets().model(&id).ok()) {
                    self.blocks.models.insert(block.block_id.clone(), model);
                }
            }
        }
        let Some(pipeline) = self.pipeline else { return };
        if self.upload {
            if event.draw.write_pipeline_buffer(pipeline, 0, 0, &sheet.bytes()).is_err() {
                self.pipeline = None;
                return;
            }
            self.upload = false;
        }
        let fog = fog_bytes();
        if self.fog != fog {
            if event.draw.write_pipeline_buffer(pipeline, 1, 0, &fog).is_err() {
                self.pipeline = None;
                return;
            }
            self.fog = fog;
        }
        let usage = event.draw.usage();
        let room = usage.quad_capacity.saturating_sub(usage.quads) as usize;
        let quads = render::quads(
            host,
            &mut self.world,
            config,
            sheet,
            &self.sim.particles,
            &self.sky,
            event.view.camera,
            camera.yaw,
            camera.pitch,
            event.view.partial_tick,
            &mut self.blocks,
            room,
        );
        for model in self.blocks.models.values() {
            let copies: Vec<_> = self.blocks.instances.iter().filter(|c| c.0 == *model).map(|c| c.1).collect();
            // A refusal leaves those bushes out of the frame.
            if !copies.is_empty() {
                let _ = event.draw.draw_model_instances(*model, &copies);
            }
        }
        if event.draw.pipeline_quads(pipeline, &quads).is_err() {
            self.pipeline = None;
        }
    }
}

/// Runs `f` on the open editor. Its input goes no further.
fn with_editor(host: &dyn ClientHost, f: impl FnOnce(&mut Editor, &mut Config)) -> Flow {
    if host.mod_screen() != Some(MOD_ID) {
        return Flow::Continue;
    }
    if let Some(State { editor: Some(editor), config: Some(config), sim, .. }) = state().as_mut() {
        f(editor, config);
        // Particles name their effect by its place in the list: none may outlive a change of it.
        if std::mem::take(&mut editor.requests.clear) {
            sim.particles.clear();
        }
        return Flow::Cancel;
    }
    Flow::Continue
}

/// The shader's fog: the colour, then the four distances.
fn fog_bytes() -> Vec<u8> {
    let fog = *FOG.lock().unwrap_or_else(|p| p.into_inner());
    let words = fog.map_or([0.0, 0.0, 0.0, 0.0, 1e9, 2e9, 1e9, 2e9], |f| {
        let [r, g, b, a] = f.color;
        let (start, end) = (f.environmental_start, f.environmental_end);
        [r, g, b, a, start, end, f.render_distance_start, f.render_distance_end]
    });
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[derive(Default)]
struct ParticleRain;

#[mod_api::horizon_mod]
impl Hooks for ParticleRain {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        config::register_settings(r);
        sim::register_particles(r);
    }

    fn register_render_pipelines(
        &self,
        _context: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        if let Ok(id) = Identifier::parse(PIPELINE) {
            event.pipelines.push(
                RenderPipeline::new(id.clone(), id, PipelineBlend::Translucent, WorldDepth::Tested)
                    .reads_buffer("sprites", sprites::BUFFER)
                    .reads_buffer("fog_data", 32),
            );
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        let requests = {
            let mut state = state();
            let state = state.get_or_insert_with(State::default);
            state.tick(host);
            state.editor_requests()
        };
        // Outside the lock: these run the screen hooks.
        if requests.close {
            host.mod_screen_close(MOD_ID);
        }
        let opening = state().as_ref().is_some_and(|s| s.opening > 0);
        if opening {
            // The chat, or a page of the settings with its parents under it: all closed
            // within this tick, so that no frame shows what is underneath.
            for _ in 0..8 {
                if host.current_screen().is_none() || !host.close_screen() {
                    break;
                }
            }
            let open = host.mod_screen_open(MOD_ID);
            if let Some(state) = state().as_mut().filter(|_| open) {
                state.opening = 0;
                state.editor = Some(Editor::new());
            }
        }
    }

    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in ["particlerain", "particlerain debug", "particlerain biometags"] {
            event.commands.push(Command::new(usage));
        }
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let mut words = event.command.split_whitespace();
        if words.next() != Some(MOD_ID) {
            return Flow::Continue;
        }
        let lines = {
            let mut state = state();
            let state = state.get_or_insert_with(State::default);
            match (words.next(), words.next()) {
                (None, _) => {
                    state.opening = 20;
                    Vec::new()
                }
                (Some("debug"), None) => state.debug_lines(host),
                (Some("biometags"), None) => state.biome_tags(host),
                _ => return Flow::Continue,
            }
        };
        for line in lines {
            let _ = host.chat_line(Text::literal(line));
        }
        Flow::Cancel
    }

    fn client_particle_added(&self, _context: &dyn LoopContext, event: &mut ClientParticleAddedEvent<'_>) -> Flow {
        if !TINTING.load(Ordering::Relaxed) {
            return Flow::Continue;
        }
        let Some(what) = sim::caught(event.options.ty) else { return Flow::Continue };
        let mut list = CAUGHT.lock().unwrap_or_else(|p| p.into_inner());
        // Nothing drains the list outside a tick: keep it from growing without one.
        if list.len() >= 1024 {
            return Flow::Continue;
        }
        list.push((what, event.position, event.velocity));
        Flow::Cancel
    }

    fn standalone_models(&self, _context: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.models.push(block_model("minecraft:dead_bush"));
    }

    fn customize_boss_event_progress(
        &self,
        _host: &dyn ClientHost,
        event: &mut CustomizeBossEventProgressEvent<'_>,
    ) -> Flow {
        if event.bar.darken_screen {
            BOSS.store(true, Ordering::Relaxed);
        }
        Flow::Continue
    }

    fn render_fog(&self, _host: &dyn ClientHost, event: &mut RenderFogEvent<'_>) {
        *FOG.lock().unwrap_or_else(|p| p.into_inner()) = Some(*event.fog);
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        with_editor(host, |editor, config| editor.draw(host, config, event.draw, event.screen.mouse));
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, config| {
            editor.pressed(host, config, event.screen.mouse, event.button, event.modifiers);
        })
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, config| editor.released(host, config, event.button))
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, config| {
            editor.dragged(host, config, event.screen.mouse, event.delta, event.button);
        })
    }

    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, _| editor.wheel(event.scroll[1]))
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, config| editor.key(host, config, event.key, event.modifiers))
    }

    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        with_editor(host, |editor, config| editor.typed(host, config, event.c))
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        if let Some(state) = state().as_mut() {
            state.draw(host, event);
        }
    }

    fn render_weather(&self, _host: &mut dyn ClientHost, _event: &mut RenderWeatherEvent<'_>) -> Flow {
        let keep = state()
            .as_ref()
            .and_then(|s| s.config.as_ref())
            .is_some_and(|c| c.render_default_rain || c.render_default_snow);
        if keep { Flow::Continue } else { Flow::Cancel }
    }

    fn tick_weather_effects(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut TickWeatherEffectsEvent<'_>,
    ) -> Flow {
        let keep = state()
            .as_ref()
            .and_then(|s| s.config.as_ref())
            .is_some_and(|c| c.do_default_splashing);
        if keep { Flow::Continue } else { Flow::Cancel }
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        if event.key == config::EDITOR_SETTING {
            // The editor shows over the world, once the settings page is gone.
            if host.client_session().client_level().is_some() {
                state().get_or_insert_with(State::default).opening = 20;
            }
            return;
        }
        if let Some(state) = state().as_mut() {
            state.config = None;
            state.sheet = None;
            state.sim.clear();
        }
    }

    fn client_resources_reloaded(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientResourcesReloadedEvent,
    ) {
        if let Some(state) = state().as_mut() {
            state.sheet = None;
            state.pipeline = None;
        }
    }

    fn client_player_logging_out(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientPlayerLoggingOutEvent,
    ) {
        if let Some(state) = state().as_mut() {
            state.sim.clear();
            state.world = World::default();
        }
    }
}
