// Pure-WGSL Bytecode Evaluator for Mold Procedural PBR MaterialGraph DAGs.
// Executes a flat topologically sorted stream of up to 64 GpuGraphOp instructions per texel
// across up to 4096x4096 UV-rasterized texels, supporting all 22 MaterialGraph node types
// plus tangent-space finite-difference NormalFromHeight and optional Emissive output.

struct GraphParams {
    // x = width, y = band_height, z = y_offset, w = full_height
    dims: vec4<u32>,
    // x = op_count, y = base_color_reg, z = metallic_reg, w = roughness_reg
    outputs_a: vec4<u32>,
    // x = height_reg (or u32::MAX), y = normal_reg (or u32::MAX), z = ao_reg (or u32::MAX), w = emissive_reg (or u32::MAX)
    outputs_b: vec4<u32>,
    // x = z_min, y = z_inv_span, z = height_normal_strength, w = world_step
    bounds_cfg: vec4<f32>,
}

// 48 bytes (3 x vec4), exact std430 layout.
struct PbrTexel {
    world_pos: vec3<f32>,
    valid: u32,
    normal: vec3<f32>,
    curvature: f32,
    tangent: vec3<f32>,
    handedness: f32,
}

// 48 bytes (3 x vec4), exact std430 layout.
struct GpuGraphOp {
    // x = opcode (0..21), y = a_reg / mode / octaves, z = b_reg / clamp / stop_offset, w = c_reg / seed / stop_count
    op_meta: vec4<u32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: GraphParams;
@group(0) @binding(1) var<storage, read> texels: array<PbrTexel>;
@group(0) @binding(2) var<storage, read> ao_in: array<f32>;
@group(0) @binding(3) var<storage, read> ops: array<GpuGraphOp>;
@group(0) @binding(4) var<storage, read> ramp_stops: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> albedo_out: array<u32>;
@group(0) @binding(6) var<storage, read_write> mr_out: array<u32>;
@group(0) @binding(7) var<storage, read_write> normal_out: array<u32>;
@group(0) @binding(8) var<storage, read_write> ao_out: array<u32>;
@group(0) @binding(9) var<storage, read_write> emissive_out: array<u32>;

const TAU: f32 = 6.28318530717958647692;
const NO_REG: u32 = 0xffffffffu;

// Opcodes
const OP_CONST_SCALAR: u32 = 0u;
const OP_CONST_COLOR: u32 = 1u;
const OP_WORLD_POS: u32 = 2u;
const OP_WORLD_NORMAL: u32 = 3u;
const OP_UV_COORD: u32 = 4u;
const OP_NOISE_3D: u32 = 5u;
const OP_FBM_3D: u32 = 6u;
const OP_VORONOI_3D: u32 = 7u;
const OP_TRIPLANAR: u32 = 8u;
const OP_CURVATURE_MASK: u32 = 9u;
const OP_AO_MASK: u32 = 10u;
const OP_HEIGHT_SLOPE_MASK: u32 = 11u;
const OP_EDGE_WEAR: u32 = 12u;
const OP_FABRIC_WEAVE: u32 = 13u;
const OP_LEATHER_GRAIN: u32 = 14u;
const OP_STONE_FRACTURE: u32 = 15u;
const OP_WOOD_RINGS: u32 = 16u;
const OP_MATH: u32 = 17u;
const OP_REMAP: u32 = 18u;
const OP_COLOR_RAMP: u32 = 19u;
const OP_BLEND_COLOR: u32 = 20u;
const OP_NORMAL_FROM_HEIGHT: u32 = 21u;
const OP_GRADIENT_Z: u32 = 22u;

fn hash3_f32(ix: i32, iy: i32, iz: i32, seed: u32) -> f32 {
    var h = bitcast<u32>(ix) * 374761393u
        ^ bitcast<u32>(iy) * 668265263u
        ^ bitcast<u32>(iz) * 2147483647u
        ^ seed * 1597334677u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0x00ffffffu) * (1.0 / 16777216.0);
}

