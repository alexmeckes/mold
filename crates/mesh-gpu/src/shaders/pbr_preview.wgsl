// Pure-WGSL Cook-Torrance GGX Metallic-Roughness PBR Previewer + Directional PCF Shadow Pass.
// Coordinate system: Right-handed Z-up (matching Mold's canonical world space).

struct PbrUniforms {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,       // xyz = camera world pos, w = normal_scale
    light_dir: vec4<f32>,        // xyz = normalized direction toward key light, w = light_intensity
    light_color: vec4<f32>,      // rgb = linear key light radiance, w = shadow_bias
    sky_color: vec4<f32>,        // rgb = upper hemisphere IBL color, w = ibl_strength
    ground_color: vec4<f32>,     // rgb = lower hemisphere IBL color, w = ao_strength
    material_factors: vec4<f32>, // rgb = base_color multiplier (linear), w = exposure
    pbr_params: vec4<f32>,       // x = metallic, y = roughness, z = has_normal_map, w = shadows_enabled
    texture_flags: vec4<f32>,    // x = has_albedo_map, y = has_mr_map, z = has_ao_map, w = shadow_map_size
};

@group(0) @binding(0) var<uniform> u: PbrUniforms;
@group(0) @binding(1) var albedo_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var mr_tex: texture_2d<f32>;
@group(0) @binding(4) var ao_tex: texture_2d<f32>;
@group(0) @binding(5) var mat_sampler: sampler;
@group(0) @binding(6) var shadow_map: texture_depth_2d;
@group(0) @binding(7) var shadow_sampler: sampler_comparison;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

const PI: f32 = 3.14159265359;

// -----------------------------------------------------------------------------
// Depth-only shadow map pass
// -----------------------------------------------------------------------------
@vertex
fn vs_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    return u.light_view_proj * vec4<f32>(v.position, 1.0);
}

// -----------------------------------------------------------------------------
// Main PBR shaded pass
// -----------------------------------------------------------------------------
@vertex
fn vs_pbr(v: VertexIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(v.position, 1.0);
    out.world_pos = v.position;
    out.world_normal = v.normal;
    out.world_tangent = v.tangent;
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

fn srgb_to_linear_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.04045) {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let n_dot_h2 = n_dot_h * n_dot_h;
    let denom = n_dot_h2 * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

fn geometry_schlick_ggx(n_dot_v: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-6);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(n_dot_v, roughness) * geometry_schlick_ggx(n_dot_l, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    let m = clamp(1.0 - cos_theta, 0.0, 1.0);
    let m2 = m * m;
    return f0 + (vec3<f32>(1.0) - f0) * (m2 * m2 * m);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let m = clamp(1.0 - cos_theta, 0.0, 1.0);
    let m2 = m * m;
    let max_f = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (max_f - f0) * (m2 * m2 * m);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn sample_shadow_pcf(world_pos: vec3<f32>, geom_normal: vec3<f32>, n_dot_l: f32) -> f32 {
    if (u.pbr_params.w < 0.5) {
        return 1.0;
    }
    let normal_offset = geom_normal * (u.light_color.w * 2.5);
    let light_clip = u.light_view_proj * vec4<f32>(world_pos + normal_offset, 1.0);
    let ndc = light_clip.xyz / max(light_clip.w, 1e-6);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z;

    let in_bounds = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && depth >= 0.0 && depth <= 1.0;
    let slope_bias = max(u.light_color.w * (1.0 - n_dot_l), u.light_color.w * 0.35);
    let cmp_depth = clamp(depth - slope_bias, 0.0, 1.0);
    let texel = 1.0 / max(u.texture_flags.w, 64.0);

    var acc: f32 = 0.0;
    for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
        for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
            let sample_uv = clamp(uv + vec2<f32>(f32(dx), f32(dy)) * texel, vec2<f32>(0.0), vec2<f32>(1.0));
            acc = acc + textureSampleCompare(shadow_map, shadow_sampler, sample_uv, cmp_depth);
        }
    }
    let visibility = acc / 9.0;
    if (!in_bounds) {
        return 1.0;
    }
    return visibility;
}

