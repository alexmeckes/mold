// Pure-WGSL GPU Block Texture Encoder for BC1 (RGB), BC4 (R), and BC5 (RG).
// Dispatches @compute @workgroup_size(8, 8, 1) where each invocation encodes one 4x4 block.
// Outputs bit-exact Khronos / D3D11 BC1 (8 B/block), BC4 (8 B/block), and BC5 (16 B/block) blocks.

struct BcnParams {
    // x = image_width, y = band_height_px, z = blocks_x, w = band_blocks_y
    dims: vec4<u32>,
    // x = mode (0 = BC1 RGB, 1 = BC4 R, 2 = BC5 RG), y..w reserved
    cfg: vec4<u32>,
}

@group(0) @binding(0) var<uniform> params: BcnParams;
// Packed RGBA8 pixels for the current horizontal band: r | (g << 8) | (b << 16) | (a << 24).
@group(0) @binding(1) var<storage, read> pixels_rgba: array<u32>;
// Output compressed block words: 2 u32/block for BC1/BC4, 4 u32/block for BC5.
@group(0) @binding(2) var<storage, read_write> out_words: array<u32>;

fn unpack_rgb(packed: u32) -> vec3<f32> {
    return vec3<f32>(
        f32(packed & 0xffu),
        f32((packed >> 8u) & 0xffu),
        f32((packed >> 16u) & 0xffu),
    );
}

fn pack_rgb565(c: vec3<f32>) -> u32 {
    let r = u32(clamp(floor(c.x * (31.0 / 255.0) + 0.5), 0.0, 31.0));
    let g = u32(clamp(floor(c.y * (63.0 / 255.0) + 0.5), 0.0, 63.0));
    let b = u32(clamp(floor(c.z * (31.0 / 255.0) + 0.5), 0.0, 31.0));
    return (r << 11u) | (g << 5u) | b;
}

fn unpack_rgb565(c: u32) -> vec3<f32> {
    let r5 = (c >> 11u) & 31u;
    let g6 = (c >> 5u) & 63u;
    let b5 = c & 31u;
    let r = (r5 << 3u) | (r5 >> 2u);
    let g = (g6 << 2u) | (g6 >> 4u);
    let b = (b5 << 3u) | (b5 >> 2u);
    return vec3<f32>(f32(r), f32(g), f32(b));
}

fn eval_bc1_candidate(block_rgb: ptr<function, array<vec3<f32>, 16>>, c0: u32, c1: u32) -> vec2<u32> {
    let p0 = unpack_rgb565(c0);
    let p1 = unpack_rgb565(c1);
    var pal: array<vec3<f32>, 4>;
    pal[0] = p0;
    pal[1] = p1;
    if c0 > c1 {
        pal[2] = floor((2.0 * p0 + p1 + vec3<f32>(1.0)) / 3.0);
        pal[3] = floor((p0 + 2.0 * p1 + vec3<f32>(1.0)) / 3.0);
    } else {
        pal[2] = floor((p0 + p1) * 0.5);
        pal[3] = vec3<f32>(0.0);
    }

    var total_err: f32 = 0.0;
    var indices: u32 = 0u;
    let count: u32 = select(3u, 4u, c0 > c1);
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let px = (*block_rgb)[i];
        var best_k: u32 = 0u;
        var best_e: f32 = 1.0e30;
        for (var k: u32 = 0u; k < count; k = k + 1u) {
            let d = px - pal[k];
            let e = dot(d, d);
            if e < best_e {
                best_e = e;
                best_k = k;
            }
        }
        indices = indices | (best_k << (i * 2u));
        total_err = total_err + best_e;
    }
    return vec2<u32>(u32(min(total_err, 4.0e9)), indices);
}

