//! Sculpted architectural stonework geometry builders (`Wall`, `Archway`, `Pillar`) for
//! [`super::build_modular_kit`]: stepped base plinths, buttress pilasters, beveled Romanesque
//! arch voussoirs, overhanging molded cornices, and 12-sided classical fluted columns.
#![forbid(unsafe_code)]

use crate::{ModelError, PolyMesh, VertexId, add_face, add_vertex, rebuild_edges, validate};
use std::f64::consts::{PI, TAU};

/// Build a sculpted stone curtain wall with stepped base plinth, twin flanking buttress pilasters,
/// recessed ashlar belly, and overhanging molded cornice capstone.
pub(super) fn build_sculpted_wall_mesh(
    g: f32,
    h: f32,
    half_g: f32,
    half_t: f32,
) -> Result<PolyMesh, ModelError> {
    let plinth_h = (h * 0.12).clamp(0.10, 0.42).min(h * 0.25);
    let cornice_h = (h * 0.10).clamp(0.08, 0.34).min(h * 0.25);
    let chamfer_z = (plinth_h * 0.28).min(cornice_h * 0.28).min(0.06);
    let plinth_y = half_t * 1.16;
    let cornice_y = half_t * 1.18;
    let pier_y = half_t * 1.06;
    let body_y = (half_t * 0.78).max(0.01);
    let pier_w = (g * 0.13).clamp(0.14, g * 0.22);
    let bevel_x = (pier_w * 0.28).min(0.06);

    let wall_ring = |x: f32, y_mid: f32| -> Vec<[f32; 3]> {
        vec![
            [x, -plinth_y, 0.0],
            [x, plinth_y, 0.0],
            [x, plinth_y, plinth_h - chamfer_z],
            [x, y_mid, plinth_h],
            [x, y_mid, h - cornice_h],
            [x, cornice_y, h - cornice_h + chamfer_z],
            [x, cornice_y, h],
            [x, -cornice_y, h],
            [x, -cornice_y, h - cornice_h + chamfer_z],
            [x, -y_mid, h - cornice_h],
            [x, -y_mid, plinth_h],
            [x, -plinth_y, plinth_h - chamfer_z],
        ]
    };
    let rings = vec![
        wall_ring(-half_g, pier_y),
        wall_ring(-half_g + pier_w - bevel_x, pier_y),
        wall_ring(-half_g + pier_w, body_y),
        wall_ring(half_g - pier_w, body_y),
        wall_ring(half_g - pier_w + bevel_x, pier_y),
        wall_ring(half_g, pier_y),
    ];

    let mut mesh_x = PolyMesh::default();
    let sides = rings[0].len();
    let mut ring_ids: Vec<Vec<VertexId>> = Vec::with_capacity(rings.len());
    for ring in &rings {
        let mut ids = Vec::with_capacity(sides);
        for &p in ring {
            ids.push(add_vertex(&mut mesh_x, p)?);
        }
        ring_ids.push(ids);
    }
    let cap_uv = |ring: &[[f32; 3]]| -> Vec<[f32; 2]> {
        ring.iter()
            .map(|p| [(p[1] / (cornice_y * 2.0) + 0.5).clamp(0.0, 1.0), p[2] / h])
            .collect()
    };

    let mut left_v = ring_ids[0].clone();
    left_v.reverse();
    let mut left_uv = cap_uv(&rings[0]);
    left_uv.reverse();
    add_face(&mut mesh_x, left_v, left_uv, 0)?;

    let bands = rings.len() - 1;
    for r in 0..bands {
        let u0 = (rings[r][0][0] + half_g) / g;
        let u1 = (rings[r + 1][0][0] + half_g) / g;
        for i in 0..sides {
            let j = (i + 1) % sides;
            let v0 = i as f32 / sides as f32;
            let v1 = (i + 1) as f32 / sides as f32;
            let a = ring_ids[r][i];
            let b = ring_ids[r][j];
            let c = ring_ids[r + 1][j];
            let d = ring_ids[r + 1][i];
            add_face(
                &mut mesh_x,
                vec![a, b, c],
                vec![[u0, v0], [u0, v1], [u1, v1]],
                0,
            )?;
            add_face(
                &mut mesh_x,
                vec![a, c, d],
                vec![[u0, v0], [u1, v1], [u1, v0]],
                0,
            )?;
        }
    }
    let last = rings.len() - 1;
    add_face(&mut mesh_x, ring_ids[last].clone(), cap_uv(&rings[last]), 0)?;
    rebuild_edges(&mut mesh_x)?;
    validate(&mesh_x)?;
    Ok(mesh_x)
}

