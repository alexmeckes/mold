//! Bounded position-only character shaping on the logical polygon mesh.
//!
//! Brush distances follow mesh edges, not straight-line proximity or exact
//! continuous-surface geodesics. Symmetry is an explicit replayable constraint.
use super::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

type Point = [f64; 3];
type Positions = BTreeMap<VertexId, Point>;
type Graph = BTreeMap<VertexId, Vec<VertexId>>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Falloff {
    Linear,
    Smooth,
    Sharp,
    Constant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexMaskGroup {
    pub vertices: Vec<VertexId>,
    /// Editable fraction in [0,1]; unspecified vertices have weight 1.
    pub weight: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SymmetryPlane {
    pub origin: [f32; 3],
    pub normal: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SymmetryConstraint {
    pub plane: SymmetryPlane,
    /// World-space correspondence and final reflected-position tolerance.
    pub tolerance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SymmetryDirection {
    NegativeToPositive,
    PositiveToNegative,
    Average,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SculptBrush {
    Grab {
        offset: [f32; 3],
    },
    Inflate,
    /// Plane attraction plus tangential pinching toward an authored center.
    Crease {
        center: [f32; 3],
        normal: [f32; 3],
    },
    Smooth,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SculptStroke {
    /// Index into the separate, count-checked seed vertex target.
    pub seed_index: u32,
    pub radius: f32,
    pub strength: f32,
    pub falloff: Falloff,
    pub brush: SculptBrush,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CharacterShapeParams {
    MaskedTransform {
        center: [f32; 3],
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
        radius: f32,
        falloff: Falloff,
        symmetry: Option<SymmetryConstraint>,
    },
    VolumeRelax {
        iterations: u32,
        strength: f32,
        symmetry: Option<SymmetryConstraint>,
    },
    Symmetrize {
        plane: SymmetryPlane,
        direction: SymmetryDirection,
        tolerance: f32,
    },
    Sculpt {
        strokes: Vec<SculptStroke>,
        symmetry: Option<SymmetryConstraint>,
    },
}

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn scale(a: Point, b: f64) -> Point {
    a.map(|v| v * b)
}
fn product(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn vector(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: Point) -> f64 {
    product(a, a).sqrt()
}
fn unit(a: Point) -> Result<Point, ModelError> {
    let n = length(a);
    if !n.is_finite() || n <= 0. {
        return Err(invalid(
            "character shaping requires a finite nonzero normal",
        ));
    }
    Ok(scale(a, 1. / n))
}
fn source_check(source: &PolyMesh) -> Result<(), ModelError> {
    if source.vertices.len() > 4096 || source.edges.len() > 8192 || source.faces.len() > 4096 {
        return Err(unsupported(
            "character shaping source exceeds 4096 vertices, 8192 edges or 4096 faces",
        ));
    }
    if source
        .faces
        .values()
        .any(|f| !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len()))
    {
        return Err(unsupported(
            "character shaping requires hole-free faces with 3..64 corners",
        ));
    }
    boundary_extrude::source_budget(source)
}
fn selected_set(
    source: &PolyMesh,
    vertices: &[VertexId],
) -> Result<BTreeSet<VertexId>, ModelError> {
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if vertices.is_empty()
        || vertices.len() > 4096
        || selected.len() != vertices.len()
        || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "character shaping requires 1..4096 distinct live selected vertices",
        ));
    }
    Ok(selected)
}
fn graph(source: &PolyMesh) -> Graph {
    let mut graph: Graph = source.vertices.keys().map(|&v| (v, vec![])).collect();
    for e in source.edges.values() {
        let [a, b] = e.vertices;
        graph.get_mut(&a).unwrap().push(b);
        graph.get_mut(&b).unwrap().push(a);
    }
    for neighbors in graph.values_mut() {
        neighbors.sort();
        neighbors.dedup();
    }
    graph
}
fn weights(
    selected: &BTreeSet<VertexId>,
    pins: &[VertexId],
    masks: &[VertexMaskGroup],
) -> Result<BTreeMap<VertexId, f64>, ModelError> {
    if pins.len() > selected.len() || masks.len() > 4096 {
        return Err(invalid(
            "character shaping pin or mask group budget exceeded",
        ));
    }
    let mut weights: BTreeMap<_, _> = selected.iter().map(|&v| (v, 1.)).collect();
    let mut seen = BTreeSet::new();
    let mut entries = 0usize;
    for group in masks {
        entries = entries.saturating_add(group.vertices.len());
        if entries > 4096
            || group.vertices.is_empty()
            || !group.weight.is_finite()
            || !(0. ..=1.).contains(&group.weight)
        {
            return Err(invalid(
                "character shaping masks require nonempty disjoint groups, at most 4096 entries and finite weights in [0,1]",
            ));
        }
        for &v in &group.vertices {
            if !selected.contains(&v) || !seen.insert(v) {
                return Err(invalid(
                    "character shaping mask groups overlap or contain unselected vertices",
                ));
            }
            weights.insert(v, f64::from(group.weight));
        }
    }
    seen.clear();
    for &v in pins {
        if !selected.contains(&v) || !seen.insert(v) {
            return Err(invalid(
                "character shaping pins require distinct selected vertices",
            ));
        }
        weights.insert(v, 0.);
    }
    Ok(weights)
}
fn seed_check(selected: &BTreeSet<VertexId>, seeds: &[VertexId]) -> Result<(), ModelError> {
    if seeds.len() > 4096
        || seeds.iter().copied().collect::<BTreeSet<_>>().len() != seeds.len()
        || seeds.iter().any(|v| !selected.contains(v))
    {
        return Err(invalid(
            "character shaping seeds require distinct selected live vertices",
        ));
    }
    Ok(())
}
#[derive(Clone, Copy, PartialEq)]
struct QueueNode(f64, VertexId);
impl Eq for QueueNode {}
impl Ord for QueueNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}
impl PartialOrd for QueueNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
fn falloff_weight(distance: f64, radius: f64, falloff: Falloff) -> f64 {
    if distance >= radius {
        return 0.;
    }
    let t = 1. - distance / radius;
    match falloff {
        Falloff::Linear => t,
        Falloff::Smooth => t * t * (3. - 2. * t),
        Falloff::Sharp => t * t,
        Falloff::Constant => 1.,
    }
}
fn distance_weights(
    positions: &Positions,
    graph: &Graph,
    seeds: &[VertexId],
    radius: f32,
    falloff: Falloff,
) -> Result<BTreeMap<VertexId, f64>, ModelError> {
    if !radius.is_finite() || radius <= 0. || seeds.is_empty() {
        return Err(invalid(
            "surface falloff requires explicit seeds and a positive finite radius",
        ));
    }
    let radius = f64::from(radius);
    let mut distances = BTreeMap::new();
    let mut queue = BinaryHeap::new();
    for &v in seeds {
        distances.insert(v, 0.);
        queue.push(QueueNode(0., v));
    }
    while let Some(QueueNode(d, v)) = queue.pop() {
        if d > distances[&v] {
            continue;
        }
        for &other in &graph[&v] {
            let next = d + length(minus(positions[&v], positions[&other]));
            if next < radius && next < *distances.get(&other).unwrap_or(&f64::INFINITY) {
                distances.insert(other, next);
                queue.push(QueueNode(next, other));
            }
        }
    }
    Ok(distances
        .into_iter()
        .map(|(v, d)| (v, falloff_weight(d, radius, falloff)))
        .collect())
}

/// Raw soft weights on selected vertices. Traversal follows the entire source
/// edge graph; disconnected surfaces never receive influence. Pins/masks are
/// multiplied separately by `build`.
pub fn soft_selection_weights(
    source: &PolyMesh,
    vertices: &[VertexId],
    seeds: &[VertexId],
    radius: f32,
    falloff: Falloff,
) -> Result<BTreeMap<VertexId, f32>, ModelError> {
    source_check(source)?;
    let selected = selected_set(source, vertices)?;
    seed_check(&selected, seeds)?;
    let positions = source
        .vertices
        .iter()
        .map(|(&v, p)| (v, p.map(f64::from)))
        .collect();
    let raw = distance_weights(&positions, &graph(source), seeds, radius, falloff)?;
    Ok(selected
        .into_iter()
        .map(|v| (v, *raw.get(&v).unwrap_or(&0.) as f32))
        .collect())
}

fn plane_data(plane: SymmetryPlane) -> Result<(Point, Point), ModelError> {
    if plane.origin.iter().any(|x| !x.is_finite()) {
        return Err(invalid("symmetry plane origin must be finite"));
    }
    Ok((
        plane.origin.map(f64::from),
        unit(plane.normal.map(f64::from))?,
    ))
}
fn reflected(p: Point, origin: Point, normal: Point) -> Point {
    minus(p, scale(normal, 2. * product(minus(p, origin), normal)))
}
fn mapping(
    source: &PolyMesh,
    selected: &BTreeSet<VertexId>,
    plane: SymmetryPlane,
    tolerance: f32,
) -> Result<BTreeMap<VertexId, VertexId>, ModelError> {
    let (origin, normal) = plane_data(plane)?;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(invalid(
            "symmetry correspondence tolerance must be positive and finite",
        ));
    }
    let mut pairs = BTreeMap::new();
    for &v in selected {
        let target = reflected(source.vertices[&v].map(f64::from), origin, normal);
        let mut found = None;
        for (&other, p) in &source.vertices {
            if length(minus(target, p.map(f64::from))) <= f64::from(tolerance) {
                if found.is_some() {
                    return Err(unsupported(
                        "symmetry correspondence is ambiguous within tolerance",
                    ));
                }
                found = Some(other);
            }
        }
        let other =
            found.ok_or_else(|| unsupported("symmetry correspondence has an unmatched vertex"))?;
        if !selected.contains(&other) {
            return Err(invalid(
                "symmetry requires both members of every selected pair",
            ));
        }
        pairs.insert(v, other);
    }
    if pairs.iter().any(|(&v, other)| pairs.get(other) != Some(&v)) {
        return Err(unsupported("symmetry correspondence must be an involution"));
    }
    let edges: BTreeSet<_> = source.edges.values().map(|e| key(e.vertices)).collect();
    for edge in source.edges.values() {
        let [a, b] = edge.vertices;
        if selected.contains(&a)
            && selected.contains(&b)
            && !edges.contains(&key([pairs[&a], pairs[&b]]))
        {
            return Err(unsupported(
                "symmetry correspondence does not preserve selected edge connectivity",
            ));
        }
    }
    Ok(pairs)
}
/// Reconstructs revision-scoped pairs; no global document constraint is installed.
pub fn symmetry_mapping(
    source: &PolyMesh,
    vertices: &[VertexId],
    plane: SymmetryPlane,
    tolerance: f32,
) -> Result<BTreeMap<VertexId, VertexId>, ModelError> {
    source_check(source)?;
    mapping(source, &selected_set(source, vertices)?, plane, tolerance)
}
struct Symmetry {
    pairs: BTreeMap<VertexId, VertexId>,
    origin: Point,
    normal: Point,
    tolerance: f64,
}
impl Symmetry {
    fn new(
        source: &PolyMesh,
        selected: &BTreeSet<VertexId>,
        weights: &BTreeMap<VertexId, f64>,
        constraint: SymmetryConstraint,
    ) -> Result<Self, ModelError> {
        let pairs = mapping(source, selected, constraint.plane, constraint.tolerance)?;
        if pairs
            .iter()
            .any(|(&v, other)| weights[&v] != weights[other])
        {
            return Err(invalid(
                "symmetry requires matching effective mask/pin weights on paired vertices",
            ));
        }
        let (origin, normal) = plane_data(constraint.plane)?;
        Ok(Self {
            pairs,
            origin,
            normal,
            tolerance: f64::from(constraint.tolerance),
        })
    }
    fn enforce(
        &self,
        positions: &mut Positions,
        weights: &BTreeMap<VertexId, f64>,
        direction: SymmetryDirection,
    ) {
        for (&a, &b) in &self.pairs {
            if a > b || weights[&a] == 0. {
                continue;
            }
            let p = positions[&a];
            let q = positions[&b];
            let value = if a == b {
                minus(
                    p,
                    scale(self.normal, product(minus(p, self.origin), self.normal)),
                )
            } else {
                let a_negative = product(minus(p, self.origin), self.normal) < 0.;
                match direction {
                    SymmetryDirection::Average => {
                        scale(add(p, reflected(q, self.origin, self.normal)), 0.5)
                    }
                    SymmetryDirection::NegativeToPositive if a_negative => p,
                    SymmetryDirection::PositiveToNegative if !a_negative => p,
                    _ => reflected(q, self.origin, self.normal),
                }
            };
            positions.insert(a, value);
            if a != b {
                positions.insert(b, reflected(value, self.origin, self.normal));
            }
        }
    }
    fn enforce_influence(&self, positions: &mut Positions, influence: &BTreeMap<VertexId, f64>) {
        for (&a, &b) in &self.pairs {
            if a > b {
                continue;
            }
            let wa = influence.get(&a).copied().unwrap_or(0.);
            let wb = influence.get(&b).copied().unwrap_or(0.);
            if wa == 0. && wb == 0. {
                continue;
            }
            let p = positions[&a];
            let q = positions[&b];
            let value = if a == b {
                minus(
                    p,
                    scale(self.normal, product(minus(p, self.origin), self.normal)),
                )
            } else if wa > wb {
                p
            } else if wb > wa {
                reflected(q, self.origin, self.normal)
            } else {
                scale(add(p, reflected(q, self.origin, self.normal)), 0.5)
            };
            positions.insert(a, value);
            if a != b {
                positions.insert(b, reflected(value, self.origin, self.normal));
            }
        }
    }
    fn audit(&self, positions: &Positions) -> Result<(), ModelError> {
        if self.pairs.iter().any(|(&a, b)| {
            length(minus(
                reflected(positions[&a], self.origin, self.normal),
                positions[b],
            )) > self.tolerance
        }) {
            return Err(unsupported(
                "represented result exceeds symmetry tolerance or pinned constraints are incompatible",
            ));
        }
        Ok(())
    }
}

fn triangles(source: &PolyMesh) -> Result<Vec<[VertexId; 3]>, ModelError> {
    let mut result = vec![];
    for face in source.faces.values() {
        result.extend(
            face_triangles(source, face)?
                .into_iter()
                .map(|t| t.map(|i| face.vertices[i])),
        );
    }
    Ok(result)
}
fn mean_neighbor(positions: &Positions, graph: &Graph, v: VertexId) -> Result<Point, ModelError> {
    let neighbors = &graph[&v];
    if neighbors.is_empty() {
        return Err(unsupported("character shaping cannot edit unused vertices"));
    }
    Ok(scale(
        neighbors
            .iter()
            .fold([0.; 3], |sum, v| add(sum, positions[v])),
        1. / neighbors.len() as f64,
    ))
}
fn normals(positions: &Positions, triangles: &[[VertexId; 3]]) -> BTreeMap<VertexId, Point> {
    let mut result: BTreeMap<_, _> = positions.keys().map(|&v| (v, [0.; 3])).collect();
    for &[a, b, c] in triangles {
        let n = vector(
            minus(positions[&b], positions[&a]),
            minus(positions[&c], positions[&a]),
        );
        for v in [a, b, c] {
            *result.get_mut(&v).unwrap() = add(result[&v], n);
        }
    }
    result
}
struct VolumeComponent {
    vertices: BTreeSet<VertexId>,
    triangles: Vec<[VertexId; 3]>,
    origin: Point,
    target: f64,
}
fn volume(positions: &Positions, component: &VolumeComponent) -> f64 {
    component
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            product(
                minus(positions[&a], component.origin),
                vector(
                    minus(positions[&b], component.origin),
                    minus(positions[&c], component.origin),
                ),
            ) / 6.
        })
        .sum()
}
fn volume_components(
    source: &PolyMesh,
    positions: &Positions,
    graph: &Graph,
    selected: &BTreeSet<VertexId>,
    triangles: &[[VertexId; 3]],
) -> Result<Vec<VolumeComponent>, ModelError> {
    let mut remaining = selected.clone();
    let mut result = vec![];
    let mut incidences: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
    for face in source.faces.values() {
        for (a, b) in face.boundary_corner_pairs()? {
            *incidences
                .entry(key([face.vertices[a], face.vertices[b]]))
                .or_default() += 1;
        }
    }
    while let Some(&first) = remaining.first() {
        let mut vertices = BTreeSet::new();
        let mut pending = vec![first];
        while let Some(v) = pending.pop() {
            if !vertices.insert(v) {
                continue;
            }
            if !selected.contains(&v) {
                return Err(unsupported(
                    "volume relaxation requires complete selected connected components",
                ));
            }
            remaining.remove(&v);
            for &other in &graph[&v] {
                if incidences.get(&key([v, other])) != Some(&2) {
                    return Err(unsupported("volume relaxation requires closed components"));
                }
                pending.push(other);
            }
        }
        let origin = scale(
            vertices
                .iter()
                .fold([0.; 3], |sum, v| add(sum, positions[v])),
            1. / vertices.len() as f64,
        );
        let mut component = VolumeComponent {
            triangles: triangles
                .iter()
                .copied()
                .filter(|t| vertices.contains(&t[0]))
                .collect(),
            vertices,
            origin,
            target: 0.,
        };
        component.target = volume(positions, &component);
        let extent = component
            .vertices
            .iter()
            .map(|v| length(minus(positions[v], origin)))
            .fold(0., f64::max);
        if !component.target.is_finite() || component.target.abs() <= extent.powi(3) * 1e-10 {
            return Err(unsupported(
                "volume relaxation requires nonzero well-conditioned enclosed volume",
            ));
        }
        result.push(component);
    }
    Ok(result)
}
fn project_volume(
    positions: &mut Positions,
    component: &VolumeComponent,
    weights: &BTreeMap<VertexId, f64>,
) -> Result<(), ModelError> {
    let error = component.target - volume(positions, component);
    if error.abs() <= component.target.abs() * 1e-11 {
        return Ok(());
    }
    let mut gradients: BTreeMap<_, _> = component.vertices.iter().map(|&v| (v, [0.; 3])).collect();
    for &[a, b, c] in &component.triangles {
        let p = minus(positions[&a], component.origin);
        let q = minus(positions[&b], component.origin);
        let r = minus(positions[&c], component.origin);
        for (v, derivative) in [(a, vector(q, r)), (b, vector(r, p)), (c, vector(p, q))] {
            *gradients.get_mut(&v).unwrap() = add(gradients[&v], scale(derivative, 1. / 6.));
        }
    }
    let denominator: f64 = gradients
        .iter()
        .map(|(v, g)| weights[v] * product(*g, *g))
        .sum();
    if !denominator.is_finite() || denominator <= f64::MIN_POSITIVE {
        return Err(unsupported(
            "volume preservation is incompatible with pins/masks or has a singular gradient",
        ));
    }
    let multiplier = error / denominator;
    for (v, gradient) in gradients {
        positions.insert(
            v,
            add(positions[&v], scale(gradient, multiplier * weights[&v])),
        );
    }
    Ok(())
}

