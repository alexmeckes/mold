//! 3D debug overlays (`show_bones`, `show_colliders`, `show_sockets`) projected onto rendered framebuffers.
use crate::rasterizer::{
    Framebuffer, Projection, Viewport, add, clip_segment_plane, cross, dot, normalize, scale_v3,
    sub, truncate_ascii,
};
use mesh_model::{
    PolyMesh, VertexId,
    assembly::Frame,
    character_skin::{BoneCapsule, Definition as SkinDefinition, Pose},
    moldpack::PackSocket,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Toggle flags controlling 3D debug wireframe/rig/socket overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayFlags {
    pub show_bones: bool,
    pub show_colliders: bool,
    pub show_sockets: bool,
}

impl OverlayFlags {
    pub fn any(self) -> bool {
        self.show_bones || self.show_colliders || self.show_sockets
    }
}

/// World-space attachment socket axis frame ready for 3D triad overlay rendering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SocketOverlay {
    pub name: String,
    pub origin: [f32; 3],
    pub x_axis: [f32; 3],
    pub y_axis: [f32; 3],
    pub z_axis: [f32; 3],
}

impl SocketOverlay {
    /// Construct a world-space socket overlay from a rigid [`Frame`].
    pub fn from_frame(name: impl Into<String>, frame: &Frame) -> Self {
        Self {
            name: name.into(),
            origin: frame.translation,
            x_axis: normalize([
                frame.rotation[0][0],
                frame.rotation[1][0],
                frame.rotation[2][0],
            ]),
            y_axis: normalize([
                frame.rotation[0][1],
                frame.rotation[1][1],
                frame.rotation[2][1],
            ]),
            z_axis: normalize([
                frame.rotation[0][2],
                frame.rotation[1][2],
                frame.rotation[2][2],
            ]),
        }
    }
}

/// Optional indexed triangle collision hull for callers holding non-`PolyMesh` collider buffers.
#[derive(Clone, Debug, PartialEq)]
pub struct ColliderOverlayMesh {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// Optional 3D debug overlay inputs (skeleton, colliders, ragdoll capsules, sockets).
#[derive(Clone, Debug, Default)]
pub struct RenderOverlayData<'a> {
    /// Active character skin/skeleton definition (for `show_bones`, posed capsules, and bone-local sockets).
    pub skin: Option<&'a SkinDefinition>,
    /// Optional evaluated pose; when `None`, bind pose (`rest_local`) is used.
    pub pose: Option<&'a Pose>,
    /// Optional pre-computed per-bone world frames (takes precedence over `pose` if non-empty).
    pub bone_world_frames: &'a [Frame],
    /// PolyMesh collision hulls (e.g. `UCX_` convex hulls).
    pub collider_meshes: &'a [&'a PolyMesh],
    /// Indexed triangle collision hulls (e.g. `PackCollider` / `ColliderMesh` buffers).
    pub indexed_colliders: &'a [ColliderOverlayMesh],
    /// Ragdoll bone capsules (rest-space; automatically transformed into posed world space when posed).
    pub ragdoll_capsules: &'a [BoneCapsule],
    /// Bone-local sockets in `MOLDPAK1` format (`PackSocket`).
    pub pack_sockets: &'a [PackSocket],
    /// Bone-local sockets mapped as `socket_name -> (bone_name, local_frame)`.
    pub bone_sockets: Option<&'a BTreeMap<String, (String, Frame)>>,
    /// Pre-resolved world-space socket frames.
    pub world_sockets: &'a [SocketOverlay],
}

fn quat_xyzw_to_mat3(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = q;
    let len = (x * x + y * y + z * z + w * w).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let inv = 1.0 / len;
    let (x, y, z, w) = (x * inv, y * inv, z * inv, w * inv);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)],
        [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)],
        [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)],
    ]
}

fn compute_rest_world_frames(skin: &SkinDefinition) -> Vec<Frame> {
    let mut world: Vec<Frame> = Vec::with_capacity(skin.bones.len());
    for (i, bone) in skin.bones.iter().enumerate() {
        let frame = match bone.parent {
            Some(p) if (p as usize) < i => world[p as usize].compose(&bone.rest_local),
            _ => bone.rest_local.clone(),
        };
        world.push(frame);
    }
    world
}

