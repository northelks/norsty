//! The data of the shape map (plan Q6): the newest shapes known by a moment, projected onto
//! their two principal axes, each with its outcome only when known by then.

use norsty_proto::research::{MapPoint, ShapeMap, ShapeMapArgs};
use norsty_search::vindex::{VQuery, mask_later};
use serde_json::Value;

use crate::Api;
use crate::shapes::index;

/// The leading eigenvector of the symmetric matrix `m` (power iteration from a fixed start,
/// so the same input gives the same axis), and its eigenvalue.
fn leading(m: &[Vec<f64>]) -> (Vec<f64>, f64) {
    let n = m.len();
    let mut v: Vec<f64> = (0..n).map(|i| 1.0 + i as f64 / n as f64).collect();
    let mut value = 0.0;
    for _ in 0..200 {
        let next: Vec<f64> = (0..n).map(|i| (0..n).map(|j| m[i][j] * v[j]).sum()).collect();
        let norm = next.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm == 0.0 {
            break;
        }
        value = norm;
        v = next.into_iter().map(|x| x / norm).collect();
    }
    (v, value)
}

/// The two principal axes of `rows` (centred), and the share of the variance they keep.
#[must_use]
pub fn principal_axes(rows: &[Vec<f64>]) -> (Vec<f64>, Vec<f64>, f64) {
    let d = rows.first().map_or(0, Vec::len);
    let n = rows.len().max(1) as f64;
    let mean: Vec<f64> = (0..d).map(|j| rows.iter().map(|r| r[j]).sum::<f64>() / n).collect();
    let mut cov = vec![vec![0.0; d]; d];
    for r in rows {
        for i in 0..d {
            for j in 0..d {
                cov[i][j] += (r[i] - mean[i]) * (r[j] - mean[j]) / n;
            }
        }
    }
    let total: f64 = (0..d).map(|i| cov[i][i]).sum();
    let (first, l1) = leading(&cov);
    // Deflate: take the first axis out, then the second is the leading one left.
    for i in 0..d {
        for j in 0..d {
            cov[i][j] -= l1 * first[i] * first[j];
        }
    }
    let (second, l2) = leading(&cov);
    let explained = if total > 0.0 { (l1 + l2) / total } else { 0.0 };
    (first, second, explained)
}

impl Api {
    /// The shape map as known at a moment.
    pub fn shape_map(&self, args: &ShapeMapArgs) -> anyhow::Result<ShapeMap> {
        let ix = index(self.data())?;
        let as_of = args.as_of_ms.map_or(i64::MAX, |ms| ms.div_euclid(1000));
        let query = VQuery::new(Vec::new(), as_of, args.n.unwrap_or(2000));
        let points = ix.recent_with_vectors(&query)?;
        let rows: Vec<Vec<f64>> =
            points.iter().map(|p| p.vector.iter().map(|x| f64::from(*x)).collect()).collect();
        if rows.is_empty() {
            return Ok(ShapeMap { explained: 0.0, points: Vec::new() });
        }
        let (a, b, explained) = principal_axes(&rows);
        let dot = |r: &[f64], axis: &[f64]| r.iter().zip(axis).map(|(x, y)| x * y).sum::<f64>();
        let out = points
            .into_iter()
            .zip(&rows)
            .map(|(mut point, row)| {
                mask_later(&mut point.payload, as_of);
                let text = |key: &str| {
                    point.payload.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
                };
                MapPoint {
                    symbol: text("symbol"),
                    date: text("date"),
                    x: dot(row, &a),
                    y: dot(row, &b),
                    return_fraction: point.payload.get("ret").and_then(Value::as_f64),
                }
            })
            .collect();
        Ok(ShapeMap { explained, points: out })
    }
}

#[cfg(test)]
mod tests {
    use super::principal_axes;

    /// Points along a line in three dimensions: the first axis is the line, it keeps all.
    #[test]
    fn a_line_has_one_axis() {
        let rows: Vec<Vec<f64>> = (0..20)
            .map(|i| {
                let t = f64::from(i);
                vec![t, 2.0 * t, -t]
            })
            .collect();
        let (first, _, explained) = principal_axes(&rows);
        let norm = (1.0f64 + 4.0 + 1.0).sqrt();
        let along = (first[0] - 1.0 / norm).abs() < 1e-6 || (first[0] + 1.0 / norm).abs() < 1e-6;
        assert!(along, "{first:?}");
        assert!((explained - 1.0).abs() < 1e-6, "{explained}");
    }
}
