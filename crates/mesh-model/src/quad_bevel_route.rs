//! Local all-quad patches on bounded, nonbranching quad-cage routes.
pub use super::quad_bevel_route_controls::{Ending, Params};
use super::*;
use quad_chain_bevel::{add_checked_face, sampled, source_normal};
use quad_corner_bevel::{Sample, blend, sample};

struct Corner {
    owners: Vec<FaceId>,
    radial: Vec<VertexId>,
    samples: Vec<Sample>,
    inner_profile_index: usize,
}
fn vector_length(position: [f64; 3]) -> f64 {
    dot(position, position).sqrt()
}
// Keep authored f64 positions for audits while storing represented mesh vertices.
fn add_sampled_vertex(
    mesh: &mut PolyMesh,
    target_positions: &mut BTreeMap<VertexId, [f64; 3]>,
    position: [f64; 3],
    scale: f64,
) -> Result<VertexId, ModelError> {
    let id = add_vertex(mesh, boundary_extrude::represented(position, scale)?)?;
    target_positions.insert(id, position);
    Ok(id)
}
// Resolved adjacent sections have equal sample sets or differ by one pole pair.
// Each corner is (section index, profile index); preserve winding when widening
// occurs opposite the source traversal.
fn transition_cells(
    incoming_samples: &[usize],
    outgoing_samples: &[usize],
    profile_samples: usize,
) -> Vec<Vec<(usize, usize)>> {
    if incoming_samples == outgoing_samples {
        return incoming_samples
            .windows(2)
            .map(|pair| vec![(0, pair[0]), (0, pair[1]), (1, pair[1]), (1, pair[0])])
            .collect();
    }
    let (narrow_samples, wide_samples, narrow_station, wide_station, reverse_winding) =
        if incoming_samples.len() < outgoing_samples.len() {
            (incoming_samples, outgoing_samples, 0, 1, false)
        } else {
            (outgoing_samples, incoming_samples, 1, 0, true)
        };
    let mut quads = vec![];
    if narrow_samples.len() == 1 {
        quads.push(vec![
            (narrow_station, profile_samples / 2),
            (wide_station, wide_samples[2]),
            (wide_station, wide_samples[1]),
            (wide_station, wide_samples[0]),
        ]);
    } else {
        let narrow_center = narrow_samples
            .iter()
            .position(|j| *j == profile_samples / 2)
            .unwrap();
        let wide_center = wide_samples
            .iter()
            .position(|j| *j == profile_samples / 2)
            .unwrap();
        for interval in 0..narrow_samples.len() - 1 {
            let wide_interval = if interval < narrow_center {
                interval
            } else {
                interval + 2
            };
            quads.push(vec![
                (narrow_station, narrow_samples[interval]),
                (narrow_station, narrow_samples[interval + 1]),
                (wide_station, wide_samples[wide_interval + 1]),
                (wide_station, wide_samples[wide_interval]),
            ]);
        }
        quads.push(vec![
            (narrow_station, profile_samples / 2),
            (wide_station, wide_samples[wide_center + 1]),
            (wide_station, profile_samples / 2),
            (wide_station, wide_samples[wide_center - 1]),
        ]);
    }
    if reverse_winding {
        for quad in &mut quads {
            quad.reverse();
        }
    }
    quads
}

// Each phase retains traversal order: vertex/face allocation order is part of the
// plan's deterministic IDs, and validation order determines the first error.
struct RouteTopology {
    /// Deterministic source traversal; closed routes omit the repeated endpoint.
    row: Vec<VertexId>,
    closed: bool,
    controls: quad_bevel_route_controls::Resolved,
    corners: BTreeMap<usize, Corner>,
    corner_indices: Vec<usize>,
    collar: BTreeSet<FaceId>,
    sides: Vec<[FaceId; 2]>,
    /// Per segment, then oriented side, then segment endpoint.
    rails: Vec<[[VertexId; 2]; 2]>,
    has_uv1: bool,
    has_color: bool,
    shared_colors: BTreeMap<VertexId, [f32; 4]>,
}

struct RouteSections {
    mesh: PolyMesh,
    target_positions: BTreeMap<VertexId, [f64; 3]>,
    colors: BTreeMap<VertexId, [f32; 4]>,
    /// Corners split sections; ordinary stations share their vertex IDs.
    incoming: Vec<Vec<VertexId>>,
    outgoing: Vec<Vec<VertexId>>,
    /// Width fractions along the two source transverse rails at each station.
    fractions: Vec<[f64; 2]>,
}

struct RouteFaces {
    mesh: PolyMesh,
    roles: BTreeMap<String, Vec<FaceId>>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
    incoming: Vec<Vec<VertexId>>,
    outgoing: Vec<Vec<VertexId>>,
    support_vertices: Vec<VertexId>,
    center_vertices: Vec<VertexId>,
    corner_vertices: Vec<VertexId>,
    support_pairs: BTreeSet<[VertexId; 2]>,
    support_vertex_roles: BTreeMap<usize, Vec<VertexId>>,
    support_edge_roles: BTreeMap<usize, BTreeSet<[VertexId; 2]>>,
}

mod faces;
mod outputs;
mod sections;
mod topology;

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let route = topology::prepare(source, edges, params)?;
    let sections = sections::sample_sections(source, params, &route)?;
    let faces = faces::build_faces(source, params, &route, sections)?;
    outputs::finish(source, params, &route, faces)
}

fn orient_to_normal(
    vertices: &mut [VertexId],
    positions: &BTreeMap<VertexId, [f64; 3]>,
    normal: [f64; 3],
) {
    let a = positions[&vertices[0]];
    let b = positions[&vertices[1]];
    let c = positions[&vertices[2]];
    if dot(
        cross(
            std::array::from_fn(|k| b[k] - a[k]),
            std::array::from_fn(|k| c[k] - a[k]),
        ),
        normal,
    ) < 0.
    {
        vertices.reverse();
    }
}
