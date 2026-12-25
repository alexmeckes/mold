//! Smooth-vs-flat GLB normal shading inference & raw-face helper for [`super::import`].
#![forbid(unsafe_code)]

pub(crate) struct RawFace {
    pub(crate) vertices: Vec<usize>,
    pub(crate) corner_uvs: Vec<[f32; 2]>,
    pub(crate) corner_colors: Option<Vec<[f32; 4]>>,
    pub(crate) material: u32,
    pub(crate) smooth: bool,
}

impl RawFace {
    #[inline]
    pub(crate) fn flat(vertices: Vec<usize>, corner_uvs: Vec<[f32; 2]>, material: u32) -> Self {
        Self {
            vertices,
            corner_uvs,
            corner_colors: None,
            material,
            smooth: false,
        }
    }

    #[inline]
    pub(crate) fn flat_tri(vertices: Vec<usize>, material: u32) -> Self {
        Self::flat(vertices, vec![[0.0, 0.0]; 3], material)
    }
}

/// Return `true` when any corner vertex normal in `normals` deviates by more than `~2.5°` from
/// the triangle's geometric face normal, indicating smooth-shaded vertex normals rather than flat
/// faceted normals.
pub(crate) fn glb_triangle_has_smooth_normals(
    positions: &[[f32; 3]],
    normals: Option<&[[f32; 3]]>,
    ordered: [usize; 3],
) -> bool {
    let Some(n_buf) = normals else {
        return false;
    };
    let p0 = positions[ordered[0]].map(f64::from);
    let p1 = positions[ordered[1]].map(f64::from);
    let p2 = positions[ordered[2]].map(f64::from);
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let fn_raw = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let fn_len = (fn_raw[0] * fn_raw[0] + fn_raw[1] * fn_raw[1] + fn_raw[2] * fn_raw[2]).sqrt();
    if !fn_len.is_finite() || fn_len <= 1e-12 {
        return false;
    }
    let fn_unit = [fn_raw[0] / fn_len, fn_raw[1] / fn_len, fn_raw[2] / fn_len];
    ordered.iter().any(|&vi| {
        let cn = n_buf[vi].map(f64::from);
        let cl = (cn[0] * cn[0] + cn[1] * cn[1] + cn[2] * cn[2]).sqrt();
        if !cl.is_finite() || cl <= 1e-9 {
            return false;
        }
        let dot = (cn[0] * fn_unit[0] + cn[1] * fn_unit[1] + cn[2] * fn_unit[2]) / cl;
        dot.abs() < 0.999
    })
}
