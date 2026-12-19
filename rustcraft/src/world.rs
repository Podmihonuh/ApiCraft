//! Подгрузка мира вокруг игрока и редактирование блоков.
//!
//! Конвейер: диск радиуса R+1 -> генерация -> (есть все 4 соседа) -> меширование (радиус R)
//! -> спавн сущностей с мешем. Чанки дальше R+3 выгружаются, их задачи отменяются.
//! Правка блока перестраивает затронутые чанки сразу, на главном потоке (мгновенный отклик).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};

use rustcraft::block::BlockId;
use rustcraft::chunk::{Chunk, ChunkPos, MAX_Y, MIN_Y};
use rustcraft::mesher::{self, ChunkMeshes, MeshBuffers, Neighborhood};
use rustcraft::physics::BlockSource;
use rustcraft::textures::{generate_atlas, ATLAS_SIZE};
use rustcraft::worldgen::WorldGen;

use crate::player::Player;

const MAX_GEN_TASKS: usize = 8;
const MAX_MESH_TASKS: usize = 8;

#[derive(Resource, Clone, Copy)]
pub struct Settings {
    pub seed: u64,
    pub render_distance: i32,
}

/// Запрос на изменение блока (ломание/установка).
#[derive(Event)]
pub struct BlockEdit {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: BlockId,
}

#[derive(Resource)]
struct ChunkMaterials {
    opaque: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
}

#[derive(Resource)]
pub struct VoxelWorld {
    generator: Arc<WorldGen>,
    chunks: HashMap<ChunkPos, Arc<Chunk>>,
    generating: HashMap<ChunkPos, Task<Arc<Chunk>>>,
    meshing: HashMap<ChunkPos, Task<ChunkMeshes>>,
    rendered: HashMap<ChunkPos, Vec<Entity>>,
}

impl VoxelWorld {
    fn new(seed: u64) -> Self {
        Self {
            generator: Arc::new(WorldGen::new(seed)),
            chunks: HashMap::new(),
            generating: HashMap::new(),
            meshing: HashMap::new(),
            rendered: HashMap::new(),
        }
    }

    /// (загружено, на экране, задач в работе)
    pub fn stats(&self) -> (usize, usize, usize) {
        (self.chunks.len(), self.rendered.len(), self.generating.len() + self.meshing.len())
    }

    pub fn is_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Arc<Chunk>> {
        self.chunks.get(&pos)
    }

    fn neighborhood(&self, pos: ChunkPos) -> Option<Neighborhood> {
        let get = |dx: i32, dz: i32| self.chunks.get(&ChunkPos::new(pos.x + dx, pos.z + dz)).cloned();
        Some(Neighborhood {
            center: get(0, 0)?,
            west: get(-1, 0)?,
            east: get(1, 0)?,
            north: get(0, -1)?,
            south: get(0, 1)?,
        })
    }

    /// Меняет блок. Возвращает чанки, которые нужно перестроить (сам чанк и соседи на границе).
    fn set_block(&mut self, x: i32, y: i32, z: i32, block: BlockId) -> Vec<ChunkPos> {
        if !(MIN_Y..MAX_Y).contains(&y) {
            return Vec::new();
        }
        let pos = ChunkPos::from_block(x, z);
        let Some(chunk) = self.chunks.get_mut(&pos) else { return Vec::new() };
        let (lx, lz) = (x.rem_euclid(16) as usize, z.rem_euclid(16) as usize);
        if chunk.get(lx, y, lz) == block {
            return Vec::new();
        }
        // Копирование при записи: безопасно, даже если чанк сейчас читает фоновая задача.
        Arc::make_mut(chunk).set(lx, y, lz, block);

        let mut dirty = vec![pos];
        if lx == 0 {
            dirty.push(ChunkPos::new(pos.x - 1, pos.z));
        }
        if lx == 15 {
            dirty.push(ChunkPos::new(pos.x + 1, pos.z));
        }
        if lz == 0 {
            dirty.push(ChunkPos::new(pos.x, pos.z - 1));
        }
        if lz == 15 {
            dirty.push(ChunkPos::new(pos.x, pos.z + 1));
        }
        dirty
    }
}

/// Для физики и лучей: незагруженный чанк = воздух (физика игрока при этом ставится на паузу).
impl BlockSource for VoxelWorld {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        match self.chunks.get(&ChunkPos::from_block(x, z)) {
            Some(c) => c.get(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize),
            None => BlockId::AIR,
        }
    }
}

pub struct WorldPlugin(pub Settings);

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0)
            .insert_resource(VoxelWorld::new(self.0.seed))
            .add_event::<BlockEdit>()
            .add_systems(Startup, setup_materials)
            .add_systems(
                Update,
                (
                    unload_chunks,
                    request_generation,
                    poll_generation,
                    request_meshing,
                    poll_meshing,
                    apply_edits,
                )
                    .chain(),
            );
    }
}

fn setup_materials(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    // Процедурный атлас; фильтр «ближайший» задаётся в main.rs (ImagePlugin::default_nearest).
    let atlas = images.add(Image::new(
        Extent3d { width: ATLAS_SIZE as u32, height: ATLAS_SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        generate_atlas(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));

    // Unlit: освещение «запечено» в цвет вершин (яркость граней, AO, оттенок биома).
    let opaque = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(atlas.clone()),
        unlit: true,
        ..default()
    });
    let water = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(atlas),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(ChunkMaterials { opaque, water });
}

fn player_chunk(q: &Query<&Transform, With<Player>>) -> Option<ChunkPos> {
    let tf = q.get_single().ok()?;
    Some(ChunkPos::from_block(tf.translation.x.floor() as i32, tf.translation.z.floor() as i32))
}

