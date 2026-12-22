//! The little vector and rotation math the quads need.

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn lerp3(a: V3, b: V3, t: f64) -> V3 {
    add(a, mul(sub(b, a), t))
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn floor(a: V3) -> [i32; 3] {
    [a[0].floor() as i32, a[1].floor() as i32, a[2].floor() as i32]
}

/// `v` turned `angle` radians around the unit vector `axis` (right-handed).
pub fn rotate(v: V3, axis: V3, angle: f64) -> V3 {
    // Most particles have no roll: spare them the trigonometry.
    if angle == 0.0 {
        return v;
    }
    turn(v, axis, angle.sin_cos())
}

/// [`rotate`] by an angle already known as its sine and cosine.
pub fn turn(v: V3, axis: V3, (s, c): (f64, f64)) -> V3 {
    add(
        add(mul(v, c), mul(cross(axis, v), s)),
        mul(axis, dot(axis, v) * (1.0 - c)),
    )
}

pub const X: V3 = [1.0, 0.0, 0.0];
pub const Y: V3 = [0.0, 1.0, 0.0];
pub const Z: V3 = [0.0, 0.0, 1.0];

/// The camera's right and up directions, from Minecraft's yaw and pitch in degrees.
pub fn camera_axes(yaw: f32, pitch: f32) -> (V3, V3) {
    let (ys, yc) = f64::from(yaw).to_radians().sin_cos();
    let (ps, pc) = f64::from(pitch).to_radians().sin_cos();
    let forward = [-ys * pc, -ps, yc * pc];
    let right = [-yc, 0.0, -ys];
    (right, cross(right, forward))
}

/// A small, fast generator: the effects need spread, not quality.
pub struct Rng(u64);

impl Rng {
    pub const fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0 up to 1.
    pub fn f32(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    /// Vanilla's `RandomSource.triangle`.
    pub fn triangle(&mut self, mode: f64, deviation: f64) -> f64 {
        mode + deviation * f64::from(self.f32() - self.f32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_looking_south_has_west_on_its_right() {
        let (right, up) = camera_axes(0.0, 0.0);
        assert!(len(sub(right, [-1.0, 0.0, 0.0])) < 1e-9);
        assert!(len(sub(up, Y)) < 1e-9);
    }
}