fn encode_bc1_block_gpu(block_rgb: ptr<function, array<vec3<f32>, 16>>) -> vec2<u32> {
    var min_c = vec3<f32>(255.0);
    var max_c = vec3<f32>(0.0);
    var mean = vec3<f32>(0.0);
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let px = (*block_rgb)[i];
        min_c = min(min_c, px);
        max_c = max(max_c, px);
        mean = mean + px;
    }
    mean = mean * (1.0 / 16.0);

    // 3x3 covariance matrix for principal color axis (power iteration).
    var cov0 = vec3<f32>(0.0);
    var cov1 = vec3<f32>(0.0);
    var cov2 = vec3<f32>(0.0);
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let d = (*block_rgb)[i] - mean;
        cov0 = cov0 + d.x * d;
        cov1 = cov1 + d.y * d;
        cov2 = cov2 + d.z * d;
    }
    var axis = max_c - min_c;
    for (var it: u32 = 0u; it < 6u; it = it + 1u) {
        let next = vec3<f32>(dot(cov0, axis), dot(cov1, axis), dot(cov2, axis));
        let l = length(next);
        if l > 1.0e-6 {
            axis = next / l;
        } else {
            break;
        }
    }

    var min_proj: f32 = 1.0e30;
    var max_proj: f32 = -1.0e30;
    var min_px = (*block_rgb)[0];
    var max_px = (*block_rgb)[0];
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let px = (*block_rgb)[i];
        let proj = dot(px - mean, axis);
        if proj < min_proj {
            min_proj = proj;
            min_px = px;
        }
        if proj > max_proj {
            max_proj = proj;
            max_px = px;
        }
    }

    var c0 = pack_rgb565(max_px);
    var c1 = pack_rgb565(min_px);
    if c0 < c1 {
        let tmp = c0;
        c0 = c1;
        c1 = tmp;
    }
    var best = eval_bc1_candidate(block_rgb, c0, c1);

    // AABB endpoint candidate.
    var bb0 = pack_rgb565(max_c);
    var bb1 = pack_rgb565(min_c);
    if bb0 < bb1 {
        let tmp = bb0;
        bb0 = bb1;
        bb1 = tmp;
    }
    let bb_eval = eval_bc1_candidate(block_rgb, bb0, bb1);
    if bb_eval.x < best.x {
        best = bb_eval;
        c0 = bb0;
        c1 = bb1;
    }

    // Two least-squares refinement passes when in 4-color mode (c0 > c1).
    for (var pass_i: u32 = 0u; pass_i < 2u; pass_i = pass_i + 1u) {
        if c0 <= c1 {
            break;
        }
        var aa: f32 = 0.0;
        var ab: f32 = 0.0;
        var bb: f32 = 0.0;
        var sum_a = vec3<f32>(0.0);
        var sum_b = vec3<f32>(0.0);
        for (var i: u32 = 0u; i < 16u; i = i + 1u) {
            let k = (best.y >> (i * 2u)) & 3u;
            var w: f32 = 0.0;
            if k == 1u {
                w = 1.0;
            } else if k == 2u {
                w = 1.0 / 3.0;
            } else if k == 3u {
                w = 2.0 / 3.0;
            }
            let omw = 1.0 - w;
            aa = aa + omw * omw;
            ab = ab + omw * w;
            bb = bb + w * w;
            let px = (*block_rgb)[i];
            sum_a = sum_a + omw * px;
            sum_b = sum_b + w * px;
        }
        let det = aa * bb - ab * ab;
        if abs(det) < 1.0e-5 {
            break;
        }
        let inv_det = 1.0 / det;
        let r0 = clamp((bb * sum_a - ab * sum_b) * inv_det, vec3<f32>(0.0), vec3<f32>(255.0));
        let r1 = clamp((-ab * sum_a + aa * sum_b) * inv_det, vec3<f32>(0.0), vec3<f32>(255.0));
        var rc0 = pack_rgb565(r0);
        var rc1 = pack_rgb565(r1);
        if rc0 < rc1 {
            let tmp = rc0;
            rc0 = rc1;
            rc1 = tmp;
        }
        if rc0 == c0 && rc1 == c1 {
            break;
        }
        let r_eval = eval_bc1_candidate(block_rgb, rc0, rc1);
        if r_eval.x < best.x {
            best = r_eval;
            c0 = rc0;
            c1 = rc1;
        } else {
            break;
        }
    }

    return vec2<u32>(c0 | (c1 << 16u), best.y);
}

