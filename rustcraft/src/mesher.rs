//! Меширование чанка: отсечение невидимых граней, текстурные координаты атласа,
//! затенение углов (AO) и оттенки биомов. Без зависимости от движка.
//! Возвращает «сырые» буферы; в `Mesh` Bevy их превращает `world.rs`.

use std::sync::Arc;

use crate::biome::Biome;
use crate::block::BlockId;
use crate::chunk::{Chunk, MAX_Y, MIN_Y, SECTIONS};
use crate::textures::{tile_for, tile_uv};

#[derive(Default)]
pub struct MeshBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl MeshBuffers {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

pub struct ChunkMeshes {
    pub opaque: MeshBuffers,
    pub water: MeshBuffers,
}

/// Центральный чанк и 4 соседа — нужны, чтобы не рисовать грани на стыках.
pub struct Neighborhood {
    pub center: Arc<Chunk>,
    pub west: Arc<Chunk>,  // x - 1
    pub east: Arc<Chunk>,  // x + 1
    pub north: Arc<Chunk>, // z - 1
    pub south: Arc<Chunk>, // z + 1
}

impl Neighborhood {
    /// Блок по локальным координатам центрального чанка; x, z допускаются в -1..=16.
    /// Диагональные чанки не загружены в окрестность — там считается воздух.
    pub fn get(&self, x: i32, y: i32, z: i32) -> BlockId {
        if y < MIN_Y {
            return BlockId::BEDROCK;
        }
        if y >= MAX_Y {
            return BlockId::AIR;
        }
        let chunk = match (x, z) {
            (0..=15, 0..=15) => &self.center,
            (-1, 0..=15) => &self.west,
            (16, 0..=15) => &self.east,
            (0..=15, -1) => &self.north,
            (0..=15, 16) => &self.south,
            _ => return BlockId::AIR,
        };
        chunk.get(x.rem_euclid(16) as usize, y, z.rem_euclid(16) as usize)
    }
}

struct Face {
    normal: [i32; 3],
    verts: [[f32; 3]; 4], // против часовой стрелки, если смотреть снаружи
    shade: f32,           // яркость грани, как в Minecraft
}

/// Порядок граней важен: 0 = верх, 1 = низ (его знает `textures::tile_for`).
static FACES: [Face; 6] = [
    Face { normal: [0, 1, 0], verts: [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]], shade: 1.0 },
    Face { normal: [0, -1, 0], verts: [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]], shade: 0.5 },
    Face { normal: [1, 0, 0], verts: [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]], shade: 0.6 },
    Face { normal: [-1, 0, 0], verts: [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]], shade: 0.6 },
    Face { normal: [0, 0, 1], verts: [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]], shade: 0.8 },
    Face { normal: [0, 0, -1], verts: [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]], shade: 0.8 },
];

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Оттенок × яркость -> линейный цвет вершины (текстура умножается на него в шейдере).
fn lin(c: u8, k: f32) -> f32 {
    srgb_to_linear((c as f32 / 255.0 * k).min(1.0))
}

fn tint_of(block: BlockId, face: usize, biome: Biome) -> [u8; 3] {
    match block {
        BlockId::GRASS_BLOCK if face == 0 => biome.grass_tint(),
        BlockId::OAK_LEAVES => biome.foliage_tint(),
        BlockId::WATER => biome.water_tint(),
        _ => [255, 255, 255],
    }
}

/// Затенение угла (ambient occlusion): 3 соседа с внешней стороны грани.
fn vertex_ao(n: &Neighborhood, cell: [i32; 3], face: &Face, k: usize) -> f32 {
    let mut t = [0usize; 2];
    let mut count = 0;
    for axis in 0..3 {
        if face.normal[axis] == 0 {
            t[count] = axis;
            count += 1;
        }
    }
    let v = face.verts[k];
    let s1 = if v[t[0]] > 0.5 { 1 } else { -1 };
    let s2 = if v[t[1]] > 0.5 { 1 } else { -1 };
    let base = [cell[0] + face.normal[0], cell[1] + face.normal[1], cell[2] + face.normal[2]];
    let at = |d1: i32, d2: i32| {
        let mut p = base;
        p[t[0]] += d1;
        p[t[1]] += d2;
        n.get(p[0], p[1], p[2]).is_opaque()
    };
    let (a, b, c) = (at(s1, 0), at(0, s2), at(s1, s2));
    let level = if a && b { 0 } else { 3 - (a as usize + b as usize + c as usize) };
    [0.5, 0.7, 0.85, 1.0][level]
}

/// UV внутри плитки (0..1): на боках текстура стоит «вертикально».
fn face_uv(face: &Face, v: &[f32; 3]) -> (f32, f32) {
    if face.normal[0] != 0 {
        (v[2], 1.0 - v[1])
    } else if face.normal[2] != 0 {
        (v[0], 1.0 - v[1])
    } else {
        (v[0], v[2])
    }
}