fn fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn value_noise_3d(p: vec3<f32>, seed: u32) -> f32 {
    let fl = floor(p);
    let ix = i32(fl.x);
    let iy = i32(fl.y);
    let iz = i32(fl.z);
    let f = p - fl;
    let u = fade(f.x);
    let v = fade(f.y);
    let w = fade(f.z);

    let c000 = hash3_f32(ix, iy, iz, seed);
    let c100 = hash3_f32(ix + 1, iy, iz, seed);
    let c010 = hash3_f32(ix, iy + 1, iz, seed);
    let c110 = hash3_f32(ix + 1, iy + 1, iz, seed);
    let c001 = hash3_f32(ix, iy, iz + 1, seed);
    let c101 = hash3_f32(ix + 1, iy, iz + 1, seed);
    let c011 = hash3_f32(ix, iy + 1, iz + 1, seed);
    let c111 = hash3_f32(ix + 1, iy + 1, iz + 1, seed);

    let x00 = mix(c000, c100, u);
    let x10 = mix(c010, c110, u);
    let x01 = mix(c001, c101, u);
    let x11 = mix(c011, c111, u);
    return mix(mix(x00, x10, v), mix(x01, x11, v), w);
}

fn fbm_3d(p: vec3<f32>, octaves: u32, lacunarity: f32, gain: f32, seed: u32) -> f32 {
    var amp: f32 = 1.0;
    var freq: f32 = 1.0;
    var sum: f32 = 0.0;
    var norm: f32 = 0.0;
    let oct_clamped = clamp(octaves, 1u, 8u);
    for (var o: u32 = 0u; o < oct_clamped; o = o + 1u) {
        sum = sum + amp * value_noise_3d(p * freq, seed + o * 1013u);
        norm = norm + amp;
        freq = freq * lacunarity;
        amp = amp * gain;
    }
    return select(0.5, sum / norm, norm > 0.0);
}

// Returns vec3(f1, f2, cell_id).
fn voronoi_3d(p: vec3<f32>, jitter: f32, seed: u32) -> vec3<f32> {
    let fl = floor(p);
    let ix = i32(fl.x);
    let iy = i32(fl.y);
    let iz = i32(fl.z);
    var f1: f32 = 1.0e20;
    var f2: f32 = 1.0e20;
    var best_cell: f32 = 0.0;

    for (var dz: i32 = -1; dz <= 1; dz = dz + 1) {
        for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
            for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
                let cx = ix + dx;
                let cy = iy + dy;
                let cz = iz + dz;
                let jx = 0.5 + (hash3_f32(cx, cy, cz, seed) - 0.5) * jitter;
                let jy = 0.5 + (hash3_f32(cx, cy, cz, seed + 17u) - 0.5) * jitter;
                let jz = 0.5 + (hash3_f32(cx, cy, cz, seed + 31u) - 0.5) * jitter;
                let d = vec3<f32>(f32(cx) + jx, f32(cy) + jy, f32(cz) + jz) - p;
                let d2 = dot(d, d);
                if d2 < f1 {
                    f2 = f1;
                    f1 = d2;
                    best_cell = hash3_f32(cx, cy, cz, seed + 73u);
                } else if d2 < f2 {
                    f2 = d2;
                }
            }
        }
    }
    return vec3<f32>(sqrt(f1), sqrt(f2), best_cell);
}

fn eval_color_ramp(t: f32, stop_offset: u32, stop_count: u32) -> vec3<f32> {
    if stop_count == 0u {
        return vec3<f32>(t);
    }
    let first = ramp_stops[stop_offset];
    if t <= first.x || stop_count == 1u {
        return first.yzw;
    }
    let last = ramp_stops[stop_offset + stop_count - 1u];
    if t >= last.x {
        return last.yzw;
    }
    for (var i: u32 = 0u; i + 1u < stop_count; i = i + 1u) {
        let s0 = ramp_stops[stop_offset + i];
        let s1 = ramp_stops[stop_offset + i + 1u];
        if t >= s0.x && t <= s1.x {
            let span = max(s1.x - s0.x, 1.0e-6);
            let u = clamp((t - s0.x) / span, 0.0, 1.0);
            return mix(s0.yzw, s1.yzw, u);
        }
    }
    return first.yzw;
}

