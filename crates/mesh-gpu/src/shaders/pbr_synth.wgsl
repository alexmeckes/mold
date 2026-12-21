// Pure-WGSL 2K/4K Procedural PBR Texture Synthesizer.
// Computes deterministic 3D gradient noise, 4-octave FBM, 3D Voronoi cellular cracks,
// 6 procedural material presets, directional top-coat layering (snow/moss/dust/rust),
// up to 32 3D-projected SDF decals, finite-difference tangent-space bump normals,
// and packs glTF 2.0 compatible RGBA8 albedo, metallic-roughness, normal, and AO maps.

struct PbrParams {
    // x = width, y = band_height, z = y_offset, w = full_height
    dims: vec4<u32>,
    // x = preset (0..5), y = seed, z = top_coat (0=none, 1=snow, 2=moss, 3=dust, 4=rust), w = decal_count
    modes: vec4<u32>,
    // x = scale, y = wear_amount, z = grime_amount, w = bump_strength
    material_a: vec4<f32>,
    // x = roughness_bias, y = top_coat_amount, z = top_coat_threshold, w = has_base_color (>0.5)
    material_b: vec4<f32>,
    // rgb = base_color override, w = has_secondary_color (>0.5)
    base_color_override: vec4<f32>,
    // rgb = secondary_color override, w = texel_world_step (for bump finite differences)
    secondary_color_override: vec4<f32>,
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

// 80 bytes (5 x vec4), exact std430 layout.
struct GpuDecal {
    // xyz = position, w = radius
    pos_radius: vec4<f32>,
    // xyz = unit normal, w = depth
    normal_depth: vec4<f32>,
    // xyz = unit tangent U, w = opacity
    tangent_opacity: vec4<f32>,
    // xyz = color override, w = bitcast<f32>(kind | (flags << 8))
    // flags: bit 0 = has_color, bit 1 = has_metallic, bit 2 = has_roughness
    color_kind: vec4<f32>,
    // x = metallic override, y = roughness override, z = cos_rot, w = sin_rot
    mr_rot: vec4<f32>,
}

struct PbrSample {
    albedo: vec3<f32>,
    roughness: f32,
    metallic: f32,
    height: f32,
}

@group(0) @binding(0) var<uniform> params: PbrParams;
@group(0) @binding(1) var<storage, read> texels: array<PbrTexel>;
@group(0) @binding(2) var<storage, read> ao_in: array<f32>;
@group(0) @binding(3) var<storage, read> decals: array<GpuDecal>;
@group(0) @binding(4) var<storage, read_write> albedo_out: array<u32>;
@group(0) @binding(5) var<storage, read_write> mr_out: array<u32>;
@group(0) @binding(6) var<storage, read_write> normal_out: array<u32>;
@group(0) @binding(7) var<storage, read_write> ao_out: array<u32>;

const TAU: f32 = 6.28318530717958647692;

fn hash3u(ix: i32, iy: i32, iz: i32, seed: u32) -> u32 {
    var h = bitcast<u32>(ix) * 374761393u
        + bitcast<u32>(iy) * 668265263u
        + bitcast<u32>(iz) * 2147483647u
        + seed * 1597334677u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return h ^ (h >> 16u);
}

fn grad3_dot(h: u32, p: vec3<f32>) -> f32 {
    let idx = h & 15u;
    switch idx {
        case 0u: { return p.x + p.y; }
        case 1u: { return -p.x + p.y; }
        case 2u: { return p.x - p.y; }
        case 3u: { return -p.x - p.y; }
        case 4u: { return p.x + p.z; }
        case 5u: { return -p.x + p.z; }
        case 6u: { return p.x - p.z; }
        case 7u: { return -p.x - p.z; }
        case 8u: { return p.y + p.z; }
        case 9u: { return -p.y + p.z; }
        case 10u: { return p.y - p.z; }
        case 11u: { return -p.y - p.z; }
        case 12u: { return p.x + p.y; }
        case 13u: { return -p.x + p.y; }
        case 14u: { return -p.y + p.z; }
        default: { return -p.y - p.z; }
    }
}

fn fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn noise3(p: vec3<f32>, seed: u32) -> f32 {
    let fl = floor(p);
    let ix = i32(fl.x);
    let iy = i32(fl.y);
    let iz = i32(fl.z);
    let f = p - fl;
    let u = fade(f.x);
    let v = fade(f.y);
    let w = fade(f.z);

    let n000 = grad3_dot(hash3u(ix, iy, iz, seed), f - vec3<f32>(0.0, 0.0, 0.0));
    let n100 = grad3_dot(hash3u(ix + 1, iy, iz, seed), f - vec3<f32>(1.0, 0.0, 0.0));
    let n010 = grad3_dot(hash3u(ix, iy + 1, iz, seed), f - vec3<f32>(0.0, 1.0, 0.0));
    let n110 = grad3_dot(hash3u(ix + 1, iy + 1, iz, seed), f - vec3<f32>(1.0, 1.0, 0.0));
    let n001 = grad3_dot(hash3u(ix, iy, iz + 1, seed), f - vec3<f32>(0.0, 0.0, 1.0));
    let n101 = grad3_dot(hash3u(ix + 1, iy, iz + 1, seed), f - vec3<f32>(1.0, 0.0, 1.0));
    let n011 = grad3_dot(hash3u(ix, iy + 1, iz + 1, seed), f - vec3<f32>(0.0, 1.0, 1.0));
    let n111 = grad3_dot(hash3u(ix + 1, iy + 1, iz + 1, seed), f - vec3<f32>(1.0, 1.0, 1.0));

    let nx00 = mix(n000, n100, u);
    let nx10 = mix(n010, n110, u);
    let nx01 = mix(n001, n101, u);
    let nx11 = mix(n011, n111, u);
    let nxy0 = mix(nx00, nx10, v);
    let nxy1 = mix(nx01, nx11, v);
    return mix(nxy0, nxy1, w);
}

fn fbm3(p: vec3<f32>, seed: u32) -> f32 {
    var sum: f32 = 0.0;
    var amp: f32 = 0.5;
    var freq: f32 = 1.0;
    for (var o: u32 = 0u; o < 4u; o = o + 1u) {
        sum = sum + amp * noise3(p * freq, seed + o * 1013u);
        freq = freq * 2.03;
        amp = amp * 0.5;
    }
    return clamp(sum * 0.5 + 0.5, 0.0, 1.0);
}

// Returns vec2(nearest_dist, edge_dist = f2 - f1) for cellular cracks & stonework.
fn voronoi3(p: vec3<f32>, seed: u32) -> vec2<f32> {
    let fl = floor(p);
    let ix = i32(fl.x);
    let iy = i32(fl.y);
    let iz = i32(fl.z);
    let f = p - fl;

    var f1: f32 = 10.0;
    var f2: f32 = 10.0;
    for (var dz: i32 = -1; dz <= 1; dz = dz + 1) {
        for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
            for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
                let h0 = hash3u(ix + dx, iy + dy, iz + dz, seed);
                let h1 = hash3u(ix + dx, iy + dy, iz + dz, seed + 7919u);
                let h2 = hash3u(ix + dx, iy + dy, iz + dz, seed + 15823u);
                let jitter = vec3<f32>(
                    f32(h0 & 1023u) * (1.0 / 1024.0),
                    f32(h1 & 1023u) * (1.0 / 1024.0),
                    f32(h2 & 1023u) * (1.0 / 1024.0),
                );
                let diff = vec3<f32>(f32(dx), f32(dy), f32(dz)) + jitter - f;
                let dist = length(diff);
                if dist < f1 {
                    f2 = f1;
                    f1 = dist;
                } else if dist < f2 {
                    f2 = dist;
                }
            }
        }
    }
    return vec2<f32>(f1, max(f2 - f1, 0.0));
}

