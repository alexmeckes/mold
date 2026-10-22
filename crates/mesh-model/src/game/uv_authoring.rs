//! Bounded UV authoring on existing charts. LSCM solves triangle conformality;
//! exact pins remove its similarity nullspace. Atlas packing never rescales a
//! requested density to conceal a no-fit result. All writes are transactional.
use super::curved_uv::Chart;
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UvPin {
    pub face_index: u32,
    pub corner: u32,
    pub uv: [f32; 2],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConformalReport {
    pub charts: u32,
    /// Energy of actual original UVs before applying any moved pin targets.
    pub before_energy: f64,
    /// Energy after changing only pinned corners; solve nonregression uses this.
    pub constrained_baseline_energy: f64,
    pub after_energy: f64,
    pub pinned_nodes: u32,
}
fn get(m: &PolyMesh, id: FaceId, c: u32) -> Result<&[[f32; 2]], ModelError> {
    if c == 0 {
        Ok(&m.faces[&id].corner_uvs)
    } else if c == 1 {
        m.game_attributes
            .uv1
            .get(&id)
            .map(Vec::as_slice)
            .ok_or_else(|| invalid("selected face missing UV1"))
    } else {
        Err(invalid("UV channel must be 0 or 1"))
    }
}
fn write(m: &mut PolyMesh, id: FaceId, c: u32, uv: Vec<[f32; 2]>) {
    if c == 0 {
        m.faces.get_mut(&id).unwrap().corner_uvs = uv;
    } else {
        m.game_attributes.uv1.insert(id, uv);
    }
}
fn read_nodes(m: &PolyMesh, c: &Chart, channel: u32) -> Result<Vec<[f64; 2]>, ModelError> {
    let mut uv = vec![[0.; 2]; c.positions.len()];
    for (&(id, i), &n) in c.corners.iter().zip(&c.nodes) {
        uv[n] = get(m, id, channel)?[i].map(f64::from);
    }
    Ok(uv)
}
fn install(m: &mut PolyMesh, c: &Chart, channel: u32, uv: &[[f64; 2]]) -> Result<(), ModelError> {
    let mut updates = BTreeMap::new();
    for (&(id, i), &n) in c.corners.iter().zip(&c.nodes) {
        let value = uv[n].map(|v| v as f32);
        if value.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
            return Err(invalid(
                "UV authoring coordinates must remain finite within 1e6",
            ));
        }
        updates
            .entry(id)
            .or_insert_with(|| get(m, id, channel).unwrap().to_vec())[i] = value;
    }
    for (id, uv) in updates {
        write(m, id, channel, uv);
    }
    Ok(())
}
fn audit(m: &PolyMesh, fs: &[FaceId], channel: u32) -> Result<(), ModelError> {
    let r = super::uv_diagnostics::inspect(m, fs, channel, [1, 1])?;
    if !r.overlaps.is_empty() || r.triangles.iter().any(|t| t.signed_uv_area <= 0.) {
        return Err(unsupported(
            "UV result folds, collapses or overlaps selected triangles",
        ));
    }
    Ok(())
}
fn rows(c: &Chart) -> Result<Vec<Vec<(usize, f64)>>, ModelError> {
    let mut rows = vec![];
    for t in &c.triangles {
        let p = t.map(|n| c.positions[n]);
        let e1 = sub(p[1], p[0]);
        let e2 = sub(p[2], p[0]);
        let len = dot(e1, e1).sqrt();
        let n = cross(e1, e2);
        let double_area = dot(n, n).sqrt();
        if len <= 0. || double_area <= 0. {
            return Err(invalid("LSCM requires nondegenerate world triangles"));
        }
        let x = dot(e1, e2) / len;
        let y = double_area / len;
        let dx = [len - x, x, -len];
        let dy = [-y, y, 0.];
        let weight = double_area.sqrt().recip();
        let mut a = vec![];
        let mut b = vec![];
        for k in 0..3 {
            a.push((2 * t[k], dy[k] * weight));
            a.push((2 * t[k] + 1, dx[k] * weight));
            b.push((2 * t[k], -dx[k] * weight));
            b.push((2 * t[k] + 1, dy[k] * weight));
        }
        if a.iter().chain(&b).any(|(_, v)| !v.is_finite()) {
            return Err(invalid("LSCM coefficient exceeds finite range"));
        }
        rows.push(a);
        rows.push(b);
    }
    Ok(rows)
}
fn energy(rows: &[Vec<(usize, f64)>], uv: &[[f64; 2]]) -> f64 {
    rows.iter()
        .map(|r| {
            r.iter()
                .map(|&(i, w)| uv[i / 2][i % 2] * w)
                .sum::<f64>()
                .powi(2)
        })
        .sum()
}
fn solve(
    rows: &[Vec<(usize, f64)>],
    uv: &mut [[f64; 2]],
    pins: &BTreeMap<usize, [f64; 2]>,
) -> Result<(), ModelError> {
    let free = (0..uv.len() * 2)
        .filter(|i| !pins.contains_key(&(i / 2)))
        .collect::<Vec<_>>();
    let map = free
        .iter()
        .enumerate()
        .map(|(j, &i)| (i, j))
        .collect::<BTreeMap<_, _>>();
    let n = free.len();
    let mut a = vec![vec![0.; n + 1]; n];
    for row in rows {
        let rhs = -row
            .iter()
            .filter_map(|&(i, w)| pins.get(&(i / 2)).map(|p| p[i % 2] * w))
            .sum::<f64>();
        for &(i, wi) in row {
            if let Some(&ii) = map.get(&i) {
                a[ii][n] += wi * rhs;
                for &(j, wj) in row {
                    if let Some(&jj) = map.get(&j) {
                        a[ii][jj] += wi * wj;
                    }
                }
            }
        }
    }
    let scale = a
        .iter()
        .enumerate()
        .map(|(i, row)| row[i].abs())
        .fold(0f64, f64::max);
    if n > 0 && (!scale.is_finite() || scale <= 0.) {
        return Err(invalid("singular LSCM system"));
    }
    for i in 0..n {
        let pivot = (i..n)
            .max_by(|&j, &k| a[j][i].abs().total_cmp(&a[k][i].abs()))
            .unwrap();
        a.swap(i, pivot);
        let value = a[i][i];
        if !value.is_finite() || value.abs() <= scale * 1e-12 {
            return Err(unsupported(
                "LSCM system exceeds relative conditioning bound1e-12",
            ));
        }
        for item in &mut a[i][i..] {
            *item /= value;
        }
        let (above, below) = a.split_at_mut(i + 1);
        let pivot = &above[i];
        for row in below {
            let factor = row[i];
            for (item, &p) in row[i..].iter_mut().zip(&pivot[i..]) {
                *item -= factor * p;
            }
        }
    }
    let mut values = vec![0.; n];
    for i in (0..n).rev() {
        values[i] = a[i][n] - (i + 1..n).map(|j| a[i][j] * values[j]).sum::<f64>();
        if !values[i].is_finite() {
            return Err(invalid("nonfinite LSCM solve"));
        }
    }
    for (&i, &v) in free.iter().zip(&values) {
        uv[i / 2][i % 2] = v;
    }
    for (&i, &p) in pins {
        uv[i] = p;
    }
    // Audit the normal-equation gradient at every unpinned coordinate.
    let mut gradient = vec![0.; uv.len() * 2];
    let mut norm = 0f64;
    for row in rows {
        let residual = row.iter().map(|&(i, w)| uv[i / 2][i % 2] * w).sum::<f64>();
        for &(i, w) in row {
            gradient[i] += w * residual;
            norm = norm.max((w * residual).abs());
        }
    }
    if free.iter().any(|&i| gradient[i].abs() > 1e-7 * (1. + norm)) {
        return Err(unsupported("LSCM solve residual audit failed"));
    }
    Ok(())
}
fn automatic_pins(c: &Chart, uv: &[[f64; 2]]) -> Result<BTreeMap<usize, [f64; 2]>, ModelError> {
    let mut edges = BTreeMap::<[usize; 2], Vec<[usize; 2]>>::new();
    for triangle in &c.triangles {
        for k in 0..3 {
            let edge = [triangle[k], triangle[(k + 1) % 3]];
            let mut pair = edge;
            pair.sort();
            edges.entry(pair).or_default().push(edge);
        }
    }
    let boundary = edges
        .values()
        .filter(|e| e.len() == 1)
        .map(|e| (e[0][0], e[0][1]))
        .collect::<BTreeMap<_, _>>();
    let start = *boundary
        .keys()
        .next()
        .ok_or_else(|| invalid("automatic UV anchors require a disk boundary"))?;
    let mut opposite = start;
    for _ in 0..boundary.len() / 2 {
        opposite = *boundary
            .get(&opposite)
            .ok_or_else(|| invalid("automatic UV anchors require one boundary walk"))?;
    }
    if start == opposite || uv[start] == uv[opposite] {
        return Err(invalid(
            "automatic UV anchors require distinct boundary UV positions",
        ));
    }
    Ok([(start, uv[start]), (opposite, uv[opposite])].into())
}
/// Existing charts must be oriented nonoverlapping disks. Explicit pins address
/// canonical sorted selected faces, independent of caller selection permutation.
/// Empty pins retain the first canonical boundary node and the node halfway
/// around its boundary walk; anchor identities do not rank floating geometry.
pub fn conformal(
    m: &mut PolyMesh,
    faces: &[FaceId],
    channel: u32,
    pins: &[UvPin],
) -> Result<ConformalReport, ModelError> {
    if pins.len() > 128 {
        return Err(unsupported("UV pin budget128"));
    }
    let charts = super::curved_uv::charts(m, faces, Some(channel))?;
    audit(m, faces, channel)?;
    let selected = faces
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut resolved = BTreeMap::new();
    for pin in pins {
        let id = *selected
            .get(pin.face_index as usize)
            .ok_or_else(|| invalid("UV pin face index outside selected faces"))?;
        if pin.corner as usize >= m.faces[&id].vertices.len()
            || pin.uv.iter().any(|v| !v.is_finite() || v.abs() > 1e6)
            || resolved
                .insert((id, pin.corner as usize), pin.uv.map(f64::from))
                .is_some()
        {
            return Err(invalid(
                "UV pins need unique live corners and finite bounded targets",
            ));
        }
    }
    let mut candidate = m.clone();
    let mut report = ConformalReport {
        charts: charts.len() as u32,
        before_energy: 0.,
        constrained_baseline_energy: 0.,
        after_energy: 0.,
        pinned_nodes: 0,
    };
    for c in &charts {
        if c.positions.len() > 256 {
            return Err(unsupported("LSCM chart vertex budget256"));
        }
        super::curved_uv::flatten(c)?;
        let mut uv = read_nodes(m, c, channel)?;
        let mut fixed = BTreeMap::new();
        for (&corner, &node) in c.corners.iter().zip(&c.nodes) {
            if let Some(&target) = resolved.get(&corner)
                && fixed.insert(node, target).is_some_and(|old| old != target)
            {
                return Err(invalid("conflicting pins on one chart vertex"));
            }
        }
        if pins.is_empty() {
            fixed = automatic_pins(c, &uv)?;
        }
        if fixed.len() < 2
            || fixed
                .values()
                .all(|p| *p == *fixed.values().next().unwrap())
        {
            return Err(invalid(
                "each LSCM chart needs at least two distinct pinned vertices and UV positions",
            ));
        }
        let rows = rows(c)?;
        let original = energy(&rows, &uv);
        for (&i, &p) in &fixed {
            uv[i] = p;
        }
        let before = energy(&rows, &uv);
        solve(&rows, &mut uv, &fixed)?;
        install(&mut candidate, c, channel, &uv)?;
        let represented = read_nodes(&candidate, c, channel)?;
        let after = energy(&rows, &represented);
        if !original.is_finite()
            || !before.is_finite()
            || !after.is_finite()
            || after > before + 1e-8 * (1. + before)
        {
            return Err(unsupported("LSCM conformal energy regressed"));
        }
        report.before_energy += original;
        report.constrained_baseline_energy += before;
        report.after_energy += after;
        report.pinned_nodes += fixed.len() as u32;
    }
    audit(&candidate, faces, channel)?;
    super::mark_seams(m, &mut candidate)?;
    *m = candidate;
    Ok(report)
}
/// Similarity-align the chart on the opposite side of the addressed seam edge.
/// Both incident faces must be selected; the addressed face's chart stays fixed.
/// Clearing a seam requires exact continuity in both authored UV channels.
pub fn stitch(
    m: &mut PolyMesh,
    faces: &[FaceId],
    channel: u32,
    face_index: u32,
    corner: u32,
) -> Result<(), ModelError> {
    let charts = super::curved_uv::charts(m, faces, Some(channel))?;
    audit(m, faces, channel)?;
    let selected = faces
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let id = *selected
        .get(face_index as usize)
        .ok_or_else(|| invalid("stitch face index outside selection"))?;
    let f = &m.faces[&id];
    let (i, j) = f
        .boundary_corner_pairs()?
        .into_iter()
        .find(|&(i, _)| i == corner as usize)
        .ok_or_else(|| invalid("stitch corner outside face boundary"))?;
    let pair = key([f.vertices[i], f.vertices[j]]);
    let other = selected
        .iter()
        .copied()
        .filter(|&x| x != id)
        .find_map(|x| {
            m.faces[&x]
                .boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .find(|&(a, b)| key([m.faces[&x].vertices[a], m.faces[&x].vertices[b]]) == pair)
                .map(|e| (x, e))
        })
        .ok_or_else(|| invalid("stitch edge requires two selected incident faces"))?;
    let (other_id, (a, b)) = other;
    let other_corners = if m.faces[&other_id].vertices[a] == f.vertices[i] {
        [a, b]
    } else {
        [b, a]
    };
    let keep = charts.iter().position(|c| c.faces.contains(&id)).unwrap();
    let moving = charts
        .iter()
        .position(|c| c.faces.contains(&other_id))
        .unwrap();
    if keep == moving {
        return Err(invalid("stitch edge must separate two UV charts"));
    }
    let target = [get(m, id, channel)?[i], get(m, id, channel)?[j]].map(|p| p.map(f64::from));
    let source = other_corners.map(|k| get(m, other_id, channel).unwrap()[k].map(f64::from));
    let x = [source[1][0] - source[0][0], source[1][1] - source[0][1]];
    let y = [target[1][0] - target[0][0], target[1][1] - target[0][1]];
    let denom = x[0] * x[0] + x[1] * x[1];
    if denom <= 0. || y == [0.; 2] {
        return Err(invalid("stitch edge has zero UV length"));
    }
    let cos = (x[0] * y[0] + x[1] * y[1]) / denom;
    let sin = (x[0] * y[1] - x[1] * y[0]) / denom;
    let c = &charts[moving];
    let mut uv = read_nodes(m, c, channel)?;
    for p in &mut uv {
        let d = [p[0] - source[0][0], p[1] - source[0][1]];
        *p = [
            target[0][0] + cos * d[0] - sin * d[1],
            target[0][1] + sin * d[0] + cos * d[1],
        ];
    }
    for (&(fid, k), &node) in c.corners.iter().zip(&c.nodes) {
        if fid == other_id {
            if k == other_corners[0] {
                uv[node] = target[0];
            }
            if k == other_corners[1] {
                uv[node] = target[1];
            }
        }
    }
    let mut candidate = m.clone();
    install(&mut candidate, c, channel, &uv)?;
    for ch in 0..2 {
        let left = if ch == 1 && !candidate.game_attributes.uv1.contains_key(&id) {
            None
        } else {
            Some([get(&candidate, id, ch)?[i], get(&candidate, id, ch)?[j]])
        };
        let right = if ch == 1 && !candidate.game_attributes.uv1.contains_key(&other_id) {
            None
        } else {
            Some(other_corners.map(|k| get(&candidate, other_id, ch).unwrap()[k]))
        };
        if left != right {
            return Err(unsupported(
                "stitch cannot clear seam while another UV channel remains discontinuous",
            ));
        }
    }
    audit(&candidate, faces, channel)?;
    let edge = candidate
        .edges
        .values_mut()
        .find(|e| key(e.vertices) == pair)
        .ok_or_else(|| invalid("stitch missing mesh edge"))?;
    edge.seam = false;
    super::mark_seams(m, &mut candidate)?;
    *m = candidate;
    Ok(())
}
/// Exact area-based target density per chart; canonical face-ID chart order shelf
/// placement in the unit atlas, padding in pixels. Rotation/rescaling is not used.
pub fn pack_density(
    m: &mut PolyMesh,
    faces: &[FaceId],
    channel: u32,
    pixels_per_unit: f32,
    texture_size: [u32; 2],
    padding_pixels: u32,
) -> Result<(), ModelError> {
    if !pixels_per_unit.is_finite()
        || pixels_per_unit <= 0.
        || texture_size.contains(&0)
        || texture_size.iter().any(|&n| n > 65536)
        || padding_pixels > 32768
    {
        return Err(invalid(
            "density pack needs positive finite density, texture sizes1..65536 and padding<=32768",
        ));
    }
    let charts = super::curved_uv::charts(m, faces, Some(channel))?;
    let report = super::uv_diagnostics::inspect(m, faces, channel, texture_size)?;
    if report.triangles.iter().any(|t| t.signed_uv_area <= 0.) {
        return Err(invalid(
            "density pack requires positive nondegenerate UV triangles",
        ));
    }
    let mut candidate = m.clone();
    let mut boxes = vec![];
    for (i, c) in charts.iter().enumerate() {
        let mut uv = read_nodes(m, c, channel)?;
        let world = report
            .triangles
            .iter()
            .filter(|t| t.chart == i as u32)
            .map(|t| t.world_area)
            .sum::<f64>();
        let area = report.charts[i].summed_uv_area;
        let scale = (world / area).sqrt() * pixels_per_unit as f64;
        for p in &mut uv {
            p[0] *= scale;
            p[1] *= scale;
        }
        let min: [f64; 2] =
            std::array::from_fn(|k| uv.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let max: [f64; 2] =
            std::array::from_fn(|k| uv.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
        let size = std::array::from_fn::<_, 2, _>(|k| max[k] - min[k] + 2. * padding_pixels as f64);
        if size.iter().any(|v| !v.is_finite()) {
            return Err(invalid("density packing size overflow"));
        }
        boxes.push((i, uv, min, size));
    }
    // Keep canonical chart order. Sorting near-equal geometric heights amplifies
    // harmless recipe rounding into whole-chart atlas relocations.
    let (mut x, mut y, mut row) = (0f64, 0f64, 0f64);
    for (i, mut uv, min, size) in boxes {
        if size[0] > texture_size[0] as f64 || size[1] > texture_size[1] as f64 {
            return Err(unsupported("target density chart does not fit atlas"));
        }
        if x + size[0] > texture_size[0] as f64 {
            x = 0.;
            y += row;
            row = 0.;
        }
        if y + size[1] > texture_size[1] as f64 {
            return Err(unsupported("target density charts do not fit shelf atlas"));
        }
        for p in &mut uv {
            p[0] = (p[0] - min[0] + x + padding_pixels as f64) / texture_size[0] as f64;
            p[1] = (p[1] - min[1] + y + padding_pixels as f64) / texture_size[1] as f64;
        }
        install(&mut candidate, &charts[i], channel, &uv)?;
        x += size[0];
        row = row.max(size[1]);
    }
    // Check density on each original chart after f32 atlas-coordinate rounding.
    // Triangle densities may differ; the target controls total pixel/world area.
    for (i, c) in charts.iter().enumerate() {
        let uv = read_nodes(&candidate, c, channel)?;
        let area = c
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|n| uv[n]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5
            })
            .sum::<f64>();
        let world = report
            .triangles
            .iter()
            .filter(|t| t.chart == i as u32)
            .map(|t| t.world_area)
            .sum::<f64>();
        let measured = (area * texture_size[0] as f64 * texture_size[1] as f64 / world).sqrt();
        if !measured.is_finite()
            || measured <= 0.
            || (measured / pixels_per_unit as f64 - 1.).abs() > 1e-5
        {
            return Err(unsupported(
                "target chart density exceeds relative f32 rounding audit1e-5",
            ));
        }
    }
    audit(&candidate, faces, channel)?;
    super::mark_seams(m, &mut candidate)?;
    *m = candidate;
    Ok(())
}
