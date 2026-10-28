//! Bounded f64 authoring diagnostics for explicit open cubic samples. No mesh IDs.
use super::*;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Sample {
    pub span_index: usize,
    pub sample_index: u32,
    pub position: [f64; 3],
    pub tangent: [f64; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub samples: Vec<Sample>,
    pub sampled_length: f64,
    pub geometry_boundary: String,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = v[0].hypot(v[1]).hypot(v[2]);
    if !l.is_finite() || l == 0. {
        return Err(invalid("curve has zero or nonfinite sampled tangent"));
    }
    Ok(v.map(|x| x / l))
}
/// Samples explicit intervals and checks sampled tangents; no continuous-curve guarantee.
pub fn sample(spans: &[([[f64; 3]; 4], u32)]) -> Result<Report, ModelError> {
    if !(1..=16).contains(&spans.len())
        || spans.iter().any(|(_, n)| !(2..=128).contains(n))
        || spans.iter().map(|(_, n)| u64::from(*n)).sum::<u64>() > 512
    {
        return Err(unsupported(
            "curve requires 1..16 spans, 2..128 intervals/span, <=512 intervals",
        ));
    }
    if spans
        .iter()
        .flat_map(|(cp, _)| cp.iter().flatten())
        .any(|x| !x.is_finite())
    {
        return Err(invalid("curve controls must be finite"));
    }
    if spans[0].0[0] == spans[spans.len() - 1].0[3] {
        return Err(unsupported(
            "curve resource supports open paths with distinct endpoints",
        ));
    }
    for pair in spans.windows(2) {
        let a = pair[0].0;
        let b = pair[1].0;
        if a[3] != b[0]
            || dot(
                unit(std::array::from_fn(|k| a[3][k] - a[2][k]))?,
                unit(std::array::from_fn(|k| b[1][k] - b[0][k]))?,
            ) < 1. - 1e-6
        {
            return Err(unsupported(
                "curve joins require equal endpoints and aligned tangents",
            ));
        }
    }
    let mut samples: Vec<Sample> = Vec::new();
    let mut length = 0.;
    for (span_index, (cp, n)) in spans.iter().enumerate() {
        for i in 0..=*n {
            let t = f64::from(i) / f64::from(*n);
            let u = 1. - t;
            let position = std::array::from_fn(|k| {
                u * u * u * cp[0][k]
                    + 3. * u * u * t * cp[1][k]
                    + 3. * u * t * t * cp[2][k]
                    + t * t * t * cp[3][k]
            });
            let tangent = unit(std::array::from_fn(|k| {
                3. * (u * u * (cp[1][k] - cp[0][k])
                    + 2. * u * t * (cp[2][k] - cp[1][k])
                    + t * t * (cp[3][k] - cp[2][k]))
            }))?;
            if !position.iter().all(|v| v.is_finite()) {
                return Err(invalid("curve sample overflow"));
            }
            if let Some(prev) = samples.last() {
                if i == 0 {
                    continue;
                }
                let d: [f64; 3] = std::array::from_fn(|k| position[k] - prev.position[k]);
                let l = d[0].hypot(d[1]).hypot(d[2]);
                if !l.is_finite() || l == 0. || dot(prev.tangent, tangent) <= 0. {
                    return Err(unsupported(
                        "curve sampled points must differ and tangent turns stay below 90 degrees",
                    ));
                }
                length += l;
            }
            samples.push(Sample {
                span_index,
                sample_index: i,
                position,
                tangent,
            });
        }
    }
    if !length.is_finite() {
        return Err(invalid("curve sampled length overflow"));
    }
    Ok(Report {
        samples,
        sampled_length: length,
        geometry_boundary:
            "f64 authored samples; mesh consumers lower controls to ordinary checked f32 inputs"
                .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line(z: f64) -> [[f64; 3]; 4] {
        [
            [0., 0., z],
            [0., 0., z + 1.],
            [0., 0., z + 2.],
            [0., 0., z + 3.],
        ]
    }
    #[test]
    fn connected_samples_share_join_and_measure_sampled_length() {
        let report = sample(&[(line(0.), 3), (line(3.), 3)]).unwrap();
        assert_eq!(report.samples.len(), 7);
        assert_eq!(report.sampled_length, 6.);
        assert_eq!(report.samples[3].span_index, 0);
        assert_eq!(report.samples[4].sample_index, 1);
        assert!(report.samples.iter().all(|s| s.tangent == [0., 0., 1.]));
    }
    #[test]
    fn authored_join_mismatch_rejects_even_when_lowering_hides_it() {
        let mut next = line(3.);
        next[0][2] += 1e-10;
        assert_eq!(next[0][2] as f32, 3.);
        assert!(sample(&[(line(0.), 3), (next, 3)]).is_err());
    }
    #[test]
    fn tiny_nonzero_samples_do_not_underflow_length() {
        let cp = line(0.).map(|row| row.map(|x| x * 1e-30));
        let report = sample(&[(cp, 3)]).unwrap();
        assert!((report.sampled_length / 3e-30 - 1.).abs() < 1e-14);
        assert!(report.samples.iter().all(|s| s.tangent == [0., 0., 1.]));
    }
    #[test]
    fn stationary_tangents_reversals_and_oversized_sampling_reject() {
        let mut cp = line(0.);
        cp[1] = cp[0];
        assert!(sample(&[(cp, 4)]).is_err());
        assert!(sample(&[(line(0.), 129)]).is_err());
        let cp = [[0., 0., 0.], [0., 0., 1.], [0., 0., -1.], [0., 0., 2.]];
        assert!(sample(&[(cp, 4)]).is_err());
    }
}
