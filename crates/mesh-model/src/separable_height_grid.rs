//! Bounded separable relief recipe lowered to the ordinary indexed polygon planner.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub x: Vec<T>,
    pub y: Vec<T>,
    pub f: Vec<T>,
    pub g: Vec<T>,
    pub base: T,
    pub bottom: T,
    pub coordinate_bound: T,
    pub max_rounding_error: T,
    pub material: u32,
}
impl<T> Params<T> {
    pub fn check_structure(&self) -> Result<(), ModelError> {
        if !(2..=33).contains(&self.x.len())
            || !(2..=33).contains(&self.y.len())
            || self.f.len() != self.x.len()
            || self.g.len() != self.y.len()
        {
            return Err(unsupported(
                "separable_height_grid requires 2..33 stations per axis and matching f/g lengths",
            ));
        }
        Ok(())
    }
}
impl Params {
    /// Preserve authored f64 arithmetic; indexed_surface performs all represented
    /// precision, polygon, contact, topology and resource checks at publication.
    pub fn lower(&self) -> Result<indexed_surface::Params, ModelError> {
        self.check_structure()?;
        if self
            .x
            .iter()
            .chain(&self.y)
            .chain(&self.f)
            .chain(&self.g)
            .chain([
                &self.base,
                &self.bottom,
                &self.coordinate_bound,
                &self.max_rounding_error,
            ])
            .any(|v| !v.is_finite())
            || self.coordinate_bound <= 0.
            || self.max_rounding_error < 0.
            || self.x.windows(2).any(|w| w[0] >= w[1])
            || self.y.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(invalid(
                "separable_height_grid requires finite values, increasing stations and valid precision bounds",
            ));
        }
        let width = self.x.len();
        let rows = self.y.len();
        let layer = width * rows;
        let mut positions = Vec::with_capacity(2 * layer);
        for &y in &self.y {
            for &x in &self.x {
                positions.push([x, y, self.bottom]);
            }
        }
        for (j, &y) in self.y.iter().enumerate() {
            for (i, &x) in self.x.iter().enumerate() {
                let z = (self.base + self.f[i]) + self.g[j];
                if !z.is_finite() || z <= self.bottom {
                    return Err(invalid(
                        "separable_height_grid upper heights must be finite and above bottom",
                    ));
                }
                positions.push([x, y, z]);
            }
        }
        let mut faces = Vec::with_capacity(2 * (width - 1) * (rows - 1) + 2 * (width + rows - 2));
        let mut face_groups = BTreeMap::<String, Vec<u32>>::new();
        let mut face = |group: &str, indices: Vec<usize>| {
            face_groups
                .entry(group.into())
                .or_default()
                .push(faces.len() as u32);
            faces.push(indices.into_iter().map(|i| i as u32).collect());
        };
        for j in 0..rows - 1 {
            for i in 0..width - 1 {
                let a = j * width + i;
                let (b, c, d) = (a + 1, a + width + 1, a + width);
                face("bottom", vec![a, d, c, b]);
                face("top", vec![a + layer, b + layer, c + layer, d + layer]);
            }
        }
        let border: Vec<usize> = (0..width)
            .chain((2 * width - 1..layer).step_by(width))
            .chain((layer - width..layer - 1).rev())
            .chain((1..rows - 1).rev().map(|j| j * width))
            .collect();
        for k in 0..border.len() {
            let (a, b) = (border[k], border[(k + 1) % border.len()]);
            face("walls", vec![a, b, b + layer, a + layer]);
        }
        Ok(indexed_surface::Params {
            positions,
            faces,
            face_groups,
            vertex_groups: BTreeMap::from([
                ("bottom".into(), (0..layer as u32).collect()),
                ("top".into(), (layer as u32..2 * layer as u32).collect()),
            ]),
            coordinate_bound: self.coordinate_bound,
            max_rounding_error: self.max_rounding_error,
            material: self.material,
        })
    }
}