fn eval_material_base(p: vec3<f32>, n: vec3<f32>, curvature: f32, ao: f32) -> PbrSample {
    let preset = params.modes.x;
    let seed = params.modes.y;
    let scale = params.material_a.x;
    let wear = params.material_a.y;
    let grime = params.material_a.z;
    let rough_bias = params.material_b.x;
    let has_base = params.material_b.w > 0.5;
    let has_sec = params.base_color_override.w > 0.5;

    let ps = p * scale;
    let fbm_lo = fbm3(ps, seed);
    let fbm_hi = fbm3(ps * 3.1, seed + 4099u);
    let cavity = clamp((1.0 - ao) * 1.4 + max(-curvature, 0.0) * 0.6, 0.0, 1.0);
    let edge_wear = clamp(max(curvature, 0.0) * 1.3 + (fbm_hi - 0.45) * 0.6, 0.0, 1.0) * wear;

    var albedo = vec3<f32>(0.5);
    var roughness: f32 = 0.5;
    var metallic: f32 = 0.0;
    var height: f32 = fbm_lo;

    if preset == 0u {
        // PaintedMetal
        let paint = select(vec3<f32>(0.18, 0.34, 0.44), params.base_color_override.xyz, has_base);
        let bare = select(vec3<f32>(0.68, 0.71, 0.75), params.secondary_color_override.xyz, has_sec);
        let chip_mask = smoothstep(0.58, 0.72, edge_wear + fbm_hi * 0.28 * wear);
        albedo = mix(paint * (0.88 + 0.24 * fbm_lo), bare, chip_mask);
        metallic = mix(0.12, 0.92, chip_mask);
        roughness = mix(0.42 + 0.18 * fbm_lo, 0.24 + 0.14 * fbm_hi, chip_mask);
        height = mix(0.55 + 0.12 * fbm_lo, 0.32 + 0.08 * fbm_hi, chip_mask);
    } else if preset == 1u {
        // BrushedMetal
        let base_c = select(vec3<f32>(0.72, 0.74, 0.77), params.base_color_override.xyz, has_base);
        let streak = fbm3(vec3<f32>(ps.x * 0.6, ps.y * 6.5, ps.z * 6.5), seed + 911u);
        albedo = base_c * (0.86 + 0.24 * streak);
        metallic = 0.94;
        roughness = 0.22 + 0.22 * streak + 0.14 * wear * fbm_hi;
        height = 0.5 + 0.25 * (streak - 0.5);
    } else if preset == 2u {
        // WeatheredStone
        let stone = select(vec3<f32>(0.42, 0.41, 0.38), params.base_color_override.xyz, has_base);
        let crack_c = select(vec3<f32>(0.20, 0.19, 0.17), params.secondary_color_override.xyz, has_sec);
        let vor = voronoi3(ps * 0.85, seed + 307u);
        let crack = 1.0 - smoothstep(0.02, 0.12, vor.y);
        albedo = mix(stone * (0.78 + 0.40 * fbm_lo), crack_c, crack * 0.75);
        metallic = 0.0;
        roughness = clamp(0.76 + 0.18 * fbm_hi + 0.10 * crack, 0.1, 0.98);
        height = clamp(0.65 * fbm_lo + 0.35 * vor.x - 0.45 * crack, 0.0, 1.0);
    } else if preset == 3u {
        // WoodGrain
        let light_w = select(vec3<f32>(0.54, 0.36, 0.20), params.base_color_override.xyz, has_base);
        let dark_w = select(vec3<f32>(0.28, 0.16, 0.08), params.secondary_color_override.xyz, has_sec);
        let warp = fbm3(ps * 0.75, seed + 521u) * 1.4;
        let radial = length(vec2<f32>(ps.x, ps.z)) * 3.2 + warp;
        let ring = 0.5 + 0.5 * sin(radial * TAU);
        let fibers = fbm3(vec3<f32>(ps.x * 5.0, ps.y * 0.5, ps.z * 5.0), seed + 1777u);
        let grain = clamp(ring * 0.72 + fibers * 0.28, 0.0, 1.0);
        albedo = mix(dark_w, light_w, grain);
        metallic = 0.0;
        roughness = 0.62 + 0.22 * (1.0 - grain);
        height = 0.45 + 0.35 * grain;
    } else if preset == 4u {
        // Concrete
        let base_c = select(vec3<f32>(0.56, 0.56, 0.54), params.base_color_override.xyz, has_base);
        let pores = voronoi3(ps * 2.2, seed + 613u);
        let pit = 1.0 - smoothstep(0.0, 0.22, pores.x);
        albedo = base_c * (0.82 + 0.30 * fbm_lo - 0.18 * pit);
        metallic = 0.0;
        roughness = clamp(0.82 + 0.14 * fbm_hi + 0.08 * pit, 0.2, 0.99);
        height = clamp(0.55 + 0.28 * (fbm_lo - 0.5) - 0.35 * pit, 0.0, 1.0);
    } else {
        // ScifiPanel (preset == 5)
        let panel_c = select(vec3<f32>(0.24, 0.28, 0.34), params.base_color_override.xyz, has_base);
        let trim_c = select(vec3<f32>(0.12, 0.15, 0.19), params.secondary_color_override.xyz, has_sec);
        let cell = abs(fract(ps * 0.5) - vec3<f32>(0.5));
        let seam_d = min(cell.x, min(cell.y, cell.z));
        let seam = 1.0 - smoothstep(0.015, 0.045, seam_d);
        albedo = mix(panel_c * (0.90 + 0.20 * fbm_lo), trim_c, seam);
        metallic = mix(0.78, 0.35, seam);
        roughness = mix(0.30 + 0.16 * fbm_hi, 0.64, seam);
        height = mix(0.62 + 0.08 * fbm_hi, 0.18, seam);
    }

    // Grime in cavities
    let grime_mask = clamp(cavity * grime * (0.65 + 0.7 * fbm_hi), 0.0, 0.85);
    albedo = mix(albedo, vec3<f32>(0.09, 0.08, 0.07), grime_mask);
    roughness = clamp(mix(roughness, 0.92, grime_mask) + rough_bias, 0.04, 0.99);

    // Optional directional top-coat (1=snow, 2=moss, 3=dust, 4=rust_streaks)
    let top_coat = params.modes.z;
    if top_coat != 0u {
        let tc_amt = params.material_b.y;
        let tc_thr = params.material_b.z;
        let up_dot = clamp(n.z, 0.0, 1.0);
        let tc_noise = fbm3(ps * 1.4, seed + 8821u);
        var tc_mask: f32 = 0.0;
        var tc_col = vec3<f32>(0.9);
        var tc_rough: f32 = 0.8;
        var tc_metal: f32 = 0.0;
        var tc_h: f32 = height;

        if top_coat == 1u {
            // Snow
            tc_mask = smoothstep(tc_thr - 0.12, tc_thr + 0.18, up_dot + (tc_noise - 0.5) * 0.35) * tc_amt;
            tc_col = vec3<f32>(0.90, 0.93, 0.96) * (0.92 + 0.08 * tc_noise);
            tc_rough = 0.78;
            tc_h = mix(height, 0.85, tc_mask);
        } else if top_coat == 2u {
            // Moss
            tc_mask = smoothstep(tc_thr - 0.15, tc_thr + 0.15, up_dot * 0.85 + cavity * 0.35 + (tc_noise - 0.5) * 0.4) * tc_amt;
            tc_col = mix(vec3<f32>(0.14, 0.28, 0.10), vec3<f32>(0.24, 0.40, 0.14), tc_noise);
            tc_rough = 0.88;
            tc_h = mix(height, 0.72 + 0.15 * tc_noise, tc_mask);
        } else if top_coat == 3u {
            // Dust
            tc_mask = smoothstep(tc_thr - 0.20, tc_thr + 0.20, up_dot + (tc_noise - 0.5) * 0.3) * tc_amt;
            tc_col = vec3<f32>(0.62, 0.56, 0.46);
            tc_rough = 0.92;
            tc_h = height;
        } else {
            // RustStreaks
            let streak_n = fbm3(vec3<f32>(ps.x * 2.5, ps.y * 2.5, ps.z * 0.45), seed + 9941u);
            tc_mask = smoothstep(tc_thr - 0.15, tc_thr + 0.20, cavity * 0.6 + streak_n * 0.75) * tc_amt;
            tc_col = mix(vec3<f32>(0.36, 0.14, 0.06), vec3<f32>(0.54, 0.24, 0.09), tc_noise);
            tc_rough = 0.86;
            tc_h = mix(height, 0.40 + 0.20 * streak_n, tc_mask);
        }
        albedo = mix(albedo, tc_col, tc_mask);
        roughness = mix(roughness, tc_rough, tc_mask);
        metallic = mix(metallic, tc_metal, tc_mask);
        height = tc_h;
    }

    // Apply 3D-projected SDF decals
    let decal_count = min(params.modes.w, 32u);
    for (var di: u32 = 0u; di < decal_count; di = di + 1u) {
        let dec = decals[di];
        let rel = p - dec.pos_radius.xyz;
        let dn = dec.normal_depth.xyz;
        let depth_dist = abs(dot(rel, dn));
        if depth_dist > dec.normal_depth.w {
            continue;
        }
        let du = dec.tangent_opacity.xyz;
        let dv = cross(dn, du);
        let raw_x = dot(rel, du);
        let raw_y = dot(rel, dv);
        let cos_r = dec.mr_rot.z;
        let sin_r = dec.mr_rot.w;
        let lx = (raw_x * cos_r - raw_y * sin_r) / max(dec.pos_radius.w, 1.0e-5);
        let ly = (raw_x * sin_r + raw_y * cos_r) / max(dec.pos_radius.w, 1.0e-5);
        let r2 = lx * lx + ly * ly;
        if r2 > 1.25 {
            continue;
        }
        let r = sqrt(r2);
        let packed_kind = bitcast<u32>(dec.color_kind.w);
        let kind = packed_kind & 255u;
        let flags = packed_kind >> 8u;

        var shape_mask: f32 = 0.0;
        var def_col = vec3<f32>(0.25);
        var def_metal: f32 = 0.8;
        var def_rough: f32 = 0.35;
        var dh: f32 = 0.0;

        if kind == 0u {
            // BoltRing: 6 bolts on ring r=0.72 + outer groove
            let angle = atan2(ly, lx);
            let bolt_a = (fract(angle / (TAU / 6.0) + 0.5) - 0.5) * (TAU / 6.0);
            let bx = r * cos(bolt_a) - 0.72;
            let by = r * sin(bolt_a);
            let bd = sqrt(bx * bx + by * by);
            let bolt = 1.0 - smoothstep(0.10, 0.14, bd);
            let ring = 1.0 - smoothstep(0.03, 0.06, abs(r - 0.90));
            shape_mask = max(bolt, ring * 0.7);
            def_col = vec3<f32>(0.55, 0.58, 0.62);
            dh = bolt * 0.25 - ring * 0.15;
        } else if kind == 1u {
            // VentGrille: horizontal slats inside box
            if abs(lx) < 0.88 && abs(ly) < 0.72 {
                let slat = 1.0 - smoothstep(0.18, 0.26, abs(fract(ly * 4.5 + 0.5) - 0.5));
                shape_mask = slat;
                def_col = vec3<f32>(0.08, 0.09, 0.10);
                def_metal = 0.2;
                def_rough = 0.75;
                dh = -0.30 * slat;
            }
        } else if kind == 2u {
            // WarningStripe: diagonal hazard stripes
            if abs(lx) < 0.92 && abs(ly) < 0.42 {
                let stripe = smoothstep(0.45, 0.55, fract((lx + ly) * 3.0));
                shape_mask = 0.95;
                def_col = mix(vec3<f32>(0.08, 0.08, 0.08), vec3<f32>(0.92, 0.72, 0.08), stripe);
                def_metal = 0.05;
                def_rough = 0.48;
                dh = 0.04;
            }
        } else if kind == 3u {
            // CrackImpact: radial Voronoi fractures
            let cn = voronoi3(vec3<f32>(lx * 3.5, ly * 3.5, 0.5), seed + di * 97u);
            let crack = (1.0 - smoothstep(0.02, 0.14, cn.y)) * (1.0 - smoothstep(0.35, 0.98, r));
            shape_mask = crack;
            def_col = vec3<f32>(0.09, 0.08, 0.08);
            def_metal = 0.0;
            def_rough = 0.92;
            dh = -0.38 * crack;
        } else if kind == 4u {
            // ScorchMark: radial soot cloud
            let sn = fbm3(vec3<f32>(lx * 2.5, ly * 2.5, 1.0), seed + di * 131u);
            shape_mask = clamp((1.0 - r * 0.95) * (0.65 + 0.55 * sn), 0.0, 1.0);
            def_col = vec3<f32>(0.07, 0.06, 0.05);
            def_metal = 0.0;
            def_rough = 0.94;
            dh = -0.08 * shape_mask;
        } else if kind == 5u {
            // CarvedRune: glowing concentric rune ring + vertical glyph bar
            let ring = 1.0 - smoothstep(0.04, 0.09, abs(r - 0.65));
            let bar = (1.0 - smoothstep(0.05, 0.09, abs(lx))) * step(abs(ly), 0.70);
            let cross_bar = (1.0 - smoothstep(0.05, 0.09, abs(ly - 0.22))) * step(abs(lx), 0.45);
            shape_mask = clamp(max(ring, max(bar, cross_bar)), 0.0, 1.0);
            def_col = vec3<f32>(0.22, 0.85, 0.96);
            def_metal = 0.1;
            def_rough = 0.25;
            dh = -0.25 * shape_mask;
        } else {
            // PanelSeam: crisp recessed line
            if abs(lx) < 0.95 {
                shape_mask = 1.0 - smoothstep(0.03, 0.07, abs(ly));
                def_col = vec3<f32>(0.10, 0.11, 0.13);
                def_metal = 0.3;
                def_rough = 0.72;
                dh = -0.22 * shape_mask;
            }
        }

        let depth_fade = 1.0 - smoothstep(dec.normal_depth.w * 0.65, dec.normal_depth.w, depth_dist);
        let alpha = clamp(shape_mask * depth_fade * dec.tangent_opacity.w, 0.0, 1.0);
        if alpha > 0.001 {
            let col = select(def_col, dec.color_kind.xyz, (flags & 1u) != 0u);
            let met = select(def_metal, dec.mr_rot.x, (flags & 2u) != 0u);
            let rou = select(def_rough, dec.mr_rot.y, (flags & 4u) != 0u);
            albedo = mix(albedo, col, alpha);
            metallic = mix(metallic, met, alpha);
            roughness = mix(roughness, rou, alpha);
            height = clamp(height + dh * alpha, 0.0, 1.0);
        }
    }

    return PbrSample(clamp(albedo, vec3<f32>(0.0), vec3<f32>(1.0)), roughness, metallic, height);
}

