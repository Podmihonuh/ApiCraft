//! Биомы и их оттенки (трава, листва, вода). Оттенки множатся на серые текстуры в мешере.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Biome {
    Ocean,
    Beach,
    #[default]
    Plains,
    Forest,
    Desert,
    SnowyPlains,
    StonyPeaks,
}

impl Biome {
    pub fn grass_tint(self) -> [u8; 3] {
        match self {
            Biome::Plains | Biome::Beach => [145, 189, 89],
            Biome::Forest => [121, 192, 90],
            Biome::Desert => [191, 183, 85],
            Biome::Ocean => [142, 185, 113],
            Biome::SnowyPlains => [128, 180, 151],
            Biome::StonyPeaks => [138, 182, 137],
        }
    }

    pub fn foliage_tint(self) -> [u8; 3] {
        match self {
            Biome::Plains | Biome::Beach => [119, 171, 47],
            Biome::Forest => [89, 174, 48],
            Biome::Desert => [174, 164, 42],
            Biome::Ocean => [113, 167, 77],
            Biome::SnowyPlains => [96, 161, 123],
            Biome::StonyPeaks => [104, 163, 101],
        }
    }

    pub fn water_tint(self) -> [u8; 3] {
        match self {
            Biome::SnowyPlains => [61, 87, 214],
            _ => [63, 118, 228],
        }
    }
}
