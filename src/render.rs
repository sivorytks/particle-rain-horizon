//! The original's `RotationType` quads.

use crate::config::{Config, RenderType, Rotation};
use crate::math::{self, V3, X, Y, Z};
use crate::sim::{Kind, Particle, Sky};
use crate::sprites::{Sheet, block_sprite};
use crate::world::World;
use mod_api::{ClientHost, LightCoords, ModelInstance, ModelRef, Overlay, PipelineQuad};
use std::collections::HashMap;

/// The block model effects the game has a baked model for, and this frame's copies of them.
#[derive(Default)]
pub struct Blocks {
    /// By block id.
    pub models: HashMap<String, ModelRef>,
    pub instances: Vec<(ModelRef, ModelInstance)>,
}

/// `BlockDisplayParticle.updateDisplay`: translation, scale, then the roll about X, inside the
/// entity's turn to where it goes. The model runs from 0 to 1.
fn block_instance(at: V3, p: &Particle, size: f64, roll: f64, light: LightCoords) -> ModelInstance {
    let yaw = p.vel[0].atan2(p.vel[2]);
    let turn = |v| math::rotate(v, Y, yaw);
    let shift = turn([0.0, -(roll + 0.8).cos() * 0.7, -(roll + 5.5).cos() * 0.7]);
    let columns = [X, Y, Z].map(|axis| turn(math::mul(math::rotate(axis, X, roll), size)));
    let mut transform = [0.0f32; 12];
    for row in 0..3 {
        for column in 0..3 {
            transform[row * 4 + column] = columns[column][row] as f32;
        }
        transform[row * 4 + 3] = shift[row] as f32;
    }
    ModelInstance::new(at, transform, 0xFFFF_FFFF, light, Overlay::NONE)
}

/// The right and up directions of a particle's quad.
fn axes(
    rotation: Rotation,
    velocity: V3,
    offset: V3,
    camera: (V3, V3),
    camera_velocity: V3,
    roll: f64,
) -> (V3, V3) {
    match rotation {
        Rotation::CopyCamera => {
            let (right, up) = camera;
            let forward = math::cross(up, right);
            // A positive roll turns the quad counter-clockwise as seen.
            let back = math::mul(forward, -1.0);
            (math::rotate(right, back, roll), math::rotate(up, back, roll))
        }
        Rotation::Vertical => {
            // Facing the eye: its bearing's sine and cosine are the offset's own.
            let facing = bearing(offset[0], offset[2]);
            let upright = |v| math::turn(math::rotate(v, Z, roll), Y, facing);
            (upright(X), upright(Y))
        }
        Rotation::Horizontal => {
            let turn = |v| math::rotate(math::rotate(v, Z, roll), X, -std::f64::consts::FRAC_PI_2);
            (turn(X), turn(Y))
        }
        Rotation::RelativeVelocity | Rotation::WorldVelocity => {
            let mut motion = velocity;
            if rotation == Rotation::RelativeVelocity {
                motion = math::sub(motion, camera_velocity);
            }
            let length = math::len(motion);
            let direction = if length > 1e-10 {
                math::mul(motion, 1.0 / length)
            } else {
                [0.0, -1.0, 0.0]
            };
            // The tilt from upright into the velocity, as its cosine and sine.
            let cos = direction[1].clamp(-1.0, 1.0);
            let sin = (1.0 - cos * cos).sqrt();
            let axis = [-motion[2], 0.0, motion[0]];
            let n = math::len(axis);
            let axis = if n > 1e-10 { math::mul(axis, 1.0 / n) } else { X };
            // Turn to face the camera in the velocity's own frame, then tilt into it.
            let local = math::turn(offset, axis, (sin, cos));
            let (s, c) = bearing(local[0], local[2]);
            let tilted = |v| math::turn(math::turn(v, Y, (-s, -c)), axis, (-sin, cos));
            (tilted(X), tilted(Y))
        }
    }
}

/// The sine and cosine of the angle from +Z towards +X of the point (`x`, `z`).
fn bearing(x: f64, z: f64) -> (f64, f64) {
    let length = (x * x + z * z).sqrt();
    if length > 0.0 { (x / length, z / length) } else { x.atan2(z).sin_cos() }
}

fn argb(color: [f32; 3], alpha: f32) -> u32 {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(alpha) << 24 | byte(color[0]) << 16 | byte(color[1]) << 8 | byte(color[2])
}

/// The corners run top left, bottom left, bottom right, top right.
fn quad(center: V3, right: V3, up: V3, half: f64, sprite: usize, color: u32) -> PipelineQuad {
    let corner = |x: f64, y: f64| math::add(center, math::add(math::mul(right, x * half), math::mul(up, y * half)));
    let u = sprite as f32 * 2.0;
    PipelineQuad::new(
        [corner(-1.0, 1.0), corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0)],
        [[u, 0.0], [u, 1.0], [u + 0.9999, 1.0], [u + 0.9999, 0.0]],
        color,
    )
}

