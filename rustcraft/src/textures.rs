//! Процедурный текстурный атлас 128×128 (плитки 16×16). Все текстуры генерируются кодом —
//! оригинальные ассеты Mojang в проект не входят. Позже их можно заменить на ресурспак.
//! Трава, листва и вода рисуются серыми и красятся оттенком биома (см. `biome.rs`).

use crate::block::BlockId;
use crate::noise::{hash3, unit};

pub const TILE_SIZE: usize = 16;
pub const ATLAS_TILES: usize = 8; // 8×8 плиток
pub const ATLAS_SIZE: usize = TILE_SIZE * ATLAS_TILES;
pub const TILE_COUNT: u8 = 15;

pub mod tile {
    pub const STONE: u8 = 0;
    pub const DIRT: u8 = 1;
    pub const GRASS_TOP: u8 = 2;
    pub const GRASS_SIDE: u8 = 3;
    pub const SAND: u8 = 4;
    pub const SANDSTONE: u8 = 5;
    pub const GRAVEL: u8 = 6;
    pub const BEDROCK: u8 = 7;
    pub const DEEPSLATE: u8 = 8;
    pub const WATER: u8 = 9;
    pub const LAVA: u8 = 10;
    pub const SNOW: u8 = 11;
    pub const LOG_SIDE: u8 = 12;
    pub const LOG_TOP: u8 = 13;
    pub const LEAVES: u8 = 14;
}

/// Плитка для грани блока. Порядок граней как в мешере: 0 = верх, 1 = низ, 2..5 = бока.
pub fn tile_for(block: BlockId, face: usize) -> u8 {
    match block {
        BlockId::GRASS_BLOCK => match face {
            0 => tile::GRASS_TOP,
            1 => tile::DIRT,
            _ => tile::GRASS_SIDE,
        },
        BlockId::OAK_LOG => {
            if face < 2 {
                tile::LOG_TOP
            } else {
                tile::LOG_SIDE
            }
        }
        BlockId::DIRT => tile::DIRT,
        BlockId::SAND => tile::SAND,
        BlockId::SANDSTONE => tile::SANDSTONE,
        BlockId::GRAVEL => tile::GRAVEL,
        BlockId::BEDROCK => tile::BEDROCK,
        BlockId::DEEPSLATE => tile::DEEPSLATE,
        BlockId::WATER => tile::WATER,
        BlockId::LAVA => tile::LAVA,
        BlockId::SNOW_BLOCK => tile::SNOW,
        BlockId::OAK_LEAVES => tile::LEAVES,
        _ => tile::STONE,
    }
}

/// Прямоугольник плитки в UV-координатах атласа: [u0, v0, u1, v1] (с отступом от краёв).
pub fn tile_uv(tile: u8) -> [f32; 4] {
    let col = (tile as usize % ATLAS_TILES) as f32;
    let row = (tile as usize / ATLAS_TILES) as f32;
    let n = ATLAS_TILES as f32;
    let eps = 0.02 / ATLAS_SIZE as f32;
    [col / n + eps, row / n + eps, (col + 1.0) / n - eps, (row + 1.0) / n - eps]
}

fn noise(t: u8, x: usize, y: usize, salt: i32) -> f32 {
    unit(hash3(0x7E57 + t as u64, x as i32, y as i32, salt)) as f32
}

fn mul(base: [u8; 3], k: f32) -> [u8; 3] {
    let f = |c: u8| (c as f32 * k).clamp(0.0, 255.0) as u8;
    [f(base[0]), f(base[1]), f(base[2])]
}

