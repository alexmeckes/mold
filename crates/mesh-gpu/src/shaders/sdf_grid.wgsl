// High-resolution (64^3 .. 256^3) 3D Signed Distance Field voxel grid evaluator.
// Matches `mesh_model::game::sdf_blend` primitive math, X-symmetry mirroring, and
// commutative C^2 cubic polynomial smooth-min / smooth-max CSG blending.

struct SdfGridParams {
    // origin.xyz, step
    origin_step: vec4<f32>,
    // dims.x, dims.y, dims.z, op_count
    dims_count: vec4<u32>,
    // z_offset (for banded dispatch on huge grids), total_nz, pad, pad
    band_info: vec4<u32>,
}

// 128 bytes (8 x vec4), zero implicit padding in std430.
// kind: 0 = Sphere, 1 = Capsule (uniform / tapered / dual-sphere), 2 = RoundedBox,
//       3 = Ellipsoid, 4 = Torus, 5 = Cylinder
// bool_op: 0 = Union, 1 = Subtract, 2 = Intersect
// flags: bit 0 = mirror_x, bits 1..2 = capsule sub-mode (0 = uniform, 1 = dual-sphere, 2 = tapered)
struct SdfOp {
    // x = kind, y = bool_op, z = flags, w = bitcast<u32>(blend_radius)
    header: vec4<u32>,
    // Sphere: center.xyz, radius
    // Capsule: start.xyz, radius_start
    // Box/Ellipsoid/Torus/Cylinder: center.xyz, param (radius / min_radius / major_radius / radius)
    p0: vec4<f32>,
    // Capsule: ba.xyz (end - start), radius_end (or end.xyz for dual-sphere)
    // Box: inner_extents.xyz, radius
    // Ellipsoid: inv_radii.xyz, min_radius
    // Torus: axis.xyz, minor_radius
    // Cylinder: axis.xyz, half_height
    p1: vec4<f32>,
    // Capsule tapered: (l2, il2, rr, a2); uniform: (il2, 0, 0, 0)
    // Ellipsoid: inv_radii_sq.xyz, 0.0
    p2: vec4<f32>,
    // rot0.xyz = inv_rot row 0; rot0.w = k_coeff (for tapered capsule)
    rot0: vec4<f32>,
    // rot1.xyz = inv_rot row 1
    rot1: vec4<f32>,
    // rot2.xyz = inv_rot row 2
    rot2: vec4<f32>,
    // Reserved / extra params for exact 128-byte stride
    extra: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: SdfGridParams;
@group(0) @binding(1) var<storage, read> ops: array<SdfOp>;
@group(0) @binding(2) var<storage, read_write> field_out: array<f32>;

const INF_SDF: f32 = 1.0e30;

fn smin_cubic(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1.0e-7 {
        return min(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * h * k * (1.0 / 6.0);
}

fn smax_cubic(a: f32, b: f32, k: f32) -> f32 {
    return -smin_cubic(-a, -b, k);
}

fn mat3_mul(op: SdfOp, v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(op.rot0.xyz, v),
        dot(op.rot1.xyz, v),
        dot(op.rot2.xyz, v),
    );
}

fn eval_primitive(op: SdfOp, p: vec3<f32>) -> f32 {
    let kind = op.header.x;
    if kind == 0u {
        // Sphere
        return length(p - op.p0.xyz) - op.p0.w;
    } else if kind == 1u {
        // Capsule: submode in bits 1..2 of flags
        let submode = (op.header.z >> 1u) & 3u;
        if submode == 0u {
            // Uniform capsule: p0=(start, r), p1=(ba, r), p2.x=il2
            let pa = p - op.p0.xyz;
            let ba = op.p1.xyz;
            let h = clamp(dot(pa, ba) * op.p2.x, 0.0, 1.0);
            return length(pa - ba * h) - op.p0.w;
        } else if submode == 1u {
            // Dual-sphere degenerate capsule: p0=(start, r0), p1=(end, r1)
            let d0 = length(p - op.p0.xyz) - op.p0.w;
            let d1 = length(p - op.p1.xyz) - op.p1.w;
            return min(d0, d1);
        } else {
            // Tapered capsule (exact round-cone SDF matching sdf_blend.rs)
            let pa = p - op.p0.xyz;
            let ba = op.p1.xyz;
            let l2 = op.p2.x;
            let il2 = op.p2.y;
            let rr = op.p2.z;
            let a2 = op.p2.w;
            let k_coeff = op.rot0.w;
            let r_start = op.p0.w;
            let r_end = op.p1.w;

            let y = dot(pa, ba);
            let z = y - l2;
            let q = pa * l2 - ba * y;
            let x2 = dot(q, q);
            let y2 = y * y * l2;
            let z2 = z * z * l2;
            let k = k_coeff * x2;
            let sz = select(-1.0, 1.0, z >= 0.0);
            if sz * a2 * z2 > k {
                return sqrt(x2 + z2) * il2 - r_end;
            }
            let sy = select(-1.0, 1.0, y >= 0.0);
            if sy * a2 * y2 < k {
                return sqrt(x2 + y2) * il2 - r_start;
            }
            return (sqrt(max(x2 * a2 * il2, 0.0)) + y * rr) * il2 - r_start;
        }
    } else if kind == 2u {
        // Oriented RoundedBox: p0.xyz=center, p1=(inner_extents, radius), rot=inv_rot
        let q = mat3_mul(op, p - op.p0.xyz);
        let d = abs(q) - op.p1.xyz;
        let outside = length(max(d, vec3<f32>(0.0)));
        let inside = min(max(d.x, max(d.y, d.z)), 0.0);
        return outside + inside - op.p1.w;
    } else if kind == 3u {
        // Oriented Ellipsoid: p0.xyz=center, p1=(inv_radii, min_radius), p2.xyz=inv_radii_sq
        let q = mat3_mul(op, p - op.p0.xyz);
        let k0 = length(q * op.p1.xyz);
        if k0 <= 1.0e-7 {
            return -op.p1.w;
        }
        let k1 = length(q * op.p2.xyz);
        return k0 * (k0 - 1.0) / max(k1, 1.0e-12);
    } else if kind == 4u {
        // Oriented Torus: p0=(center, major_radius), p1=(axis, minor_radius)
        let d = p - op.p0.xyz;
        let z = dot(d, op.p1.xyz);
        let r_xy = sqrt(max(dot(d, d) - z * z, 0.0));
        let qx = r_xy - op.p0.w;
        return sqrt(qx * qx + z * z) - op.p1.w;
    } else {
        // Oriented Capped Cylinder (kind == 5): p0=(center, radius), p1=(axis, half_height)
        let d = p - op.p0.xyz;
        let z = dot(d, op.p1.xyz);
        let r_xy = sqrt(max(dot(d, d) - z * z, 0.0));
        let dx = r_xy - op.p0.w;
        let dy = abs(z) - op.p1.w;
        let outside = length(max(vec2<f32>(dx, dy), vec2<f32>(0.0)));
        let inside = min(max(dx, dy), 0.0);
        return outside + inside;
    }
}

@compute @workgroup_size(4, 4, 4)
fn eval_sdf_grid(@builtin(global_invocation_id) gid: vec3<u32>) {
    let nx = params.dims_count.x;
    let ny = params.dims_count.y;
    let nz_band = params.dims_count.z;
    if gid.x >= nx || gid.y >= ny || gid.z >= nz_band {
        return;
    }

    let z_global = gid.z + params.band_info.x;
    let origin = params.origin_step.xyz;
    let step = params.origin_step.w;
    let p = origin + vec3<f32>(f32(gid.x), f32(gid.y), f32(z_global)) * step;

    let op_count = params.dims_count.w;
    var acc: f32 = INF_SDF;
    var initialized: bool = false;

    for (var i: u32 = 0u; i < op_count; i = i + 1u) {
        let op = ops[i];
        let blend_k = bitcast<f32>(op.header.w);
        let mirror_x = (op.header.z & 1u) != 0u;

        var d = eval_primitive(op, p);
        if mirror_x {
            let pm = vec3<f32>(-p.x, p.y, p.z);
            let dm = eval_primitive(op, pm);
            d = smin_cubic(d, dm, blend_k);
        }

        if !initialized {
            acc = d;
            initialized = true;
        } else {
            let bool_op = op.header.y;
            if bool_op == 0u {
                acc = smin_cubic(acc, d, blend_k);
            } else if bool_op == 1u {
                acc = smax_cubic(acc, -d, blend_k);
            } else {
                acc = smax_cubic(acc, d, blend_k);
            }
        }
    }

    let idx = gid.x + nx * (gid.y + ny * gid.z);
    field_out[idx] = acc;
}
