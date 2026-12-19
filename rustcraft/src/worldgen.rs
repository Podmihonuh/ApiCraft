//! Генерация Overworld. Рамки как в 1.20.1: высота -64..320, уровень моря 63,
//! бедрок -64..-60, глубинный сланец ниже y=0 (градиент 0..8), пещеры, деревья.
//!
//! ВАЖНО: это упрощённая модель (карта высот + шум биомов + 3D-шум пещер), а не
//! побитовая копия ванильного «multi-noise router». Совпадение с сидами оригинала
//! не обещается — это отдельный большой этап.

use crate::block::BlockId;
use crate::chunk::{Chunk, ChunkPos, MAX_Y, MIN_Y};
use crate::noise::{hash3, unit, Fbm, Perlin};

pub const SEA_LEVEL: i32 = 63;

pub use crate::biome::Biome;

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub height: i32,
    pub biome: Biome,
    gravel: bool,
}

impl Column {
    /// (верхний блок, подповерхностный блок, толщина подповерхностного слоя)
    fn surface(&self) -> (BlockId, BlockId, i32) {
        match self.biome {
            Biome::Plains | Biome::Forest => (BlockId::GRASS_BLOCK, BlockId::DIRT, 3),
            Biome::Desert => (BlockId::SAND, BlockId::SANDSTONE, 5),
            Biome::Beach => (BlockId::SAND, BlockId::SAND, 3),
            Biome::Ocean => {
                let b = if self.gravel { BlockId::GRAVEL } else { BlockId::SAND };
                (b, b, 3)
            }
            Biome::SnowyPlains => (BlockId::SNOW_BLOCK, BlockId::DIRT, 3),
            Biome::StonyPeaks => {
                let top = if self.height >= 135 { BlockId::SNOW_BLOCK } else { BlockId::STONE };
                (top, BlockId::STONE, 3)
            }
        }
    }
}

/// Кусочно-линейная зависимость базовой высоты от «континентальности» (-1..1).
const SPLINE: [(f64, f64); 6] =
    [(-1.0, 28.0), (-0.35, 44.0), (-0.1, 60.0), (0.05, 66.0), (0.45, 80.0), (1.0, 150.0)];

fn spline(c: f64) -> f64 {
    for w in SPLINE.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if c <= x1 {
            let t = ((c - x0) / (x1 - x0)).clamp(0.0, 1.0);
            return y0 + (y1 - y0) * t;
        }
    }
    SPLINE[SPLINE.len() - 1].1
}

const TREE_SALT: u64 = 0x7265_6573;
const MAX_TREE_CHANCE: f64 = 0.02;

pub struct WorldGen {
    seed: u64,
    continent: Fbm,
    hills: Fbm,
    temperature: Fbm,
    humidity: Fbm,
    cheese: Fbm,
    tunnel_a: Perlin,
    tunnel_b: Perlin,
    patches: Perlin,
}

impl WorldGen {
    pub fn new(seed: u64) -> Self {
        let s = |n: u64| seed.wrapping_mul(31).wrapping_add(n);
        Self {
            seed,
            continent: Fbm::new(s(1), 4),
            hills: Fbm::new(s(2), 4),
            temperature: Fbm::new(s(3), 3),
            humidity: Fbm::new(s(4), 3),
            cheese: Fbm::new(s(5), 2),
            tunnel_a: Perlin::new(s(6)),
            tunnel_b: Perlin::new(s(7)),
            patches: Perlin::new(s(8)),
        }
    }

    /// Высота поверхности и биом для вертикальной колонки (x, z).
    pub fn column(&self, x: i32, z: i32) -> Column {
        let (xf, zf) = (x as f64, z as f64);
        let c = (self.continent.get2(xf * 0.0015, zf * 0.0015) * 2.0).clamp(-1.0, 1.0);
        let hills = self.hills.get2(xf * 0.010, zf * 0.010);
        let inland = ((c + 0.1) / 1.1).clamp(0.0, 1.0);
        let height = (spline(c) + hills * (3.0 + 16.0 * inland)).round() as i32;
        let height = height.clamp(MIN_Y + 8, MAX_Y - 8);

        let temp = (self.temperature.get2(xf * 0.0012, zf * 0.0012) * 2.5).clamp(-1.0, 1.0);
        let humid = (self.humidity.get2(xf * 0.0012 + 500.0, zf * 0.0012) * 2.5).clamp(-1.0, 1.0);

        let biome = if height < SEA_LEVEL - 1 {
            Biome::Ocean
        } else if height <= SEA_LEVEL + 2 {
            Biome::Beach
        } else if height > 105 {
            Biome::StonyPeaks
        } else if temp > 0.3 && humid < 0.0 {
            Biome::Desert
        } else if temp < -0.4 {
            Biome::SnowyPlains
        } else if humid > 0.15 {
            Biome::Forest
        } else {
            Biome::Plains
        };

        let gravel = self.patches.get2(xf * 0.05, zf * 0.05) > 0.15;
        Column { height, biome, gravel }
    }

    /// Пещеры: «сырные» полости (низкочастотный 3D-шум) + «спагетти»-туннели.
    /// Константы порогов — главное место для тюнинга плотности пещер.
    fn is_cave(&self, x: i32, y: i32, z: i32) -> bool {
        let (xf, yf, zf) = (x as f64, y as f64, z as f64);
        if self.cheese.get3(xf * 0.012, yf * 0.020, zf * 0.012) > 0.38 {
            return true;
        }
        let a = self.tunnel_a.get3(xf * 0.020, yf * 0.030, zf * 0.020).abs();
        if a >= 0.06 {
            return false;
        }
        let b = self.tunnel_b.get3(xf * 0.020 + 100.0, yf * 0.030, zf * 0.020).abs();
        b < 0.06
    }

