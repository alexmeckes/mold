// Pure-WGSL BVH2 High-Poly to Low-Poly PBR Map Baker.
// Transfers tangent-space normal, signed height (displacement), ambient occlusion,
// and internal thickness from a high-poly triangle mesh onto low-poly UV texels.

struct HighToLowParams {
    // x = texel_count, y = node_count, z = tri_count, w = ao_samples
    counts: vec4<u32>,
    // x = cage_distance, y = max_ray_distance, z = ao_radius, w = thickness_radius
    ray_cfg: vec4<f32>,
    // x = ray_bias, y = bitcast<f32>(seed), z = bitcast<f32>(texel_offset), w = bitcast<f32>(thickness_samples)
    seed_cfg: vec4<f32>,
}

// 32 bytes (2 x vec4), exact std430 layout matching GpuBvhNode.
struct BvhNode {
    bounds_min: vec3<f32>,
    left_or_first: u32,
    bounds_max: vec3<f32>,
    count_or_right: u32,
}

// 96 bytes (6 x vec4), exact std430 layout: geometry + smooth vertex normals.
struct GpuHighTri {
    v0: vec3<f32>,
    _pad0: f32,
    e1: vec3<f32>,
    _pad1: f32,
    e2: vec3<f32>,
    _pad2: f32,
    n0: vec3<f32>,
    _pad3: f32,
    n1: vec3<f32>,
    _pad4: f32,
    n2: vec3<f32>,
    _pad5: f32,
}

// 48 bytes (3 x vec4), exact std430 layout matching GpuPbrTexel.
struct PbrTexel {
    world_pos: vec3<f32>,
    valid: u32,
    normal: vec3<f32>,
    curvature: f32,
    tangent: vec3<f32>,
    handedness: f32,
}

struct ClosestHit {
    hit: bool,
    t: f32,
    normal: vec3<f32>,
    pos: vec3<f32>,
}

@group(0) @binding(0) var<uniform> params: HighToLowParams;
@group(0) @binding(1) var<storage, read> nodes: array<BvhNode>;
@group(0) @binding(2) var<storage, read> tris: array<GpuHighTri>;
@group(0) @binding(3) var<storage, read> texels: array<PbrTexel>;
@group(0) @binding(4) var<storage, read_write> normal_out: array<u32>;
@group(0) @binding(5) var<storage, read_write> ao_out: array<u32>;
@group(0) @binding(6) var<storage, read_write> height_out: array<u32>;
@group(0) @binding(7) var<storage, read_write> thickness_out: array<u32>;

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

fn trace_closest_hit(ro: vec3<f32>, rd: vec3<f32>, t_min: f32, t_max: f32) -> ClosestHit {
    var best = ClosestHit(false, t_max, vec3<f32>(0.0, 0.0, 1.0), ro);
    if params.counts.y == 0u || params.counts.z == 0u {
        return best;
    }
    let inv_d = vec3<f32>(safe_inv(rd.x), safe_inv(rd.y), safe_inv(rd.z));

    var stack: array<u32, 64>;
    var sp: u32 = 1u;
    stack[0] = 0u;

    while sp > 0u {
        sp = sp - 1u;
        let node = nodes[stack[sp]];
        if !hit_aabb(ro, inv_d, node.bounds_min, node.bounds_max, t_min, best.t) {
            continue;
        }
        if (node.count_or_right & LEAF_FLAG) != 0u {
            let count = node.count_or_right & 0x7fffffffu;
            let first = node.left_or_first;
            for (var k: u32 = 0u; k < count; k = k + 1u) {
                let tri = tris[first + k];
                let h = cross(rd, tri.e2);
                let a = dot(tri.e1, h);
                if abs(a) < 1.0e-10 {
                    continue;
                }
                let f = 1.0 / a;
                let s = ro - tri.v0;
                let u = f * dot(s, h);
                if u < 0.0 || u > 1.0 {
                    continue;
                }
                let q = cross(s, tri.e1);
                let v = f * dot(rd, q);
                if v < 0.0 || (u + v) > 1.0 {
                    continue;
                }
                let t = f * dot(tri.e2, q);
                if t > t_min && t < best.t {
                    let w = 1.0 - u - v;
                    let n_raw = w * tri.n0 + u * tri.n1 + v * tri.n2;
                    let n_len = length(n_raw);
                    best.hit = true;
                    best.t = t;
                    best.pos = ro + rd * t;
                    best.normal = select(vec3<f32>(0.0, 0.0, 1.0), n_raw / n_len, n_len > 1.0e-6);
                }
            }
        } else if sp + 2u <= 64u {
            stack[sp] = node.count_or_right;
            stack[sp + 1u] = node.left_or_first;
            sp = sp + 2u;
        }
    }
    return best;
}

