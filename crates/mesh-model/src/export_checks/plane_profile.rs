use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::panels::{
    Point2, area2, bounded_number, coordinates, coverage, distance, edges, frame, intersect,
    mapping, on, options, orient, project, sign, simple,
};
use super::{ObjMesh, check_obj, rat};

const MAX_XY: usize = 576;
const MAX_TRIANGLES: usize = 2332;

fn inside(point: &Point2, polygon: &[Point2]) -> bool {
    let mut winding = 0;
    for (a, b) in edges(polygon) {
        if on(a, b, point) {
            return false;
        }
        let orientation = sign(&orient(a, b, point));
        winding += i32::from(a[1] <= point[1] && point[1] < b[1] && orientation > 0);
        winding -= i32::from(b[1] <= point[1] && point[1] < a[1] && orientation < 0);
    }
    winding != 0
}

fn domain(loops: &[Vec<Point2>]) -> Result<(), String> {
    for (i, polygon) in loops.iter().enumerate() {
        if !simple(polygon) {
            return Err(
                "profile loops must be simple without repeated or collinear corners".into(),
            );
        }
        if sign(&area2(polygon)) != if i == 0 { 1 } else { -1 } {
            return Err("profile requires CCW outer and CW holes".into());
        }
        if i > 0 && !inside(&polygon[0], &loops[0]) {
            return Err("profile holes must lie strictly inside outer".into());
        }
        for (j, other) in loops[..i].iter().enumerate() {
            if edges(polygon).any(|(a, b)| edges(other).any(|(c, d)| intersect(a, b, c, d))) {
                return Err("profile loops must not cross or touch".into());
            }
            if j > 0 && (inside(&polygon[0], other) || inside(&other[0], polygon)) {
                return Err("profile holes must not nest or overlap".into());
            }
        }
    }
    Ok(())
}

fn hole_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 48
        && name != "outer"
        && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

struct Target {
    vertices: Vec<[f64; 3]>,
    loops: Vec<Vec<usize>>,
    walls: Vec<[usize; 4]>,
    frames: Vec<(usize, i8)>,
    tolerance: f64,
    max_triangles: u64,
    coordinate_bound: f64,
}