fn geometric_audit(
    source: &PolyMesh,
    positions: &Positions,
    selected: &BTreeSet<VertexId>,
    triangles: &[[VertexId; 3]],
) -> Result<BTreeMap<VertexId, f64>, ModelError> {
    let mut features: BTreeMap<_, _> = selected.iter().map(|&v| (v, f64::INFINITY)).collect();
    for t in triangles
        .iter()
        .filter(|t| t.iter().any(|v| selected.contains(v)))
    {
        let before = t.map(|v| source.vertices[&v].map(f64::from));
        let after = t.map(|v| positions[&v]);
        let old_normal = vector(minus(before[1], before[0]), minus(before[2], before[0]));
        let new_normal = vector(minus(after[1], after[0]), minus(after[2], after[0]));
        let orientation = product(old_normal, new_normal);
        if !orientation.is_finite() || orientation <= 0. {
            return Err(unsupported(
                "character shaping would invert or collapse an affected source triangle",
            ));
        }
        let mut feature = f64::INFINITY;
        for tri in [before, after] {
            let area = length(vector(minus(tri[1], tri[0]), minus(tri[2], tri[0])));
            for i in 0..3 {
                let edge = length(minus(tri[i], tri[(i + 1) % 3]));
                feature = feature.min(edge).min(area / edge);
            }
        }
        for v in t {
            if let Some(local) = features.get_mut(v) {
                *local = local.min(feature);
            }
        }
    }
    if features
        .values()
        .any(|feature| !feature.is_finite() || *feature <= 0.)
    {
        return Err(unsupported(
            "character shaping requires incident nondegenerate surface features",
        ));
    }
    Ok(features)
}
fn planar(mesh: &PolyMesh, face: &PolyFace) -> Result<(), ModelError> {
    if face.quad_diagonal.is_some() || face.vertices.len() == 3 {
        return Ok(());
    }
    let p = mesh.vertices[&face.vertices[0]].map(f64::from);
    let mut n = [0.; 3];
    for pair in face.vertices[1..].windows(2) {
        n = add(
            n,
            vector(
                minus(mesh.vertices[&pair[0]].map(f64::from), p),
                minus(mesh.vertices[&pair[1]].map(f64::from), p),
            ),
        );
    }
    let n = unit(n)?;
    let extent = face
        .vertices
        .iter()
        .map(|v| length(minus(mesh.vertices[v].map(f64::from), p)))
        .fold(0., f64::max);
    if face
        .vertices
        .iter()
        .any(|v| product(minus(mesh.vertices[v].map(f64::from), p), n).abs() > extent * 2e-7)
    {
        return Err(unsupported(
            "character shaping requires ordinary affected polygons to remain planar; triangulate or author explicit quad diagonals first",
        ));
    }
    Ok(())
}

