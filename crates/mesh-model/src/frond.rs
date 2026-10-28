//! A deterministic joined open frond sheet with edge-attached leaflets.
use super::*;
use crate::leaf_blade::{Sheet, minus, plus, times, unit};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeafletArrangement {
    Paired,
    Alternating,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrondParams {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub up: [f64; 3],
    pub length: f64,
    pub arch: f64,
    pub rachis_width: f64,
    pub leaflet_pairs: u32,
    pub arrangement: LeafletArrangement,
    pub start_fraction: f64,
    pub end_fraction: f64,
    pub leaflet_length: f64,
    pub leaflet_width: f64,
    pub root_span: f64,
    pub forward_angle: f64,
    pub leaflet_camber: f64,
    pub taper: f64,
    pub material: u32,
}
struct Attachment {
    lo: f64,
    hi: f64,
    side: f64,
    scale: f64,
}
pub(crate) fn plan(source: &PolyMesh, p: &FrondParams) -> Result<OperationPlan, ModelError> {
    let scalars = [
        p.length,
        p.arch,
        p.rachis_width,
        p.start_fraction,
        p.end_fraction,
        p.leaflet_length,
        p.leaflet_width,
        p.root_span,
        p.forward_angle,
        p.leaflet_camber,
        p.taper,
    ];
    if p.origin
        .iter()
        .chain(p.direction.iter())
        .chain(p.up.iter())
        .chain(scalars.iter())
        .any(|v| !v.is_finite())
        || !(1..=16).contains(&p.leaflet_pairs)
        || p.length <= 0.
        || p.rachis_width <= 0.
        || p.leaflet_length <= 0.
        || p.leaflet_width <= 0.
        || p.root_span <= 0.
        || p.start_fraction <= 0.
        || p.end_fraction >= 1.
        || p.start_fraction > p.end_fraction
        || !(0. ..=1.).contains(&p.taper)
        || p.taper == 0.
        || p.forward_angle.abs() > std::f64::consts::PI / 3.
    {
        return Err(invalid(
            "frond requires finite controls, 1..16 leaflet pairs, positive dimensions/taper, interior ordered attachment fractions, angle within +/-pi/3",
        ));
    }
    let dir = unit(p.direction)?;
    let authored_up = unit(p.up)?;
    if dot(dir, authored_up).abs() > 1. - 1e-8 {
        return Err(unsupported("frond up must not be parallel to direction"));
    }
    let width = unit(cross(dir, authored_up))?;
    let up = unit(cross(width, dir))?;
    let count = if p.arrangement == LeafletArrangement::Paired {
        p.leaflet_pairs as usize
    } else {
        2 * p.leaflet_pairs as usize
    };
    if count > 1 && p.start_fraction == p.end_fraction {
        return Err(invalid(
            "multiple frond attachment stations need a nonzero interval",
        ));
    }
    let mut attachments = Vec::new();
    let mut stations = vec![0., 1.];
    for i in 0..count {
        let t = if count == 1 {
            0.
        } else {
            i as f64 / (count - 1) as f64
        };
        let center = p.start_fraction + (p.end_fraction - p.start_fraction) * t;
        let lo = center - p.root_span / (2. * p.length);
        let hi = center + p.root_span / (2. * p.length);
        if lo <= 0.
            || hi >= 1.
            || (count > 1
                && p.root_span
                    >= (p.end_fraction - p.start_fraction) * p.length / (count - 1) as f64)
        {
            return Err(unsupported(
                "frond leaflet root spans must be separated and clear both rachis ends",
            ));
        }
        stations.extend([lo, hi]);
        let scale = 1. + (p.taper - 1.) * t;
        if p.arrangement == LeafletArrangement::Paired {
            for side in [-1., 1.] {
                attachments.push(Attachment {
                    lo,
                    hi,
                    side,
                    scale,
                });
            }
        } else {
            attachments.push(Attachment {
                lo,
                hi,
                side: if i % 2 == 0 { -1. } else { 1. },
                scale,
            });
        }
    }
    stations.sort_by(f64::total_cmp);
    stations.dedup();
    let position = |s: f64| {
        plus(
            p.origin,
            plus(
                times(dir, p.length * s),
                times(up, 4. * p.arch * s * (1. - s)),
            ),
        )
    };
    let mut out = Sheet::new(source, p.material);
    let mut rows = Vec::new();
    for &s in &stations {
        let q = position(s);
        rows.push([
            out.vertex(plus(q, times(width, -p.rachis_width / 2.)))?,
            out.vertex(plus(q, times(width, p.rachis_width / 2.)))?,
        ]);
    }
    for i in 0..rows.len() - 1 {
        let [a, b] = rows[i];
        let [c, d] = rows[i + 1];
        let v = stations[i] as f32;
        let v1 = stations[i + 1] as f32;
        out.triangle([a, b, d], [[0., v], [1., v], [1., v1]], "rachis")?;
        out.triangle([a, d, c], [[0., v], [1., v1], [0., v1]], "rachis")?;
    }
    for (index, a) in attachments.iter().enumerate() {
        let i = stations.binary_search_by(|v| v.total_cmp(&a.lo)).unwrap();
        let j = stations.binary_search_by(|v| v.total_cmp(&a.hi)).unwrap();
        if j != i + 1 {
            return Err(unsupported(
                "frond root interval contains another attachment",
            ));
        }
        let side = usize::from(a.side > 0.);
        let rootlo = rows[i][side];
        let roothi = rows[j][side];
        let qlo = plus(position(a.lo), times(width, a.side * p.rachis_width / 2.));
        let qhi = plus(position(a.hi), times(width, a.side * p.rachis_width / 2.));
        let tangent = unit(minus(qhi, qlo))?;
        let normal = unit(cross(width, tangent))?;
        let root = times(plus(qlo, qhi), 0.5);
        let direction = plus(
            times(width, a.side * p.forward_angle.cos()),
            times(tangent, p.forward_angle.sin()),
        );
        let end = plus(root, times(direction, p.leaflet_length * a.scale));
        let middle = plus(
            plus(root, times(direction, p.leaflet_length * a.scale * 0.5)),
            times(normal, p.leaflet_camber * a.scale),
        );
        let low = out.vertex(plus(
            middle,
            times(tangent, -p.leaflet_width * a.scale / 2.),
        ))?;
        let high = out.vertex(plus(middle, times(tangent, p.leaflet_width * a.scale / 2.)))?;
        let tip = out.vertex(end)?;
        let faces = if a.side < 0. {
            vec![
                ([rootlo, roothi, high], [[0., 0.], [1., 0.], [1., 0.5]]),
                ([rootlo, high, low], [[0., 0.], [1., 0.5], [0., 0.5]]),
                ([low, high, tip], [[0., 0.5], [1., 0.5], [0.5, 1.]]),
            ]
        } else {
            vec![
                ([roothi, rootlo, low], [[1., 0.], [0., 0.], [0., 0.5]]),
                ([roothi, low, high], [[1., 0.], [0., 0.5], [1., 0.5]]),
                ([high, low, tip], [[1., 0.5], [0., 0.5], [0.5, 1.]]),
            ]
        };
        for (v, uv) in faces {
            let id = out.triangle(v, uv, "leaflets")?;
            out.roles
                .entry(format!("leaflets.{index}"))
                .or_default()
                .push(id);
            out.roles
                .entry(if a.side < 0. {
                    "left_leaflets".into()
                } else {
                    "right_leaflets".into()
                })
                .or_default()
                .push(id);
        }
    }
    out.finish(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> FrondParams {
        FrondParams {
            origin: [0.; 3],
            direction: [0., 1., 0.],
            up: [0., 0., 1.],
            length: 8.,
            arch: 0.2,
            rachis_width: 0.2,
            leaflet_pairs: 3,
            arrangement: LeafletArrangement::Paired,
            start_fraction: 0.2,
            end_fraction: 0.8,
            leaflet_length: 1.5,
            leaflet_width: 0.7,
            root_span: 0.3,
            forward_angle: 0.15,
            leaflet_camber: 0.1,
            taper: 0.5,
            material: 5,
        }
    }
    #[test]
    fn paired_and_alternating_are_single_joined_disks_with_named_leaflets() {
        for arrangement in [LeafletArrangement::Paired, LeafletArrangement::Alternating] {
            let mut p = params();
            p.arrangement = arrangement;
            let out = plan(&PolyMesh::default(), &p).unwrap();
            crate::leaf_blade::tests::disk(&out.topology);
            assert_eq!(out.output_roles["leaflets"].len(), 18);
            assert_eq!(out.output_roles["left_leaflets"].len(), 9);
            assert_eq!(out.output_roles["right_leaflets"].len(), 9);
            for i in 0..6 {
                assert_eq!(out.output_roles[&format!("leaflets.{i}")].len(), 3);
            }
            assert_eq!(
                out.topology,
                plan(&PolyMesh::default(), &p).unwrap().topology
            );
        }
    }
    #[test]
    fn taper_and_arch_change_authored_geometry_and_preserve_source() {
        let p = params();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        let extent = |role: &str| {
            out.output_roles[role]
                .iter()
                .flat_map(|f| out.topology.faces[f].vertices.iter())
                .map(|v| out.topology.vertices[v][0].abs())
                .fold(0., f32::max)
        };
        assert!(extent("leaflets.0") > extent("leaflets.4"));
        let mut shifted = p.clone();
        shifted.origin[0] = 10.;
        let appended = plan(&out.topology, &shifted).unwrap();
        for (id, f) in &out.topology.faces {
            assert_eq!(&appended.topology.faces[id], f);
        }
        assert!(out.topology.vertices.values().any(|q| q[2] > 0.1));
    }
    #[test]
    fn root_overlap_leaf_overlap_and_precision_collapse_reject() {
        let mut p = params();
        p.root_span = 3.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = params();
        p.leaflet_width = 10.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = params();
        p.origin = [1e12; 3];
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = params();
        p.direction = [0.; 3];
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = params();
        p.taper = 0.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
    }
}
