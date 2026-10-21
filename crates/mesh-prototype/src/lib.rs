use mesh_core::{Mesh, SplitRequest};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub workload: String,
    pub grid: u32,
    pub iterations: usize,
    pub warmup: usize,
    pub seed: u64,
    pub branches: Vec<usize>,
    pub output: Option<String>,
    pub verify: bool,
}
impl Options {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut o = Self {
            workload: "all".into(),
            grid: 32,
            iterations: 5,
            warmup: 1,
            seed: 1,
            branches: vec![1, 8, 32],
            output: None,
            verify: false,
        };
        let mut args = args.into_iter();
        while let Some(key) = args.next() {
            if key == "--verify" {
                o.verify = true;
                continue;
            }
            if key == "--help" || key == "-h" {
                return Err("usage: mesh-prototype [--workload local|bulk|branches|all] [--grid N] [--iterations N] [--warmup N] [--seed N] [--branches 1,8,32] [--output FILE] [--verify]".into());
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {key}"))?;
            let invalid = || format!("invalid value for {key}: {value}");
            match key.as_str() {
                "--workload" => o.workload = value,
                "--grid" => o.grid = value.parse().map_err(|_| invalid())?,
                "--iterations" => o.iterations = value.parse().map_err(|_| invalid())?,
                "--warmup" => o.warmup = value.parse().map_err(|_| invalid())?,
                "--seed" => o.seed = value.parse().map_err(|_| invalid())?,
                "--branches" => {
                    o.branches = value
                        .split(',')
                        .map(|s| s.parse().map_err(|_| invalid()))
                        .collect::<Result<_, _>>()?
                }
                "--output" => o.output = Some(value),
                _ => return Err(format!("unknown option {key}")),
            }
        }
        if !["local", "bulk", "branches", "all"].contains(&o.workload.as_str())
            || o.grid == 0
            || o.grid > 256
            || o.iterations == 0
            || o.iterations > 10000
            || o.warmup > 10000
            || o.branches.len() > 32
            || o.branches.is_empty()
            || o.branches.contains(&0)
            || o.branches.iter().any(|n| *n > 32)
        {
            return Err("workload must be local|bulk|branches|all; grid 1..256; iterations 1..10000; warmup 0..10000; branches 1..32".into());
        }
        Ok(o)
    }
}
#[derive(Debug, Serialize)]
pub struct Distribution {
    pub trials_ms: Vec<f64>,
    pub median_ms: Option<f64>,
    pub p95_ms: Option<f64>,
}
impl Distribution {
    pub fn new(trials_ms: Vec<f64>) -> Self {
        let mut sorted = trials_ms.clone();
        sorted.sort_by(f64::total_cmp);
        let quantile = |q: f64| {
            if sorted.is_empty() {
                None
            } else {
                Some(sorted[((sorted.len() as f64 * q).ceil() as usize).saturating_sub(1)])
            }
        };
        Self {
            median_ms: quantile(0.5),
            p95_ms: quantile(0.95),
            trials_ms,
        }
    }
}
/// Greedily choose edges whose incident triangle sets are disjoint.
/// Selection uses only the deterministic CPU fixture, never candidate GPU readback.
pub fn select(mesh: &Mesh, seed: u64, bulk: bool) -> Vec<SplitRequest> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut edges = BTreeMap::<[u32; 2], Vec<usize>>::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        for j in 0..3 {
            let mut e = [t[j], t[(j + 1) % 3]];
            e.sort();
            edges.entry(e).or_default().push(i);
        }
    }
    let mut ordered: Vec<_> = edges.into_iter().collect();
    let mut state = seed;
    for i in (1..ordered.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ordered.swap(i, (state as usize) % (i + 1));
    }
    let mut used = BTreeSet::new();
    let mut out = Vec::new();
    for (edge, faces) in ordered {
        if faces.iter().all(|f| !used.contains(f)) {
            used.extend(faces);
            out.push(SplitRequest { edge, t: 0.5 });
            if !bulk || out.len() == 64 {
                break;
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsing() {
        let o = Options::parse(["--grid", "8", "--verify"].map(str::to_owned)).unwrap();
        assert_eq!(o.grid, 8);
        assert!(o.verify);
        for a in [
            vec!["--grid"],
            vec!["--iterations", "0"],
            vec!["--branches", "0"],
            vec!["--bogus", "x"],
        ] {
            assert!(Options::parse(a.into_iter().map(str::to_owned)).is_err());
        }
    }
    #[test]
    fn percentiles() {
        assert!(Distribution::new(vec![]).median_ms.is_none());
        let d = Distribution::new(vec![3., 1., 2., 4.]);
        assert_eq!(d.median_ms, Some(2.));
        assert_eq!(d.p95_ms, Some(4.));
    }
    #[test]
    fn deterministic_disjoint() {
        let m = mesh_reference::grid(4, 4);
        let a = select(&m, 23, true);
        let b = select(&m, 23, true);
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        mesh_reference::split_edges(&m, &a).unwrap();
    }
}