fn trace_any_hit(ro: vec3<f32>, rd: vec3<f32>, t_min: f32, t_max: f32) -> bool {
    if params.counts.y == 0u || params.counts.z == 0u {
        return false;
    }
    let inv_d = vec3<f32>(safe_inv(rd.x), safe_inv(rd.y), safe_inv(rd.z));

    var stack: array<u32, 64>;
    var sp: u32 = 1u;
    stack[0] = 0u;

    while sp > 0u {
        sp = sp - 1u;
        let node = nodes[stack[sp]];
        if !hit_aabb(ro, inv_d, node.bounds_min, node.bounds_max, t_min, t_max) {
            continue;
        }
        if (node.count_or_right & LEAF_FLAG) != 0u {
            let count = node.count_or_right & 0x7fffffffu;
            let first = node.left_or_first;
            for (var k: u32 = 0u; k < count; k = k + 1u) {
                let tri = tris[first + k];
                let h = cross(rd, tri.e2);
                let a = dot(tri.e1, h);
                if abs(a) < 1.0e-10 {
                    continue;
                }
                let f = 1.0 / a;
                let s = ro - tri.v0;
                let u = f * dot(s, h);
                if u < 0.0 || u > 1.0 {
                    continue;
                }
                let q = cross(s, tri.e1);
                let v = f * dot(rd, q);
                if v < 0.0 || (u + v) > 1.0 {
                    continue;
                }
                let t = f * dot(tri.e2, q);
                if t > t_min && t < t_max {
                    return true;
                }
            }
        } else if sp + 2u <= 64u {
            stack[sp] = node.count_or_right;
            stack[sp + 1u] = node.left_or_first;
            sp = sp + 2u;
        }
    }
    return false;
}

fn pack_rgba8(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let ru = u32(clamp(floor(r * 255.0 + 0.5), 0.0, 255.0));
    let gu = u32(clamp(floor(g * 255.0 + 0.5), 0.0, 255.0));
    let bu = u32(clamp(floor(b * 255.0 + 0.5), 0.0, 255.0));
    let au = u32(clamp(floor(a * 255.0 + 0.5), 0.0, 255.0));
    return ru | (gu << 8u) | (bu << 16u) | (au << 24u);
}

fn pack_u8(v: f32) -> u32 {
    return u32(clamp(floor(v * 255.0 + 0.5), 0.0, 255.0));
}

fn ortho_basis(n: vec3<f32>) -> mat3x3<f32> {
    let axis = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
    let u = normalize(cross(axis, n));
    let v = cross(n, u);
    return mat3x3<f32>(u, v, n);
}

