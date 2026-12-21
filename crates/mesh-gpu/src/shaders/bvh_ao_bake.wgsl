// Pure-WGSL stack-based BVH2 ray-traced cosine-hemisphere Ambient Occlusion baker.
// Shoots deterministic Halton(2,3) + per-texel Cranley-Patterson rotated cosine-weighted
// hemisphere rays with Moller-Trumbore triangle intersection.

struct AoParams {
    // x = texel_count, y = node_count, z = tri_count, w = ao_samples
    counts: vec4<u32>,
    // x = max_distance, y = bias, z = bitcast<f32>(base_seed), w = texel_offset
    ray_cfg: vec4<f32>,
}

// 32 bytes (2 x vec4), exact std430 layout.
// High bit (0x80000000) of max_and_meta.w indicates leaf node:
//   leaf:     min_and_left.w = first_tri, count = max_and_meta.w & 0x7FFFFFFF
//   internal: min_and_left.w = left_child, right_child = max_and_meta.w
struct BvhNode {
    bounds_min: vec3<f32>,
    left_or_first: u32,
    bounds_max: vec3<f32>,
    count_or_right: u32,
}

// 48 bytes (3 x vec4), exact std430 layout.
struct GpuTri {
    v0: vec3<f32>,
    _pad0: f32,
    e1: vec3<f32>,
    _pad1: f32,
    e2: vec3<f32>,
    _pad2: f32,
}

// 32 bytes (2 x vec4), exact std430 layout.
struct AoTexel {
    position: vec3<f32>,
    valid: u32,
    normal: vec3<f32>,
    seed: u32,
}

@group(0) @binding(0) var<uniform> params: AoParams;
@group(0) @binding(1) var<storage, read> nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> tris: array<GpuTri>;
@group(0) @binding(3) var<storage, read> texels: array<AoTexel>;
@group(0) @binding(4) var<storage, read_write> ao_out: array<f32>;

const PI: f32 = 3.14159265358979323846;
const TAU: f32 = 6.28318530717958647692;
const LEAF_FLAG: u32 = 0x80000000u;

