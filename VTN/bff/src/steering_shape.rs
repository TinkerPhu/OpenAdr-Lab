//! The shapes a new steering target can take from the fleet plan (docs/plans/roadmap/fleet_cockpit.md,
//! step 2): the plan itself, the plan flattened to its mean, or the plan capped at X kW with the
//! shaved energy moved into the lowest hours.
//!
//! A target is advice for the advisor, never sent to a VEN. The shapes keep the plan's energy, because
//! a fleet can move load but not drop it: a target that only cut the peak would ask for a gap no
//! tariff can close. Only hours the plan covers take part; an hour without a plan keeps no value.
//! The shapes work on the hourly means (`steering_gap::planned_mean`) before any rounding.

use serde::Deserialize;

/// How a target started from the plan is shaped; absent in a request, it is the plan itself.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TargetShape {
    /// Hour by hour as planned.
    #[default]
    Plan,
    /// Every planned hour at the plan's mean over the planned hours.
    Flatten,
    /// No hour above `cap_kw`; what the plan has above it is water-filled into the lowest hours
    /// (they are raised evenly, never above the cap). When the plan's mean is above the cap, every
    /// hour ends at the cap and the rest of the energy has nowhere to go.
    #[serde(rename_all = "camelCase")]
    Cap { cap_kw: f64 },
}

/// The planned hourly means (net kW, positive = import; `None` = no plan) shaped by `shape`.
pub fn shape(planned: &[Option<f64>], shape: TargetShape) -> Vec<Option<f64>> {
    match shape {
        TargetShape::Plan => planned.to_vec(),
        TargetShape::Flatten => {
            let values: Vec<f64> = planned.iter().flatten().copied().collect();
            if values.is_empty() {
                return planned.to_vec();
            }
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            planned.iter().map(|v| v.map(|_| mean)).collect()
        }
        TargetShape::Cap { cap_kw } => {
            let capped: Vec<Option<f64>> =
                planned.iter().map(|v| v.map(|kw| kw.min(cap_kw))).collect();
            let shaved: f64 = planned
                .iter()
                .flatten()
                .map(|kw| (kw - cap_kw).max(0.0))
                .sum();
            let level = fill_level(&capped, shaved).min(cap_kw);
            capped.iter().map(|v| v.map(|kw| kw.max(level))).collect()
        }
    }
}

/// The level `L` the lowest hours are raised to so they take `energy` kWh (hourly slots):
/// sum over the hours below `L` of `L - kw` equals `energy`. `-inf` when there is nothing to move.
fn fill_level(values: &[Option<f64>], energy: f64) -> f64 {
    let mut sorted: Vec<f64> = values.iter().flatten().copied().collect();
    if energy <= 0.0 || sorted.is_empty() {
        return f64::NEG_INFINITY;
    }
    sorted.sort_by(f64::total_cmp);
    let mut below = 0.0;
    for (k, &kw) in sorted.iter().enumerate() {
        below += kw;
        let level = (energy + below) / (k + 1) as f64;
        if sorted.get(k + 1).is_some_and(|&next| level <= next) {
            return level;
        }
    }
    // Every hour is below the level: all of them are raised.
    (energy + below) / sorted.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(v: &[f64]) -> Vec<Option<f64>> {
        v.iter().map(|&x| Some(x)).collect()
    }

    fn close(a: &[Option<f64>], b: &[Option<f64>]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| match (x, y) {
                (Some(x), Some(y)) => (x - y).abs() < 1e-9,
                (None, None) => true,
                _ => false,
            })
    }

    #[test]
    fn shape_plan_keeps_every_hour() {
        let p = vec![Some(10.0), None, Some(-3.0)];
        assert_eq!(shape(&p, TargetShape::Plan), p);
    }

    #[test]
    fn shape_flatten_holds_the_mean_and_leaves_unplanned_hours_alone() {
        let p = vec![Some(10.0), Some(20.0), None, Some(30.0)];
        let out = shape(&p, TargetShape::Flatten);
        assert!(
            close(&out, &[Some(20.0), Some(20.0), None, Some(20.0)]),
            "{out:?}"
        );
    }

    #[test]
    fn shape_cap_moves_the_shaved_energy_into_the_lowest_hours() {
        // An evening peak of 60 kW for three hours, capped at 40 kW: 60 kWh water-filled into the
        // three lowest hours, which all end at the same level, 100/3 kW.
        let p = some(&[10.0, 60.0, 60.0, 60.0, 20.0, 10.0]);
        let out = shape(&p, TargetShape::Cap { cap_kw: 40.0 });
        let l = 100.0 / 3.0;
        assert!(close(&out, &some(&[l, 40.0, 40.0, 40.0, l, l])), "{out:?}");
        let sum = |v: &[Option<f64>]| v.iter().flatten().sum::<f64>();
        assert!((sum(&out) - sum(&p)).abs() < 1e-9);
    }

    #[test]
    fn shape_cap_never_fills_an_hour_above_the_cap() {
        let out = shape(
            &some(&[50.0, 50.0, 10.0]),
            TargetShape::Cap { cap_kw: 30.0 },
        );
        assert!(close(&out, &some(&[30.0, 30.0, 30.0])), "{out:?}");
    }

    #[test]
    fn shape_cap_above_the_peak_changes_nothing() {
        let p = vec![Some(10.0), None, Some(25.0)];
        assert!(close(&shape(&p, TargetShape::Cap { cap_kw: 40.0 }), &p));
    }

    #[test]
    fn target_shape_reads_the_request_body() {
        let read = |s: &str| serde_json::from_str::<TargetShape>(s).unwrap();
        assert_eq!(read(r#"{"kind":"plan"}"#), TargetShape::Plan);
        assert_eq!(read(r#"{"kind":"flatten"}"#), TargetShape::Flatten);
        assert_eq!(
            read(r#"{"kind":"cap","capKw":40}"#),
            TargetShape::Cap { cap_kw: 40.0 }
        );
    }
}
