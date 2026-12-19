//! Чанки 16×16 по горизонтали, высота мира как в 1.20.1: y ∈ [-64, 320).
//! Хранение по секциям 16×16×16, как в оригинале; пустые секции не занимают памяти.

use crate::biome::Biome;
use crate::block::BlockId;

pub const MIN_Y: i32 = -64;
pub const MAX_Y: i32 = 320; // не включительно
pub const SECTIONS: usize = ((MAX_Y - MIN_Y) / 16) as usize; // 24

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    pub fn from_block(x: i32, z: i32) -> Self {
        Self::new(x.div_euclid(16), z.div_euclid(16))
    }

    pub fn dist_sq(self, other: Self) -> i32 {
        let (dx, dz) = (self.x - other.x, self.z - other.z);
        dx * dx + dz * dz
    }
}

type Section = Box<[BlockId; 4096]>;

#[derive(Clone)]
pub struct Chunk {
    pub pos: ChunkPos,
    sections: Vec<Option<Section>>,
    biomes: Box<[Biome; 256]>, // биом колонки (x, z); упрощение: в оригинале сетка 4×4×4
}

impl Chunk {
    pub fn new(pos: ChunkPos) -> Self {
        Self { pos, sections: (0..SECTIONS).map(|_| None).collect(), biomes: Box::new([Biome::Plains; 256]) }
    }

    /// (индекс секции, индекс внутри секции). Внутри секции: (y << 8) | (z << 4) | x.
    #[inline]
    fn locate(x: usize, y: i32, z: usize) -> Option<(usize, usize)> {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return None;
        }
        let ly = (y - MIN_Y) as usize;
        Some((ly >> 4, ((ly & 15) << 8) | (z << 4) | x))
    }

    #[inline]
    pub fn get(&self, x: usize, y: i32, z: usize) -> BlockId {
        match Self::locate(x, y, z) {
            Some((s, i)) => self.sections[s].as_ref().map_or(BlockId::AIR, |sec| sec[i]),
            None => BlockId::AIR,
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: i32, z: usize, block: BlockId) {
        if let Some((s, i)) = Self::locate(x, y, z) {
            let sec = self.sections[s].get_or_insert_with(|| Box::new([BlockId::AIR; 4096]));
            sec[i] = block;
        }
    }

    pub fn biome(&self, x: usize, z: usize) -> Biome {
        self.biomes[(z << 4) | x]
    }

    pub fn set_biome(&mut self, x: usize, z: usize, biome: Biome) {
        self.biomes[(z << 4) | x] = biome;
    }

    pub fn section(&self, s: usize) -> Option<&[BlockId; 4096]> {
        self.sections[s].as_deref()
    }

    pub fn top_y(&self, x: usize, z: usize) -> Option<i32> {
        (MIN_Y..MAX_Y).rev().find(|&y| !self.get(x, y, z).is_air())
    }
}
