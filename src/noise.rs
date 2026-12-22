//! `Biome.TEMPERATURE_NOISE`, which makes the snow line wander: one octave of simplex noise over
//! `LegacyRandomSource(1234)`.

use std::sync::LazyLock;

struct Legacy(u64);

const MULTIPLIER: u64 = 0x5_DEEC_E66D;
const MASK: u64 = (1 << 48) - 1;

impl Legacy {
    fn new(seed: u64) -> Self {
        Self((seed ^ MULTIPLIER) & MASK)
    }

    fn next(&mut self, bits: u32) -> u32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        (self.0 >> (48 - bits)) as u32
    }

    fn double(&mut self) -> f64 {
        let (high, low) = (u64::from(self.next(26)), u64::from(self.next(27)));
        ((high << 27) + low) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31) as i32;
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
}

static PERMUTATION: LazyLock<[u8; 256]> = LazyLock::new(|| {
    let mut random = Legacy::new(1234);
    // The offsets the two-dimensional noise never adds, drawn all the same.
    for _ in 0..3 {
        random.double();
    }
    let mut p: [u8; 256] = std::array::from_fn(|i| i as u8);
    for i in 0..256 {
        let j = random.below(256 - i as i32) as usize;
        p.swap(i, i + j);
    }
    p
});

/// The x and y of the sixteen gradients; z never counts in two dimensions.
const GRADIENTS: [[f64; 2]; 16] = [
    [1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0], [1.0, 0.0], [-1.0, 0.0], [1.0, 0.0], [-1.0, 0.0],
    [0.0, 1.0], [0.0, -1.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [0.0, -1.0], [-1.0, 1.0], [0.0, -1.0],
];

fn simplex(x: f64, y: f64) -> f64 {
    let root = 3.0f64.sqrt();
    let (skew, unskew) = (0.5 * (root - 1.0), (3.0 - root) / 6.0);
    let s = (x + y) * skew;
    let (i, j) = ((x + s).floor() as i64, (y + s).floor() as i64);
    let t = (i + j) as f64 * unskew;
    let (x0, y0) = (x - (i as f64 - t), y - (j as f64 - t));
    let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
    let p = |v: i64| i64::from(PERMUTATION[(v & 255) as usize]);
    let (ii, jj) = (i & 255, j & 255);
    let corner = |gradient: i64, x: f64, y: f64| {
        let t = 0.5 - x * x - y * y;
        if t < 0.0 {
            return 0.0;
        }
        let [gx, gy] = GRADIENTS[(gradient % 12) as usize];
        t * t * t * t * (gx * x + gy * y)
    };
    70.0 * (corner(p(ii + p(jj)), x0, y0)
        + corner(p(ii + i1 + p(jj + j1)), x0 - i1 as f64 + unskew, y0 - j1 as f64 + unskew)
        + corner(p(ii + 1 + p(jj + 1)), x0 - 1.0 + 2.0 * unskew, y0 - 1.0 + 2.0 * unskew))
}

/// What the height adds to a block's distance above the snow line.
pub fn snow_line(x: i32, z: i32) -> f32 {
    (simplex(f64::from(x as f32 / 8.0), f64::from(z as f32 / 8.0)) * 8.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_is_javas() {
        // `new Random(0).nextDouble()`.
        assert!((Legacy::new(0).double() - 0.730967787376657).abs() < 1e-15);
        assert_eq!(Legacy::new(0).below(100), 60);
    }

    #[test]
    fn noise_stays_in_range() {
        let mut highest = 0.0f32;
        for x in -200..200 {
            for z in -200..200 {
                highest = highest.max(snow_line(x, z).abs());
            }
        }
        assert!(highest > 4.0 && highest <= 8.5, "{highest}");
        assert_eq!(snow_line(0, 0), 0.0);
    }
}
