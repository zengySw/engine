use noise::{NoiseFn, Perlin};
use bytemuck::{Pod, Zeroable};
use super::block::Block;

pub const CHUNK_W: usize = 16;   // X
pub const CHUNK_H: usize = 256;  // Y (высота мира)
pub const CHUNK_D: usize = 16;   // Z

/// Вершина для GPU
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos:      [f32; 3],
    pub normal:   [f32; 3],
    pub tex_idx:  u32,       // какой блок (потом → UV в атласе)
}

impl Vertex {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        use std::mem;
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                // pos
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                // normal
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                // tex_idx
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        }
    }
}

pub struct Chunk {
    pub cx: i32, // позиция чанка в мире (в единицах чанков)
    pub cz: i32,
    blocks: Box<[[[Block; CHUNK_D]; CHUNK_H]; CHUNK_W]>,
}

impl Chunk {
    /// Генерация чанка через Perlin-шум
    pub fn generate(cx: i32, cz: i32, seed: u32) -> Self {
        let perlin  = Perlin::new(seed);
        let mut blocks = Box::new(
            [[[Block::Air; CHUNK_D]; CHUNK_H]; CHUNK_W]
        );

        for x in 0..CHUNK_W {
            for z in 0..CHUNK_D {
                // мировые координаты для шума
                let wx = (cx * CHUNK_W as i32 + x as i32) as f64 / 64.0;
                let wz = (cz * CHUNK_D as i32 + z as i32) as f64 / 64.0;

                // высота поверхности: 60–100
                let n       = perlin.get([wx, wz]);          // -1..1
                let surface = (70.0 + n * 20.0) as usize;
                let surface = surface.clamp(1, CHUNK_H - 1);

                for y in 0..CHUNK_H {
                    blocks[x][y][z] = if y == 0 {
                        Block::Stone                // дно — камень
                    } else if y < surface - 4 {
                        Block::Stone
                    } else if y < surface {
                        Block::Dirt
                    } else if y == surface {
                        Block::Grass
                    } else {
                        Block::Air
                    };
                }
            }
        }

        Self { cx, cz, blocks }
    }

    #[allow(dead_code)]
    pub fn get(&self, x: usize, y: usize, z: usize) -> Block {
        self.blocks[x][y][z]
    }

    /// Генерация меша — только видимые грани (face culling)
    /// Каждая грань = 2 треугольника = 6 вершин
    pub fn build_mesh(&self) -> Vec<Vertex> {
        let mut verts = Vec::new();

        // 6 направлений: +X -X +Y -Y +Z -Z
        const FACES: [([f32;3], [[f32;3];4]); 6] = [
            // +X (правая)
            ([1.0,0.0,0.0], [[1.,0.,0.],[1.,1.,0.],[1.,1.,1.],[1.,0.,1.]]),
            // -X (левая)
            ([-1.,0.,0.], [[0.,0.,1.],[0.,1.,1.],[0.,1.,0.],[0.,0.,0.]]),
            // +Y (верх)
            ([0.,1.,0.], [[0.,1.,0.],[0.,1.,1.],[1.,1.,1.],[1.,1.,0.]]),
            // -Y (низ)
            ([0.,-1.,0.],[[0.,0.,1.],[0.,0.,0.],[1.,0.,0.],[1.,0.,1.]]),
            // +Z (перед)
            ([0.,0.,1.], [[1.,0.,1.],[1.,1.,1.],[0.,1.,1.],[0.,0.,1.]]),
            // -Z (зад)
            ([0.,0.,-1.],[[0.,0.,0.],[0.,1.,0.],[1.,1.,0.],[1.,0.,0.]]),
        ];

        for x in 0..CHUNK_W {
            for y in 0..CHUNK_H {
                for z in 0..CHUNK_D {
                    let block = self.blocks[x][y][z];
                    if !block.is_solid() { continue; }

                    let tex = block.texture_index();
                    let ox  = (self.cx * CHUNK_W as i32 + x as i32) as f32;
                    let oy  = y as f32;
                    let oz  = (self.cz * CHUNK_D as i32 + z as i32) as f32;

                    // соседи для face culling
                    let neighbors: [Option<Block>; 6] = [
                        self.neighbor(x+1, y, z),          // +X
                        x.checked_sub(1).map(|nx| self.blocks[nx][y][z]), // -X
                        self.neighbor_y(x, y+1, z),        // +Y
                        y.checked_sub(1).map(|ny| self.blocks[x][ny][z]), // -Y
                        self.neighbor_z(x, y, z+1),        // +Z
                        z.checked_sub(1).map(|nz| self.blocks[x][y][nz]), // -Z
                    ];

                    for (i, (normal, corners)) in FACES.iter().enumerate() {
                        // рисуем грань только если сосед — воздух или край чанка
                        let draw = match neighbors[i] {
                            Some(nb) => !nb.is_solid(),
                            None     => true, // край чанка — пока рисуем
                        };
                        if !draw { continue; }

                        // quad → 2 треугольника (0,1,2) и (0,2,3)
                        let v: Vec<Vertex> = corners.iter().map(|c| Vertex {
                            pos:     [ox + c[0], oy + c[1], oz + c[2]],
                            normal:  *normal,
                            tex_idx: tex,
                        }).collect();

                        verts.extend_from_slice(&[v[0],v[1],v[2], v[0],v[2],v[3]]);
                    }
                }
            }
        }

        verts
    }

    // ── Хелперы для проверки соседей ─────────────────────────
    fn neighbor(&self, x: usize, y: usize, z: usize) -> Option<Block> {
        if x < CHUNK_W { Some(self.blocks[x][y][z]) } else { None }
    }
    fn neighbor_y(&self, x: usize, y: usize, z: usize) -> Option<Block> {
        if y < CHUNK_H { Some(self.blocks[x][y][z]) } else { None }
    }
    fn neighbor_z(&self, x: usize, y: usize, z: usize) -> Option<Block> {
        if z < CHUNK_D { Some(self.blocks[x][y][z]) } else { None }
    }
}