/// Where the camera looks, from its right and up.
fn forward((r, u): (V3, V3)) -> V3 {
    [u[1] * r[2] - u[2] * r[1], u[2] * r[0] - u[0] * r[2], u[0] * r[1] - u[1] * r[0]]
}

/// Whether a particle `offset` from the eye can reach the picture: within 82 degrees of the
/// view's middle, wider than the corner of the widest field of view, with room for the
/// particle itself. What is left out is behind the camera or beside it.
fn may_be_seen(offset: V3, forward: V3, size: f64) -> bool {
    math::dot(offset, forward) + size * 2.0 + 1.5 >= 0.14 * math::dot(offset, offset).sqrt()
}

const SMOKE: [&str; 8] = [
    "game:generic_0", "game:generic_1", "game:generic_2", "game:generic_3",
    "game:generic_4", "game:generic_5", "game:generic_6", "game:generic_7",
];
const SPLASHES: [&str; 4] = ["splash:0", "splash:1", "splash:2", "splash:3"];

/// The frame's quads, farthest first, as translucent things blend: at most `room`, the nearest.
#[allow(clippy::too_many_arguments)]
pub fn quads(
    host: &dyn ClientHost,
    world: &mut World,
    config: &Config,
    sheet: &Sheet,
    particles: &[Particle],
    sky: &Sky,
    eye: V3,
    yaw: f32,
    pitch: f32,
    partial: f32,
    blocks: &mut Blocks,
    room: usize,
) -> Vec<PipelineQuad> {
    blocks.instances.clear();
    let camera = math::camera_axes(yaw, pitch);
    let forward = forward(camera);
    // What can be seen, farthest first: sorting distances and places moves far less than
    // sorting quads.
    let mut order: Vec<(f64, u32)> = Vec::with_capacity(particles.len());
    for (index, p) in particles.iter().enumerate() {
        let offset = math::sub(math::lerp3(p.prev, p.pos, f64::from(partial)), eye);
        if may_be_seen(offset, forward, f64::from(math::lerp(p.prev_size, p.size, partial))) {
            order.push((math::dot(offset, offset), index as u32));
        }
    }
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out: Vec<PipelineQuad> = Vec::with_capacity(order.len().min(room));
    let smoke: [Option<usize>; 8] = std::array::from_fn(|i| sheet.get(SMOKE[i]));
    let splashes: [Option<usize>; 4] = std::array::from_fn(|i| sheet.get(SPLASHES[i]));
    let (drip_fall, drip_hang) = (sheet.get("game:drip_fall"), sheet.get("game:drip_hang"));
    let sprites: Vec<Vec<Option<usize>>> = config
        .particles
        .iter()
        .map(|d| d.sprite_locations.iter().map(|id| sheet.get(id)).collect())
        .collect();
    let sprite_of = |p: &Particle| sprites[p.def].get(p.sprite).copied().flatten();
    // Nearest first, so that once the game takes no more quads the rest, the farthest, cost
    // nothing.
    for &(_, index) in order.iter().rev() {
        let p = &particles[index as usize];
        if out.len() >= room && p.kind != Kind::Shrub {
            continue;
        }
        let data = &config.particles[p.def];
        let at = math::lerp3(p.prev, p.pos, f64::from(partial));
        let offset = math::sub(at, eye);
        let size = f64::from(math::lerp(p.prev_size, p.size, partial));
        let light = world.light(host, math::floor(p.pos));
        let lit = [0, 1, 2].map(|i| p.color[i] * light[i]);
        let blended = data.render_type == RenderType::Blended;
        let mut alpha = p.alpha;
        if data.render_type == RenderType::Opaque {
            // Opaque particles discard what is faint and draw the rest solid.
            alpha = if alpha > 0.1 { 1.0 } else { 0.0 };
        }
        if alpha <= 0.0 || size <= 0.0 {
            continue;
        }
        let color = argb(lit, alpha);
        match p.kind {
            Kind::Shrub => {
                let roll = f64::from(math::lerp(p.prev_roll, p.roll, partial));
                if let Some(model) = blocks.models.get(&data.block_id) {
                    let (sky_light, block_light) = world.levels(host, math::floor(p.pos));
                    let light = LightCoords::new(block_light, sky_light).unwrap_or(LightCoords::FULL_BRIGHT);
                    blocks.instances.push((*model, block_instance(at, p, size, roll, light)));
                    continue;
                }
                // A block the mod did not have baked: its two crossed planes.
                let Some(sprite) = sheet.get(&block_sprite(&data.block_id)) else { continue };
                let yaw = p.vel[0].atan2(p.vel[2]);
                let shift = [0.0, -(roll + 0.8).cos() * 0.7, -(roll + 5.5).cos() * 0.7];
                let turn = |v| math::rotate(math::rotate(v, X, roll), Y, yaw);
                let center = math::add(shift, math::rotate([size * 0.5; 3], X, roll));
                let center = math::add(at, math::rotate(center, Y, yaw));
                let color = argb(lit, 1.0);
                // Each plane runs from 0.05 to 0.95 along a diagonal.
                let reach = 0.9 * std::f64::consts::SQRT_2 * std::f64::consts::FRAC_1_SQRT_2;
                for side in [1.0, -1.0] {
                    let right = [reach, 0.0, reach * side];
                    out.push(quad(center, turn(right), turn(Y), size * 0.5, sprite, color));
                }
            }
            Kind::Smoke => {
                // The sprite runs from the largest puff to the smallest over its life.
                let frame = 7 - (p.age * 7 / p.lifetime.max(1)).clamp(0, 7);
                let Some(sprite) = smoke[frame as usize] else { continue };
                let grown = ((p.age as f32 + partial) / p.lifetime as f32 * 32.0).clamp(0.0, 1.0);
                out.push(quad(at, camera.0, camera.1, size * f64::from(grown), sprite, color));
            }
            Kind::Drip { falling, .. } => {
                let Some(sprite) = (if falling { drip_fall } else { drip_hang }) else { continue };
                out.push(quad(at, camera.0, camera.1, size, sprite, color));
            }
            Kind::Splash => {
                let Some(sprite) = splashes[p.sprite % 4] else { continue };
                out.push(quad(at, camera.0, camera.1, size, sprite, color));
            }
            Kind::Streak(direction) => {
                let Some(sprite) = sprite_of(p) else {
                    continue;
                };
                // Flat against the wall, standing on the particle's position.
                let right = if direction[0] != 0 { Z } else { X };
                let center = [at[0], at[1] + size, at[2]];
                out.push(quad(center, right, Y, size, sprite, color));
            }
            Kind::Normal => {
                let Some(sprite) = sprite_of(p) else {
                    continue;
                };
                let roll = f64::from(math::lerp(p.prev_roll, p.roll, partial));
                let (right, up) = axes(data.rotation_type, p.vel, offset, camera, sky.camera_velocity, roll);
                let mut quad = quad(at, right, up, size, sprite, color);
                if blended {
                    // The shader keeps faint texels of these.
                    for uv in &mut quad.uv {
                        uv[1] += 2.0;
                    }
                }
                out.push(quad);
            }
        }
    }
    out.reverse();
    // A bush of two planes may have gone one over.
    out.drain(..out.len().saturating_sub(room));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's way, by angles.
    fn by_angles(vertical: bool, motion: V3, offset: V3, roll: f64) -> (V3, V3) {
        if vertical {
            let yaw = offset[0].atan2(offset[2]);
            let turn = |v| math::rotate(math::rotate(v, Z, roll), Y, yaw);
            return (turn(X), turn(Y));
        }
        let direction = math::mul(motion, 1.0 / math::len(motion));
        let angle = direction[1].clamp(-1.0, 1.0).acos();
        let axis = [-motion[2], 0.0, motion[0]];
        let n = math::len(axis);
        let axis = if n > 1e-10 { math::mul(axis, 1.0 / n) } else { X };
        let local = math::rotate(offset, axis, angle);
        let yaw = local[0].atan2(local[2]) + std::f64::consts::PI;
        let turn = |v| math::rotate(math::rotate(v, Y, yaw), axis, -angle);
        (turn(X), turn(Y))
    }

    #[test]
    fn quick_turns_match_the_angles() {
        let mut rng = math::Rng::new(7);
        let mut next = || [(); 3].map(|()| f64::from(rng.f32()) * 20.0 - 10.0);
        for i in 0..2000 {
            // Straight up and straight down too.
            let motion = match i % 10 {
                0 => [0.0, -0.8, 0.0],
                1 => [0.0, 0.3, 0.0],
                _ => next(),
            };
            let offset = next();
            let roll = if i % 3 == 0 { 0.0 } else { next()[0] };
            for (rotation, vertical) in [(Rotation::WorldVelocity, false), (Rotation::Vertical, true)] {
                let camera = (X, Y);
                let got = axes(rotation, motion, offset, camera, [0.0; 3], roll);
                let want = by_angles(vertical, motion, offset, roll);
                for (a, b) in [(got.0, want.0), (got.1, want.1)] {
                    // Near straight up the arccosine itself is good to about 1e-8.
                    assert!(math::len(math::sub(a, b)) < 1e-6, "{rotation:?} {motion:?} {offset:?}: {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn only_what_is_behind_is_left_out() {
        let ahead = forward(math::camera_axes(0.0, 0.0));
        assert!((ahead[2] - 1.0).abs() < 1e-6, "{ahead:?}");
        assert!(may_be_seen([0.0, 0.0, 10.0], ahead, 0.1));
        // The corner of a wide screen.
        assert!(may_be_seen([9.7, 0.0, 2.3], ahead, 0.1));
        assert!(!may_be_seen([0.0, 0.0, -10.0], ahead, 0.1));
        // Behind, but near or large enough to reach into view.
        assert!(may_be_seen([0.0, 0.0, -1.0], ahead, 0.1));
        assert!(may_be_seen([0.0, 0.0, -5.0], ahead, 3.0));
    }
}
