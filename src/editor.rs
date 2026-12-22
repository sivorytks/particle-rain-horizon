//! The original's config screens (`MainConfigScreen`, `ParticleEditScreen`): every effect with a
//! switch and all its values, lists, new effects, and the four pages of global options.

use crate::config::{self, Config, ParticleData, Style, Tint};
use crate::tags;
use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};
use serde_json::Value;

const TOP: f32 = 33.0;
const FOOTER: f32 = 32.0;
const ROW: f32 = 25.0;
const WIDE: f32 = 310.0;
const HALF: f32 = 150.0;
const WHITE: u32 = 0xFFFF_FFFF;
const TEXT: u32 = 0xFFE0_E0E0;
const RED: u32 = 0xFFFF_5555;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Main,
    Effect(usize),
    /// A list of an effect: its field's name.
    List(usize, &'static str),
    /// One of the pages of global options.
    Group(&'static str),
    Ignored,
}

#[derive(Clone, Copy)]
enum Kind {
    Switch,
    Choice(&'static str, &'static [&'static str]),
    Float,
    Int,
    Id,
    Color,
    Percent(f32),
    List,
}

struct Field {
    name: &'static str,
    kind: Kind,
    section: Option<&'static str>,
    shown: fn(&ParticleData) -> bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Global {
    Switch,
    Int,
    Float,
    /// A slider of hundredths.
    Percent,
    /// The same, saying "off" at nothing.
    Volume,
    Blocks,
}

/// The pages of global options, their fields in the original's order.
const GROUPS: &[(&str, &[(&str, Global)])] = &[
    (
        "perf",
        &[
            ("particleAmount", Global::Int),
            ("particleStormDensity", Global::Float),
            ("particleDistance", Global::Int),
            ("surfaceRange", Global::Int),
        ],
    ),
    ("sound", &[("rainVolume", Global::Volume), ("snowVolume", Global::Volume), ("windVolume", Global::Volume)]),
    (
        "wind",
        &[
            ("strength", Global::Float),
            ("gustFrequency", Global::Float),
            ("modulationSpeed", Global::Float),
            ("yLevelAdjustment", Global::Switch),
        ],
    ),
    (
        "compat",
        &[
            ("renderDefaultRain", Global::Switch),
            ("renderDefaultSnow", Global::Switch),
            ("doDefaultSplashing", Global::Switch),
            ("waterTint", Global::Switch),
            ("tintMix", Global::Percent),
            ("crossBiomeBorder", Global::Switch),
            ("useHeightmapTemp", Global::Switch),
            ("weatherIgnoreBlocks", Global::Blocks),
            ("doSpawnHeightLimit", Global::Switch),
            ("spawnHeightLimit", Global::Int),
            ("rippleRes", Global::Int),
            ("rippleUsePackRes", Global::Switch),
        ],
    ),
];

fn group(name: &str) -> &'static [(&'static str, Global)] {
    GROUPS.iter().find(|g| g.0 == name).map_or(&[], |g| g.1)
}

const PRECIPITATION: &[&str] = &["NONE", "RAIN", "SNOW"];

const fn field(name: &'static str, kind: Kind, shown: fn(&ParticleData) -> bool) -> Field {
    Field { name, kind, section: None, shown }
}

const fn section(title: &'static str, mut field: Field) -> Field {
    field.section = Some(title);
    field
}

fn always(_: &ParticleData) -> bool {
    true
}

fn drawn(d: &ParticleData) -> bool {
    d.particle_style != Style::Registered
}

/// The original's fields in its order.
const FIELDS: &[Field] = &[
    field("particleStyle", Kind::Choice("ParticleStyle", &["REGISTERED", "BLOCK_MODEL", "CUSTOM"]), always),
    field("registeredParticleId", Kind::Id, |d| d.particle_style == Style::Registered),
    field("blockId", Kind::Id, |d| d.particle_style == Style::BlockModel),
    section("particlerain.spawning", field("enabled", Kind::Switch, always)),
    field("density", Kind::Percent(0.001), always),
    field(
        "weather",
        Kind::Choice(
            "Weather",
            &[
                "DURING_WEATHER",
                "ONLY_DURING_NORMAL_WEATHER",
                "ONLY_DURING_STORMY_WEATHER",
                "AFTER_WEATHER",
                "CLEAR",
                "ALWAYS",
            ],
        ),
        always,
    ),
    field("precipitation", Kind::List, always),
    field("biomeList", Kind::List, always),
    field("blockList", Kind::List, always),
    field("needsSkyAccess", Kind::Switch, always),
    field(
        "spawnPos",
        Kind::Choice("SpawnPos", &["SKY", "BLOCK_SIDES", "BLOCK_BOTTOM", "BLOCK_TOP", "WORLD_SURFACE"]),
        always,
    ),
    section("particlerain.motion", field("windStrength", Kind::Float, always)),
    field("stormWindStrength", Kind::Float, always),
    field("gravity", Kind::Float, drawn),
    field("rotationAmount", Kind::Float, drawn),
    field("bounciness", Kind::Float, drawn),
    field("lifetime", Kind::Int, drawn),
    section("particlerain.appearance", field("opacity", Kind::Percent(0.01), drawn)),
    field("fadeType", Kind::Choice("FadeType", &["IN_AND_OUT", "OUT", "DISTANCE"]), drawn),
    field("size", Kind::Float, drawn),
    field("distanceScaling", Kind::Percent(0.01), drawn),
    field("renderType", Kind::Choice("RenderType", &["OPAQUE", "TRANSLUCENT", "BLENDED"]), drawn),
    field("animateSprites", Kind::Switch, drawn),
    field("spriteLocations", Kind::List, drawn),
    field("tintType", Kind::Choice("TintType", &["WATER", "FOG", "MAP", "CUSTOM", "NONE"]), drawn),
    field("customTint", Kind::Color, |d| drawn(d) && d.tint_type == Tint::Custom),
    field(
        "rotationType",
        Kind::Choice(
            "RotationType",
            &["COPY_CAMERA", "RELATIVE_VELOCITY", "WORLD_VELOCITY", "VERTICAL", "HORIZONTAL"],
        ),
        |d| d.particle_style == Style::Custom,
    ),
];

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Open(Page),
    /// Switch a global option.
    Toggle(&'static str),
    /// The wiki page of common tags.
    Wiki(&'static str),
    /// Switch an effect on or off from the main page.
    Enable(usize),
    RemoveEffect(usize),
    AddEffect,
    Flip(&'static str),
    Next(&'static str, &'static [&'static str]),
    WhitelistMode,
    NextEntry(usize),
    RemoveEntry(usize),
    AddEntry,
    Reset,
    Done,
}

/// What a text box writes to.
#[derive(Clone, Copy, PartialEq)]
enum Bind {
    Field(&'static str, Input),
    Name,
    Entry(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Input {
    Float,
    Int,
    Id,
    Color,
}

enum Cell {
    Button(WidgetId, Action),
    Box(WidgetId, Bind),
    /// The slider of a field: its value and step.
    Slider(&'static str, f32, f32),
    /// Text, right-aligned to the end of the cell when `true`, else centred.
    Label(String, bool),
}

struct Placed {
    /// Offset from the left of the rows, the row's number and the width.
    x: f32,
    row: usize,
    width: f32,
    cell: Cell,
    tip: Option<String>,
}

/// What the mod does once the editor's call is over, with the state free again.
#[derive(Default)]
pub struct Requests {
    /// The effects changed: running particles may name ones that are gone.
    pub clear: bool,
    pub sprites: bool,
    pub close: bool,
}

pub struct Editor {
    pages: Vec<(Page, f32)>,
    cells: Vec<Placed>,
    rows: usize,
    list: Widgets,
    footer: Widgets,
    footer_ids: [Option<WidgetId>; 2],
    /// The window the widgets were laid out for.
    size: [f32; 2],
    stale: bool,
    sliding: Option<usize>,
    scrolling: bool,
    /// The names a list page completes, once asked for.
    suggestions: Option<(Page, Vec<String>)>,
    pub requests: Requests,
}

fn tr(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// An effect's name, or the id of one the player added.
fn effect_name(host: &dyn ClientHost, id: &str) -> String {
    host.translate(&format!("particlerain.{id}")).unwrap_or_else(|| id.to_owned())
}

fn colored(text: String, color: &str) -> Text {
    let mut text = Text::literal(text);
    text.style.color = Some(color.to_owned());
    text
}

fn switch(host: &dyn ClientHost, name: &str, on: bool) -> Text {
    let state = if on { colored(tr(host, "options.on"), "green") } else { colored(tr(host, "options.off"), "red") };
    Text::literal(format!("{name}: ")).append(state)
}

fn number(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn over(rect: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= rect[0] && at[0] < rect[0] + rect[2] && at[1] >= rect[1] && at[1] < rect[1] + rect[3]
}

/// Whether a text box takes `c`, as the original's filters.
fn accepts(bind: Bind, c: char) -> bool {
    match bind {
        Bind::Field(_, Input::Float) => c.is_ascii_digit() || ".-".contains(c),
        Bind::Field(_, Input::Int) => c.is_ascii_digit() || c == '-',
        Bind::Field(_, Input::Color) => c.is_ascii_hexdigit() || c == '#',
        _ => c.is_ascii_lowercase() || c.is_ascii_digit() || "#:/._-".contains(c),
    }
}

/// The value a text stands for, or `None` for one that is not finished or not valid.
fn parse(input: Input, text: &str) -> Option<Value> {
    match input {
        Input::Float => text.parse::<f64>().ok().filter(|n| n.is_finite()).map(Value::from),
        Input::Int => text.parse::<i32>().ok().map(Value::from),
        Input::Id => Some(text.into()),
        Input::Color => config::parse_hex(text).map(|_| text.into()),
    }
}

/// The strings of a list page.
fn entries(config: &mut Config, page: Page) -> Option<&mut Vec<String>> {
    match page {
        Page::Ignored => Some(&mut config.weather_ignore_blocks.entries),
        Page::List(def, name) => {
            let data = config.particles.get_mut(def)?;
            Some(match name {
                "precipitation" => &mut data.precipitation,
                "biomeList" => &mut data.biome_list.entries,
                "blockList" => &mut data.block_list.entries,
                _ => &mut data.sprite_locations,
            })
        }
        _ => None,
    }
}

fn is_added(config: &Config, id: &str) -> bool {
    !config.base.iter().any(|d| d.id == id)
}

impl Editor {
    pub fn new() -> Self {
        Self {
            pages: vec![(Page::Main, 0.0)],
            cells: Vec::new(),
            rows: 0,
            list: Widgets::new(),
            footer: Widgets::new(),
            footer_ids: [None; 2],
            size: [0.0; 2],
            stale: true,
            sliding: None,
            scrolling: false,
            suggestions: None,
            requests: Requests::default(),
        }
    }

    fn page(&self) -> Page {
        self.pages.last().map_or(Page::Main, |p| p.0)
    }

    fn scroll(&self) -> f32 {
        self.pages.last().map_or(0.0, |p| p.1)
    }

    fn view(&self) -> f32 {
        (self.size[1] - TOP - FOOTER).max(1.0)
    }

    fn max_scroll(&self) -> f32 {
        (self.rows as f32 * ROW + 8.0 - self.view()).max(0.0)
    }

    fn scroll_to(&mut self, to: f32) {
        let to = to.clamp(0.0, self.max_scroll());
        if let Some(page) = self.pages.last_mut() {
            page.1 = to;
        }
        self.place();
    }

    fn left(&self) -> f32 {
        (self.size[0] / 2.0 - 155.0).floor()
    }

    fn rect(&self, placed: &Placed) -> [f32; 4] {
        let y = TOP + 4.0 + placed.row as f32 * ROW - self.scroll();
        [self.left() + placed.x, y.floor(), placed.width, 20.0]
    }

    fn bar(&self) -> Option<[f32; 4]> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let view = self.view();
        let height = (view * view / (view + max)).clamp(32.0_f32.min(view), view);
        let y = TOP + (view - height) * self.scroll() / max;
        Some([self.left() + WIDE + 8.0, y, 6.0, height])
    }

    /// Puts the widgets where the scroll has them.
    fn place(&mut self) {
        for i in 0..self.cells.len() {
            let rect = self.rect(&self.cells[i]);
            match self.cells[i].cell {
                Cell::Button(id, _) => {
                    if let Some(button) = self.list.button_mut(id) {
                        button.rect = rect;
                    }
                }
                Cell::Box(id, _) => {
                    if let Some(field) = self.list.text_field_mut(id) {
                        field.rect = rect;
                    }
                }
                _ => {}
            }
        }
    }

    fn put(&mut self, x: f32, width: f32, cell: Cell, tip: Option<String>) {
        let row = self.rows;
        self.cells.push(Placed { x, row, width, cell, tip });
    }

    fn button(&mut self, x: f32, width: f32, label: Text, action: Action, tip: Option<String>) {
        let id = self.list.add_button(Button::new([0.0, 0.0, width, 20.0], label));
        self.put(x, width, Cell::Button(id, action), tip);
    }

    fn text_box(&mut self, x: f32, width: f32, value: &str, bind: Bind, tip: Option<String>) {
        let mut field = TextField::new([0.0, 0.0, width, 20.0], 128);
        field.set_value(value);
        let id = self.list.add_text_field(field);
        self.put(x, width, Cell::Box(id, bind), tip);
    }

    /// Makes the page's rows from the config.
    fn build(&mut self, host: &dyn ClientHost, config: &mut Config) {
        self.stale = false;
        self.cells.clear();
        self.rows = 0;
        self.sliding = None;
        self.list = Widgets::new();
        self.footer = Widgets::new();
        match self.page() {
            Page::Main => self.build_main(host, config),
            Page::Effect(def) => self.build_effect(host, config, def),
            Page::Group(name) => self.build_group(host, config, name),
            page => self.build_list(host, config, page),
        }
        let y = self.size[1] - 26.0;
        let middle = self.size[0] / 2.0;
        // Longer than this does not fit the button; the page's title says what is reset.
        let reset = format!("{} {}", tr(host, "controls.reset"), self.title(host, config));
        let reset = Text::literal(if reset.chars().count() > 27 { tr(host, "controls.reset") } else { reset });
        self.footer_ids = [
            Some(self.footer.add_button(Button::new([middle - 154.0, y, HALF, 20.0], reset))),
            Some(self.footer.add_button(Button::new(
                [middle + 4.0, y, HALF, 20.0],
                Text::literal(tr(host, "gui.done")),
            ))),
        ];
        self.scroll_to(self.scroll());
    }

    fn title(&self, host: &dyn ClientHost, config: &Config) -> String {
        match self.page() {
            Page::Main => tr(host, "particlerain.title"),
            Page::Effect(def) => {
                config.particles.get(def).map(|d| effect_name(host, &d.id)).unwrap_or_default()
            }
            Page::List(_, name) => tr(host, &format!("particlerain.{name}")),
            Page::Group(name) => tr(host, &format!("particlerain.{name}")),
            Page::Ignored => tr(host, "particlerain.weatherIgnoreBlocks"),
        }
    }

    fn build_main(&mut self, host: &dyn ClientHost, config: &Config) {
        for (name, _) in GROUPS {
            let tip = host.translate(&format!("particlerain.{name}.description"));
            let text = Text::literal(tr(host, &format!("particlerain.{name}")));
            self.button(0.0, WIDE, text, Action::Open(Page::Group(name)), tip);
            self.rows += 1;
        }
        for (def, data) in config.particles.iter().enumerate() {
            let name = effect_name(host, &data.id);
            self.button(0.0, HALF, switch(host, &name, data.enabled), Action::Enable(def), None);
            let added = is_added(config, &data.id);
            let width = if added { HALF - 22.0 } else { HALF };
            let edit = Text::literal(tr(host, "selectWorld.edit"));
            self.button(HALF + 10.0, width, edit, Action::Open(Page::Effect(def)), None);
            if added {
                self.button(WIDE - 20.0, 20.0, colored("\u{274c}".into(), "red"), Action::RemoveEffect(def), None);
            }
            self.rows += 1;
        }
        self.button(0.0, WIDE, Text::literal(tr(host, "particlerain.addNew")), Action::AddEffect, None);
        self.rows += 1;
    }

    fn build_effect(&mut self, host: &dyn ClientHost, config: &Config, def: usize) {
        let Some(data) = config.particles.get(def) else { return };
        let values = data.fields();
        for field in FIELDS.iter().filter(|f| (f.shown)(data)) {
            if field.name == "enabled" && is_added(config, &data.id) {
                let label = format!("{}:", tr(host, "particlerain.id"));
                self.put(0.0, HALF, Cell::Label(label, true), None);
                self.text_box(HALF + 8.0, HALF, &data.id, Bind::Name, None);
                self.rows += 1;
            }
            if let Some(title) = field.section {
                self.put(0.0, WIDE, Cell::Label(tr(host, title), false), None);
                self.rows += 1;
            }
            let key = format!("particlerain.{}", field.name);
            let name = tr(host, &key);
            let tip = host.translate(&format!("{key}.description"));
            let value = &values[field.name];
            let boxed = |editor: &mut Self, text: String, input: Input| {
                editor.put(0.0, HALF, Cell::Label(format!("{name}:"), true), tip.clone());
                let bind = Bind::Field(field.name, input);
                editor.text_box(HALF + 8.0, HALF, &text, bind, tip.clone());
            };
            let float = value.as_f64().unwrap_or(0.0);
            let string = || value.as_str().unwrap_or_default().to_owned();
            match field.kind {
                Kind::Switch => {
                    let on = value.as_bool().unwrap_or(false);
                    self.button(0.0, WIDE, switch(host, &name, on), Action::Flip(field.name), tip);
                }
                Kind::Choice(class, all) => {
                    let choice = tr(host, &format!("particlerain.{class}.{}", string()));
                    let text = Text::literal(format!("{name}: {choice}"));
                    self.button(0.0, WIDE, text, Action::Next(field.name, all), tip);
                }
                Kind::Float => boxed(self, number(float), Input::Float),
                Kind::Int => boxed(self, number(float), Input::Int),
                Kind::Id => boxed(self, string(), Input::Id),
                Kind::Color => boxed(self, string(), Input::Color),
                Kind::Percent(step) => {
                    self.put(0.0, WIDE, Cell::Slider(field.name, float as f32, step), tip);
                }
                Kind::List => {
                    let page = Page::List(def, field.name);
                    self.button(0.0, WIDE, Text::literal(name), Action::Open(page), tip);
                }
            }
            self.rows += 1;
        }
    }

    fn build_list(&mut self, host: &dyn ClientHost, config: &mut Config, page: Page) {
        let tags = match page {
            Page::List(_, "biomeList") => Some("biome_tags"),
            Page::List(_, "blockList") | Page::Ignored => Some("block_tags"),
            _ => None,
        };
        if let Some(tags) = tags {
            let text = Text::literal(tr(host, "particlerain.wikiLink"));
            self.button(0.0, WIDE, text, Action::Wiki(tags), None);
            self.rows += 1;
        }
        let precipitation = matches!(page, Page::List(_, "precipitation"));
        let list = entries(config, page).cloned().unwrap_or_default();
        if list.is_empty() {
            let text = tr(host, "mco.configure.world.slot.empty");
            self.put(0.0, WIDE, Cell::Label(text, false), None);
            self.rows += 1;
        }
        for (i, entry) in list.iter().enumerate() {
            if precipitation {
                let text = Text::literal(tr(host, &format!("particlerain.Precipitation.{entry}")));
                self.button(0.0, WIDE - 22.0, text, Action::NextEntry(i), None);
            } else {
                self.text_box(0.0, WIDE - 22.0, entry, Bind::Entry(i), None);
            }
            self.button(WIDE - 20.0, 20.0, colored("\u{274c}".into(), "red"), Action::RemoveEntry(i), None);
            self.rows += 1;
        }
        self.button(0.0, WIDE, Text::literal(tr(host, "particlerain.addNew")), Action::AddEntry, None);
        self.rows += 1;
        if let Some(whitelist) = list_mode(config, page) {
            let mode = if *whitelist { "particlerain.whitelist" } else { "particlerain.blacklist" };
            let text = format!("{}: {}", tr(host, "particlerain.isWhitelist"), tr(host, mode));
            self.button(0.0, WIDE, Text::literal(text), Action::WhitelistMode, None);
            self.rows += 1;
        }
    }

    fn build_group(&mut self, host: &dyn ClientHost, config: &Config, group_name: &str) {
        for &(name, kind) in group(group_name) {
            let key = format!("particlerain.{name}");
            let label = tr(host, &key);
            let tip = host.translate(&format!("{key}.description"));
            let value = config.option(name);
            match kind {
                Global::Switch => {
                    let on = value.as_bool().unwrap_or(false);
                    self.button(0.0, WIDE, switch(host, &label, on), Action::Toggle(name), tip);
                }
                Global::Int | Global::Float => {
                    let input = if kind == Global::Int { Input::Int } else { Input::Float };
                    self.put(0.0, HALF, Cell::Label(format!("{label}:"), true), tip.clone());
                    let text = number(value.as_f64().unwrap_or(0.0));
                    self.text_box(HALF + 8.0, HALF, &text, Bind::Field(name, input), tip);
                }
                Global::Percent | Global::Volume => {
                    let value = value.as_f64().unwrap_or(0.0) as f32;
                    self.put(0.0, WIDE, Cell::Slider(name, value, 0.01), tip);
                }
                Global::Blocks => {
                    self.button(0.0, WIDE, Text::literal(label), Action::Open(Page::Ignored), tip);
                }
            }
            self.rows += 1;
        }
    }

    pub fn draw(
        &mut self,
        host: &dyn ClientHost,
        config: &mut Config,
        draw: &mut dyn DrawContext,
        mouse: [f32; 2],
    ) {
        let size = draw.size();
        if size != self.size {
            self.size = size;
            self.stale = true;
        }
        if self.stale {
            self.build(host, config);
        }
        draw.blur_behind();
        draw.draw_menu_background([0.0, 0.0, size[0], size[1]], true);
        let title = self.title(host, config);
        draw.text(&title, [((size[0] - draw.text_width(&title)) / 2.0).floor(), 12.0], WHITE, true);
        let bottom = size[1] - FOOTER;
        draw.fill([0.0, TOP - 2.0, size[0], 1.0], 0x33FF_FFFF);
        draw.fill([0.0, TOP - 1.0, size[0], 1.0], 0xBF00_0000);
        draw.fill([0.0, TOP, size[0], bottom - TOP], 0x4000_0000);
        draw.fill([0.0, bottom, size[0], 1.0], 0xBF00_0000);
        draw.fill([0.0, bottom + 1.0, size[0], 1.0], 0x33FF_FFFF);

        let inside = mouse[1] >= TOP && mouse[1] < bottom;
        let pointer = if inside { mouse } else { [-1.0, -1.0] };
        let focused = self.list.focused();
        let mut formatted = Vec::new();
        for placed in &self.cells {
            if let Cell::Box(id, bind) = placed.cell
                && let Some(text) = self.list.text_field(id).map(|f| f.value().to_owned())
            {
                // A value with a unit shows it until the box is clicked.
                let unit = (focused != Some(id)).then(|| with_unit(host, bind, &text)).flatten();
                if let Some(field) = self.list.text_field_mut(id) {
                    let valid = !matches!(bind, Bind::Field(_, input) if parse(input, &text).is_none());
                    field.text_color = if unit.is_some() { 0 } else if valid { TEXT } else { RED };
                }
                formatted.extend(unit.map(|text| (text, self.rect(placed))));
            }
        }
        if draw.push_clip([0.0, TOP, size[0], bottom - TOP]).is_err() {
            return;
        }
        let _ = self.list.draw(draw, host, pointer);
        for (text, rect) in formatted {
            draw.text(&text, [rect[0] + 4.0, rect[1] + 6.0], TEXT, true);
        }
        let mut tip = None;
        for (i, placed) in self.cells.iter().enumerate() {
            let rect = self.rect(placed);
            let hovered = over(rect, pointer);
            if hovered {
                tip = placed.tip.clone();
            }
            match &placed.cell {
                Cell::Label(text, right) => {
                    let width = draw.text_width(text);
                    let x = if *right { rect[0] + rect[2] - width } else { rect[0] + (rect[2] - width) / 2.0 };
                    draw.text(text, [x.floor(), rect[1] + 6.0], WHITE, true);
                }
                Cell::Slider(name, value, _) => {
                    let active = hovered || self.sliding == Some(i);
                    // A slider's track is the look of a button that is off.
                    let _ = draw.widget_button(rect, &Text::literal(""), false, false);
                    let handle = [rect[0] + (value.clamp(0.0, 1.0) * (rect[2] - 8.0)).floor(), rect[1], 8.0, 20.0];
                    let _ = draw.widget_button(handle, &Text::literal(""), true, active);
                    let off = *value == 0.0 && group("sound").iter().any(|g| g.0 == *name);
                    let shown = if off { tr(host, "options.off") } else { format!("{}%", (f64::from(*value) * 100.0).round()) };
                    let label = format!("{}: ", tr(host, &format!("particlerain.{name}")));
                    let width = draw.text_width(&label);
                    let x = (rect[0] + (rect[2] - width - draw.text_width(&shown)) / 2.0).floor();
                    draw.text(&label, [x, rect[1] + 6.0], WHITE, true);
                    draw.text(&shown, [x + width, rect[1] + 6.0], if off { RED } else { WHITE }, true);
                }
                _ => {}
            }
        }
        if let Some(bar) = self.bar() {
            draw.fill([bar[0], TOP, bar[2], bottom - TOP], 0xFF00_0000);
            draw.fill(bar, 0xFF80_8080);
            draw.fill([bar[0], bar[1], bar[2] - 1.0, bar[3] - 1.0], 0xFFC0_C0C0);
        }
        let _ = draw.pop_clip();
        let _ = self.footer.draw(draw, host, mouse);
        if let Some(tip) = tip.filter(|_| self.sliding.is_none()) {
            let lines: Vec<Text> = wrap(&tip, 45).into_iter().map(Text::literal).collect();
            let _ = draw.gui_tooltip(&lines, mouse);
        }
    }

    /// Whether the press was the editor's.
    pub fn pressed(
        &mut self,
        host: &dyn ClientHost,
        config: &mut Config,
        at: [f32; 2],
        button: i32,
        modifiers: u32,
    ) {
        if button != 0 {
            return;
        }
        if let Outcome::Pressed(id) = self.footer.mouse_pressed(host, at, button, modifiers) {
            self.list.set_focus(host, None);
            let action = if self.footer_ids[0] == Some(id) { Action::Reset } else { Action::Done };
            self.act(host, config, action);
            return;
        }
        if at[1] < TOP || at[1] >= self.size[1] - FOOTER {
            self.list.set_focus(host, None);
            return;
        }
        if self.bar().is_some_and(|b| at[0] >= b[0] && at[0] < b[0] + b[2]) {
            self.scrolling = true;
            return;
        }
        let slider = self.cells.iter().position(|placed| {
            matches!(placed.cell, Cell::Slider(..)) && over(self.rect(placed), at)
        });
        if slider.is_some() {
            self.sliding = slider;
            self.slide(config, at);
        }
        let outcome = self.list.mouse_pressed(host, at, button, modifiers);
        self.outcome(host, config, outcome);
    }

    pub fn released(&mut self, host: &dyn ClientHost, config: &Config, button: i32) {
        self.list.mouse_released(button);
        self.footer.mouse_released(button);
        self.scrolling = false;
        if self.sliding.take().is_some() {
            config.save(host);
        }
    }

    pub fn dragged(&mut self, host: &dyn ClientHost, config: &mut Config, at: [f32; 2], delta: [f32; 2], button: i32) {
        if self.sliding.is_some() {
            self.slide(config, at);
        } else if self.scrolling {
            let travel = self.view() - self.bar().map_or(0.0, |b| b[3]);
            if travel > 0.0 {
                self.scroll_to(self.scroll() + delta[1] * self.max_scroll() / travel);
            }
        } else {
            self.list.mouse_dragged(host, at, button);
        }
    }

    pub fn wheel(&mut self, amount: f64) {
        self.scroll_to(self.scroll() - amount as f32 * ROW / 2.0);
    }

    pub fn key(&mut self, host: &dyn ClientHost, config: &mut Config, key: &str, modifiers: u32) {
        if key == "key.keyboard.escape" {
            self.act(host, config, Action::Done);
            return;
        }
        if key == "key.keyboard.tab" && self.complete(host, config) {
            return;
        }
        let outcome = self.list.key_pressed(host, key, modifiers);
        self.outcome(host, config, outcome);
    }

    pub fn typed(&mut self, host: &dyn ClientHost, config: &mut Config, c: char) {
        if self.focused_box().is_some_and(|(_, bind)| accepts(bind, c)) {
            let outcome = self.list.char_typed(host, c);
            self.outcome(host, config, outcome);
        }
    }

    fn focused_box(&self) -> Option<(WidgetId, Bind)> {
        let focused = self.list.focused()?;
        self.cells.iter().find_map(|placed| match placed.cell {
            Cell::Box(id, bind) if id == focused => Some((id, bind)),
            _ => None,
        })
    }

    fn slide(&mut self, config: &mut Config, at: [f32; 2]) {
        let Some(i) = self.sliding else { return };
        let page = self.page();
        let rect = self.rect(&self.cells[i]);
        let Cell::Slider(name, value, step) = &mut self.cells[i].cell else { return };
        let to = ((at[0] - rect[0] - 4.0) / (rect[2] - 8.0)).clamp(0.0, 1.0);
        *value = (to / *step).round() * *step;
        let (name, value) = (*name, *value);
        match page {
            Page::Effect(def) => set(config, def, name, f64::from(value).into()),
            Page::Group(_) => config.set_option(name, f64::from(value).into()),
            _ => {}
        }
    }

    /// Takes the suggestion of the focused box.
    fn complete(&mut self, host: &dyn ClientHost, config: &mut Config) -> bool {
        let Some((id, bind)) = self.focused_box() else { return false };
        let Some(field) = self.list.text_field_mut(id) else { return false };
        let Some(rest) = field.suggestion.take() else { return false };
        let whole = format!("{}{rest}", field.value());
        field.set_value(&whole);
        self.write(config, bind, &whole);
        self.suggest(host, id, bind);
        config.save(host);
        true
    }

    /// Shows how the first known name that starts as the text does goes on.
    fn suggest(&mut self, host: &dyn ClientHost, id: WidgetId, bind: Bind) {
        if !matches!(bind, Bind::Entry(_)) {
            return;
        }
        let page = self.page();
        if self.suggestions.as_ref().is_none_or(|(of, _)| *of != page) {
            let names = match page {
                Page::List(_, "biomeList") => biome_names(host),
                Page::List(_, "blockList") | Page::Ignored => block_names(host),
                _ => Vec::new(),
            };
            self.suggestions = Some((page, names));
        }
        let Some((_, names)) = &self.suggestions else { return };
        let Some(field) = self.list.text_field_mut(id) else { return };
        let text = field.value().to_owned();
        field.suggestion = (!text.is_empty())
            .then(|| names.iter().find_map(|name| name.strip_prefix(text.as_str())))
            .flatten()
            .filter(|rest| !rest.is_empty())
            .map(str::to_owned);
    }

    fn outcome(&mut self, host: &dyn ClientHost, config: &mut Config, outcome: Outcome) {
        match outcome {
            Outcome::Pressed(id) => {
                let action = self.cells.iter().find_map(|placed| match placed.cell {
                    Cell::Button(button, action) if button == id => Some(action),
                    _ => None,
                });
                if let Some(action) = action {
                    self.act(host, config, action);
                }
            }
            Outcome::Changed(id) => {
                let bind = self.cells.iter().find_map(|placed| match placed.cell {
                    Cell::Box(field, bind) if field == id => Some(bind),
                    _ => None,
                });
                if let Some(bind) = bind {
                    let text = self.list.text_field(id).map(|f| f.value().to_owned()).unwrap_or_default();
                    self.write(config, bind, &text);
                    self.suggest(host, id, bind);
                }
            }
            _ => {}
        }
    }

    /// A text box's text goes to what it stands for; one that is not valid changes nothing.
    fn write(&mut self, config: &mut Config, bind: Bind, text: &str) {
        match (bind, self.page()) {
            (Bind::Field(name, input), Page::Effect(def)) => {
                if let Some(value) = parse(input, text) {
                    set(config, def, name, value);
                }
            }
            (Bind::Field(name, input), Page::Group(_)) => {
                if let Some(value) = parse(input, text) {
                    config.set_option(name, value);
                    self.requests.clear |= name == "particleAmount";
                }
            }
            (Bind::Name, Page::Effect(def)) => {
                let taken = config.particles.iter().any(|d| d.id == text);
                if !text.is_empty() && !taken && let Some(data) = config.particles.get_mut(def) {
                    data.id = text.to_owned();
                }
            }
            (Bind::Entry(i), page) => {
                if let Some(entry) = entries(config, page).and_then(|list| list.get_mut(i)) {
                    *entry = text.to_owned();
                }
            }
            _ => {}
        }
    }

    fn act(&mut self, host: &dyn ClientHost, config: &mut Config, action: Action) {
        let page = self.page();
        self.stale = true;
        match action {
            Action::Open(page) => self.pages.push((page, 0.0)),
            Action::Toggle(name) => {
                let on = config.option(name).as_bool().unwrap_or(false);
                config.set_option(name, (!on).into());
            }
            Action::Wiki(tags) => {
                let url = format!("https://wiki.fabricmc.net/community:common_tags#{tags}");
                host.open_url(&url);
            }
            Action::Enable(def) => {
                let on = config.particles.get(def).is_some_and(|d| !d.enabled);
                enable(config, def, on);
            }
            Action::RemoveEffect(def) => {
                if def < config.particles.len() {
                    config.particles.remove(def);
                    self.requests.clear = true;
                }
            }
            Action::AddEffect => {
                let mut id = "new_particle".to_owned();
                let mut n = 2;
                while config.particles.iter().any(|d| d.id == id) {
                    id = format!("new_particle_{n}");
                    n += 1;
                }
                config.particles.push(ParticleData { id, ..Default::default() });
                self.requests.sprites = true;
                self.pages.push((Page::Effect(config.particles.len() - 1), 0.0));
            }
            Action::Flip(name) => {
                if let Page::Effect(def) = page
                    && let Some(on) = config.particles.get(def).and_then(|d| d.fields()[name].as_bool())
                {
                    if name == "enabled" {
                        enable(config, def, !on);
                    } else {
                        set(config, def, name, (!on).into());
                    }
                }
            }
            Action::Next(name, all) => {
                if let Page::Effect(def) = page
                    && let Some(data) = config.particles.get(def)
                {
                    let fields = data.fields();
                    let now = all.iter().position(|v| fields[name] == **v).unwrap_or(0);
                    set(config, def, name, all[(now + 1) % all.len()].into());
                    self.requests.clear = true;
                    self.requests.sprites = true;
                }
            }
            Action::WhitelistMode => {
                if let Some(whitelist) = list_mode(config, page) {
                    *whitelist = !*whitelist;
                }
            }
            Action::NextEntry(i) => {
                if let Some(entry) = entries(config, page).and_then(|list| list.get_mut(i)) {
                    let now = PRECIPITATION.iter().position(|p| p == entry).unwrap_or(0);
                    *entry = PRECIPITATION[(now + 1) % PRECIPITATION.len()].to_owned();
                }
            }
            Action::RemoveEntry(i) => {
                if let Some(list) = entries(config, page).filter(|list| i < list.len()) {
                    list.remove(i);
                    self.requests.clear |= matches!(page, Page::List(_, "spriteLocations"));
                }
            }
            Action::AddEntry => {
                let new = if matches!(page, Page::List(_, "precipitation")) { PRECIPITATION[0] } else { "" };
                if let Some(list) = entries(config, page) {
                    list.push(new.to_owned());
                    self.stale = true;
                }
                // Show the new row, at the end.
                if let Some(page) = self.pages.last_mut() {
                    page.1 = f32::MAX;
                }
            }
            Action::Reset => self.reset(config, page),
            Action::Done => {
                // Water tint and ripple size are made with the sprites.
                if matches!(page, Page::Effect(_) | Page::List(_, "spriteLocations") | Page::Group("compat")) {
                    self.requests.sprites = true;
                }
                self.pages.pop();
                if self.pages.is_empty() {
                    self.pages.push((Page::Main, 0.0));
                    self.requests.close = true;
                }
            }
        }
        config.save(host);
    }

    fn reset(&mut self, config: &mut Config, page: Page) {
        match page {
            Page::Main => {
                let default = Config::default();
                for (_, fields) in GROUPS {
                    for (name, _) in *fields {
                        config.set_option(name, default.option(name));
                    }
                }
                config.particles = config.base.clone();
            }
            Page::Group(group_name) => {
                let default = Config::default();
                for (name, _) in group(group_name) {
                    config.set_option(name, default.option(name));
                }
            }
            Page::Ignored => config.weather_ignore_blocks = config::default_ignored(),
            Page::Effect(def) | Page::List(def, _) => {
                let Some(data) = config.particles.get(def) else { return };
                let id = data.id.clone();
                let original = config.base.iter().find(|d| d.id == id).cloned();
                let original = original.unwrap_or(ParticleData { id, ..Default::default() });
                if let Page::List(_, name) = page {
                    set(config, def, name, original.fields()[name].clone());
                } else {
                    config.particles[def] = original;
                }
            }
        }
        self.requests.clear = true;
        self.requests.sprites = true;
    }
}

fn set(config: &mut Config, def: usize, name: &str, value: Value) {
    if let Some(data) = config.particles.get_mut(def)
        && let Some(changed) = data.with(name, value)
    {
        *data = changed;
    }
}

fn enable(config: &mut Config, def: usize, on: bool) {
    if let Some(data) = config.particles.get_mut(def) {
        data.enabled = on;
    }
}

/// The mode of a page's list, if it has one.
fn list_mode(config: &mut Config, page: Page) -> Option<&mut bool> {
    match page {
        Page::Ignored => Some(&mut config.weather_ignore_blocks.is_whitelist),
        Page::List(def, name @ ("biomeList" | "blockList")) => {
            let data = config.particles.get_mut(def)?;
            let list = if name == "biomeList" { &mut data.biome_list } else { &mut data.block_list };
            Some(&mut list.is_whitelist)
        }
        _ => None,
    }
}

fn with_unit(host: &dyn ClientHost, bind: Bind, text: &str) -> Option<String> {
    match bind {
        Bind::Field("size" | "particleDistance" | "surfaceRange", _) if !text.is_empty() => {
            Some(tr(host, "particlerain.distanceInblocks").replacen("%s", text, 1))
        }
        Bind::Field("spawnHeightLimit", _) if text == "0" => Some(tr(host, "particlerain.auto")),
        Bind::Field("lifetime", _) => {
            let ticks: i32 = text.parse().ok()?;
            let seconds = number(f64::from(ticks) / 20.0);
            Some(tr(host, "particlerain.timeInTicks").replacen("%s", text, 1).replacen("%s", &seconds, 1))
        }
        _ => None,
    }
}

fn block_names(host: &dyn ClientHost) -> Vec<String> {
    // One call for the whole registry: asking block by block outlasts a hook's time.
    let blocks = host.registry_entries("minecraft:block").unwrap_or_default();
    let mut names: Vec<String> = blocks.iter().map(ToString::to_string).collect();
    names.sort_unstable();
    let game = host.tags().block_tag_names().unwrap_or_default();
    names.extend(game.iter().map(|tag| format!("#{tag}")));
    names.extend(tags::block_tags().map(|tag| format!("#{tag}")));
    names
}

fn biome_names(host: &dyn ClientHost) -> Vec<String> {
    let biomes = host.registry_entries("minecraft:worldgen/biome").unwrap_or_default();
    let mut names: Vec<String> = biomes.iter().map(ToString::to_string).collect();
    names.sort_unstable();
    names.extend(tags::biome_tags().map(|tag| format!("#{tag}")));
    names
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() >= width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rotation;

    #[test]
    fn every_field_has_a_row() {
        let fields = ParticleData::default().fields();
        for name in fields.keys() {
            assert!(FIELDS.iter().any(|f| f.name == name), "{name} has no row");
        }
        for field in FIELDS {
            assert!(fields.contains_key(field.name), "{} is not a field", field.name);
        }
    }

    #[test]
    fn every_option_has_a_row_and_takes_its_value() {
        let mut config = Config::default();
        let mut rows = 0;
        for (_, fields) in GROUPS {
            for (name, kind) in *fields {
                rows += 1;
                let value = match kind {
                    Global::Switch => Value::from(!config.option(name).as_bool().unwrap()),
                    Global::Int => parse(Input::Int, "7").unwrap(),
                    Global::Float | Global::Percent | Global::Volume => Value::from(0.5),
                    Global::Blocks => continue,
                };
                config.set_option(name, value.clone());
                assert_eq!(config.option(name).as_f64(), value.as_f64(), "{name}");
                assert_eq!(config.option(name).as_bool(), value.as_bool(), "{name}");
            }
        }
        assert_eq!(rows, 23);
    }

    #[test]
    fn every_choice_fits_its_field() {
        let data = ParticleData::default();
        for field in FIELDS {
            if let Kind::Choice(_, all) = field.kind {
                for choice in all {
                    assert!(data.with(field.name, (*choice).into()).is_some(), "{} {choice}", field.name);
                }
            }
        }
        assert_eq!(data.with("rotationType", "VERTICAL".into()).unwrap().rotation_type, Rotation::Vertical);
    }

    #[test]
    fn text_is_checked() {
        assert!(parse(Input::Float, "1.5").is_some());
        assert!(parse(Input::Float, "-").is_none());
        assert!(parse(Input::Int, "1.5").is_none());
        assert!(parse(Input::Color, "#12ab34").is_some());
        assert!(parse(Input::Color, "#12ab3").is_none());
        assert_eq!(number(0.05), "0.05");
        assert_eq!(number(30.0), "30");
    }
}