    fn block_at(&self, col: &Column, x: i32, y: i32, z: i32) -> BlockId {
        if y > col.height {
            return if y <= SEA_LEVEL { BlockId::WATER } else { BlockId::AIR };
        }

        // Бедрок: y=-64 всегда, дальше вероятность падает до -60 (как в 1.18+).
        let chance = (-59 - y) as f64 / 5.0;
        if chance > 0.0 && unit(hash3(self.seed, x, y, z)) < chance {
            return BlockId::BEDROCK;
        }

        let depth = col.height - y;
        if depth > 5 && y > MIN_Y + 4 && self.is_cave(x, y, z) {
            return if y <= -55 { BlockId::LAVA } else { BlockId::AIR };
        }

        let (top, sub, sub_depth) = col.surface();
        if depth == 0 {
            return top;
        }
        if depth <= sub_depth {
            return sub;
        }

        // Глубинный сланец: полностью ниже 0, градиент между 0 и 8.
        if y < 0 {
            BlockId::DEEPSLATE
        } else if y < 8 && unit(hash3(self.seed ^ 0xD5, x, y, z)) < (8 - y) as f64 / 8.0 {
            BlockId::DEEPSLATE
        } else {
            BlockId::STONE
        }
    }

    pub fn generate(&self, pos: ChunkPos) -> Chunk {
        let mut chunk = Chunk::new(pos);
        let (ox, oz) = (pos.x * 16, pos.z * 16);

        for lx in 0..16usize {
            for lz in 0..16usize {
                let (x, z) = (ox + lx as i32, oz + lz as i32);
                let col = self.column(x, z);
                chunk.set_biome(lx, lz, col.biome);
                let top = col.height.max(SEA_LEVEL);
                for y in MIN_Y..=top {
                    let block = self.block_at(&col, x, y, z);
                    if !block.is_air() {
                        chunk.set(lx, y, lz, block);
                    }
                }
            }
        }

        self.place_trees(&mut chunk);
        chunk
    }

    /// Дерево определяется только координатами корня (хеш), поэтому крона,
    /// пересекающая границу чанка, получается одинаковой с обеих сторон.
    fn place_trees(&self, chunk: &mut Chunk) {
        let (ox, oz) = (chunk.pos.x * 16, chunk.pos.z * 16);
        for x in (ox - 2)..(ox + 18) {
            for z in (oz - 2)..(oz + 18) {
                let h = hash3(self.seed ^ TREE_SALT, x, 0, z);
                let r = unit(h);
                if r >= MAX_TREE_CHANCE {
                    continue;
                }
                let col = self.column(x, z);
                let chance = match col.biome {
                    Biome::Forest => 0.02,
                    Biome::Plains => 0.002,
                    _ => 0.0,
                };
                if r >= chance || col.height <= SEA_LEVEL {
                    continue;
                }

                let trunk = 4 + ((h >> 40) % 3) as i32;
                let (lx, lz) = (x - ox, z - oz);
                for dy in 1..=trunk {
                    put(chunk, lx, col.height + dy, lz, BlockId::OAK_LOG, true);
                }
                for dy in (trunk - 2)..=(trunk + 1) {
                    let rad: i32 = if dy >= trunk { 1 } else { 2 };
                    for dx in -rad..=rad {
                        for dz in -rad..=rad {
                            let corner = dx.abs() == rad && dz.abs() == rad;
                            if corner && (dy == trunk + 1 || (h >> ((dx + dz + dy + 8) as u32 & 31)) & 1 == 1) {
                                continue;
                            }
                            put(chunk, lx + dx, col.height + dy, lz + dz, BlockId::OAK_LEAVES, false);
                        }
                    }
                }
            }
        }
    }
}

fn put(chunk: &mut Chunk, lx: i32, y: i32, lz: i32, block: BlockId, overwrite: bool) {
    if !(0..16).contains(&lx) || !(0..16).contains(&lz) || !(MIN_Y..MAX_Y).contains(&y) {
        return;
    }
    let (x, z) = (lx as usize, lz as usize);
    if overwrite || chunk.get(x, y, z).is_air() {
        chunk.set(x, y, z, block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let a = WorldGen::new(42).generate(ChunkPos::new(3, -2));
        let b = WorldGen::new(42).generate(ChunkPos::new(3, -2));
        for x in 0..16 {
            for z in 0..16 {
                for y in MIN_Y..MAX_Y {
                    assert_eq!(a.get(x, y, z), b.get(x, y, z));
                }
            }
        }
    }

    #[test]
    fn bedrock_floor_and_empty_sky() {
        let c = WorldGen::new(7).generate(ChunkPos::new(0, 0));
        for x in 0..16 {
            for z in 0..16 {
                assert_eq!(c.get(x, MIN_Y, z), BlockId::BEDROCK);
                assert!(c.get(x, MAX_Y - 1, z).is_air());
            }
        }
    }

    #[test]
    fn oceans_are_filled_to_sea_level() {
        let g = WorldGen::new(1);
        let mut found = false;
        for x in (0..40_000).step_by(37) {
            if g.column(x, 0).height < SEA_LEVEL - 2 {
                let pos = ChunkPos::from_block(x, 0);
                let chunk = g.generate(pos);
                let lx = x.rem_euclid(16) as usize;
                assert_eq!(chunk.get(lx, SEA_LEVEL, 0), BlockId::WATER);
                found = true;
                break;
            }
        }
        assert!(found, "в тестовой области не нашлось океана");
    }
}