fn target(input: &Value) -> Result<Target, String> {
    let fields = options(
        input,
        &["outer", "holes", "lower", "upper", "tolerance"],
        &["max_triangles", "coordinate_bound", "max_rounding_error"],
    )?;
    let tolerance = bounded_number(&fields["tolerance"])
        .filter(|x| *x >= 0.0)
        .ok_or("tolerance must be nonnegative finite metres <= 1e30")?;
    let coordinate_bound = fields
        .get("coordinate_bound")
        .map(|v| {
            bounded_number(v)
                .filter(|x| *x > 0.0)
                .ok_or("coordinate_bound must be a positive finite literal <= 1e30")
        })
        .transpose()?
        .unwrap_or(1e6);
    let max_rounding_error = fields
        .get("max_rounding_error")
        .map(|v| {
            bounded_number(v)
                .filter(|x| *x >= 0.0)
                .ok_or("max_rounding_error must be a nonnegative finite literal <= 1e30")
        })
        .transpose()?
        .unwrap_or(1e-5);
    let max_triangles = fields
        .get("max_triangles")
        .map(|v| {
            v.as_i64()
                .and_then(|i| u64::try_from(i).ok())
                .ok_or("invalid max_triangles")
        })
        .transpose()?
        .unwrap_or(MAX_TRIANGLES as u64);
    let holes = fields["holes"]
        .as_array()
        .filter(|v| v.len() <= 8)
        .ok_or("profile requires 0 to 8 named holes")?;
    let mut names = BTreeSet::new();
    let mut loops = vec![&fields["outer"]];
    let name_error = "holes require unique ASCII names starting with a letter and points";
    for hole in holes {
        let map = hole
            .as_object()
            .filter(|map| map.len() == 2)
            .ok_or(name_error)?;
        map.get("name")
            .and_then(Value::as_str)
            .filter(|name| hole_name(name) && names.insert(*name))
            .ok_or(name_error)?;
        loops.push(map.get("points").ok_or(name_error)?);
    }
    let loops: Vec<Vec<[f64; 2]>> = loops
        .into_iter()
        .map(|v| {
            let error = "profile loops require 3 to 64 finite lossless XY points";
            v.as_array()
                .filter(|points| (3..=64).contains(&points.len()))
                .ok_or(error)?
                .iter()
                .map(coordinates)
                .collect::<Option<_>>()
                .ok_or(error)
        })
        .collect::<Result<_, _>>()?;
    let plane_error = "planes require finite [intercept,x_slope,y_slope]";
    let lower = coordinates::<3>(&fields["lower"]).ok_or(plane_error)?;
    let upper = coordinates::<3>(&fields["upper"]).ok_or(plane_error)?;
    let exact: Vec<Vec<_>> = loops
        .iter()
        .map(|ps| ps.iter().map(|p| p.map(rat)).collect())
        .collect();
    domain(&exact)?;
    let xy: Vec<_> = loops.iter().flatten().copied().collect();
    let count = xy.len();
    let triangle_count = 4 * count + 4 * holes.len() - 4;
    if count > MAX_XY || triangle_count > MAX_TRIANGLES || triangle_count as u64 > max_triangles {
        return Err("profile exceeds vertex or triangle budget".into());
    }
    let vertices: Vec<_> = [lower, upper]
        .into_iter()
        .flat_map(|plane| {
            xy.iter()
                .map(move |&[x, y]| [x, y, (plane[0] + plane[1] * x) + plane[2] * y])
        })
        .collect();
    if vertices.iter().any(|p| !p[2].is_finite()) {
        return Err("plane evaluation exceeds finite f64 coordinates".into());
    }
    let [delta0, delta1, delta2] =
        std::array::from_fn::<_, 3, _>(|i| rat(upper[i]) - rat(lower[i]));
    if exact.iter().flatten().enumerate().any(|(i, p)| {
        vertices[i][2] >= vertices[count + i][2]
            || sign(&(&delta0 + &delta1 * &p[0] + &delta2 * &p[1])) <= 0
    }) {
        return Err("upper plane must be strictly above lower throughout profile".into());
    }
    let mut represented = Vec::with_capacity(vertices.len());
    for point in &vertices {
        let rounded = point.map(|v| f64::from(v as f32));
        if rounded.iter().any(|x| !x.is_finite()) {
            return Err("profile exceeds finite f32 precision".into());
        }
        if point.iter().zip(rounded).any(|(&value, out)| {
            (out == 0.0 && value != 0.0)
                || value.abs() > coordinate_bound
                || out.abs() > coordinate_bound
                || (out - value).abs() > max_rounding_error
        }) {
            return Err("profile exceeds coordinate_bound or max_rounding_error".into());
        }
        represented.push(rounded);
    }
    let mut offset = 0;
    let indices: Vec<Vec<_>> = loops
        .iter()
        .map(|polygon| {
            let start = offset;
            offset += polygon.len();
            (start..offset).collect()
        })
        .collect();
    domain(&project_domain(&represented, &indices, 0))?;
    let unique = represented
        .iter()
        .map(|p| p.map(|x| if x == 0.0 { 0 } else { x.to_bits() }))
        .collect::<BTreeSet<_>>();
    if unique.len() != vertices.len() {
        return Err("profile precision collapses distinct vertices".into());
    }
    if (0..count).any(|i| represented[i][2] >= represented[count + i][2]) {
        return Err("represented upper plane must remain above lower".into());
    }
    for &point in &represented {
        if vertices
            .iter()
            .filter(|&&v| distance(point, v) <= tolerance)
            .count()
            != 1
        {
            return Err(
                "profile tolerance gives missing or ambiguous vertex correspondence".into(),
            );
        }
    }
    let walls: Vec<_> = indices
        .iter()
        .flat_map(|polygon| edges(polygon).map(|(&a, &b)| [a, b, b + count, a + count]))
        .collect();
    let frames = walls
        .iter()
        .map(|wall| {
            let result = frame(&wall.map(|i| vertices[i]), tolerance)?;
            frame(&wall.map(|i| represented[i]), tolerance)?;
            Ok::<_, String>(result)
        })
        .collect::<Result<_, _>>()?;
    Ok(Target {
        vertices,
        loops: indices,
        walls,
        frames,
        tolerance,
        max_triangles,
        coordinate_bound,
    })
}

fn project_domain(vertices: &[[f64; 3]], loops: &[Vec<usize>], offset: usize) -> Vec<Vec<Point2>> {
    loops
        .iter()
        .map(|polygon| {
            polygon
                .iter()
                .map(|&i| project(vertices[i + offset], 2))
                .collect()
        })
        .collect()
}

fn oriented(
    vertices: &[[f64; 3]],
    represented: &[[f64; 3]],
    triangle: [usize; 3],
    drop: usize,
    expected: i8,
) -> bool {
    [vertices, represented].into_iter().all(|points| {
        let [a, b, c] = triangle.map(|i| project(points[i], drop));
        sign(&orient(&a, &b, &c)) == expected
    })
}