fn eval_single_op(
    op: GpuGraphOp,
    regs: ptr<function, array<vec4<f32>, 64>>,
    pos: vec3<f32>,
    uv: vec2<f32>,
    normal: vec3<f32>,
    curvature: f32,
    ao: f32,
    z_norm: f32,
) -> vec4<f32> {
    let code = op.op_meta.x;
    switch code {
        case OP_CONST_SCALAR: {
            let v = op.p0.x;
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_CONST_COLOR: {
            return vec4<f32>(op.p0.xyz, 1.0);
        }
        case OP_WORLD_POS: {
            return vec4<f32>(pos, 1.0);
        }
        case OP_WORLD_NORMAL: {
            return vec4<f32>(normal, 1.0);
        }
        case OP_UV_COORD: {
            return vec4<f32>(uv.x, uv.y, 0.0, 1.0);
        }
        case OP_NOISE_3D: {
            let v = value_noise_3d(pos * op.p0.x, op.op_meta.w);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_FBM_3D: {
            let v = fbm_3d(pos * op.p0.x, op.op_meta.y, op.p0.y, op.p0.z, op.op_meta.w);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_VORONOI_3D: {
            let res = voronoi_3d(pos * op.p0.x, op.p0.y, op.op_meta.w);
            var v = clamp(res.x, 0.0, 1.0);
            if op.op_meta.y == 1u {
                v = clamp(res.y - res.x, 0.0, 1.0);
            } else if op.op_meta.y == 2u {
                v = res.z;
            }
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_CURVATURE_MASK: {
            let v = clamp((curvature - 0.5) * op.p0.x + 0.5 + op.p0.y, 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_AO_MASK: {
            let v = pow(clamp(ao, 0.0, 1.0), op.p0.x);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_GRADIENT_Z: {
            let v = clamp(z_norm, 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_HEIGHT_SLOPE_MASK: {
            let h_span = max(op.p0.y - op.p0.x, 1.0e-5);
            let s_span = max(op.p0.w - op.p0.z, 1.0e-5);
            let h = clamp((z_norm - op.p0.x) / h_span, 0.0, 1.0);
            let s = clamp((normal.z - op.p0.z) / s_span, 0.0, 1.0);
            let v = h * s;
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_EDGE_WEAR: {
            let convex = max((curvature - 0.5) * 2.0 * op.p0.x, 0.0);
            let n = fbm_3d(pos * op.p0.y, 3u, 2.0, 0.5, op.op_meta.w);
            let raw = convex + (n - 0.5) * op.p0.z;
            let v = clamp((raw - op.p0.w) * 4.0, 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_FABRIC_WEAVE: {
            let u = uv.x * op.p0.x;
            let v_coord = uv.y * op.p0.x;
            let iu = i32(floor(u));
            let iv = i32(floor(v_coord));
            let fu = u - floor(u);
            let fv = v_coord - floor(v_coord);
            let half_w = 0.5 * clamp(op.p0.y, 0.1, 0.99);
            let warp = pow(max(1.0 - min(abs(fu - 0.5) / half_w, 1.0), 0.0), 0.6);
            let weft = pow(max(1.0 - min(abs(fv - 0.5) / half_w, 1.0), 0.0), 0.6);
            let over_warp = ((iu + iv) & 1) == 0;
            let h = select(max(weft, warp * 0.45), max(warp, weft * 0.45), over_warp);
            let res = clamp(0.5 + (h - 0.5) * (1.0 + op.p0.z), 0.0, 1.0);
            return vec4<f32>(res, res, res, 0.0);
        }
        case OP_LEATHER_GRAIN: {
            let p = pos * op.p0.x;
            let vor = voronoi_3d(p, 0.9, op.op_meta.w);
            let crease = clamp((vor.y - vor.x) * 4.0, 0.0, 1.0);
            let dome = clamp(1.0 - vor.x * 0.8, 0.0, 1.0);
            let fine = value_noise_3d(p * 3.0, op.op_meta.w + 5u);
            let v = clamp(mix(1.0 - op.p0.y, 1.0, crease) * (0.7 + 0.3 * dome) + (fine - 0.5) * 0.08, 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_STONE_FRACTURE: {
            let warp = fbm_3d(pos * op.p0.x, 3u, 2.0, 0.5, op.op_meta.w);
            let p = (pos + vec3<f32>(warp * 0.15)) * op.p0.x;
            let vor = voronoi_3d(p, 0.9, op.op_meta.w + 11u);
            let crack = clamp(max(vor.y - vor.x, 0.0) / max(op.p0.y, 1.0e-4), 0.0, 1.0);
            let grain = fbm_3d(p * 2.5, 4u, 2.0, 0.5, op.op_meta.w + 29u);
            let v = clamp(mix(1.0 - clamp(op.p0.z, 0.0, 1.0), 0.65 + 0.35 * grain, crack), 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_WOOD_RINGS: {
            let p = pos * op.p0.x;
            let n = fbm_3d(vec3<f32>(p.x * 0.5, p.y * 0.5, p.z * 0.15), 3u, 2.0, 0.5, op.op_meta.w);
            let r = length(p.xy) + op.p0.z * n;
            let v = clamp(0.5 + 0.5 * sin(r * op.p0.y * TAU), 0.0, 1.0);
            return vec4<f32>(v, v, v, 0.0);
        }
        case OP_MATH: {
            let va = (*regs)[op.op_meta.y].x;
            let vb = (*regs)[op.op_meta.z].x;
            let math_op = bitcast<u32>(op.p0.x);
            var res: f32 = va;
            if math_op == 0u {
                res = va + vb;
            } else if math_op == 1u {
                res = va - vb;
            } else if math_op == 2u {
                res = va * vb;
            } else if math_op == 3u {
                let t = select((*regs)[op.op_meta.w].x, 0.5, op.op_meta.w == NO_REG);
                res = mix(va, vb, t);
            } else if math_op == 4u {
                res = min(va, vb);
            } else if math_op == 5u {
                res = max(va, vb);
            } else if math_op == 6u {
                res = pow(max(va, 0.0), vb);
            }
            return vec4<f32>(res, res, res, 0.0);
        }
        case OP_REMAP: {
            let v = (*regs)[op.op_meta.y].x;
            let span = op.p0.y - op.p0.x;
            var t = select(0.0, (v - op.p0.x) / span, abs(span) > 1.0e-7);
            if op.op_meta.z != 0u {
                t = clamp(t, 0.0, 1.0);
            }
            let res = mix(op.p0.z, op.p0.w, t);
            return vec4<f32>(res, res, res, 0.0);
        }
        case OP_COLOR_RAMP: {
            let t = (*regs)[op.op_meta.y].x;
            let col = eval_color_ramp(t, op.op_meta.z, op.op_meta.w);
            return vec4<f32>(col, 1.0);
        }
        case OP_BLEND_COLOR: {
            let ca = (*regs)[op.op_meta.y].xyz;
            let cb = (*regs)[op.op_meta.z].xyz;
            let t = clamp((*regs)[op.op_meta.w].x, 0.0, 1.0);
            let mode = bitcast<u32>(op.p0.x);
            var blended = cb;
            if mode == 1u {
                blended = ca * cb;
            } else if mode == 2u {
                let lo = 2.0 * ca * cb;
                let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - ca) * (vec3<f32>(1.0) - cb);
                blended = vec3<f32>(
                    select(hi.x, lo.x, ca.x < 0.5),
                    select(hi.y, lo.y, ca.y < 0.5),
                    select(hi.z, lo.z, ca.z < 0.5),
                );
            } else if mode == 3u {
                blended = vec3<f32>(1.0) - (vec3<f32>(1.0) - ca) * (vec3<f32>(1.0) - cb);
            }
            let out_c = clamp(mix(ca, blended, t), vec3<f32>(0.0), vec3<f32>(1.0));
            return vec4<f32>(out_c, 1.0);
        }
        case OP_NORMAL_FROM_HEIGHT: {
            // Height register value is forwarded here; tangent-space gradient is resolved at output.
            let h = (*regs)[op.op_meta.y].x;
            return vec4<f32>(h, op.p0.x, 1.0, 2.0);
        }
        default: {
            return vec4<f32>(0.0);
        }
    }
}

// Non-recursive prefix evaluator used for Triplanar projections and NormalFromHeight finite differences.
fn eval_prefix(
    limit_reg: u32,
    pos: vec3<f32>,
    uv: vec2<f32>,
    normal: vec3<f32>,
    curvature: f32,
    ao: f32,
    z_norm: f32,
) -> vec4<f32> {
    var local_regs: array<vec4<f32>, 64>;
    let end_i = min(limit_reg + 1u, params.outputs_a.x);
    for (var i: u32 = 0u; i < end_i; i = i + 1u) {
        let op = ops[i];
        if op.op_meta.x == OP_TRIPLANAR {
            local_regs[i] = local_regs[op.op_meta.y];
        } else {
            local_regs[i] = eval_single_op(op, &local_regs, pos, uv, normal, curvature, ao, z_norm);
        }
    }
    return local_regs[limit_reg];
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

@compute @workgroup_size(8, 8, 1)
fn eval_material_graph(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.dims.x;
    let band_h = params.dims.y;
    if gid.x >= width || gid.y >= band_h {
        return;
    }
    let tid = gid.y * width + gid.x;
    let texel = texels[tid];

    if texel.valid == 0u {
        albedo_out[tid] = pack_rgba8(0.5, 0.5, 0.5, 1.0);
        mr_out[tid] = pack_rgba8(0.0, 0.5, 0.0, 1.0);
        normal_out[tid] = pack_rgba8(0.5, 0.5, 1.0, 1.0);
        ao_out[tid] = 255u;
        emissive_out[tid] = pack_rgba8(0.0, 0.0, 0.0, 1.0);
        return;
    }

    let full_h = max(params.dims.w, 1u);
    let u = (f32(gid.x) + 0.5) / f32(width);
    let v = 1.0 - (f32(params.dims.z + gid.y) + 0.5) / f32(full_h);
    let uv = vec2<f32>(u, v);

    let pos = texel.world_pos;
    let normal = normalize(texel.normal);
    let curvature = texel.curvature;
    let ao_baked = clamp(ao_in[tid], 0.0, 1.0);
    let z_norm = clamp((pos.z - params.bounds_cfg.x) * params.bounds_cfg.y, 0.0, 1.0);

    var regs: array<vec4<f32>, 64>;
    let op_count = min(params.outputs_a.x, 64u);
    for (var i: u32 = 0u; i < op_count; i = i + 1u) {
        let op = ops[i];
        if op.op_meta.x == OP_TRIPLANAR {
            let src = op.op_meta.y;
            let scale = op.p0.x;
            let sharp = op.p0.y;
            let wx = pow(abs(normal.x), sharp);
            let wy = pow(abs(normal.y), sharp);
            let wz = pow(abs(normal.z), sharp);
            let wsum = max(wx + wy + wz, 1.0e-6);
            let vx = eval_prefix(src, vec3<f32>(pos.y * scale, pos.z * scale, 0.0), vec2<f32>(pos.y * scale, pos.z * scale), normal, curvature, ao_baked, z_norm);
            let vy = eval_prefix(src, vec3<f32>(pos.x * scale, pos.z * scale, 0.0), vec2<f32>(pos.x * scale, pos.z * scale), normal, curvature, ao_baked, z_norm);
            let vz = eval_prefix(src, vec3<f32>(pos.x * scale, pos.y * scale, 0.0), vec2<f32>(pos.x * scale, pos.y * scale), normal, curvature, ao_baked, z_norm);
            regs[i] = (vx * wx + vy * wy + vz * wz) / wsum;
        } else {
            regs[i] = eval_single_op(op, &regs, pos, uv, normal, curvature, ao_baked, z_norm);
        }
    }

    let albedo = clamp(regs[params.outputs_a.y].xyz, vec3<f32>(0.0), vec3<f32>(1.0));
    let metallic = clamp(regs[params.outputs_a.z].x, 0.0, 1.0);
    let roughness = clamp(regs[params.outputs_a.w].x, 0.0, 1.0);

    var ao_final = ao_baked;
    if params.outputs_b.z != NO_REG {
        ao_final = clamp(regs[params.outputs_b.z].x, 0.0, 1.0);
    }

    // Resolve tangent-space normal via finite-difference height gradient when NormalFromHeight
    // or output.height is wired.
    var ts_n = vec3<f32>(0.0, 0.0, 1.0);
    var height_src_reg: u32 = NO_REG;
    var bump_strength: f32 = params.bounds_cfg.z;

    if params.outputs_b.y != NO_REG {
        let n_op = ops[params.outputs_b.y];
        if n_op.op_meta.x == OP_NORMAL_FROM_HEIGHT {
            height_src_reg = n_op.op_meta.y;
            bump_strength = n_op.p0.x;
        } else {
            let raw_n = regs[params.outputs_b.y].xyz;
            let nl = length(raw_n);
            ts_n = select(vec3<f32>(0.0, 0.0, 1.0), raw_n / nl, nl > 1.0e-5);
        }
    } else if params.outputs_b.x != NO_REG {
        height_src_reg = params.outputs_b.x;
    }

    if height_src_reg != NO_REG && bump_strength > 0.0 {
        let t_raw = texel.tangent - normal * dot(texel.tangent, normal);
        let t_len = length(t_raw);
        let fallback_axis = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(normal.x) < 0.9);
        let tangent = select(normalize(cross(fallback_axis, normal)), t_raw / t_len, t_len > 1.0e-5);
        let bitangent = cross(normal, tangent) * select(-1.0, 1.0, texel.handedness >= 0.0);
        let eps = params.bounds_cfg.w;
        let uv_eps = 1.0 / f32(max(width, full_h));

        let h0 = regs[height_src_reg].x;
        let hu = eval_prefix(height_src_reg, pos + tangent * eps, uv + vec2<f32>(uv_eps, 0.0), normal, curvature, ao_baked, z_norm).x;
        let hv = eval_prefix(height_src_reg, pos + bitangent * eps, uv + vec2<f32>(0.0, uv_eps), normal, curvature, ao_baked, z_norm).x;
        let dx = (hu - h0) * bump_strength * 4.0;
        let dy = (hv - h0) * bump_strength * 4.0;
        ts_n = normalize(vec3<f32>(-dx, -dy, 1.0));
    }

    albedo_out[tid] = pack_rgba8(albedo.x, albedo.y, albedo.z, 1.0);
    // glTF 2.0 metallic-roughness packing: R = 0, G = roughness, B = metallic
    mr_out[tid] = pack_rgba8(0.0, roughness, metallic, 1.0);
    normal_out[tid] = pack_rgba8(ts_n.x * 0.5 + 0.5, ts_n.y * 0.5 + 0.5, ts_n.z * 0.5 + 0.5, 1.0);
    ao_out[tid] = pack_u8(ao_final);

    if params.outputs_b.w != NO_REG {
        let em = clamp(regs[params.outputs_b.w].xyz, vec3<f32>(0.0), vec3<f32>(1.0));
        emissive_out[tid] = pack_rgba8(em.x, em.y, em.z, 1.0);
    } else {
        emissive_out[tid] = pack_rgba8(0.0, 0.0, 0.0, 1.0);
    }
}
