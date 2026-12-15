//! Bounded finite expressions over an explicitly sampled rectangular domain.
use super::*;

pub const MAX_NODES: usize = 256;
pub const MAX_DEPTH: usize = 32;
pub const MAX_SAMPLES: usize = 16_384;
pub const MAX_EVALUATIONS: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expr<T = f64> {
    U,
    V,
    Scalar { value: T },
    Add { left: Box<Self>, right: Box<Self> },
    Sub { left: Box<Self>, right: Box<Self> },
    Mul { left: Box<Self>, right: Box<Self> },
    Div { left: Box<Self>, right: Box<Self> },
    Sin { arg: Box<Self> },
    Cos { arg: Box<Self> },
    Exp { arg: Box<Self> },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Domain<T = f64> {
    pub range: [T; 2],
    pub segments: u32,
    pub periodic: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    UCrossV,
    VCrossU,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub u: Domain<T>,
    pub v: Domain<T>,
    pub position: [Expr<T>; 3],
    pub orientation: Orientation,
    pub coordinate_bound: T,
    pub max_rounding_error: T,
    pub material: u32,
}

impl<T> Expr<T> {
    fn count(&self, depth: usize, nodes: &mut usize) -> Result<(), ModelError> {
        *nodes += 1;
        if depth > MAX_DEPTH || *nodes > MAX_NODES {
            return Err(unsupported(
                "sampled_surface exceeds 256 expression nodes or depth 32",
            ));
        }
        match self {
            Self::Add { left, right }
            | Self::Sub { left, right }
            | Self::Mul { left, right }
            | Self::Div { left, right } => {
                left.count(depth + 1, nodes)?;
                right.count(depth + 1, nodes)?;
            }
            Self::Sin { arg } | Self::Cos { arg } | Self::Exp { arg } => {
                arg.count(depth + 1, nodes)?
            }
            _ => {}
        }
        Ok(())
    }
    /// Call only after `Params::work` has bounded the authored tree.
    pub fn map<E>(&self, f: &mut impl FnMut(&T) -> Result<f64, E>) -> Result<Expr, E> {
        Ok(match self {
            Self::U => Expr::U,
            Self::V => Expr::V,
            Self::Scalar { value } => Expr::Scalar { value: f(value)? },
            Self::Add { left, right } => Expr::Add {
                left: Box::new(left.map(f)?),
                right: Box::new(right.map(f)?),
            },
            Self::Sub { left, right } => Expr::Sub {
                left: Box::new(left.map(f)?),
                right: Box::new(right.map(f)?),
            },
            Self::Mul { left, right } => Expr::Mul {
                left: Box::new(left.map(f)?),
                right: Box::new(right.map(f)?),
            },
            Self::Div { left, right } => Expr::Div {
                left: Box::new(left.map(f)?),
                right: Box::new(right.map(f)?),
            },
            Self::Sin { arg } => Expr::Sin {
                arg: Box::new(arg.map(f)?),
            },
            Self::Cos { arg } => Expr::Cos {
                arg: Box::new(arg.map(f)?),
            },
            Self::Exp { arg } => Expr::Exp {
                arg: Box::new(arg.map(f)?),
            },
        })
    }
}
impl<T> Params<T> {
    /// Node evaluations including both periodic seam endpoint audits.
    pub fn work(&self) -> Result<usize, ModelError> {
        let mut nodes = 0;
        for e in &self.position {
            e.count(1, &mut nodes)?;
        }
        for d in [&self.u, &self.v] {
            if d.segments < if d.periodic { 3 } else { 1 } || d.segments > 256 {
                return Err(unsupported(
                    "sampled_surface segments must be 1..256 (periodic 3..256)",
                ));
            }
        }
        let samples = (self.u.segments as usize + 1) * (self.v.segments as usize + 1);
        let work = samples * nodes;
        if samples > MAX_SAMPLES || work > MAX_EVALUATIONS {
            return Err(unsupported(
                "sampled_surface exceeds 16384 samples or 2000000 node evaluations",
            ));
        }
        Ok(work)
    }
}
impl Expr {
    pub(crate) fn evaluate(&self, u: f64, v: f64) -> Result<f64, ModelError> {
        let x = match self {
            Self::U => u,
            Self::V => v,
            Self::Scalar { value } => *value,
            Self::Add { left, right } => left.evaluate(u, v)? + right.evaluate(u, v)?,
            Self::Sub { left, right } => left.evaluate(u, v)? - right.evaluate(u, v)?,
            Self::Mul { left, right } => left.evaluate(u, v)? * right.evaluate(u, v)?,
            Self::Div { left, right } => {
                let a = left.evaluate(u, v)?;
                let b = right.evaluate(u, v)?;
                if b == 0. {
                    return Err(invalid("sampled_surface division by zero"));
                }
                a / b
            }
            Self::Sin { arg } => arg.evaluate(u, v)?.sin(),
            Self::Cos { arg } => arg.evaluate(u, v)?.cos(),
            Self::Exp { arg } => arg.evaluate(u, v)?.exp(),
        };
        if !x.is_finite() {
            return Err(invalid("sampled_surface expression is nonfinite"));
        }
        Ok(x)
    }
}
fn station(d: &Domain, i: usize) -> f64 {
    if i == 0 {
        d.range[0]
    } else if i == d.segments as usize {
        d.range[1]
    } else {
        d.range[0] + (d.range[1] - d.range[0]) * (i as f64 / f64::from(d.segments))
    }
}
pub(crate) fn build(source: &PolyMesh, p: &Params) -> Result<OperationPlan, ModelError> {
    p.work()?;
    for d in [&p.u, &p.v] {
        if !d.range.iter().all(|x| x.is_finite())
            || d.range[0] >= d.range[1]
            || !(d.range[1] - d.range[0]).is_finite()
        {
            return Err(invalid(
                "sampled_surface requires finite strictly increasing domains",
            ));
        }
    }
    if !p.coordinate_bound.is_finite()
        || p.coordinate_bound <= 0.
        || !p.max_rounding_error.is_finite()
        || p.max_rounding_error < 0.
    {
        return Err(invalid(
            "sampled_surface requires positive finite coordinate_bound and nonnegative finite max_rounding_error",
        ));
    }
    let nu = p.u.segments as usize;
    let nv = p.v.segments as usize;
    let cols = nu + usize::from(!p.u.periodic);
    let rows = nv + usize::from(!p.v.periodic);
    let existing_triangles = source
        .faces
        .values()
        .try_fold(0usize, |total, f| {
            total
                .checked_add(f.vertices.len().saturating_sub(2))?
                .checked_add(f.hole_starts.len().checked_mul(2)?)
        })
        .ok_or_else(|| unsupported("sampled_surface source triangle budget overflow"))?;
    if source.vertices.len().saturating_add(cols * rows) > 100_000
        || source.faces.len().saturating_add(2 * nu * nv) > 100_000
        || existing_triangles.saturating_add(2 * nu * nv) > spatial::MAX_TRIANGLES
    {
        return Err(unsupported(
            "sampled_surface exceeds entity or derived triangle budgets",
        ));
    }
    source
        .next_id
        .checked_add((cols * rows + 2 * nu * nv + 3 * (nu + 1) * (nv + 1)) as u64)
        .ok_or_else(|| invalid("sampled_surface ID capacity exhausted"))?;
    validate(source)?;
    let mut samples = Vec::with_capacity((nu + 1) * (nv + 1));
    let mut authored = Vec::with_capacity((nu + 1) * (nv + 1));
    for j in 0..=nv {
        for i in 0..=nu {
            let mut q = [0.; 3];
            let mut point = [0.; 3];
            for (k, e) in p.position.iter().enumerate() {
                let x = e.evaluate(station(&p.u, i), station(&p.v, j))?;
                point[k] = x;
                q[k] = mesh_core::checked_f32(x, p.coordinate_bound, p.max_rounding_error)
                    .map_err(|_| {
                        unsupported("sampled_surface coordinate exceeds authored precision bounds")
                    })?;
                if x != 0. && q[k] == 0. {
                    return Err(unsupported(
                        "sampled_surface coordinate exceeds authored precision bounds",
                    ));
                }
            }
            samples.push(q);
            authored.push(point);
        }
    }
    // Declared periodic endpoints must represent the same point within the
    // explicitly authored conversion error. No position averaging or repair.
    let seam = |a: usize, b: usize| -> Result<(), ModelError> {
        if (0..3).any(|k| {
            (authored[a][k] - authored[b][k]).abs() > p.max_rounding_error
                || (f64::from(samples[a][k]) - authored[b][k]).abs() > p.max_rounding_error
        }) {
            return Err(invalid(
                "sampled_surface periodic seam does not close within max_rounding_error",
            ));
        }
        Ok(())
    };
    if p.u.periodic {
        for j in 0..=nv {
            seam(j * (nu + 1), j * (nu + 1) + nu)?;
        }
    }
    if p.v.periodic {
        for i in 0..=nu {
            seam(i, nv * (nu + 1) + i)?;
        }
    }
    if p.u.periodic && p.v.periodic {
        seam(0, nv * (nu + 1) + nu)?;
    }
    let mut mesh = source.clone();
    let mut ids = Vec::with_capacity(cols * rows);
    for j in 0..rows {
        for i in 0..cols {
            ids.push(add_vertex(&mut mesh, samples[j * (nu + 1) + i])?);
        }
    }
    let mut faces = Vec::with_capacity(2 * nu * nv);
    for j in 0..nv {
        for i in 0..nu {
            let vertices = [
                ids[j * cols + i],
                ids[j * cols + (i + 1) % cols],
                ids[((j + 1) % rows) * cols + (i + 1) % cols],
                ids[((j + 1) % rows) * cols + i],
            ];
            let uv = [
                [i as f32 / nu as f32, j as f32 / nv as f32],
                [(i + 1) as f32 / nu as f32, j as f32 / nv as f32],
                [(i + 1) as f32 / nu as f32, (j + 1) as f32 / nv as f32],
                [i as f32 / nu as f32, (j + 1) as f32 / nv as f32],
            ];
            for mut tri in [[0, 1, 2], [0, 2, 3]] {
                if p.orientation == Orientation::VCrossU {
                    tri.swap(1, 2);
                }
                faces.push(add_face(
                    &mut mesh,
                    tri.map(|k| vertices[k]).to_vec(),
                    tri.map(|k| uv[k]).to_vec(),
                    p.material,
                )?);
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    let mut plan = game::explicit_plan(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("surface".into(), faces)]),
    )?;
    plan.vertex_roles.insert("samples".into(), ids.clone());
    let edge_ids = plan
        .topology
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect::<BTreeMap<_, _>>();
    for (name, chain, closed) in [
        (
            "u_start",
            (0..rows).map(|j| ids[j * cols]).collect::<Vec<_>>(),
            p.v.periodic,
        ),
        (
            "u_end",
            (0..rows).map(|j| ids[j * cols + cols - 1]).collect(),
            p.v.periodic,
        ),
        ("v_start", ids[..cols].to_vec(), p.u.periodic),
        ("v_end", ids[(rows - 1) * cols..].to_vec(), p.u.periodic),
    ] {
        if (name.starts_with("u_") && p.u.periodic) || (name.starts_with("v_") && p.v.periodic) {
            continue;
        }
        let mut pairs = chain.windows(2).map(|x| [x[0], x[1]]).collect::<Vec<_>>();
        if closed {
            pairs.push([*chain.last().unwrap(), chain[0]]);
        }
        let edges = pairs
            .into_iter()
            .map(|pair| {
                edge_ids
                    .get(&key(pair))
                    .copied()
                    .ok_or_else(|| invalid("sampled_surface boundary edge missing"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        plan.vertex_roles.insert(name.into(), chain);
        plan.edge_roles.insert(name.into(), edges);
    }
    Ok(plan)
}