/// Build a sculpted Romanesque stone archway with smooth 10-segment vault, beveled voussoir
/// reveal, and flared stone crown molding.
pub(super) fn build_sculpted_archway_mesh(
    g: f32,
    h: f32,
    half_g: f32,
    half_t: f32,
) -> Result<PolyMesh, ModelError> {
    let mut arch_r = (g * 0.30).clamp(0.12, half_g * 0.70);
    let crown_margin = (h * 0.14).max(0.12);
    let spring_z = (h - crown_margin - arch_r).max(h * 0.35);
    if spring_z + arch_r > h - 0.10 {
        arch_r = (h - 0.10 - spring_z).max(0.08);
    }
    const ARCH_SEGS: usize = 10;
    let build_arch_ring = |y: f32, arch_inset: f32, z_crown_delta: f32| -> Vec<[f32; 3]> {
        let r_eff = (arch_r - arch_inset).max(0.05);
        let top_z = h + z_crown_delta;
        let mut ring = Vec::with_capacity(7 + ARCH_SEGS);
        ring.push([-half_g, y, 0.0]);
        ring.push([-r_eff, y, 0.0]);
        for k in 0..=ARCH_SEGS {
            let angle = PI * (1.0 - k as f64 / ARCH_SEGS as f64);
            let ax = (f64::from(r_eff) * angle.cos()) as f32;
            let az = (f64::from(spring_z) + f64::from(r_eff) * angle.sin()) as f32;
            ring.push([ax, y, az]);
        }
        ring.push([r_eff, y, 0.0]);
        ring.push([half_g, y, 0.0]);
        ring.push([half_g, y, top_z]);
        ring.push([-half_g, y, top_z]);
        ring
    };

    let outer_y = half_t * 1.14;
    let mid_y = half_t * 0.92;
    let reveal = (arch_r * 0.085).clamp(0.025, 0.09);
    let crown_lip = (h * 0.022).clamp(0.02, 0.08);
    let rings = vec![
        build_arch_ring(-outer_y, 0.0, 0.0),
        build_arch_ring(-mid_y, reveal, -crown_lip),
        build_arch_ring(mid_y, reveal, -crown_lip),
        build_arch_ring(outer_y, 0.0, 0.0),
    ];
    let sides = rings[0].len();
    let mut mesh_a = PolyMesh::default();
    let mut ring_ids: Vec<Vec<VertexId>> = Vec::with_capacity(rings.len());
    for ring in &rings {
        let mut ids = Vec::with_capacity(sides);
        for &p in ring {
            ids.push(add_vertex(&mut mesh_a, p)?);
        }
        ring_ids.push(ids);
    }

    let uv_xz = |p: [f32; 3]| -> [f32; 2] { [(p[0] + half_g) / g, p[2] / h] };
    let front_uvs: Vec<[f32; 2]> = rings[0].iter().map(|&p| uv_xz(p)).collect();
    add_face(&mut mesh_a, ring_ids[0].clone(), front_uvs, 0)?;
    let last = rings.len() - 1;
    let mut back_v = ring_ids[last].clone();
    back_v.reverse();
    let mut back_uvs: Vec<[f32; 2]> = rings[last].iter().map(|&p| uv_xz(p)).collect();
    back_uvs.reverse();
    add_face(&mut mesh_a, back_v, back_uvs, 0)?;

    for r in 0..(rings.len() - 1) {
        let v0 = (rings[r][0][1] + outer_y) / (2.0 * outer_y);
        let v1 = (rings[r + 1][0][1] + outer_y) / (2.0 * outer_y);
        for i in 0..sides {
            let j = (i + 1) % sides;
            let u0 = i as f32 / sides as f32;
            let u1 = (i + 1) as f32 / sides as f32;
            let a = ring_ids[r][i];
            let b = ring_ids[r][j];
            let c = ring_ids[r + 1][j];
            let d = ring_ids[r + 1][i];
            add_face(
                &mut mesh_a,
                vec![b, a, d],
                vec![[u1, v0], [u0, v0], [u0, v1]],
                0,
            )?;
            add_face(
                &mut mesh_a,
                vec![b, d, c],
                vec![[u1, v0], [u0, v1], [u1, v1]],
                0,
            )?;
        }
    }
    rebuild_edges(&mut mesh_a)?;
    validate(&mesh_a)?;
    Ok(mesh_a)
}

/// Build rings for a sculpted 12-sided stone column with stepped base plinth, torus collar,
/// tapered shaft, flared echinus, and wide abacus capital.
pub(super) fn build_sculpted_pillar_rings(h: f32, half_g: f32, half_t: f32) -> Vec<Vec<[f32; 3]>> {
    let plinth_r = (half_t * 1.24).min(half_g * 0.45);
    let torus_r = plinth_r * 0.90;
    let shaft_bot_r = plinth_r * 0.68;
    let shaft_top_r = plinth_r * 0.56;
    let echinus_r = plinth_r * 0.88;
    let plinth_h = (h * 0.14).clamp(0.12, 0.44).min(h * 0.25);
    let cap_h = (h * 0.13).clamp(0.10, 0.40).min(h * 0.25);
    let poly12 = |apothem: f32, z: f32| -> Vec<[f32; 3]> {
        let r = f64::from(apothem) / (PI / 12.0).cos();
        (0..12)
            .map(|k| {
                let a = (k as f64 + 0.5) * TAU / 12.0;
                [(r * a.cos()) as f32, (r * a.sin()) as f32, z]
            })
            .collect()
    };
    vec![
        poly12(plinth_r, 0.0),
        poly12(plinth_r, plinth_h * 0.52),
        poly12(torus_r, plinth_h * 0.78),
        poly12(shaft_bot_r, plinth_h),
        poly12(shaft_top_r, h - cap_h),
        poly12(echinus_r, h - cap_h * 0.68),
        poly12(plinth_r, h - cap_h * 0.34),
        poly12(plinth_r, h),
    ]
}
