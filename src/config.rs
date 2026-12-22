//! The original's `ConfigData` and `ParticleData`: the same names and defaults.
//!
//! Global options are rows on the mod's page in Options > Mods. The effects start from the
//! built-in definitions, then every resource pack's `particlerain:particles.json`, then
//! `config/particlerain-particles.json`, which holds what the player changed in the editor.

use mod_api::{ClientHost, ConfigPath, Identifier, PackType, Registrar, SettingSpec};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

const DEFAULTS: &str = include_str!("particles.json");
const PARTICLES_FILE: &str = "particlerain-particles.json";
const OPTIONS_FILE: &str = "particlerain-options.json";
pub const MOD_ID: &str = "particlerain";

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Weather {
    #[default]
    DuringWeather,
    OnlyDuringNormalWeather,
    OnlyDuringStormyWeather,
    AfterWeather,
    Clear,
    Always,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SpawnPos {
    #[default]
    Sky,
    BlockSides,
    BlockBottom,
    BlockTop,
    WorldSurface,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Style {
    #[default]
    Custom,
    Registered,
    BlockModel,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Fade {
    InAndOut,
    Out,
    #[default]
    Distance,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RenderType {
    Opaque,
    #[default]
    Translucent,
    Blended,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Tint {
    Water,
    Fog,
    Map,
    Custom,
    #[default]
    None,
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rotation {
    #[default]
    CopyCamera,
    RelativeVelocity,
    WorldVelocity,
    Vertical,
    Horizontal,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
/// An empty list allows everything.
pub struct Whitelist {
    pub entries: Vec<String>,
    pub is_whitelist: bool,
}

impl Default for Whitelist {
    fn default() -> Self {
        Self { entries: Vec::new(), is_whitelist: true }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ParticleData {
    #[serde(skip)]
    pub id: String,
    pub particle_style: Style,
    pub registered_particle_id: String,
    pub block_id: String,
    pub enabled: bool,
    pub density: f32,
    pub weather: Weather,
    pub precipitation: Vec<String>,
    pub biome_list: Whitelist,
    pub block_list: Whitelist,
    pub needs_sky_access: bool,
    pub spawn_pos: SpawnPos,
    pub wind_strength: f32,
    pub storm_wind_strength: f32,
    pub gravity: f32,
    pub rotation_amount: f32,
    pub bounciness: f32,
    pub lifetime: i32,
    pub opacity: f32,
    pub fade_type: Fade,
    pub size: f32,
    pub distance_scaling: f32,
    pub render_type: RenderType,
    pub animate_sprites: bool,
    pub sprite_locations: Vec<String>,
    pub tint_type: Tint,
    #[serde(serialize_with = "to_hex", deserialize_with = "from_hex")]
    pub custom_tint: u32,
    pub rotation_type: Rotation,
}

impl Default for ParticleData {
    fn default() -> Self {
        Self {
            id: String::new(),
            particle_style: Style::Custom,
            registered_particle_id: "minecraft:cloud".into(),
            block_id: "minecraft:dead_bush".into(),
            enabled: true,
            density: 1.0,
            weather: Weather::DuringWeather,
            precipitation: vec!["RAIN".into()],
            biome_list: Whitelist::default(),
            block_list: Whitelist::default(),
            needs_sky_access: true,
            spawn_pos: SpawnPos::Sky,
            wind_strength: 0.1,
            storm_wind_strength: 0.5,
            gravity: 0.1,
            rotation_amount: 0.0,
            bounciness: 0.0,
            lifetime: 3000,
            opacity: 1.0,
            fade_type: Fade::Distance,
            size: 0.5,
            distance_scaling: 0.0,
            render_type: RenderType::Translucent,
            animate_sprites: false,
            sprite_locations: vec!["particlerain:new_custom_particle".into()],
            tint_type: Tint::None,
            custom_tint: 0,
            rotation_type: Rotation::CopyCamera,
        }
    }
}

fn to_hex<S: Serializer>(color: &u32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("#{:06X}", color & 0xFF_FFFF))
}

/// `#RRGGBB`, as the original writes it, or a number.
fn from_hex<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let value = Value::deserialize(d)?;
    let color = match &value {
        Value::String(text) => parse_hex(text),
        other => other.as_u64().map(|n| n as u32 & 0xFF_FFFF),
    };
    color.ok_or_else(|| serde::de::Error::custom("not a colour"))
}

pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    (digits.len() == 6).then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

type Fields = Map<String, Value>;

impl ParticleData {
    /// The definition as its file's fields. Numbers are rounded: an `f32` read as an `f64` has a
    /// tail of digits nobody typed.
    pub fn fields(&self) -> Fields {
        let Ok(Value::Object(mut map)) = serde_json::to_value(self) else {
            return Fields::new();
        };
        for value in map.values_mut() {
            if value.is_f64()
                && let Some(n) = value.as_f64()
            {
                *value = Value::from((n * 1e5).round() / 1e5);
            }
        }
        map
    }

    /// The definition with one field changed; `None` when the value does not fit it.
    pub fn with(&self, field: &str, value: Value) -> Option<Self> {
        let mut map = self.fields();
        map.insert(field.to_owned(), value);
        Self::from_fields(&self.id, map)
    }

    fn from_fields(id: &str, map: Fields) -> Option<Self> {
        let mut data: Self = serde_json::from_value(Value::Object(map)).ok()?;
        data.id = id.to_owned();
        Some(data)
    }
}

/// Lays a definitions file over `list`: an effect it already has takes the file's fields, a new
/// one is added. An effect whose values do not fit is left as it was.
pub fn merge(list: &mut Vec<ParticleData>, text: &str) {
    let Ok(Value::Object(map)) = serde_json::from_str(text) else {
        return;
    };
    for (id, value) in map {
        let Value::Object(fields) = value else { continue };
        let at = list.iter().position(|d| d.id == id);
        let mut all = at.map_or_else(|| ParticleData::default().fields(), |i| list[i].fields());
        all.extend(fields.into_iter().filter(|(_, v)| !v.is_null()));
        let Some(data) = ParticleData::from_fields(&id, all) else { continue };
        match at {
            Some(i) => list[i] = data,
            None => list.push(data),
        }
    }
}

/// What a player's file has to hold for `particles` to come out of `base`.
fn changes(base: &[ParticleData], particles: &[ParticleData]) -> Fields {
    let mut out = Fields::new();
    for data in particles {
        let mut fields = data.fields();
        if let Some(original) = base.iter().find(|d| d.id == data.id) {
            let original = original.fields();
            fields.retain(|key, value| original.get(key) != Some(value));
            if fields.is_empty() {
                continue;
            }
        }
        out.insert(data.id.clone(), Value::Object(fields));
    }
    out
}

pub fn defaults() -> Vec<ParticleData> {
    let mut list = Vec::new();
    merge(&mut list, DEFAULTS);
    list
}

pub fn default_ignored() -> Whitelist {
    let entries = ["#minecraft:fences", "#minecraft:all_signs", "minecraft:barrier"].map(String::from);
    Whitelist { entries: entries.to_vec(), is_whitelist: true }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub particle_amount: usize,
    pub storm_density: f32,
    pub particle_distance: f64,
    pub surface_range: f64,
    pub rain_volume: f32,
    pub snow_volume: f32,
    pub wind_volume: f32,
    pub wind_strength: f32,
    pub gust_frequency: f32,
    pub modulation_speed: f32,
    pub y_level_adjustment: bool,
    pub render_default_rain: bool,
    pub render_default_snow: bool,
    pub do_default_splashing: bool,
    pub water_tint: bool,
    pub tint_mix: f32,
    pub cross_biome_border: bool,
    pub use_heightmap_temp: bool,
    pub spawn_height_limit: bool,
    pub spawn_height: i32,
    pub ripple_res: u32,
    pub ripple_use_pack_res: bool,
    pub weather_ignore_blocks: Whitelist,
    pub particles: Vec<ParticleData>,
    /// The effects before the player's changes.
    pub base: Vec<ParticleData>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            particle_amount: 1500,
            storm_density: 1.5,
            particle_distance: 16.0,
            surface_range: 100.0,
            rain_volume: 0.2,
            snow_volume: 0.1,
            wind_volume: 0.1,
            wind_strength: 0.03,
            gust_frequency: 0.15,
            modulation_speed: 0.1,
            y_level_adjustment: true,
            render_default_rain: false,
            render_default_snow: false,
            do_default_splashing: false,
            water_tint: true,
            tint_mix: 0.6,
            cross_biome_border: false,
            use_heightmap_temp: true,
            spawn_height_limit: false,
            spawn_height: 0,
            ripple_res: 16,
            ripple_use_pack_res: true,
            weather_ignore_blocks: default_ignored(),
            particles: defaults(),
            base: defaults(),
        }
    }
}

/// The options outside the effects, under the original's names.
macro_rules! options {
    ($($name:literal => $field:ident),* $(,)?) => {
        const OPTIONS: &[&str] = &[$($name),*];

        impl Config {
            pub fn option(&self, name: &str) -> Value {
                match name {
                    $($name => serde_json::to_value(&self.$field).unwrap_or(Value::Null),)*
                    _ => Value::Null,
                }
            }

            /// Changes an option; a value that does not fit it changes nothing.
            pub fn set_option(&mut self, name: &str, value: Value) {
                match name {
                    $($name => {
                        if let Ok(value) = serde_json::from_value(value) {
                            self.$field = value;
                        }
                    })*
                    _ => {}
                }
                // Nothing spawns in a range of no width.
                self.particle_distance = self.particle_distance.max(1.0);
                self.surface_range = self.surface_range.max(1.0);
            }
        }
    };
}

options! {
    "particleAmount" => particle_amount,
    "particleStormDensity" => storm_density,
    "particleDistance" => particle_distance,
    "surfaceRange" => surface_range,
    "rainVolume" => rain_volume,
    "snowVolume" => snow_volume,
    "windVolume" => wind_volume,
    "strength" => wind_strength,
    "gustFrequency" => gust_frequency,
    "modulationSpeed" => modulation_speed,
    "yLevelAdjustment" => y_level_adjustment,
    "renderDefaultRain" => render_default_rain,
    "renderDefaultSnow" => render_default_snow,
    "doDefaultSplashing" => do_default_splashing,
    "waterTint" => water_tint,
    "tintMix" => tint_mix,
    "crossBiomeBorder" => cross_biome_border,
    "useHeightmapTemp" => use_heightmap_temp,
    "weatherIgnoreBlocks" => weather_ignore_blocks,
    "doSpawnHeightLimit" => spawn_height_limit,
    "spawnHeightLimit" => spawn_height,
    "rippleRes" => ripple_res,
    "rippleUsePackRes" => ripple_use_pack_res,
}

/// The row of the settings page that opens the effects editor.
pub const EDITOR_SETTING: &str = "editor";

/// The page in Options > Mods only leads to the editor, which holds every option.
pub fn register_settings(r: &mut dyn Registrar) {
    // A page has no plain buttons: any press of this one opens the editor.
    let open = ["particlerain.setting.editor.open", "particlerain.setting.editor.open"].map(String::from);
    let _ = r.register_setting(SettingSpec::choice(EDITOR_SETTING, "particlerain.setting.editor".to_owned(), open, 0));
}

impl Config {
    /// The player's options and effects, over the defaults.
    pub fn load(host: &dyn ClientHost) -> Self {
        let mut c = Self::default();
        if let Ok(id) = Identifier::parse("particlerain:particles.json") {
            for bytes in host.resource_stack(PackType::ClientResources, &id) {
                merge(&mut c.base, &String::from_utf8_lossy(&bytes));
            }
        }
        c.particles = c.base.clone();
        if let Some(text) = read(host, PARTICLES_FILE) {
            merge(&mut c.particles, &text);
        }
        if let Some(Ok(Value::Object(options))) = read(host, OPTIONS_FILE).map(|t| serde_json::from_str(&t)) {
            for (name, value) in options {
                c.set_option(&name, value);
            }
        }
        c
    }

    /// Writes what the player changed in the editor.
    pub fn save(&self, host: &dyn ClientHost) {
        write(host, PARTICLES_FILE, changes(&self.base, &self.particles));
        let default = Self::default();
        let mut options = Fields::new();
        for name in OPTIONS {
            if self.option(name) != default.option(name) {
                options.insert((*name).to_owned(), self.option(name));
            }
        }
        write(host, OPTIONS_FILE, options);
    }
}

fn read(host: &dyn ClientHost, name: &str) -> Option<String> {
    let bytes = host.config_files().read(&ConfigPath::new(name).ok()?).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn write(host: &dyn ClientHost, name: &str, value: Fields) {
    if let (Ok(path), Ok(text)) = (ConfigPath::new(name), serde_json::to_string_pretty(&value)) {
        let _ = host.config_files().write(&path, text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_definitions_parse() {
        let list = defaults();
        assert_eq!(list.len(), 16);
        let streak = list.iter().find(|d| d.id == "streak").unwrap();
        assert_eq!(streak.spawn_pos, SpawnPos::BlockSides);
        assert_eq!(streak.rotation_type, Rotation::Vertical);
    }

    #[test]
    fn only_changes_are_saved_and_they_come_back() {
        let base = defaults();
        assert!(changes(&base, &base).is_empty());
        let mut mine = base.clone();
        mine[0] = mine[0].with("size", 0.7.into()).unwrap();
        mine[0] = mine[0].with("customTint", "#12AB34".into()).unwrap();
        let mut new = ParticleData { id: "mine".into(), ..Default::default() };
        new.lifetime = 40;
        mine.push(new);
        let saved = changes(&base, &mine);
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[&base[0].id].as_object().unwrap().len(), 2);
        let mut back = base.clone();
        merge(&mut back, &serde_json::to_string(&saved).unwrap());
        assert_eq!(back.len(), 17);
        assert_eq!(back[0].size, 0.7);
        assert_eq!(back[0].custom_tint, 0x12_AB34);
        assert_eq!(back[16].lifetime, 40);
        assert!(mine[0].with("size", "big".into()).is_none());
    }
}