@compute @workgroup_size(64, 1, 1)
fn bake_high_to_low(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tid = gid.x;
    if tid >= params.counts.x {
        return;
    }

    let texel = texels[tid];
    if texel.valid == 0u {
        normal_out[tid] = pack_rgba8(0.5, 0.5, 1.0, 1.0);
        ao_out[tid] = 255u;
        height_out[tid] = 128u;
        thickness_out[tid] = 255u;
        return;
    }

    let n_low = normalize(texel.normal);
    let t_raw = texel.tangent - n_low * dot(texel.tangent, n_low);
    let t_len = length(t_raw);
    let t_low = select(ortho_basis(n_low)[0], t_raw / t_len, t_len > 1.0e-5);
    let b_low = cross(n_low, t_low) * select(-1.0, 1.0, texel.handedness >= 0.0);

    let cage_dist = params.ray_cfg.x;
    let max_ray = params.ray_cfg.y;
    let ao_radius = params.ray_cfg.z;
    let thick_radius = params.ray_cfg.w;
    let bias = params.seed_cfg.x;
    let base_seed = bitcast<u32>(params.seed_cfg.y);
    let texel_offset = bitcast<u32>(params.seed_cfg.z);
    let thick_samples = bitcast<u32>(params.seed_cfg.w);

    // 1. Bidirectional cage raycast onto high-poly BVH2 (matches bake_high_to_low conventions).
    let cage_origin = texel.world_pos + n_low * cage_dist;
    var best = trace_closest_hit(cage_origin, -n_low, 0.0, cage_dist + max_ray);
    if !best.hit {
        best = trace_closest_hit(texel.world_pos, n_low, 0.0, max_ray);
    }

    var n_sample = n_low;
    var p_sample = texel.world_pos;
    var signed_disp: f32 = 0.0;
    if best.hit {
        n_sample = best.normal;
        // Align flipped backfaces toward the low-poly normal if needed.
        if dot(n_sample, n_low) < 0.0 {
            n_sample = -n_sample;
        }
        p_sample = best.pos;
        signed_disp = dot(best.pos - texel.world_pos, n_low);
    }

    // Tangent-space normal (OpenGL convention: +X right, +Y up, +Z out -> [0.5, 0.5, 1.0] flat).
    let ts_n = normalize(vec3<f32>(
        dot(n_sample, t_low),
        dot(n_sample, b_low),
        max(dot(n_sample, n_low), 1.0e-4),
    ));
    normal_out[tid] = pack_rgba8(
        ts_n.x * 0.5 + 0.5,
        ts_n.y * 0.5 + 0.5,
        ts_n.z * 0.5 + 0.5,
        1.0,
    );

    // Signed height displacement normalized into [0, 1] (0.5 = zero displacement).
    let h_norm = clamp(0.5 + 0.5 * (signed_disp / max(max_ray, 1.0e-5)), 0.0, 1.0);
    height_out[tid] = pack_u8(h_norm);

    // 2. Cosine-weighted hemisphere AO against high-poly BVH2.
    let ao_samples = params.counts.w;
    let global_id = texel_offset + tid;
    let rot_u = u32_to_unit_f32(pcg_hash(global_id ^ base_seed ^ 0x9e3779b9u));
    let rot_v = u32_to_unit_f32(pcg_hash(global_id * 1664525u + base_seed + 1013904223u));

    let ao_basis = ortho_basis(n_sample);
    let ao_origin = p_sample + n_sample * bias;
    var unoccluded: u32 = 0u;
    for (var s: u32 = 0u; s < ao_samples; s = s + 1u) {
        let u1 = fract(halton_base2(s + 1u) + rot_u);
        let u2 = fract(halton_base3(s + 1u) + rot_v);
        let r = sqrt(u1);
        let phi = TAU * u2;
        let z = sqrt(max(0.0, 1.0 - u1));
        let local_d = vec3<f32>(r * cos(phi), r * sin(phi), z);
        let world_d = normalize(ao_basis * local_d);
        if !trace_any_hit(ao_origin, world_d, bias, ao_radius) {
            unoccluded = unoccluded + 1u;
        }
    }
    let ao_val = select(1.0, f32(unoccluded) / f32(ao_samples), ao_samples > 0u);
    ao_out[tid] = pack_u8(ao_val);

    // 3. Internal thickness via inverted-normal cosine-hemisphere raycast against high-poly BVH2.
    let inv_basis = ortho_basis(-n_sample);
    let thick_origin = p_sample - n_sample * bias;
    var thick_sum: f32 = 0.0;
    for (var s: u32 = 0u; s < thick_samples; s = s + 1u) {
        let u1 = fract(halton_base2(s + 1u) + rot_v);
        let u2 = fract(halton_base3(s + 1u) + rot_u);
        let r = sqrt(u1);
        let phi = TAU * u2;
        let z = sqrt(max(0.0, 1.0 - u1));
        let local_d = vec3<f32>(r * cos(phi), r * sin(phi), z);
        let world_d = normalize(inv_basis * local_d);
        let hit = trace_closest_hit(thick_origin, world_d, bias, thick_radius);
        let dist = select(thick_radius, hit.t, hit.hit);
        thick_sum = thick_sum + clamp(dist / max(thick_radius, 1.0e-5), 0.0, 1.0);
    }
    let thick_val = select(1.0, thick_sum / f32(thick_samples), thick_samples > 0u);
    thickness_out[tid] = pack_u8(thick_val);
}