fn pixel(t: u8, x: usize, y: usize) -> [u8; 3] {
    let n = noise(t, x, y, 0);
    let c = n * 2.0 - 1.0; // -1..1
    match t {
        tile::STONE => {
            let mut k = 1.0 + c * 0.10;
            if noise(t, x, y, 1) < 0.07 {
                k *= 0.8;
            }
            mul([125, 125, 125], k)
        }
        tile::DIRT => {
            let mut k = 1.0 + c * 0.14;
            if noise(t, x, y, 1) < 0.10 {
                k *= 0.78;
            }
            mul([134, 96, 67], k)
        }
        tile::GRASS_TOP => mul([205, 205, 205], 1.0 + c * 0.10),
        tile::GRASS_SIDE => {
            let depth = 3 + (noise(t, x, 0, 2) * 2.5) as usize;
            if y < depth {
                mul([95, 159, 53], 1.0 + c * 0.10)
            } else {
                let mut k = 1.0 + c * 0.14;
                if noise(t, x, y, 1) < 0.10 {
                    k *= 0.78;
                }
                mul([134, 96, 67], k)
            }
        }
        tile::SAND => mul([219, 207, 163], 1.0 + c * 0.04),
        tile::SANDSTONE => {
            let band = if y % 4 == 0 { 0.96 } else { 1.0 };
            mul([216, 203, 155], band * (1.0 + c * 0.03))
        }
        tile::GRAVEL => {
            let mut k = 1.0 + c * 0.18;
            if noise(t, x / 2, y / 2, 1) < 0.3 {
                k *= 0.85;
            }
            mul([131, 127, 126], k)
        }
        tile::BEDROCK => mul([75, 75, 75], 1.0 + c * 0.4),
        tile::DEEPSLATE => {
            let band = if y % 4 < 2 { 1.0 } else { 0.93 };
            mul([82, 82, 86], band * (1.0 + c * 0.08))
        }
        tile::WATER => mul([210, 210, 210], 1.0 + c * 0.04),
        tile::LAVA => {
            let k = 0.75 + n * 0.5;
            [
                (255.0 * k).min(255.0) as u8,
                (110.0 * k).min(255.0) as u8,
                (20.0 * k).min(255.0) as u8,
            ]
        }
        tile::SNOW => mul([245, 250, 250], 1.0 + c * 0.02),
        tile::LOG_SIDE => {
            let streak = noise(t, x, 0, 3);
            mul([102, 81, 50], 0.85 + streak * 0.3 + c * 0.05)
        }
        tile::LOG_TOP => {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 7.0 {
                mul([102, 81, 50], 0.9 + c * 0.1)
            } else if (d as usize) % 2 == 0 {
                mul([172, 140, 86], 1.0 + c * 0.04)
            } else {
                mul([150, 120, 72], 1.0 + c * 0.04)
            }
        }
        tile::LEAVES => {
            let mut k = 1.0 + c * 0.12;
            if noise(t, x, y, 1) < 0.22 {
                k *= 0.65;
            }
            mul([200, 200, 200], k)
        }
        _ => [255, 0, 255],
    }
}

/// RGBA8 (sRGB) данные атласа, ATLAS_SIZE × ATLAS_SIZE.
pub fn generate_atlas() -> Vec<u8> {
    let mut data = vec![0u8; ATLAS_SIZE * ATLAS_SIZE * 4];
    for t in 0..TILE_COUNT {
        let ox = (t as usize % ATLAS_TILES) * TILE_SIZE;
        let oy = (t as usize / ATLAS_TILES) * TILE_SIZE;
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let rgb = pixel(t, x, y);
                let i = ((oy + y) * ATLAS_SIZE + ox + x) * 4;
                data[i..i + 3].copy_from_slice(&rgb);
                data[i + 3] = 255;
            }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_has_expected_size() {
        assert_eq!(generate_atlas().len(), ATLAS_SIZE * ATLAS_SIZE * 4);
    }

    #[test]
    fn grass_uses_three_different_tiles() {
        assert_eq!(tile_for(BlockId::GRASS_BLOCK, 0), tile::GRASS_TOP);
        assert_eq!(tile_for(BlockId::GRASS_BLOCK, 1), tile::DIRT);
        assert_eq!(tile_for(BlockId::GRASS_BLOCK, 3), tile::GRASS_SIDE);
    }

    #[test]
    fn tile_uvs_are_inside_atlas() {
        for t in 0..TILE_COUNT {
            let [u0, v0, u1, v1] = tile_uv(t);
            assert!(0.0 <= u0 && u0 < u1 && u1 <= 1.0);
            assert!(0.0 <= v0 && v0 < v1 && v1 <= 1.0);
        }
    }
}
