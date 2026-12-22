//! The original's `SpriteLoaderMixin` and `TextureUtil`: the weather sprites cut and merged
//! from the game's (or the resource pack's) rain and snow textures, plus everything the effects
//! draw, packed into the one buffer the shader reads.

use crate::config::{Config, Style};
use mod_api::{ClientHost, Identifier, PackType};
use std::collections::HashMap;

/// The size of the shader's buffer, in bytes.
pub const BUFFER: u32 = 6 << 20;
/// The sprite of a block model effect's block.
pub fn block_sprite(block: &str) -> String {
    format!("block:{block}")
}

#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA, row by row.
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0; 4]; (width * height) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            self.pixels[(y as u32 * self.width + x as u32) as usize] = color;
        }
    }

    fn boost_alpha(&mut self) {
        let highest = self.pixels.iter().map(|p| p[3]).max().unwrap_or(0);
        if highest == 0 || highest == 255 {
            return;
        }
        let multiplier = 255 / highest;
        for p in &mut self.pixels {
            p[3] = p[3].saturating_mul(multiplier);
        }
    }

    fn desaturate(&mut self) {
        for p in &mut self.pixels {
            let gray = p[0].max(p[1]).max(p[2]);
            *p = [gray, gray, gray, p[3]];
        }
    }

    /// Cell `i` of a two-column sheet, turned half round. With `merge`, only where it is more
    /// opaque than the sheet's first cell there: what the original compares with.
    fn copy_cell(&mut self, sheet: &Image, i: u32, merge: bool) {
        let size = self.width;
        let rows = sheet.height / size;
        if rows == 0 || i >= rows * 2 {
            return;
        }
        let (column, row) = (i / rows, i % rows);
        for y in 0..size {
            for x in 0..size {
                let from = sheet.pixels[((row * size + y) * sheet.width + column * size + x) as usize];
                let (dx, dy) = (size - 1 - x, size - 1 - y);
                if !merge || from[3] > sheet.pixels[(dy * sheet.width + dx) as usize][3] {
                    self.pixels[(dy * size + dx) as usize] = from;
                }
            }
        }
    }
}

pub fn decode(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut data).ok()?;
    let data = &data[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgba => data.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    Some(Image {
        width: info.width,
        height: info.height,
        pixels,
    })
}

fn texture(host: &dyn ClientHost, namespace: &str, path: &str) -> Option<Image> {
    let id = Identifier::parse(&format!("{namespace}:textures/{path}.png")).ok()?;
    decode(host.resource_stack(PackType::ClientResources, &id).last()?)
}

fn ripple(i: u32, size: u32) -> Image {
    let mut image = Image::new(size, size);
    let radius = ((size as f32 / 2.0) / 8.0 * (i + 1) as f32) as i32;
    let radius = radius.clamp(1, (size as i32 / 2 - 1).max(1));
    let center = size as i32 / 2;
    let (mut x, mut y, mut d) = (0, radius, 3 - 2 * radius);
    let mut plot = |x: i32, y: i32| {
        for (dx, dy) in [(x, y), (-x, y), (x, -y), (-x, -y), (y, x), (-y, x), (y, -x), (-y, -x)] {
            image.set(center + dx, center + dy, [255; 4]);
        }
    };
    plot(x, y);
    while y >= x {
        if d > 0 {
            y -= 1;
            d += 4 * (x - y) + 10;
        } else {
            d += 4 * x + 6;
        }
        x += 1;
        plot(x, y);
    }
    image
}

/// Every sprite by the id the definitions name it by.
#[derive(Default)]
pub struct Sheet {
    index: HashMap<String, usize>,
    images: Vec<Image>,
}

impl Sheet {
    pub fn get(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    fn push(&mut self, id: String, image: Image) {
        self.index.insert(id, self.images.len());
        self.images.push(image);
    }

    pub fn load(host: &dyn ClientHost, config: &Config) -> Self {
        let mut sheet = Self::default();
        for (name, path) in [("rain", "environment/rain"), ("snow", "environment/snow")] {
            let Some(mut source) = texture(host, "minecraft", path) else {
                continue;
            };
            source.boost_alpha();
            if name == "rain" && config.water_tint {
                source.desaturate();
            }
            let size = source.width / 2;
            if size == 0 {
                continue;
            }
            for i in 0..16 {
                let mut cell = Image::new(size, size);
                cell.copy_cell(&source, i, false);
                sheet.push(format!("particlerain:{name}_{i}"), cell);
            }
            for k in 0..4 {
                let mut heavy = Image::new(size, size);
                for i in k * 4..k * 4 + 4 {
                    heavy.copy_cell(&source, i, true);
                }
                sheet.push(format!("particlerain:heavy_{name}_{k}"), heavy);
            }
        }
        let pack = texture(host, "minecraft", "particle/big_smoke_0").map(|i| i.width);
        let resolution = pack
            .filter(|_| config.ripple_use_pack_res)
            .unwrap_or(config.ripple_res)
            .clamp(4, 256);
        for i in 0..8 {
            sheet.push(format!("particlerain:ripple_{i}"), ripple(i, resolution));
        }
        for i in 0..4 {
            if let Some(mut splash) = texture(host, "minecraft", &format!("particle/splash_{i}")) {
                if config.water_tint {
                    splash.desaturate();
                }
                sheet.push(format!("splash:{i}"), splash);
            }
        }
        // The game's smoke and drips, which the mod draws to move and tint them.
        for name in ["generic_0", "generic_1", "generic_2", "generic_3", "generic_4", "generic_5", "generic_6", "generic_7", "drip_hang", "drip_fall"] {
            if let Some(image) = texture(host, "minecraft", &format!("particle/{name}")) {
                sheet.push(format!("game:{name}"), image);
            }
        }
        for data in &config.particles {
            if data.particle_style == Style::BlockModel {
                let (ns, name) = data.block_id.split_once(':').unwrap_or(("minecraft", &data.block_id));
                if let Some(image) = texture(host, ns, &format!("block/{name}")) {
                    sheet.push(block_sprite(&data.block_id), image);
                }
                continue;
            }
            for id in &data.sprite_locations {
                if sheet.index.contains_key(id) {
                    continue;
                }
                let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
                if let Some(image) = texture(host, ns, &format!("particle/{name}")) {
                    sheet.push(id.clone(), image);
                }
            }
        }
        sheet
    }

    /// The shader's buffer: two words a sprite (where its texels start, and its size), then the
    /// texels. A sprite that would not fit is left empty.
    pub fn bytes(&self) -> Vec<u8> {
        let header = self.images.len() * 2;
        let mut table = Vec::with_capacity(header);
        let mut texels: Vec<u8> = Vec::new();
        let limit = BUFFER as usize - header * 4 - 16;
        for image in &self.images {
            let offset = header + texels.len() / 4;
            if texels.len() + image.pixels.len() * 4 > limit {
                table.extend([0u32, 0]);
                continue;
            }
            table.extend([offset as u32, image.width << 16 | image.height]);
            texels.extend(image.pixels.iter().flatten());
        }
        let mut bytes: Vec<u8> = table.iter().flat_map(|w| w.to_le_bytes()).collect();
        bytes.append(&mut texels);
        bytes
    }
}