fn pack_rgba8(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let ru = u32(round(clamp(r, 0.0, 1.0) * 255.0));
    let gu = u32(round(clamp(g, 0.0, 1.0) * 255.0));
    let bu = u32(round(clamp(b, 0.0, 1.0) * 255.0));
    let au = u32(round(clamp(a, 0.0, 1.0) * 255.0));
    return ru | (gu << 8u) | (bu << 16u) | (au << 24u);
}

@compute @workgroup_size(8, 8, 1)
fn synth_pbr_texels(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = params.dims.x;
    let bh = params.dims.y;
    if gid.x >= w || gid.y >= bh {
        return;
    }

    let idx = gid.y * w + gid.x;
    let tex = texels[idx];
    if tex.valid == 0u {
        albedo_out[idx] = pack_rgba8(0.0, 0.0, 0.0, 1.0);
        mr_out[idx] = pack_rgba8(0.0, 0.5, 0.0, 1.0);
        normal_out[idx] = pack_rgba8(0.5, 0.5, 1.0, 1.0);
        ao_out[idx] = 255u;
        return;
    }

    let n = normalize(tex.normal);
    let t_raw = tex.tangent;
    let t_len = length(t_raw);
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.x) < 0.9);
    let t = select(normalize(cross(up, n)), normalize(t_raw - n * dot(t_raw, n)), t_len > 1.0e-5);
    let handed = select(-1.0, 1.0, tex.handedness >= 0.0);
    let b = normalize(cross(n, t) * handed);

    let ao = clamp(ao_in[idx], 0.0, 1.0);
    let center = eval_material_base(tex.world_pos, n, tex.curvature, ao);

    // Finite-difference tangent-space bump normal from procedural heightfield
    let bump_strength = params.material_a.w;
    let eps = max(params.secondary_color_override.w, 1.0e-4);
    var ts_n = vec3<f32>(0.0, 0.0, 1.0);
    if bump_strength > 1.0e-5 {
        let h_u = eval_material_base(tex.world_pos + t * eps, n, tex.curvature, ao).height;
        let h_v = eval_material_base(tex.world_pos + b * eps, n, tex.curvature, ao).height;
        let dhu = (h_u - center.height) / eps;
        let dhv = (h_v - center.height) / eps;
        let strength = bump_strength * 0.06;
        ts_n = normalize(vec3<f32>(-dhu * strength, -dhv * strength, 1.0));
    }

    albedo_out[idx] = pack_rgba8(center.albedo.x, center.albedo.y, center.albedo.z, 1.0);
    // glTF 2.0 metallicRoughnessTexture: G = roughness, B = metallic
    mr_out[idx] = pack_rgba8(0.0, center.roughness, center.metallic, 1.0);
    normal_out[idx] = pack_rgba8(ts_n.x * 0.5 + 0.5, ts_n.y * 0.5 + 0.5, ts_n.z * 0.5 + 0.5, 1.0);
    ao_out[idx] = u32(round(ao * 255.0));
}