fn push_face(
    buf: &mut MeshBuffers,
    origin: [f32; 3],
    face: &Face,
    uv_rect: [f32; 4],
    colors: [[f32; 4]; 4],
    ao: [f32; 4],
    lower_top: bool,
) {
    let base = buf.positions.len() as u32;
    let normal = [face.normal[0] as f32, face.normal[1] as f32, face.normal[2] as f32];
    for (k, v) in face.verts.iter().enumerate() {
        let mut p = [origin[0] + v[0], origin[1] + v[1], origin[2] + v[2]];
        if lower_top && v[1] > 0.5 {
            p[1] -= 0.125; // поверхность воды на 14/16 высоты
        }
        let (lu, lv) = face_uv(face, v);
        buf.positions.push(p);
        buf.normals.push(normal);
        buf.uvs.push([
            uv_rect[0] + lu * (uv_rect[2] - uv_rect[0]),
            uv_rect[1] + lv * (uv_rect[3] - uv_rect[1]),
        ]);
        buf.colors.push(colors[k]);
    }
    // Диагональ выбираем по AO, чтобы градиент не «ломался» на перекошенных квадах.
    if ao[1] + ao[3] > ao[0] + ao[2] {
        buf.indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
    } else {
        buf.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Вершины чанка заданы в локальных x/z (0..16) и мировом y — объект ставится в (chunk.x*16, 0, chunk.z*16).
pub fn build(n: &Neighborhood) -> ChunkMeshes {
    let mut opaque = MeshBuffers::default();
    let mut water = MeshBuffers::default();

    for s in 0..SECTIONS {
        let Some(section) = n.center.section(s) else { continue };
        let base_y = MIN_Y + (s as i32) * 16;

        for ly in 0..16usize {
            for z in 0..16usize {
                for x in 0..16usize {
                    let block = section[(ly << 8) | (z << 4) | x];
                    if block.is_air() {
                        continue;
                    }
                    let (bx, by, bz) = (x as i32, base_y + ly as i32, z as i32);
                    let is_water = block.is_water();
                    let biome = n.center.biome(x, z);
                    let alpha = if is_water { 0.65 } else { 1.0 };
                    let lower_top = is_water && !n.get(bx, by + 1, bz).is_water();
                    let buf = if is_water { &mut water } else { &mut opaque };

                    for (fi, face) in FACES.iter().enumerate() {
                        let [nx, ny, nz] = face.normal;
                        let neighbor = n.get(bx + nx, by + ny, bz + nz);
                        let visible = if is_water {
                            !neighbor.is_opaque() && !neighbor.is_water()
                        } else {
                            !neighbor.is_opaque()
                        };
                        if !visible {
                            continue;
                        }

                        let tint = tint_of(block, fi, biome);
                        let mut ao = [1.0f32; 4];
                        if !is_water {
                            for k in 0..4 {
                                ao[k] = vertex_ao(n, [bx, by, bz], face, k);
                            }
                        }
                        let mut colors = [[0.0f32; 4]; 4];
                        for k in 0..4 {
                            let m = face.shade * ao[k];
                            colors[k] = [lin(tint[0], m), lin(tint[1], m), lin(tint[2], m), alpha];
                        }
                        let uv = tile_uv(tile_for(block, fi));
                        push_face(buf, [bx as f32, by as f32, bz as f32], face, uv, colors, ao, lower_top);
                    }
                }
            }
        }
    }

    ChunkMeshes { opaque, water }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::ChunkPos;

    fn flat(pos: ChunkPos) -> Arc<Chunk> {
        let mut c = Chunk::new(pos);
        for y in MIN_Y..0 {
            for x in 0..16 {
                for z in 0..16 {
                    c.set(x, y, z, BlockId::STONE);
                }
            }
        }
        Arc::new(c)
    }

    fn hood(center: Chunk, fill: impl Fn(ChunkPos) -> Arc<Chunk>) -> Neighborhood {
        let p = center.pos;
        Neighborhood {
            center: Arc::new(center),
            west: fill(ChunkPos::new(p.x - 1, p.z)),
            east: fill(ChunkPos::new(p.x + 1, p.z)),
            north: fill(ChunkPos::new(p.x, p.z - 1)),
            south: fill(ChunkPos::new(p.x, p.z + 1)),
        }
    }

    #[test]
    fn flat_world_has_only_top_faces() {
        let mut center = Chunk::new(ChunkPos::new(0, 0));
        for y in MIN_Y..0 {
            for x in 0..16 {
                for z in 0..16 {
                    center.set(x, y, z, BlockId::STONE);
                }
            }
        }
        let m = build(&hood(center, flat));
        assert_eq!(m.opaque.positions.len(), 256 * 4);
        assert_eq!(m.opaque.uvs.len(), m.opaque.positions.len());
        assert_eq!(m.opaque.colors.len(), m.opaque.positions.len());
        assert!(m.water.is_empty());
    }

    #[test]
    fn winding_matches_normals() {
        let mut center = Chunk::new(ChunkPos::new(0, 0));
        center.set(5, 10, 5, BlockId::STONE);
        center.set(6, 10, 5, BlockId::STONE); // сосед создаёт разные AO и разные диагонали
        let m = build(&hood(center, |p| Arc::new(Chunk::new(p))));
        assert_eq!(m.opaque.positions.len(), 10 * 4);

        let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        for tri in m.opaque.indices.chunks(3) {
            let p: Vec<[f32; 3]> = tri.iter().map(|&i| m.opaque.positions[i as usize]).collect();
            let (a, b) = (sub(p[1], p[0]), sub(p[2], p[0]));
            let cross = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let n = m.opaque.normals[tri[0] as usize];
            let dot = cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2];
            assert!(dot > 0.0, "грань повёрнута внутрь");
        }
    }

    #[test]
    fn open_top_face_has_no_occlusion_and_uvs_are_valid() {
        let mut center = Chunk::new(ChunkPos::new(0, 0));
        center.set(8, 10, 8, BlockId::STONE);
        let m = build(&hood(center, |p| Arc::new(Chunk::new(p))));
        for uv in &m.opaque.uvs {
            assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]));
        }
        // Верхняя грань одинокого блока: все 4 вершины одного цвета (AO = 1).
        let top: Vec<_> = m.opaque.normals.iter().enumerate().filter(|(_, n)| n[1] > 0.5).map(|(i, _)| i).collect();
        assert_eq!(top.len(), 4);
        assert!(top.iter().all(|&i| m.opaque.colors[i] == m.opaque.colors[top[0]]));
    }
}
