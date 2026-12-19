//! Ядро игры БЕЗ зависимости от движка: блоки, чанки, шум, генерация, меширование.
//! Его же позже переиспользует выделенный сервер (`rustcraft-server`).

pub mod biome;
pub mod block;
pub mod chunk;
pub mod mesher;
pub mod noise;
pub mod physics;
pub mod textures;
pub mod worldgen;