pub fn check_plane_capped_profile(mesh: &ObjMesh, input: &Value) -> Result<Value, String> {
    check_plane_capped_profile_with_error(Ok(mesh), input)
}

pub fn check_plane_capped_profile_with_error(
    mesh: Result<&ObjMesh, &str>,
    input: &Value,
) -> Result<Value, String> {
    let Target {
        vertices,
        loops,
        walls,
        frames,
        tolerance,
        max_triangles,
        coordinate_bound,
    } = target(input)?;
    let count = vertices.len() / 2;
    let holes = loops.len() - 1;
    let fail = |code: &str| Ok(json!({"ok":false,"issues":[code],"tolerance":tolerance}));
    let mesh = match mesh {
        Ok(mesh) => mesh,
        Err(error) => return fail(error),
    };
    if let Err(error) = mesh.validate() {
        return fail(&error);
    }
    if mesh.positions.len() != vertices.len() {
        return fail("vertex_count_mismatch");
    }
    if mesh.triangles.len() != 4 * count + 4 * holes - 4
        || mesh.triangles.len() as u64 > max_triangles
    {
        return fail("triangle_count_or_budget_mismatch");
    }
    let (mapping, represented) = match mapping(
        &mesh.positions,
        &vertices,
        tolerance,
        Some(coordinate_bound),
    ) {
        Ok(mapping) => mapping,
        Err(code) => return fail(code),
    };
    if (0..count).any(|i| {
        represented[i][..2] != represented[i + count][..2]
            || represented[i][2] >= represented[i + count][2]
    }) {
        return fail("invalid_vertical_layer_correspondence");
    }
    if [0, count]
        .into_iter()
        .any(|offset| domain(&project_domain(&represented, &loops, offset)).is_err())
    {
        return fail("invalid_represented_domain");
    }
    let mut cap_groups = [Vec::new(), Vec::new()];
    let mut wall_groups = vec![Vec::new(); walls.len()];
    for triangle in &mesh.triangles {
        let mapped = triangle.map(|i| mapping[i]);
        let (layer, expected) = if mapped.iter().all(|&i| i < count) {
            (0, -1)
        } else if mapped.iter().all(|&i| i >= count) {
            (1, 1)
        } else {
            let mut candidates = walls
                .iter()
                .enumerate()
                .filter(|(_, wall)| mapped.iter().all(|i| wall.contains(i)));
            let Some((index, _)) = candidates.next() else {
                return fail("unassigned_or_ambiguous_wall_triangle");
            };
            if candidates.next().is_some() {
                return fail("unassigned_or_ambiguous_wall_triangle");
            }
            wall_groups[index].push(mapped);
            continue;
        };
        if !oriented(&vertices, &represented, mapped, 2, expected) {
            return fail("invalid_cap_triangle_orientation");
        }
        cap_groups[layer].push(mapped);
    }
    for (layer, triangles) in cap_groups.iter().enumerate() {
        let boundary = loops.iter().flat_map(|polygon| {
            edges(polygon).map(|(&a, &b)| {
                if layer == 0 {
                    (b, a)
                } else {
                    (a + count, b + count)
                }
            })
        });
        if triangles.len() != count + 2 * holes - 2 || !coverage(triangles, boundary) {
            return fail("cap_boundary_or_coverage_mismatch");
        }
    }
    for ((wall, (drop, expected)), group) in walls.iter().zip(frames).zip(wall_groups) {
        if frame(&wall.map(|i| represented[i]), tolerance).is_err() {
            return fail("invalid_represented_wall");
        }
        if group.len() != 2 || !coverage(&group, edges(wall).map(|(&a, &b)| (a, b))) {
            return fail("wall_boundary_or_coverage_mismatch");
        }
        if group
            .into_iter()
            .any(|triangle| !oriented(&vertices, &represented, triangle, drop, expected))
        {
            return fail("invalid_wall_triangle_orientation");
        }
    }
    let topology = check_obj(mesh, None)?;
    if topology["ok"] != true
        || topology["topology"]["closed"] != true
        || topology["counts"]["components"] != 1
        || topology["topology"]["euler_characteristic"] != 2 - 2 * holes as i64
        || !topology["signed_volume"]
            .as_f64()
            .is_some_and(|volume| volume > 0.0)
    {
        return fail("closed_oriented_profile_topology_mismatch");
    }
    Ok(json!({"ok":true,"issues":[],"tolerance":tolerance,
        "counts":{"vertices":mesh.positions.len(),"triangles":mesh.triangles.len(),"holes":holes,"walls":walls.len()},"obj":topology}))
}
