// ── Uniform — матрица камеры ──────────────────────────────────
struct Camera {
    view_proj: mat4x4<f32>,
}
@group(0) @binding(0)
var<uniform> cam: Camera;

// ── Vertex ────────────────────────────────────────────────────
struct VertIn {
    @location(0) pos:     vec3<f32>,
    @location(1) normal:  vec3<f32>,
    @location(2) tex_idx: u32,
}

struct VertOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) normal:  vec3<f32>,
    @location(1) tex_idx: u32,
}

@vertex
fn vs_main(v: VertIn) -> VertOut {
    var out: VertOut;
    out.clip_pos = cam.view_proj * vec4<f32>(v.pos, 1.0);
    out.normal   = v.normal;
    out.tex_idx  = v.tex_idx;
    return out;
}

// ── Fragment ──────────────────────────────────────────────────
// Пока цвет по типу блока — без текстур
@fragment
fn fs_main(in: VertOut) -> @location(0) vec4<f32> {
    // Простое освещение: солнце сверху
    let sun     = normalize(vec3<f32>(0.6, 1.0, 0.4));
    let diffuse = max(dot(in.normal, sun), 0.0);
    let ambient = 0.35;
    let light   = ambient + diffuse * 0.65;

    // Цвет по блоку
    var color: vec3<f32>;
    switch in.tex_idx {
        case 1u: { color = vec3(0.3, 0.6, 0.2); }  // Grass
        case 2u: { color = vec3(0.5, 0.35,0.2); }  // Dirt
        case 3u: { color = vec3(0.5, 0.5, 0.5); }  // Stone
        case 4u: { color = vec3(0.85,0.8, 0.5); }  // Sand
        case 5u: { color = vec3(0.2, 0.4, 0.8); }  // Water
        default: { color = vec3(1.0, 0.0, 1.0); }  // Unknown (пурпур)
    }

    return vec4<f32>(color * light, 1.0);
}