/// Все чанки в круге радиуса r, ближние первыми.
fn disc(center: ChunkPos, r: i32) -> Vec<ChunkPos> {
    let mut v = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            if dx * dx + dz * dz <= r * r {
                v.push(ChunkPos::new(center.x + dx, center.z + dz));
            }
        }
    }
    v.sort_by_key(|p| p.dist_sq(center));
    v
}

fn unload_chunks(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    settings: Res<Settings>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(center) = player_chunk(&player) else { return };
    let world = &mut *world;
    let limit = (settings.render_distance + 3).pow(2);
    let far = |p: &ChunkPos| p.dist_sq(center) > limit;

    world.chunks.retain(|p, _| !far(p));
    world.generating.retain(|p, _| !far(p)); // drop(Task) отменяет задачу
    world.meshing.retain(|p, _| !far(p));
    world.rendered.retain(|p, entities| {
        if far(p) {
            for e in entities.iter() {
                commands.entity(*e).despawn();
            }
            false
        } else {
            true
        }
    });
}

fn request_generation(
    mut world: ResMut<VoxelWorld>,
    settings: Res<Settings>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(center) = player_chunk(&player) else { return };
    let world = &mut *world;
    let pool = AsyncComputeTaskPool::get();

    for pos in disc(center, settings.render_distance + 1) {
        if world.generating.len() >= MAX_GEN_TASKS {
            break;
        }
        if world.chunks.contains_key(&pos) || world.generating.contains_key(&pos) {
            continue;
        }
        let generator = Arc::clone(&world.generator);
        let task = pool.spawn(async move { Arc::new(generator.generate(pos)) });
        world.generating.insert(pos, task);
    }
}

fn poll_generation(mut world: ResMut<VoxelWorld>) {
    let world = &mut *world;
    let mut done = Vec::new();
    for (pos, task) in world.generating.iter_mut() {
        if let Some(chunk) = block_on(future::poll_once(task)) {
            done.push((*pos, chunk));
        }
    }
    for (pos, chunk) in done {
        world.generating.remove(&pos);
        world.chunks.insert(pos, chunk);
    }
}

fn request_meshing(
    mut world: ResMut<VoxelWorld>,
    settings: Res<Settings>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(center) = player_chunk(&player) else { return };
    let world = &mut *world;
    let pool = AsyncComputeTaskPool::get();

    for pos in disc(center, settings.render_distance) {
        if world.meshing.len() >= MAX_MESH_TASKS {
            break;
        }
        if world.rendered.contains_key(&pos) || world.meshing.contains_key(&pos) {
            continue;
        }
        let Some(hood) = world.neighborhood(pos) else { continue };
        let task = pool.spawn(async move { mesher::build(&hood) });
        world.meshing.insert(pos, task);
    }
}

fn to_mesh(b: MeshBuffers) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.colors);
    mesh.insert_indices(Indices::U32(b.indices));
    mesh
}

fn spawn_chunk_entities(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &ChunkMaterials,
    pos: ChunkPos,
    result: ChunkMeshes,
) -> Vec<Entity> {
    let origin = Transform::from_xyz((pos.x * 16) as f32, 0.0, (pos.z * 16) as f32);
    let mut entities = Vec::new();
    if !result.opaque.is_empty() {
        let id = commands
            .spawn((Mesh3d(meshes.add(to_mesh(result.opaque))), MeshMaterial3d(materials.opaque.clone()), origin))
            .id();
        entities.push(id);
    }
    if !result.water.is_empty() {
        let id = commands
            .spawn((Mesh3d(meshes.add(to_mesh(result.water))), MeshMaterial3d(materials.water.clone()), origin))
            .id();
        entities.push(id);
    }
    entities
}

fn poll_meshing(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Option<Res<ChunkMaterials>>,
) {
    let Some(materials) = materials else { return };
    let world = &mut *world;

    let mut done = Vec::new();
    for (pos, task) in world.meshing.iter_mut() {
        if let Some(result) = block_on(future::poll_once(task)) {
            done.push((*pos, result));
        }
    }

    for (pos, result) in done {
        world.meshing.remove(&pos);
        if !world.chunks.contains_key(&pos) {
            continue; // чанк успели выгрузить
        }
        let entities = spawn_chunk_entities(&mut commands, &mut meshes, &materials, pos, result);
        world.rendered.insert(pos, entities);
    }
}

/// Немедленная перестройка чанка (после правки блока): старый меш заменяется в том же кадре.
fn remesh_now(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &ChunkMaterials,
    world: &mut VoxelWorld,
    pos: ChunkPos,
) {
    if !world.chunks.contains_key(&pos) {
        return;
    }
    world.meshing.remove(&pos); // устаревшую фоновую задачу отменяем
    let Some(hood) = world.neighborhood(pos) else { return };
    let result = mesher::build(&hood);
    drop(hood);

    if let Some(old) = world.rendered.remove(&pos) {
        for e in old {
            commands.entity(e).despawn();
        }
    }
    let entities = spawn_chunk_entities(commands, meshes, materials, pos, result);
    world.rendered.insert(pos, entities);
}

fn apply_edits(
    mut events: EventReader<BlockEdit>,
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Option<Res<ChunkMaterials>>,
) {
    let Some(materials) = materials else { return };
    let world = &mut *world;

    let mut dirty: Vec<ChunkPos> = Vec::new();
    for ev in events.read() {
        for pos in world.set_block(ev.x, ev.y, ev.z, ev.block) {
            if !dirty.contains(&pos) {
                dirty.push(pos);
            }
        }
    }
    for pos in dirty {
        remesh_now(&mut commands, &mut meshes, &materials, world, pos);
    }
}