@fragment
fn fs_pbr(in: VsOut) -> @location(0) vec4<f32> {
    let geom_n = normalize(in.world_normal);

    // Sample all textures unconditionally in uniform control flow for WebGPU/WGSL compliance.
    let albedo_sample = textureSample(albedo_tex, mat_sampler, in.uv);
    let normal_sample = textureSample(normal_tex, mat_sampler, in.uv);
    let mr_sample = textureSample(mr_tex, mat_sampler, in.uv);
    let ao_sample = textureSample(ao_tex, mat_sampler, in.uv);

    // Tangent-space normal map with graceful geometric-normal fallback when unbound.
    var n: vec3<f32> = geom_n;
    if (u.pbr_params.z > 0.5) {
        let t_raw = in.world_tangent.xyz;
        let t_ortho = t_raw - geom_n * dot(t_raw, geom_n);
        let t_len = length(t_ortho);
        if (t_len > 1e-4) {
            let t = t_ortho / t_len;
            let handedness = select(-1.0, 1.0, in.world_tangent.w >= 0.0);
            let b = cross(geom_n, t) * handedness;
            let ts_xy = (normal_sample.xy * 2.0 - vec2<f32>(1.0)) * u.camera_pos.w;
            let ts_z = max(normal_sample.z * 2.0 - 1.0, 0.001);
            let ts_n = normalize(vec3<f32>(ts_xy, ts_z));
            n = normalize(t * ts_n.x + b * ts_n.y + geom_n * ts_n.z);
        }
    }

    var albedo = u.material_factors.rgb * in.color.rgb;
    if (u.texture_flags.x > 0.5) {
        let tex_lin = vec3<f32>(
            srgb_to_linear_channel(albedo_sample.r),
            srgb_to_linear_channel(albedo_sample.g),
            srgb_to_linear_channel(albedo_sample.b),
        );
        albedo = albedo * tex_lin;
    }

    var metallic = clamp(u.pbr_params.x, 0.0, 1.0);
    var roughness = clamp(u.pbr_params.y, 0.04, 1.0);
    if (u.texture_flags.y > 0.5) {
        roughness = clamp(roughness * mr_sample.g, 0.04, 1.0);
        metallic = clamp(metallic * mr_sample.b, 0.0, 1.0);
    }

    var ao = in.color.a;
    if (u.texture_flags.z > 0.5) {
        ao = ao * ao_sample.r;
    }
    let ao_term = mix(1.0, clamp(ao, 0.0, 1.0), clamp(u.ground_color.w, 0.0, 1.0));

    let v = normalize(u.camera_pos.xyz - in.world_pos);
    let l = normalize(u.light_dir.xyz);
    let h = normalize(v + l);

    let n_dot_v = max(dot(n, v), 1e-4);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_h = max(dot(n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    // Direct Cook-Torrance GGX directional key light + 3x3 PCF shadow map.
    let d_term = distribution_ggx(n_dot_h, roughness);
    let g_term = geometry_smith(n_dot_v, n_dot_l, roughness);
    let f_term = fresnel_schlick(h_dot_v, f0);
    let specular = (d_term * g_term * f_term) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
    let k_d = (vec3<f32>(1.0) - f_term) * (1.0 - metallic);
    let diffuse = (k_d * albedo) / PI;

    let shadow_vis = sample_shadow_pcf(in.world_pos, geom_n, max(dot(geom_n, l), 0.0));
    let key_radiance = u.light_color.rgb * u.light_dir.w;
    let direct = (diffuse + specular) * key_radiance * n_dot_l * shadow_vis;

    // Subtle cool rim/fill directional bounce from opposite side for studio silhouette clarity.
    let fill_l = normalize(vec3<f32>(-l.x * 0.85, -l.y * 0.85, max(l.z * 0.45, 0.2)));
    let fill_ndl = max(dot(n, fill_l), 0.0);
    let fill_radiance = u.sky_color.rgb * (0.28 * u.sky_color.w);
    let fill_direct = (k_d * albedo / PI) * fill_radiance * fill_ndl;

    // Hemisphere IBL (Z-up) + ambient occlusion term.
    let hemi_t = clamp(n.z * 0.5 + 0.5, 0.0, 1.0);
    let irradiance = mix(u.ground_color.rgb, u.sky_color.rgb, hemi_t);
    let f_ibl = fresnel_schlick_roughness(n_dot_v, f0, roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let ibl_diffuse = kd_ibl * irradiance * albedo;

    let r_dir = reflect(-v, n);
    let refl_t = clamp(r_dir.z * 0.5 + 0.5, 0.0, 1.0);
    let prefiltered = mix(u.ground_color.rgb, u.sky_color.rgb, refl_t);
    let spec_atten = 1.0 - roughness * 0.72;
    let ibl_specular = prefiltered * f_ibl * spec_atten;

    let ambient = (ibl_diffuse + ibl_specular) * u.sky_color.w * ao_term;

    // Exposure + ACES filmic tone-mapping + linear->sRGB encode.
    let hdr = (direct + fill_direct + ambient) * u.material_factors.w;
    let mapped = aces_filmic(hdr);
    let srgb = vec3<f32>(
        linear_to_srgb_channel(mapped.r),
        linear_to_srgb_channel(mapped.g),
        linear_to_srgb_channel(mapped.b),
    );
    return vec4<f32>(srgb, 1.0);
}