fn pcg_hash(v_in: u32) -> u32 {
    var state = v_in * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn u32_to_unit_f32(h: u32) -> f32 {
    return f32(h & 0x00ffffffu) * (1.0 / 16777216.0);
}

fn halton_base2(index_in: u32) -> f32 {
    var i = index_in;
    var f: f32 = 0.5;
    var r: f32 = 0.0;
    for (var k: u32 = 0u; k < 16u; k = k + 1u) {
        if i == 0u {
            break;
        }
        r = r + f * f32(i & 1u);
        i = i >> 1u;
        f = f * 0.5;
    }
    return r;
}

fn halton_base3(index_in: u32) -> f32 {
    var i = index_in;
    var f: f32 = 1.0 / 3.0;
    var r: f32 = 0.0;
    for (var k: u32 = 0u; k < 12u; k = k + 1u) {
        if i == 0u {
            break;
        }
        let q = i / 3u;
        let rem = i - q * 3u;
        r = r + f * f32(rem);
        i = q;
        f = f * (1.0 / 3.0);
    }
    return r;
}

fn safe_inv(v: f32) -> f32 {
    if abs(v) < 1.0e-12 {
        return select(-1.0e12, 1.0e12, v >= 0.0);
    }
    return 1.0 / v;
}

fn hit_aabb(
    ro: vec3<f32>,
    inv_d: vec3<f32>,
    bmin: vec3<f32>,
    bmax: vec3<f32>,
    t_min: f32,
    t_max: f32,
) -> bool {
    let t0 = (bmin - ro) * inv_d;
    let t1 = (bmax - ro) * inv_d;
    let t_near_v = min(t0, t1);
    let t_far_v = max(t0, t1);
    let t_near = max(max(t_near_v.x, t_near_v.y), max(t_near_v.z, t_min));
    let t_far = min(min(t_far_v.x, t_far_v.y), min(t_far_v.z, t_max));
    return t_far >= t_near;
}

fn hit_triangle(ro: vec3<f32>, rd: vec3<f32>, tri: GpuTri, t_min: f32, t_max: f32) -> bool {
    let h = cross(rd, tri.e2);
    let a = dot(tri.e1, h);
    if abs(a) < 1.0e-10 {
        return false;
    }
    let f = 1.0 / a;
    let s = ro - tri.v0;
    let u = f * dot(s, h);
    if u < 0.0 || u > 1.0 {
        return false;
    }
    let q = cross(s, tri.e1);
    let v = f * dot(rd, q);
    if v < 0.0 || (u + v) > 1.0 {
        return false;
    }
    let t = f * dot(tri.e2, q);
    return t > t_min && t < t_max;
}

fn trace_any_hit(ro: vec3<f32>, rd: vec3<f32>, t_min: f32, t_max: f32) -> bool {
    if params.counts.y == 0u || params.counts.z == 0u {
        return false;
    }
    let inv_d = vec3<f32>(safe_inv(rd.x), safe_inv(rd.y), safe_inv(rd.z));

    var stack: array<u32, 64>;
    var sp: u32 = 0u;
    stack[0] = 0u;
    sp = 1u;

    while sp > 0u {
        sp = sp - 1u;
        let node_idx = stack[sp];
        let node = nodes[node_idx];
        if !hit_aabb(ro, inv_d, node.bounds_min, node.bounds_max, t_min, t_max) {
            continue;
        }
        if (node.count_or_right & LEAF_FLAG) != 0u {
            let count = node.count_or_right & 0x7fffffffu;
            let first = node.left_or_first;
            for (var k: u32 = 0u; k < count; k = k + 1u) {
                if hit_triangle(ro, rd, tris[first + k], t_min, t_max) {
                    return true;
                }
            }
        } else {
            let left = node.left_or_first;
            let right = node.count_or_right;
            if sp + 2u <= 64u {
                stack[sp] = right;
                stack[sp + 1u] = left;
                sp = sp + 2u;
            }
        }
    }
    return false;
}

@compute @workgroup_size(64, 1, 1)
fn bake_bvh_ao(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tid = gid.x;
    if tid >= params.counts.x {
        return;
    }

    let tex = texels[tid];
    if tex.valid == 0u {
        ao_out[tid] = 1.0;
        return;
    }

    let n_len = length(tex.normal);
    if n_len < 1.0e-8 {
        ao_out[tid] = 1.0;
        return;
    }
    let n = tex.normal / n_len;

    // Build deterministic orthonormal tangent basis (t, b, n)
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
    let t = normalize(cross(up, n));
    let b = cross(n, t);

    let samples = clamp(params.counts.w, 1u, 64u);
    let max_dist = params.ray_cfg.x;
    let bias = params.ray_cfg.y;
    let base_seed = bitcast<u32>(params.ray_cfg.z);
    let global_idx = tid + bitcast<u32>(params.ray_cfg.w);

    let h0 = pcg_hash(tex.seed ^ (global_idx * 1664525u) ^ (base_seed * 22695477u));
    let h1 = pcg_hash(h0 ^ 0x9e3779b9u);
    let rot_u = u32_to_unit_f32(h0);
    let rot_v = u32_to_unit_f32(h1);

    let ro = tex.position + n * bias;
    var occluded: u32 = 0u;

    for (var s: u32 = 0u; s < samples; s = s + 1u) {
        let u1 = fract(halton_base2(s + 1u) + rot_u);
        let u2 = fract(halton_base3(s + 1u) + rot_v);

        // Malley cosine-weighted hemisphere sampling
        let phi = TAU * u1;
        let r = sqrt(clamp(u2, 0.0, 0.999999));
        let z = sqrt(max(1.0 - u2, 1.0e-6));
        let local_dir = vec3<f32>(cos(phi) * r, sin(phi) * r, z);
        let rd = normalize(t * local_dir.x + b * local_dir.y + n * local_dir.z);

        if trace_any_hit(ro, rd, 1.0e-5, max_dist) {
            occluded = occluded + 1u;
        }
    }

    ao_out[tid] = clamp(1.0 - f32(occluded) / f32(samples), 0.0, 1.0);
}