/// Plans a deterministic, atomic, position-only edit. Entity inputs are
/// revision-scoped; document/program wrappers must resolve their targets again.
pub fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    seeds: &[VertexId],
    pins: &[VertexId],
    masks: &[VertexMaskGroup],
    params: &CharacterShapeParams,
) -> Result<OperationPlan, ModelError> {
    source_check(source)?;
    let selected = selected_set(source, vertices)?;
    seed_check(&selected, seeds)?;
    let weights = weights(&selected, pins, masks)?;
    let graph = graph(source);
    if selected.iter().any(|v| graph[v].is_empty()) {
        return Err(unsupported(
            "character shaping cannot select unused vertices",
        ));
    }
    let mut positions: Positions = source
        .vertices
        .iter()
        .map(|(&v, p)| (v, p.map(f64::from)))
        .collect();
    let triangles = triangles(source)?;
    geometric_audit(source, &positions, &selected, &triangles)?;
    let constraint = match params {
        CharacterShapeParams::MaskedTransform { symmetry, .. }
        | CharacterShapeParams::VolumeRelax { symmetry, .. }
        | CharacterShapeParams::Sculpt { symmetry, .. } => *symmetry,
        CharacterShapeParams::Symmetrize {
            plane, tolerance, ..
        } => Some(SymmetryConstraint {
            plane: *plane,
            tolerance: *tolerance,
        }),
    };
    let symmetry = constraint
        .map(|c| Symmetry::new(source, &selected, &weights, c))
        .transpose()?;
    let mut components = vec![];
    let mut influenced = BTreeSet::new();
    let mut operands: BTreeMap<_, _> = selected.iter().map(|&v| (v, 0f64)).collect();
    match params {
        CharacterShapeParams::MaskedTransform {
            center,
            matrix,
            offset,
            radius,
            falloff,
            ..
        } => {
            if center
                .iter()
                .chain(offset)
                .chain(matrix.iter().flatten())
                .any(|v| !v.is_finite())
            {
                return Err(invalid(
                    "masked transform requires finite center, matrix and offset",
                ));
            }
            let center = center.map(f64::from);
            let base_operand = center
                .into_iter()
                .chain(offset.iter().map(|&x| f64::from(x)))
                .map(f64::abs)
                .fold(0., f64::max);
            let raw = distance_weights(&positions, &graph, seeds, *radius, *falloff)?;
            for &v in &selected {
                let weight = weights[&v] * raw.get(&v).copied().unwrap_or(0.);
                if weight == 0. {
                    continue;
                }
                influenced.insert(v);
                let mut operand = base_operand;
                let old = positions[&v];
                let delta = minus(old, center);
                for row in matrix {
                    for (&m, d) in row.iter().zip(delta) {
                        operand = operand.max((f64::from(m) * d).abs());
                    }
                }
                let mapped: Point = std::array::from_fn(|k| {
                    matrix[k]
                        .iter()
                        .zip(delta)
                        .map(|(&m, p)| f64::from(m) * p)
                        .sum::<f64>()
                });
                operand = operand.max(mapped.into_iter().map(f64::abs).fold(0., f64::max));
                operands.insert(v, operand);
                let target = add(add(center, mapped), offset.map(f64::from));
                positions.insert(v, add(old, scale(minus(target, old), weight)));
            }
            if let Some(s) = &symmetry {
                let influence = raw
                    .iter()
                    .filter_map(|(&v, &w)| weights.get(&v).map(|mask| (v, mask * w)))
                    .collect();
                s.enforce_influence(&mut positions, &influence);
            }
        }
        CharacterShapeParams::VolumeRelax {
            iterations,
            strength,
            ..
        } => {
            influenced.extend(weights.iter().filter_map(|(&v, &w)| (w > 0.).then_some(v)));
            if !(1..=64).contains(iterations)
                || !strength.is_finite()
                || *strength <= 0.
                || *strength > 0.5
            {
                return Err(invalid(
                    "volume relaxation requires 1..64 iterations and strength in (0,0.5]",
                ));
            }
            components = volume_components(source, &positions, &graph, &selected, &triangles)?;
            for _ in 0..*iterations {
                let old = positions.clone();
                for &v in &selected {
                    positions.insert(
                        v,
                        add(
                            old[&v],
                            scale(
                                minus(mean_neighbor(&old, &graph, v)?, old[&v]),
                                f64::from(*strength) * weights[&v],
                            ),
                        ),
                    );
                }
                for _ in 0..32 {
                    for component in &components {
                        project_volume(&mut positions, component, &weights)?;
                    }
                    if let Some(s) = &symmetry {
                        s.enforce(&mut positions, &weights, SymmetryDirection::Average);
                    }
                    if components
                        .iter()
                        .all(|c| (volume(&positions, c) - c.target).abs() <= c.target.abs() * 1e-10)
                    {
                        break;
                    }
                }
                if components
                    .iter()
                    .any(|c| (volume(&positions, c) - c.target).abs() > c.target.abs() * 1e-9)
                {
                    return Err(unsupported(
                        "volume constraint did not converge within 32 bounded projection steps",
                    ));
                }
                geometric_audit(source, &positions, &selected, &triangles)?;
            }
        }
        CharacterShapeParams::Symmetrize { direction, .. } => {
            influenced.extend(weights.iter().filter_map(|(&v, &w)| (w > 0.).then_some(v)));
            // A nonzero mask controls eligibility; a partial mask would conflict
            // with exact one-sided copying, so reject it explicitly.
            if weights.values().any(|&w| w != 0. && w != 1.) {
                return Err(invalid(
                    "symmetrize accepts binary masks and pins; partial weights conflict with the symmetry constraint",
                ));
            }
            symmetry
                .as_ref()
                .unwrap()
                .enforce(&mut positions, &weights, *direction);
        }
        CharacterShapeParams::Sculpt { strokes, .. } => {
            if strokes.is_empty() || strokes.len() > 128 {
                return Err(invalid("sculpt requires 1..128 authored strokes"));
            }
            for stroke in strokes {
                if !stroke.strength.is_finite()
                    || stroke.strength.abs() > 1.
                    || stroke.strength == 0.
                {
                    return Err(invalid(
                        "sculpt strength must be finite, nonzero and in [-1,1]",
                    ));
                }
                if !matches!(stroke.brush, SculptBrush::Inflate) && stroke.strength < 0. {
                    return Err(invalid(
                        "grab, crease and smooth strengths must be positive",
                    ));
                }
                let seed = seeds.get(stroke.seed_index as usize).ok_or_else(|| {
                    invalid("sculpt seed_index is outside the separate seed target")
                })?;
                let raw =
                    distance_weights(&positions, &graph, &[*seed], stroke.radius, stroke.falloff)?;
                let old = positions.clone();
                let normals = normals(&old, &triangles);
                let mut operand = 0f64;
                let crease = match &stroke.brush {
                    SculptBrush::Crease { center, normal } => {
                        if center.iter().any(|x| !x.is_finite()) {
                            return Err(invalid("crease center must be finite"));
                        }
                        operand = operand.max(
                            center
                                .iter()
                                .map(|&x| f64::from(x).abs())
                                .fold(0., f64::max),
                        );
                        Some((center.map(f64::from), unit(normal.map(f64::from))?))
                    }
                    SculptBrush::Grab { offset } => {
                        if offset.iter().any(|x| !x.is_finite()) {
                            return Err(invalid("grab offset must be finite"));
                        }
                        operand = operand.max(
                            offset
                                .iter()
                                .map(|&x| f64::from(x).abs())
                                .fold(0., f64::max),
                        );
                        None
                    }
                    _ => None,
                };
                for &v in &selected {
                    let weight = weights[&v] * raw.get(&v).copied().unwrap_or(0.);
                    if weight == 0. {
                        continue;
                    }
                    influenced.insert(v);
                    *operands.get_mut(&v).unwrap() = operands[&v].max(operand);
                    let delta = match &stroke.brush {
                        SculptBrush::Grab { offset } => offset.map(f64::from),
                        SculptBrush::Inflate => scale(unit(normals[&v])?, f64::from(stroke.radius)),
                        SculptBrush::Smooth => minus(mean_neighbor(&old, &graph, v)?, old[&v]),
                        SculptBrush::Crease { .. } => {
                            let (center, normal) = crease.unwrap();
                            let toward = minus(center, old[&v]);
                            let normal_delta = scale(normal, product(toward, normal));
                            add(normal_delta, scale(minus(toward, normal_delta), 0.25))
                        }
                    };
                    positions.insert(
                        v,
                        add(old[&v], scale(delta, f64::from(stroke.strength) * weight)),
                    );
                }
                if let Some(s) = &symmetry {
                    let influence = raw
                        .iter()
                        .filter_map(|(&v, &w)| weights.get(&v).map(|mask| (v, mask * w)))
                        .collect();
                    s.enforce_influence(&mut positions, &influence);
                }
                geometric_audit(source, &positions, &selected, &triangles)?;
            }
        }
    }
    let features = geometric_audit(source, &positions, &selected, &triangles)?;
    if let Some(symmetry) = &symmetry {
        let origin_operand = symmetry.origin.into_iter().map(f64::abs).fold(0., f64::max);
        for (&a, &b) in &symmetry.pairs {
            if influenced.contains(&a) || influenced.contains(&b) {
                let operand = operands[&a].max(operands[&b]).max(origin_operand);
                operands.insert(a, operand);
                operands.insert(b, operand);
            }
        }
    }
    if features
        .iter()
        .any(|(v, feature)| operands[v] > feature * 1e8)
    {
        return Err(unsupported(
            "character shaping operands exceed final-feature conditioning bound",
        ));
    }
    let mut mesh = source.clone();
    let mut moved = vec![];
    let mut quantized = vec![];
    for &v in &selected {
        let old = source.vertices[&v].map(f64::from);
        let motion = length(minus(positions[&v], old));
        if motion == 0. {
            continue;
        }
        let represented = boundary_extrude::represented(positions[&v], features[&v])?;
        if represented == source.vertices[&v] {
            quantized.push(v);
            continue;
        }
        mesh.vertices.insert(v, represented);
        moved.push(v);
    }
    let final_positions: Positions = mesh
        .vertices
        .iter()
        .map(|(&v, p)| (v, p.map(f64::from)))
        .collect();
    let final_features = geometric_audit(source, &final_positions, &selected, &triangles)?;
    if final_features
        .iter()
        .any(|(v, feature)| operands[v] > feature * 1e8)
    {
        return Err(unsupported(
            "character shaping operands exceed represented-final-feature conditioning bound",
        ));
    }
    for &v in moved.iter().chain(&quantized) {
        let feature = features[&v].min(final_features[&v]);
        if boundary_extrude::represented(positions[&v], feature)? != mesh.vertices[&v] {
            return Err(unsupported(
                "character shaping failed final represented-feature audit",
            ));
        }
    }
    if moved.is_empty() && !quantized.is_empty() {
        return Err(unsupported(
            "character shaping is wholly ineffective after feature-bounded f32 quantization",
        ));
    }
    if let Some(s) = &symmetry {
        let mirrored: Vec<_> = influenced.iter().map(|v| s.pairs[v]).collect();
        influenced.extend(mirrored);
        s.audit(&final_positions)?;
    }
    if components
        .iter()
        .any(|c| (volume(&final_positions, c) - c.target).abs() > c.target.abs() * 2e-6)
    {
        return Err(unsupported(
            "represented volume relaxation exceeds relative enclosed-volume error 2e-6",
        ));
    }
    let affected: Vec<_> = source
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            f.vertices
                .iter()
                .any(|v| selected.contains(v))
                .then_some(id)
        })
        .collect();
    for &id in &affected {
        planar(source, &source.faces[&id])?;
        planar(&mesh, &mesh.faces[&id])?;
        face_triangles(&mesh, &mesh.faces[&id])?;
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("selected".into(), selected.into_iter().collect());
    plan.vertex_roles.insert("moved".into(), moved);
    plan.vertex_roles.insert("quantized".into(), quantized);
    plan.vertex_roles.insert(
        "pinned".into(),
        pins.iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    plan.vertex_roles
        .insert("influenced".into(), influenced.into_iter().collect());
    Ok(plan)
}
