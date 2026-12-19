//! Блоки. Пока минимальный набор для Overworld 1.20.1.
//! `name()` совпадает с ванильными идентификаторами — пригодится для протокола и сохранений.
//! Числовые ID внутренние; к ванильным state-ID их надо будет отображать на этапе сети.

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct BlockId(pub u16);

impl BlockId {
    pub const AIR: Self = Self(0);
    pub const STONE: Self = Self(1);
    pub const GRASS_BLOCK: Self = Self(2);
    pub const DIRT: Self = Self(3);
    pub const SAND: Self = Self(4);
    pub const SANDSTONE: Self = Self(5);
    pub const GRAVEL: Self = Self(6);
    pub const BEDROCK: Self = Self(7);
    pub const DEEPSLATE: Self = Self(8);
    pub const WATER: Self = Self(9);
    pub const LAVA: Self = Self(10);
    pub const SNOW_BLOCK: Self = Self(11);
    pub const OAK_LOG: Self = Self(12);
    pub const OAK_LEAVES: Self = Self(13);

    pub fn name(self) -> &'static str {
        match self {
            Self::STONE => "minecraft:stone",
            Self::GRASS_BLOCK => "minecraft:grass_block",
            Self::DIRT => "minecraft:dirt",
            Self::SAND => "minecraft:sand",
            Self::SANDSTONE => "minecraft:sandstone",
            Self::GRAVEL => "minecraft:gravel",
            Self::BEDROCK => "minecraft:bedrock",
            Self::DEEPSLATE => "minecraft:deepslate",
            Self::WATER => "minecraft:water",
            Self::LAVA => "minecraft:lava",
            Self::SNOW_BLOCK => "minecraft:snow_block",
            Self::OAK_LOG => "minecraft:oak_log",
            Self::OAK_LEAVES => "minecraft:oak_leaves",
            _ => "minecraft:air",
        }
    }

    #[inline]
    pub fn is_air(self) -> bool {
        self == Self::AIR
    }

    #[inline]
    pub fn is_water(self) -> bool {
        self == Self::WATER
    }

    /// Скрывает соседние грани (для отсечения невидимых граней при меширинге).
    #[inline]
    pub fn is_opaque(self) -> bool {
        !matches!(self, Self::AIR | Self::WATER)
    }

    /// Твёрдый блок: с ним сталкивается игрок и его можно выбрать лучом.
    #[inline]
    pub fn is_solid(self) -> bool {
        !matches!(self, Self::AIR | Self::WATER | Self::LAVA)
    }

    /// Блок можно заменить при установке (воздух и жидкости).
    #[inline]
    pub fn is_replaceable(self) -> bool {
        !self.is_solid()
    }

    /// Временный цвет вместо текстур (ассеты Mojang в репозиторий не кладём).
    pub fn color_srgb(self) -> [u8; 3] {
        match self {
            Self::STONE => [125, 125, 125],
            Self::GRASS_BLOCK => [95, 159, 53],
            Self::DIRT => [134, 96, 67],
            Self::SAND => [219, 207, 163],
            Self::SANDSTONE => [216, 203, 155],
            Self::GRAVEL => [131, 127, 126],
            Self::BEDROCK => [60, 60, 60],
            Self::DEEPSLATE => [80, 80, 84],
            Self::WATER => [63, 118, 228],
            Self::LAVA => [230, 100, 20],
            Self::SNOW_BLOCK => [245, 250, 250],
            Self::OAK_LOG => [102, 81, 50],
            Self::OAK_LEAVES => [60, 130, 40],
            _ => [0, 0, 0],
        }
    }
}
