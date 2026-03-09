use std::collections::HashMap;
use super::chunk::{Chunk, CHUNK_W, CHUNK_D};

const RENDER_DIST: i32 = 4; // чанков в каждую сторону

pub struct World {
    pub chunks:  HashMap<(i32, i32), Chunk>,
    pub dirty:   bool,   // нужно ли пересобрать меш
    seed: u32,
}

impl World {
    pub fn new(seed: u32) -> Self {
        Self {
            chunks: HashMap::new(),
            dirty:  false,
            seed,
        }
    }

    /// Вызывается каждый кадр — загружает/выгружает чанки вокруг игрока
    pub fn update(&mut self, player_x: f32, player_z: f32) {
        let cx = (player_x / CHUNK_W as f32).floor() as i32;
        let cz = (player_z / CHUNK_D as f32).floor() as i32;

        // ── Загружаем новые чанки ─────────────────────────────
        for dx in -RENDER_DIST..=RENDER_DIST {
            for dz in -RENDER_DIST..=RENDER_DIST {
                let key = (cx + dx, cz + dz);
                if !self.chunks.contains_key(&key) {
                    self.chunks.insert(key, Chunk::generate(key.0, key.1, self.seed));
                    self.dirty = true;
                }
            }
        }

        // ── Выгружаем далёкие чанки ───────────────────────────
        let unload: Vec<_> = self.chunks.keys()
            .filter(|(x, z)| {
                (x - cx).abs() > RENDER_DIST + 1 ||
                (z - cz).abs() > RENDER_DIST + 1
            })
            .cloned()
            .collect();

        if !unload.is_empty() {
            for key in unload {
                self.chunks.remove(&key);
            }
            self.dirty = true;
        }
    }

    pub fn all_chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks.values()
    }
}