fn encode_bc4_channel_gpu(vals: ptr<function, array<u32, 16>>) -> vec2<u32> {
    var min_v: u32 = 255u;
    var max_v: u32 = 0u;
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let v = (*vals)[i];
        min_v = min(min_v, v);
        max_v = max(max_v, v);
    }

    let e0 = max_v;
    let e1 = min_v;
    if e0 == e1 {
        return vec2<u32>(e0 | (e1 << 8u), 0u);
    }

    // 8-value BC4 palette (e0 > e1).
    var pal: array<i32, 8>;
    pal[0] = i32(e0);
    pal[1] = i32(e1);
    pal[2] = (6 * i32(e0) + 1 * i32(e1) + 3) / 7;
    pal[3] = (5 * i32(e0) + 2 * i32(e1) + 3) / 7;
    pal[4] = (4 * i32(e0) + 3 * i32(e1) + 3) / 7;
    pal[5] = (3 * i32(e0) + 4 * i32(e1) + 3) / 7;
    pal[6] = (2 * i32(e0) + 5 * i32(e1) + 3) / 7;
    pal[7] = (1 * i32(e0) + 6 * i32(e1) + 3) / 7;

    // Pack 16 x 3-bit indices = 48 bits into (lo16, hi32) matching BC4 byte layout:
    // bytes 0..1 = [e0, e1], bytes 2..7 = 48-bit little-endian indices.
    var lo16: u32 = 0u;
    var hi32: u32 = 0u;
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let v = i32((*vals)[i]);
        var best_k: u32 = 0u;
        var best_e: i32 = 1000000;
        for (var k: u32 = 0u; k < 8u; k = k + 1u) {
            let d = v - pal[k];
            let e = d * d;
            if e < best_e {
                best_e = e;
                best_k = k;
            }
        }
        let bit_pos = i * 3u;
        if bit_pos < 16u {
            lo16 = lo16 | ((best_k << bit_pos) & 0xffffu);
            if bit_pos + 3u > 16u {
                hi32 = hi32 | (best_k >> (16u - bit_pos));
            }
        } else {
            hi32 = hi32 | (best_k << (bit_pos - 16u));
        }
    }

    let w0 = e0 | (e1 << 8u) | (lo16 << 16u);
    return vec2<u32>(w0, hi32);
}

@compute @workgroup_size(8, 8, 1)
fn encode_bcn_blocks(@builtin(global_invocation_id) gid: vec3<u32>) {
    let bx = gid.x;
    let by = gid.y;
    let blocks_x = params.dims.z;
    let band_blocks_y = params.dims.w;
    if bx >= blocks_x || by >= band_blocks_y {
        return;
    }

    let width = params.dims.x;
    let band_h = params.dims.y;
    let mode = params.cfg.x;
    let block_idx = by * blocks_x + bx;

    if mode == 0u {
        var block_rgb: array<vec3<f32>, 16>;
        for (var py: u32 = 0u; py < 4u; py = py + 1u) {
            let sy = min(by * 4u + py, band_h - 1u);
            for (var px: u32 = 0u; px < 4u; px = px + 1u) {
                let sx = min(bx * 4u + px, width - 1u);
                block_rgb[py * 4u + px] = unpack_rgb(pixels_rgba[sy * width + sx]);
            }
        }
        let words = encode_bc1_block_gpu(&block_rgb);
        out_words[block_idx * 2u] = words.x;
        out_words[block_idx * 2u + 1u] = words.y;
    } else if mode == 1u {
        var r_vals: array<u32, 16>;
        for (var py: u32 = 0u; py < 4u; py = py + 1u) {
            let sy = min(by * 4u + py, band_h - 1u);
            for (var px: u32 = 0u; px < 4u; px = px + 1u) {
                let sx = min(bx * 4u + px, width - 1u);
                r_vals[py * 4u + px] = pixels_rgba[sy * width + sx] & 0xffu;
            }
        }
        let words = encode_bc4_channel_gpu(&r_vals);
        out_words[block_idx * 2u] = words.x;
        out_words[block_idx * 2u + 1u] = words.y;
    } else {
        var r_vals: array<u32, 16>;
        var g_vals: array<u32, 16>;
        for (var py: u32 = 0u; py < 4u; py = py + 1u) {
            let sy = min(by * 4u + py, band_h - 1u);
            for (var px: u32 = 0u; px < 4u; px = px + 1u) {
                let sx = min(bx * 4u + px, width - 1u);
                let packed = pixels_rgba[sy * width + sx];
                r_vals[py * 4u + px] = packed & 0xffu;
                g_vals[py * 4u + px] = (packed >> 8u) & 0xffu;
            }
        }
        let r_words = encode_bc4_channel_gpu(&r_vals);
        let g_words = encode_bc4_channel_gpu(&g_vals);
        out_words[block_idx * 4u] = r_words.x;
        out_words[block_idx * 4u + 1u] = r_words.y;
        out_words[block_idx * 4u + 2u] = g_words.x;
        out_words[block_idx * 4u + 3u] = g_words.y;
    }
}
