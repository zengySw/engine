use std::collections::{HashMap, HashSet};
use glam::Vec3;
use super::chunk::{Chunk, CHUNK_W, CHUNK_D};

const RENDER_DIST: i32 = 6;   // чанков в каждую сторону
const UNLOAD_DIST: i32 = 8;   // чуть больше — чтобы не мигало

pub struct ChunkManager {
    pub chunks:   HashMap<(i32, i32), Chunk>,
    seed:         u32,
    last_cx:      i32,
    last_cz:      i32,
    pub dirty:    bool,   // true = надо переотправить меш на GPU
}

impl ChunkManager {
    pub fn new(seed: u32) -> Self {
        Self {
            chunks:  HashMap::new(),
            seed,
            last_cx: i32::MAX, // чтобы сразу триггернуть первую загрузку
            last_cz: i32::MAX,
            dirty:   true,
        }
    }

    /// Вызывать каждый кадр с позицией игрока
    pub fn update(&mut self, player_pos: Vec3) {
        let cx = (player_pos.x / CHUNK_W as f32).floor() as i32;
        let cz = (player_pos.z / CHUNK_D as f32).floor() as i32;

        // Игрок не сменил чанк — ничего не делаем
        if cx == self.last_cx && cz == self.last_cz {
            return;
        }
        self.last_cx = cx;
        self.last_cz = cz;

        // ── Выгружаем дальние чанки ───────────────────────────
        let before = self.chunks.len();
        self.chunks.retain(|&(px, pz), _| {
            (px - cx).abs() <= UNLOAD_DIST && (pz - cz).abs() <= UNLOAD_DIST
        });
        let unloaded = before - self.chunks.len();

        // ── Определяем какие нужно загрузить ─────────────────
        let mut to_load: Vec<(i32, i32)> = Vec::new();
        for dx in -RENDER_DIST..=RENDER_DIST {
            for dz in -RENDER_DIST..=RENDER_DIST {
                // Круглая зона вместо квадратной — красивее
                if dx * dx + dz * dz > RENDER_DIST * RENDER_DIST { continue; }
                let key = (cx + dx, cz + dz);
                if !self.chunks.contains_key(&key) {
                    to_load.push(key);
                }
            }
        }

        if to_load.is_empty() && unloaded == 0 { return; }

        // Сортируем — ближние грузим первыми
        to_load.sort_by_key(|&(px, pz)| {
            let dx = px - cx;
            let dz = pz - cz;
            dx * dx + dz * dz
        });

        // ── Генерируем чанки ──────────────────────────────────
        let loaded = to_load.len();
        for (px, pz) in to_load {
            self.chunks.insert((px, pz), Chunk::generate(px, pz, self.seed));
        }

        if loaded > 0 || unloaded > 0 {
            log::debug!("chunks: +{loaded} -{unloaded} | total: {}", self.chunks.len());
            self.dirty = true;
        }
    }

    /// Все чанки как срез для upload_chunks
    pub fn all_chunks(&self) -> Vec<&Chunk> {
        self.chunks.values().collect()
    }

    pub fn loaded_count(&self) -> usize {
        self.chunks.len()
    }
}