fn compute_active_world_frames(data: &RenderOverlayData<'_>) -> (Vec<Frame>, Vec<Frame>) {
    let Some(skin) = data.skin else {
        if !data.bone_world_frames.is_empty() {
            let frames = data.bone_world_frames.to_vec();
            return (frames.clone(), frames);
        }
        return (Vec::new(), Vec::new());
    };
    let rest_world = compute_rest_world_frames(skin);
    if !data.bone_world_frames.is_empty() {
        return (rest_world, data.bone_world_frames.to_vec());
    }
    let Some(pose) = data.pose else {
        return (rest_world.clone(), rest_world);
    };
    if pose.local_transforms.is_empty() {
        return (rest_world.clone(), rest_world);
    }
    let mut posed_world: Vec<Frame> = Vec::with_capacity(skin.bones.len());
    for (i, bone) in skin.bones.iter().enumerate() {
        let local = pose.local_transforms.get(i).unwrap_or(&bone.rest_local);
        let frame = match bone.parent {
            Some(p) if (p as usize) < i => posed_world[p as usize].compose(local),
            _ => local.clone(),
        };
        posed_world.push(frame);
    }
    (rest_world, posed_world)
}

fn draw_line_clipped_to_vp(
    fb: &mut Framebuffer,
    vp: Viewport,
    start: [f32; 2],
    end: [f32; 2],
    rgb: [u8; 3],
    alpha: u8,
    thick: bool,
) {
    let [x0, y0] = start;
    let [x1, y1] = end;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return;
    }
    let min_x = vp.x0 as i32;
    let min_y = vp.y0 as i32;
    let max_x = (vp.x0 + vp.w) as i32;
    let max_y = (vp.y0 + vp.h) as i32;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil().min(4096.0) as i32;
    if steps <= 0 {
        let px = x0.round() as i32;
        let py = y0.round() as i32;
        if px >= min_x && px < max_x && py >= min_y && py < max_y {
            fb.blend_pixel(px, py, rgb, alpha);
        }
        return;
    }
    let inv = 1.0 / steps as f32;
    for i in 0..=steps {
        let t = i as f32 * inv;
        let px = (x0 + dx * t).round() as i32;
        let py = (y0 + dy * t).round() as i32;
        if px >= min_x && px < max_x && py >= min_y && py < max_y {
            fb.blend_pixel(px, py, rgb, alpha);
        }
        if thick {
            if px + 1 >= min_x && px + 1 < max_x && py >= min_y && py < max_y {
                fb.blend_pixel(px + 1, py, rgb, alpha);
            }
            if px >= min_x && px < max_x && py + 1 >= min_y && py + 1 < max_y {
                fb.blend_pixel(px, py + 1, rgb, alpha);
            }
        }
    }
}

