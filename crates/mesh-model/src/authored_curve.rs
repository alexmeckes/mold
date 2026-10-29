//! Bounded f64 authoring diagnostics and immutable cubic derivations. No mesh IDs.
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
    pub closed: bool,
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
    sample_impl(spans, false)
}
/// Closed sampling excludes the repeated seam station and includes its chord length.
pub fn sample_closed(spans: &[([[f64; 3]; 4], u32)]) -> Result<Report, ModelError> {
    sample_impl(spans, true)
}
fn sample_impl(spans: &[([[f64; 3]; 4], u32)], closed: bool) -> Result<Report, ModelError> {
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
    if (spans[0].0[0] == spans[spans.len() - 1].0[3]) != closed {
        return Err(unsupported(
            "curve endpoints must agree exactly for closed paths and differ for open paths",
        ));
    }
    for i in 0..(spans.len() - 1 + usize::from(closed)) {
        let a = spans[i].0;
        let b = spans[(i + 1) % spans.len()].0;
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
    if closed {
        let last = samples.pop().unwrap();
        if dot(last.tangent, samples[0].tangent) < 1. - 1e-6 {
            return Err(unsupported("closed curve seam tangents must align"));
        }
    }
    if !length.is_finite() {
        return Err(invalid("curve sampled length overflow"));
    }
    Ok(Report {
        closed,
        samples,
        sampled_length: length,
        geometry_boundary:
            "f64 authored samples; mesh consumers lower to ordinary checked f32 inputs".into(),
    })
}

/// Recipe-local address; endpoints may be written as either adjacent span endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub span: u32,
    pub t: f64,
}
pub type CubicControls = [[f64; 3]; 4];
pub type AuthoredSpan = (CubicControls, u32);
fn address(spans: &[AuthoredSpan], a: Address) -> Result<(usize, f64), ModelError> {
    if a.span as usize >= spans.len() || !a.t.is_finite() || !(0. ..=1.).contains(&a.t) {
        return Err(invalid(
            "curve address requires an existing span and finite t in 0..1",
        ));
    }
    Ok((a.span as usize, a.t))
}
/// Immutable de Casteljau subdivision in authored f64 coordinates.
pub fn split_controls(
    cp: [[f64; 3]; 4],
    t: f64,
) -> Result<(CubicControls, CubicControls), ModelError> {
    if !t.is_finite() || !(0. ..=1.).contains(&t) || cp.iter().flatten().any(|x| !x.is_finite()) {
        return Err(invalid(
            "curve subdivision needs finite controls and t in 0..1",
        ));
    }
    let lerp = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| (1. - t) * a[k] + t * b[k]);
    let a = lerp(cp[0], cp[1]);
    let b = lerp(cp[1], cp[2]);
    let c = lerp(cp[2], cp[3]);
    let d = lerp(a, b);
    let e = lerp(b, c);
    let f = lerp(d, e);
    Ok(([cp[0], a, d, f], [f, e, c, cp[3]]))
}
/// Trims an ordered non-wrapping domain. Every resulting span needs an explicit interval count.
pub fn trim(
    spans: &[AuthoredSpan],
    start: Address,
    end: Address,
    intervals: &[u32],
) -> Result<Vec<AuthoredSpan>, ModelError> {
    if spans.first().map(|s| s.0[0]) == spans.last().map(|s| s.0[3]) {
        sample_closed(spans)?;
    } else {
        sample(spans)?;
    }
    let (a, ta) = address(spans, start)?;
    let (b, tb) = address(spans, end)?;
    if a > b || (a == b && ta >= tb) {
        return Err(invalid("curve trim domain must increase"));
    }
    let mut out = Vec::new();
    for (i, (cp, _)) in spans.iter().enumerate().take(b + 1).skip(a) {
        let lo = if i == a { ta } else { 0. };
        let hi = if i == b { tb } else { 1. };
        if lo == hi {
            continue;
        }
        let left = if hi == 1. {
            *cp
        } else {
            split_controls(*cp, hi)?.0
        };
        let clipped = if lo == 0. {
            left
        } else {
            split_controls(left, lo / hi)?.1
        };
        out.push((clipped, 0));
    }
    if out.len() != intervals.len() {
        return Err(invalid(
            "curve trim needs one explicit interval count per resulting span",
        ));
    }
    for (span, n) in out.iter_mut().zip(intervals) {
        span.1 = *n;
    }
    sample(&out)?;
    Ok(out)
}
/// Reverses span order and controls without changing authored coordinates or sampling counts.
pub fn reverse(spans: &[AuthoredSpan]) -> Vec<AuthoredSpan> {
    spans
        .iter()
        .rev()
        .map(|(cp, n)| {
            let mut cp = *cp;
            cp.reverse();
            (cp, *n)
        })
        .collect()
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
    fn circle() -> Vec<AuthoredSpan> {
        let k = 0.5522847498307936;
        vec![
            ([[1., 0., 0.], [1., k, 0.], [k, 1., 0.], [0., 1., 0.]], 4),
            ([[0., 1., 0.], [-k, 1., 0.], [-1., k, 0.], [-1., 0., 0.]], 4),
            (
                [[-1., 0., 0.], [-1., -k, 0.], [-k, -1., 0.], [0., -1., 0.]],
                4,
            ),
            ([[0., -1., 0.], [k, -1., 0.], [1., -k, 0.], [1., 0., 0.]], 4),
        ]
    }
    #[test]
    fn closed_samples_have_one_shared_seam_and_reversible_length() {
        let spans = circle();
        let report = sample_closed(&spans).unwrap();
        assert_eq!(report.samples.len(), 16);
        assert_ne!(report.samples[0].position, report.samples[15].position);
        assert!(
            (report.sampled_length - sample_closed(&reverse(&spans)).unwrap().sampled_length).abs()
                < 1e-14
        );
        assert!(sample(&spans).is_err());
        let mut broken = spans;
        broken[3].0[2][0] += 0.1;
        assert!(sample_closed(&broken).is_err());
    }
    #[test]
    fn de_casteljau_trim_preserves_authored_curve_and_original_input() {
        let spans = vec![(line(0.), 7), (line(3.), 9)];
        let original = spans.clone();
        let trimmed = trim(
            &spans,
            Address { span: 0, t: 0.25 },
            Address { span: 1, t: 0.75 },
            &[7, 9],
        )
        .unwrap();
        assert_eq!(spans, original);
        assert_eq!(trimmed[0].0[0], [0., 0., 0.75]);
        assert_eq!(trimmed[1].0[3], [0., 0., 5.25]);
        assert_eq!(trimmed[0].0[3], trimmed[1].0[0]);
        assert_eq!(reverse(&reverse(&trimmed)), trimmed);
        assert!(
            trim(
                &spans,
                Address { span: 0, t: 0.5 },
                Address { span: 0, t: 0.5 },
                &[7]
            )
            .is_err()
        );
    }
    #[test]
    fn subdivision_matches_original_cubic_and_endpoint_domains() {
        let cp = [
            [0., 0., 0.],
            [0.25, 1., 0.5],
            [0.75, -0.5, 1.],
            [1., 0., 2.],
        ];
        let evaluate = |p: [[f64; 3]; 4], t: f64| -> [f64; 3] {
            let u = 1. - t;
            std::array::from_fn(|k| {
                u * u * u * p[0][k]
                    + 3. * u * u * t * p[1][k]
                    + 3. * u * t * t * p[2][k]
                    + t * t * t * p[3][k]
            })
        };
        let (left, right) = split_controls(cp, 0.375).unwrap();
        assert_eq!(left[3], right[0]);
        for i in 0..=16 {
            let t = f64::from(i) / 16.;
            for (p, original_t) in [(left, t * 0.375), (right, 0.375 + t * 0.625)] {
                let actual = evaluate(p, t);
                let expected = evaluate(cp, original_t);
                for k in 0..3 {
                    assert!((actual[k] - expected[k]).abs() < 1e-14);
                }
            }
        }
        let spans = vec![(line(0.), 3), (line(3.), 4)];
        assert_eq!(
            trim(
                &spans,
                Address { span: 0, t: 1. },
                Address { span: 1, t: 1. },
                &[4]
            )
            .unwrap(),
            vec![spans[1]]
        );
        assert_eq!(
            trim(
                &spans,
                Address { span: 0, t: 0. },
                Address { span: 1, t: 0. },
                &[3]
            )
            .unwrap(),
            vec![spans[0]]
        );
        assert!(
            trim(
                &spans,
                Address { span: 1, t: 1. },
                Address { span: 1, t: 1. },
                &[]
            )
            .is_err()
        );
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
