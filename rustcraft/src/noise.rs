//! Детерминированный шум без внешних зависимостей: Perlin 2D/3D, fBm и хеши координат.

pub fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Хеш целочисленных координат: один и тот же результат на любом чанке и потоке.
pub fn hash3(seed: u64, x: i32, y: i32, z: i32) -> u64 {
    let a = splitmix64(seed ^ (x as u32 as u64));
    let b = splitmix64(a ^ (y as u32 as u64).wrapping_mul(0x9E37_79B1));
    splitmix64(b ^ (z as u32 as u64).wrapping_mul(0x85EB_CA77))
}

/// Хеш -> число в [0, 1).
pub fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn grad2(h: u8, x: f64, y: f64) -> f64 {
    match h & 7 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x,
        5 => -x,
        6 => y,
        _ => -y,
    }
}

fn grad3(h: u8, x: f64, y: f64, z: f64) -> f64 {
    let h = h & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
}

pub struct Perlin {
    perm: [u8; 512],
}

impl Perlin {
    pub fn new(seed: u64) -> Self {
        let mut p = [0u8; 256];
        for (i, v) in p.iter_mut().enumerate() {
            *v = i as u8;
        }
        let mut state = seed;
        for i in (1..256usize).rev() {
            state = splitmix64(state);
            let j = (state % (i as u64 + 1)) as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        for (i, v) in perm.iter_mut().enumerate() {
            *v = p[i & 255];
        }
        Self { perm }
    }

    /// Значение примерно в [-1, 1].
    pub fn get2(&self, x: f64, y: f64) -> f64 {
        let xi = (x.floor() as i64 & 255) as usize;
        let yi = (y.floor() as i64 & 255) as usize;
        let (xf, yf) = (x - x.floor(), y - y.floor());
        let (u, v) = (fade(xf), fade(yf));
        let p = &self.perm;
        let aa = p[p[xi] as usize + yi];
        let ab = p[p[xi] as usize + yi + 1];
        let ba = p[p[xi + 1] as usize + yi];
        let bb = p[p[xi + 1] as usize + yi + 1];
        lerp(
            v,
            lerp(u, grad2(aa, xf, yf), grad2(ba, xf - 1.0, yf)),
            lerp(u, grad2(ab, xf, yf - 1.0), grad2(bb, xf - 1.0, yf - 1.0)),
        )
    }

    /// Значение примерно в [-1.2, 1.2].
    pub fn get3(&self, x: f64, y: f64, z: f64) -> f64 {
        let xi = (x.floor() as i64 & 255) as usize;
        let yi = (y.floor() as i64 & 255) as usize;
        let zi = (z.floor() as i64 & 255) as usize;
        let (xf, yf, zf) = (x - x.floor(), y - y.floor(), z - z.floor());
        let (u, v, w) = (fade(xf), fade(yf), fade(zf));
        let p = &self.perm;
        let a = p[xi] as usize + yi;
        let aa = p[a] as usize + zi;
        let ab = p[a + 1] as usize + zi;
        let b = p[xi + 1] as usize + yi;
        let ba = p[b] as usize + zi;
        let bb = p[b + 1] as usize + zi;
        lerp(
            w,
            lerp(
                v,
                lerp(u, grad3(p[aa], xf, yf, zf), grad3(p[ba], xf - 1.0, yf, zf)),
                lerp(u, grad3(p[ab], xf, yf - 1.0, zf), grad3(p[bb], xf - 1.0, yf - 1.0, zf)),
            ),
            lerp(
                v,
                lerp(
                    u,
                    grad3(p[aa + 1], xf, yf, zf - 1.0),
                    grad3(p[ba + 1], xf - 1.0, yf, zf - 1.0),
                ),
                lerp(
                    u,
                    grad3(p[ab + 1], xf, yf - 1.0, zf - 1.0),
                    grad3(p[bb + 1], xf - 1.0, yf - 1.0, zf - 1.0),
                ),
            ),
        )
    }
}

/// Фрактальный шум: сумма октав, нормированная на сумму амплитуд.
pub struct Fbm {
    layers: Vec<Perlin>,
}

impl Fbm {
    pub fn new(seed: u64, octaves: usize) -> Self {
        let layers = (0..octaves)
            .map(|i| Perlin::new(splitmix64(seed.wrapping_add(i as u64))))
            .collect();
        Self { layers }
    }

    pub fn get2(&self, x: f64, y: f64) -> f64 {
        let (mut sum, mut norm, mut amp, mut freq) = (0.0, 0.0, 1.0, 1.0);
        for layer in &self.layers {
            sum += layer.get2(x * freq, y * freq) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    pub fn get3(&self, x: f64, y: f64, z: f64) -> f64 {
        let (mut sum, mut norm, mut amp, mut freq) = (0.0, 0.0, 1.0, 1.0);
        for layer in &self.layers {
            sum += layer.get3(x * freq, y * freq, z * freq) * amp;
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perlin_is_bounded_and_deterministic() {
        let a = Perlin::new(5);
        let b = Perlin::new(5);
        for i in 0..5000 {
            let (x, y, z) = (i as f64 * 0.37 - 900.0, i as f64 * 0.11, i as f64 * 0.23 + 7.0);
            assert!(a.get2(x, y).abs() <= 1.05);
            assert!(a.get3(x, y, z).abs() <= 1.3);
            assert_eq!(a.get2(x, y), b.get2(x, y));
        }
    }

    #[test]
    fn hash_is_stable() {
        assert_eq!(hash3(1, 2, 3, 4), hash3(1, 2, 3, 4));
        assert_ne!(hash3(1, 2, 3, 4), hash3(1, 3, 2, 4));
        let u = unit(hash3(9, -5, 100, 77));
        assert!((0.0..1.0).contains(&u));
    }
}