fn draw_circle_clipped_to_vp(
    fb: &mut Framebuffer,
    vp: Viewport,
    cx: i32,
    cy: i32,
    radius: i32,
    rgb: [u8; 3],
    alpha: u8,
) {
    let min_x = vp.x0 as i32;
    let min_y = vp.y0 as i32;
    let max_x = (vp.x0 + vp.w) as i32;
    let max_y = (vp.y0 + vp.h) as i32;
    let r2 = radius * radius;
    for dy in -radius..=radius {
        let py = cy + dy;
        if py < min_y || py >= max_y {
            continue;
        }
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                let px = cx + dx;
                if px >= min_x && px < max_x {
                    fb.blend_pixel(px, py, rgb, alpha);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct LineStyle {
    rgb: [u8; 3],
    alpha: u8,
    thick: bool,
}

fn draw_segment_3d(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    a: [f32; 3],
    b: [f32; 3],
    style: LineStyle,
) {
    let (ca, cb) = if let Some(near_plane) = proj.near_clip_plane() {
        let Some(clipped) = clip_segment_plane(a, b, &near_plane) else {
            return;
        };
        clipped
    } else {
        (a, b)
    };
    let pa = proj.project(ca);
    let pb = proj.project(cb);
    draw_line_clipped_to_vp(
        fb,
        vp,
        [pa[0], pa[1]],
        [pb[0], pb[1]],
        style.rgb,
        style.alpha,
        style.thick,
    );
}

fn point_visible_in_front(proj: &Projection, p: [f32; 3]) -> bool {
    let Some(near_plane) = proj.near_clip_plane() else {
        return true;
    };
    near_plane.signed_distance(p) <= 0.0
}

fn draw_bones_overlay(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    skin: Option<&SkinDefinition>,
    active_world: &[Frame],
) {
    if active_world.is_empty() {
        return;
    }
    const BONE_OUTLINE_RGB: [u8; 3] = [20, 22, 28];
    const BONE_LINE_RGB: [u8; 3] = [255, 212, 64];
    const ROOT_JOINT_RGB: [u8; 3] = [255, 112, 214];
    const JOINT_DOT_RGB: [u8; 3] = [255, 236, 124];

    if let Some(skin) = skin {
        for (i, bone) in skin.bones.iter().enumerate() {
            let Some(child_frame) = active_world.get(i) else {
                continue;
            };
            if let Some(parent_idx) = bone.parent
                && let Some(parent_frame) = active_world.get(parent_idx as usize)
            {
                let a = parent_frame.translation;
                let b = child_frame.translation;
                // Subtle dark halo first, then crisp golden bone shaft.
                draw_segment_3d(
                    fb,
                    proj,
                    vp,
                    a,
                    b,
                    LineStyle {
                        rgb: BONE_OUTLINE_RGB,
                        alpha: 185,
                        thick: true,
                    },
                );
                draw_segment_3d(
                    fb,
                    proj,
                    vp,
                    a,
                    b,
                    LineStyle {
                        rgb: BONE_LINE_RGB,
                        alpha: 240,
                        thick: true,
                    },
                );
            }
        }
    }

    for (i, frame) in active_world.iter().enumerate() {
        let origin = frame.translation;
        if !point_visible_in_front(proj, origin) {
            continue;
        }
        let p = proj.project(origin);
        let cx = p[0].round() as i32;
        let cy = p[1].round() as i32;
        let is_root = skin
            .and_then(|s| s.bones.get(i))
            .map_or(i == 0, |b| b.parent.is_none());
        let dot_rgb = if is_root {
            ROOT_JOINT_RGB
        } else {
            JOINT_DOT_RGB
        };
        draw_circle_clipped_to_vp(fb, vp, cx, cy, 4, BONE_OUTLINE_RGB, 215);
        draw_circle_clipped_to_vp(fb, vp, cx, cy, 2, dot_rgb, 255);
    }
}

fn draw_poly_collider(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    mesh: &PolyMesh,
    rgb: [u8; 3],
) {
    let mut edges: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for face in mesh.faces.values() {
        if let Ok(pairs) = face.boundary_corner_pairs() {
            for (i, j) in pairs {
                let a = face.vertices[i];
                let b = face.vertices[j];
                let key = if a <= b { [a, b] } else { [b, a] };
                edges.insert(key);
            }
        }
    }
    for [va, vb] in edges {
        let (Some(&pa), Some(&pb)) = (mesh.vertices.get(&va), mesh.vertices.get(&vb)) else {
            continue;
        };
        draw_segment_3d(
            fb,
            proj,
            vp,
            pa,
            pb,
            LineStyle {
                rgb,
                alpha: 225,
                thick: false,
            },
        );
    }
}

fn draw_indexed_collider(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    mesh: &ColliderOverlayMesh,
    rgb: [u8; 3],
) {
    let mut edges: BTreeSet<[u32; 2]> = BTreeSet::new();
    for tri in mesh.indices.as_chunks::<3>().0 {
        let pairs = [[tri[0], tri[1]], [tri[1], tri[2]], [tri[2], tri[0]]];
        for [a, b] in pairs {
            let key = if a <= b { [a, b] } else { [b, a] };
            edges.insert(key);
        }
    }
    for [ia, ib] in edges {
        let (Some(&pa), Some(&pb)) = (
            mesh.positions.get(ia as usize),
            mesh.positions.get(ib as usize),
        ) else {
            continue;
        };
        draw_segment_3d(
            fb,
            proj,
            vp,
            pa,
            pb,
            LineStyle {
                rgb,
                alpha: 225,
                thick: false,
            },
        );
    }
}

fn orthonormal_basis_from_axis(axis: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let w = normalize(axis);
    let helper = if w[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = normalize(cross(helper, w));
    let v = normalize(cross(w, u));
    (u, v, w)
}

fn draw_capsule_wireframe(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    start: [f32; 3],
    end: [f32; 3],
    radius: f32,
    rgb: [u8; 3],
) {
    if !radius.is_finite() || radius <= 1e-6 {
        return;
    }
    let seg = sub(end, start);
    let seg_len = dot(seg, seg).sqrt();
    let axis = if seg_len > 1e-6 {
        scale_v3(seg, 1.0 / seg_len)
    } else {
        [0.0, 0.0, 1.0]
    };
    let (u, v, w) = orthonormal_basis_from_axis(axis);

    const RING_STEPS: usize = 16;
    const ARC_STEPS: usize = 8;

    let ring_point = |center: [f32; 3], angle: f32| {
        let (s, c) = angle.sin_cos();
        add(
            center,
            add(scale_v3(u, radius * c), scale_v3(v, radius * s)),
        )
    };

    // Draw endcap rings at start and end.
    for center in [start, end] {
        for i in 0..RING_STEPS {
            let a0 = (i as f32) * std::f32::consts::TAU / (RING_STEPS as f32);
            let a1 = ((i + 1) as f32) * std::f32::consts::TAU / (RING_STEPS as f32);
            let p0 = ring_point(center, a0);
            let p1 = ring_point(center, a1);
            draw_segment_3d(
                fb,
                proj,
                vp,
                p0,
                p1,
                LineStyle {
                    rgb,
                    alpha: 225,
                    thick: false,
                },
            );
        }
    }

    // Draw 4 longitudinal struts connecting start and end rings.
    for dir in [u, scale_v3(u, -1.0), v, scale_v3(v, -1.0)] {
        let p0 = add(start, scale_v3(dir, radius));
        let p1 = add(end, scale_v3(dir, radius));
        draw_segment_3d(
            fb,
            proj,
            vp,
            p0,
            p1,
            LineStyle {
                rgb,
                alpha: 225,
                thick: false,
            },
        );
    }

    // Draw 2 orthogonal hemisphere arcs at each cap.
    for (center, cap_dir) in [(start, scale_v3(w, -1.0)), (end, w)] {
        for plane_axis in [u, v] {
            for i in 0..ARC_STEPS {
                let t0 = (i as f32) * std::f32::consts::PI / (ARC_STEPS as f32);
                let t1 = ((i + 1) as f32) * std::f32::consts::PI / (ARC_STEPS as f32);
                let (s0, c0) = t0.sin_cos();
                let (s1, c1) = t1.sin_cos();
                let p0 = add(
                    center,
                    add(
                        scale_v3(plane_axis, radius * c0),
                        scale_v3(cap_dir, radius * s0),
                    ),
                );
                let p1 = add(
                    center,
                    add(
                        scale_v3(plane_axis, radius * c1),
                        scale_v3(cap_dir, radius * s1),
                    ),
                );
                draw_segment_3d(
                    fb,
                    proj,
                    vp,
                    p0,
                    p1,
                    LineStyle {
                        rgb,
                        alpha: 200,
                        thick: false,
                    },
                );
            }
        }
    }
}

fn draw_colliders_overlay(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    data: &RenderOverlayData<'_>,
    rest_world: &[Frame],
    active_world: &[Frame],
) {
    const HULL_RGB: [u8; 3] = [56, 232, 248];
    const CAPSULE_RGB: [u8; 3] = [255, 152, 48];

    for mesh in data.collider_meshes {
        draw_poly_collider(fb, proj, vp, mesh, HULL_RGB);
    }
    for indexed in data.indexed_colliders {
        draw_indexed_collider(fb, proj, vp, indexed, HULL_RGB);
    }
    for cap in data.ragdoll_capsules {
        let (start, end) = if let (Some(rest), Some(posed)) = (
            rest_world.get(cap.bone_index),
            active_world.get(cap.bone_index),
        ) {
            let delta = posed.compose(&rest.inverse());
            (
                delta.transform_point(cap.start),
                delta.transform_point(cap.end),
            )
        } else {
            (cap.start, cap.end)
        };
        draw_capsule_wireframe(fb, proj, vp, start, end, cap.radius, CAPSULE_RGB);
    }
}

fn resolve_sockets(data: &RenderOverlayData<'_>, active_world: &[Frame]) -> Vec<SocketOverlay> {
    let mut out = Vec::with_capacity(
        data.world_sockets.len()
            + data.pack_sockets.len()
            + data.bone_sockets.map_or(0, BTreeMap::len),
    );
    out.extend(data.world_sockets.iter().cloned());

    let bone_index_by_name: BTreeMap<&str, usize> = data
        .skin
        .map(|skin| {
            skin.bones
                .iter()
                .enumerate()
                .map(|(idx, b)| (b.name.as_str(), idx))
                .collect()
        })
        .unwrap_or_default();

    for ps in data.pack_sockets {
        let local = Frame {
            translation: ps.local_translation,
            rotation: quat_xyzw_to_mat3(ps.local_rotation_quat),
        };
        let parent_frame = active_world.get(ps.bone_index as usize).or_else(|| {
            bone_index_by_name
                .get(ps.bone_name.as_str())
                .and_then(|&idx| active_world.get(idx))
        });
        let world = match parent_frame {
            Some(parent) => parent.compose(&local),
            None => local,
        };
        out.push(SocketOverlay::from_frame(&ps.name, &world));
    }

    if let Some(map) = data.bone_sockets {
        for (socket_name, (bone_name, local)) in map {
            let parent_frame = bone_index_by_name
                .get(bone_name.as_str())
                .and_then(|&idx| active_world.get(idx));
            let world = match parent_frame {
                Some(parent) => parent.compose(local),
                None => local.clone(),
            };
            out.push(SocketOverlay::from_frame(socket_name, &world));
        }
    }

    out
}

fn draw_sockets_overlay(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    data: &RenderOverlayData<'_>,
    active_world: &[Frame],
    mesh_radius: f32,
    annotate: bool,
) {
    let sockets = resolve_sockets(data, active_world);
    if sockets.is_empty() {
        return;
    }
    let axis_len = (mesh_radius * 0.14).clamp(0.03, 0.35);
    const X_RGB: [u8; 3] = [255, 76, 76];
    const Y_RGB: [u8; 3] = [80, 238, 120];
    const Z_RGB: [u8; 3] = [92, 168, 255];
    const HALO_RGB: [u8; 3] = [18, 22, 28];
    const DOT_RGB: [u8; 3] = [255, 255, 220];

    for sock in &sockets {
        let o = sock.origin;
        draw_segment_3d(
            fb,
            proj,
            vp,
            o,
            add(o, scale_v3(normalize(sock.x_axis), axis_len)),
            LineStyle {
                rgb: X_RGB,
                alpha: 245,
                thick: true,
            },
        );
        draw_segment_3d(
            fb,
            proj,
            vp,
            o,
            add(o, scale_v3(normalize(sock.y_axis), axis_len)),
            LineStyle {
                rgb: Y_RGB,
                alpha: 245,
                thick: true,
            },
        );
        draw_segment_3d(
            fb,
            proj,
            vp,
            o,
            add(o, scale_v3(normalize(sock.z_axis), axis_len)),
            LineStyle {
                rgb: Z_RGB,
                alpha: 245,
                thick: true,
            },
        );
        if point_visible_in_front(proj, o) {
            let p = proj.project(o);
            let cx = p[0].round() as i32;
            let cy = p[1].round() as i32;
            draw_circle_clipped_to_vp(fb, vp, cx, cy, 4, HALO_RGB, 225);
            draw_circle_clipped_to_vp(fb, vp, cx, cy, 2, DOT_RGB, 255);
            if annotate && !sock.name.is_empty() {
                let tag = truncate_ascii(&sock.name, 12);
                let lx = cx + 6;
                let ly = cy - 5;
                if lx >= vp.x0 as i32
                    && lx + 48 < (vp.x0 + vp.w) as i32
                    && ly >= vp.y0 as i32
                    && ly + 10 < (vp.y0 + vp.h) as i32
                {
                    fb.draw_badge(
                        lx,
                        ly,
                        &tag,
                        [248, 250, 252],
                        [16, 22, 30],
                        205,
                        Some([130, 180, 225]),
                        1,
                    );
                }
            }
        }
    }
}

pub(crate) fn draw_debug_overlays(
    fb: &mut Framebuffer,
    proj: &Projection,
    vp: Viewport,
    flags: OverlayFlags,
    data: &RenderOverlayData<'_>,
    mesh_bounds: Option<([f32; 3], [f32; 3])>,
    annotate: bool,
) {
    if !flags.any() {
        return;
    }
    let (rest_world, active_world) = compute_active_world_frames(data);
    let mesh_radius = mesh_bounds
        .map(|(lo, hi)| {
            let d = sub(hi, lo);
            (0.5 * dot(d, d).sqrt()).max(0.05)
        })
        .unwrap_or(1.0);

    // Draw colliders first, then bones, then sockets on top so joint dots & axis triads stay crisp.
    if flags.show_colliders {
        draw_colliders_overlay(fb, proj, vp, data, &rest_world, &active_world);
    }
    if flags.show_bones {
        draw_bones_overlay(fb, proj, vp, data.skin, &active_world);
    }
    if flags.show_sockets {
        draw_sockets_overlay(fb, proj, vp, data, &active_world, mesh_radius, annotate);
    }
}
