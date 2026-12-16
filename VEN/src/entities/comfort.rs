//! Comfort curves: what a curve must look like to be accepted, and which curve planning uses.
//!
//! A user may replace an asset's built-in `default_comfort_rates()` with their own bid curve
//! (WP4.2, BL-19; the overrides live in `AppState` and persist through `SettingsPort`, see
//! `services::comfort`). The two rules here are pure domain logic, so they live with the type
//! they act on: the infrastructure that builds the planner's asset contexts
//! (`simulator::plan_context`) must be able to ask "which curve applies?" without reaching up
//! into the application ring (R-108).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

use super::comfort_spend::{cumulative_spend_view, ComfortFillSpan, ComfortSpendPoint};

/// One point on the comfort/value curve (§2.7).
/// MaxMarginalPrice is a priority bid, not the actual price paid.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ComfortRate {
    pub fill: f64, // 0.0..1.0 task completion fraction
    #[serde(rename = "max_marginal_price")]
    pub max_marginal_price_eur_kwh: f64, // max €/kWh the user bids — determines priority
    pub max_marginal_co2: f64, // max gCO2/kWh user accepts at this fill level
}

impl ComfortRate {
    /// A curve from empty (fill 0) to full (fill 1) whose bid falls linearly from `empty_eur_kwh` to
    /// `full_eur_kwh`, with no CO2 limit: the shape of every asset kind's default curve.
    pub fn price_curve(empty_eur_kwh: f64, full_eur_kwh: f64) -> Vec<ComfortRate> {
        [(0.0, empty_eur_kwh), (1.0, full_eur_kwh)]
            .map(|(fill, max_marginal_price_eur_kwh)| ComfortRate {
                fill,
                max_marginal_price_eur_kwh,
                max_marginal_co2: 0.0,
            })
            .to_vec()
    }

    /// Interpolate an arbitrary `ComfortRate` field (selected by `extract`) at a fill level.
    /// `rates` must be sorted non-decreasing by `fill` (guaranteed by
    /// `entities/comfort.rs::validate_curve` for any persisted curve) and non-empty. Exact
    /// breakpoint queries return the stored value; mid-curve queries interpolate linearly
    /// between the two bracketing points; queries outside the stored range clamp to the
    /// nearest boundary breakpoint.
    fn interpolate_at_fill(
        rates: &[ComfortRate],
        fill: f64,
        extract: impl Fn(&ComfortRate) -> f64,
    ) -> f64 {
        if fill <= rates[0].fill {
            return extract(&rates[0]);
        }
        let last = rates.len() - 1;
        if fill >= rates[last].fill {
            return extract(&rates[last]);
        }
        let hi = rates.iter().position(|r| r.fill >= fill).unwrap();
        let lo = hi - 1;
        let (r_lo, r_hi) = (&rates[lo], &rates[hi]);
        if r_hi.fill == r_lo.fill {
            return extract(r_hi);
        }
        let t = (fill - r_lo.fill) / (r_hi.fill - r_lo.fill);
        extract(r_lo) + t * (extract(r_hi) - extract(r_lo))
    }

    /// Interpolate `max_marginal_price` at an arbitrary fill level. See `interpolate_at_fill`.
    pub fn value_at_fill(rates: &[ComfortRate], fill: f64) -> f64 {
        Self::interpolate_at_fill(rates, fill, |r| r.max_marginal_price_eur_kwh)
    }

    /// Interpolate `max_marginal_co2` at an arbitrary fill level. See `interpolate_at_fill`.
    pub fn co2_value_at_fill(rates: &[ComfortRate], fill: f64) -> f64 {
        Self::interpolate_at_fill(rates, fill, |r| r.max_marginal_co2)
    }
}

/// Bid-price sanity bound [€/kWh] — an order of magnitude above any real tariff.
const MAX_BID_EUR_KWH: f64 = 10.0;

/// Validate a user-provided curve: non-empty, all values finite, fills in
/// [0, 1] and strictly increasing, bids bounded and **non-increasing**.
///
/// The non-increasing rule is load-bearing, not cosmetic: the EV prices energy
/// by walking this curve with one continuous variable per segment
/// (`ev-comfort-piecewise-core`), which is exactly solvable without binaries
/// only while the marginal bid never rises. A rising bid would also read oddly —
/// paying more for the next kWh the fuller the battery gets.
pub fn validate_curve(rates: &[ComfortRate]) -> Result<(), String> {
    if rates.is_empty() {
        return Err("comfort curve must contain at least one point".into());
    }
    let mut prev_fill = -1.0_f64;
    let mut prev_price: Option<f64> = None;
    for (i, r) in rates.iter().enumerate() {
        if !(r.fill.is_finite()
            && r.max_marginal_price_eur_kwh.is_finite()
            && r.max_marginal_co2.is_finite())
        {
            return Err(format!("point {i}: values must be finite"));
        }
        if !(0.0..=1.0).contains(&r.fill) {
            return Err(format!("point {i}: fill {} outside [0, 1]", r.fill));
        }
        if r.fill <= prev_fill {
            return Err(format!(
                "point {i}: fill {} not strictly increasing (previous {prev_fill})",
                r.fill
            ));
        }
        if !(0.0..=MAX_BID_EUR_KWH).contains(&r.max_marginal_price_eur_kwh) {
            return Err(format!(
                "point {i}: max_marginal_price {} outside [0, {MAX_BID_EUR_KWH}] €/kWh",
                r.max_marginal_price_eur_kwh
            ));
        }
        if r.max_marginal_co2 < 0.0 {
            return Err(format!("point {i}: max_marginal_co2 must be ≥ 0"));
        }
        if let Some(prev) = prev_price {
            if r.max_marginal_price_eur_kwh > prev {
                return Err(format!(
                    "point {i}: max_marginal_price {} rises above the previous {prev} — \
                     bids must not increase with fill",
                    r.max_marginal_price_eur_kwh
                ));
            }
        }
        prev_fill = r.fill;
        prev_price = Some(r.max_marginal_price_eur_kwh);
    }
    Ok(())
}

/// One band of energy priced at a single marginal bid: what a comfort curve says the next
/// `kwh` are worth, in €/kWh. Walking a curve from the asset's current charge to its limit
/// produces these (`assets::ev_comfort`); the planner buys the bands whose bid beats their cost
/// (`ev-comfort-piecewise-core`), and the comfort-curve card sums them (`max_cost_eur`).
#[derive(Debug, Clone, PartialEq)]
pub struct EnergyBand {
    /// Energy in this band [kWh].
    pub kwh: f64,
    /// What the user bids for each kWh in it [€/kWh].
    pub eur_per_kwh: f64,
}

/// The most a curve can cost: the sum of kWh × bid over its bands, i.e. the area under the
/// curve. Every kWh the planner buys has a tariff no higher than its bid, so a curve's spend is
/// bounded by this without a constraint.
pub fn max_cost_eur(bands: &[EnergyBand]) -> f64 {
    bands.iter().map(|b| b.kwh * b.eur_per_kwh).sum()
}

/// The energy a set of bands covers [kWh].
pub fn bands_energy_kwh(bands: &[EnergyBand]) -> f64 {
    bands.iter().map(|b| b.kwh).sum()
}

/// What a curve can cost and what the plan spends on its asset, for the comfort-curve card.
/// `max_cost_eur` and `energy_kwh` are `None` for an asset that does not price energy by a
/// curve; `planned_cost_eur` is `0.0` when the plan allocates nothing to the asset.
#[derive(Debug, Clone, PartialEq, serde::Serialize, TS)]
pub struct ComfortCurveCost {
    pub max_cost_eur: Option<f64>,
    pub energy_kwh: Option<f64>,
    pub planned_cost_eur: f64,
    /// The same curve as cumulative spend from the asset's current charge (`None` where the
    /// asset declares no span): what the card shows in its spend view.
    pub spend_points: Option<Vec<ComfortSpendPoint>>,
    /// The fill those spend points are counted from (the asset's current charge).
    pub spend_from_fill: Option<f64>,
}

/// The card's two numbers from the asset's own `bands` and the active plan: the one place
/// that pairs a curve's maximum with the plan's spend.
pub fn comfort_curve_cost(
    curve: &ComfortCurveBasis<'_>,
    plan: Option<&super::plan::Plan>,
    asset_id: &str,
) -> ComfortCurveCost {
    let planned_cost_eur = plan
        .and_then(|p| {
            let until = p.slots.last()?.end;
            super::plan_cost::asset_planned_cost(&p.slots, asset_id, until)
        })
        .map_or(0.0, |(cost_eur, _co2_g)| cost_eur);
    let bands = curve.bands;
    ComfortCurveCost {
        max_cost_eur: bands.map(max_cost_eur),
        energy_kwh: bands.map(bands_energy_kwh),
        planned_cost_eur,
        spend_points: bands
            .zip(curve.span)
            .map(|(bands, span)| cumulative_spend_view(curve.rates, bands, span)),
        spend_from_fill: curve.span.map(|span| span.from_fill),
    }
}

/// What the asset declared about a curve: its priced bands and its fill span, with the curve
/// itself. Both declarations are `None` together for an asset that prices nothing by a curve.
pub struct ComfortCurveBasis<'a> {
    pub rates: &'a [ComfortRate],
    pub bands: Option<&'a [EnergyBand]>,
    pub span: Option<&'a ComfortFillSpan>,
}

/// The curve planning should use: the user override when present, the
/// asset's built-in default otherwise (BL-19 verify clause).
pub fn effective_comfort_rates(
    overrides: &HashMap<String, Vec<ComfortRate>>,
    asset_id: &str,
    default_rates: Vec<ComfortRate>,
) -> Vec<ComfortRate> {
    overrides.get(asset_id).cloned().unwrap_or(default_rates)
}

/// Where the curve in force for an asset comes from. Serialised lowercase: it is the `source`
/// field of `GET /assets/:id/comfort_curve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ComfortCurveSource {
    /// The user replaced the asset's built-in curve.
    Override,
    /// The asset's own built-in curve.
    Default,
}

/// Which source `effective_comfort_rates` takes the curve from: the one place that knows the
/// override-versus-default rule, so a caller that reports it never re-derives it.
pub fn comfort_curve_source(
    overrides: &HashMap<String, Vec<ComfortRate>>,
    asset_id: &str,
) -> ComfortCurveSource {
    if overrides.contains_key(asset_id) {
        ComfortCurveSource::Override
    } else {
        ComfortCurveSource::Default
    }
}

#[cfg(test)]
pub(crate) fn curve_point(fill: f64, bid: f64) -> ComfortRate {
    ComfortRate {
        fill,
        max_marginal_price_eur_kwh: bid,
        max_marginal_co2: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(fill: f64, bid: f64) -> ComfortRate {
        curve_point(fill, bid)
    }

    #[test]
    fn validate_curve_rejects_a_bid_that_rises_with_fill() {
        let err = validate_curve(&[pt(0.0, 0.10), pt(1.0, 0.40)])
            .expect_err("a rising bid must be refused");
        assert!(
            err.contains("point 1"),
            "the error must name the offending point: {err}"
        );
        assert!(
            err.contains("0.4") && err.contains("0.1"),
            "the error must show both bids so the user can see the rise: {err}"
        );
    }

    #[test]
    fn validate_curve_accepts_a_falling_or_flat_curve() {
        assert!(validate_curve(&[pt(0.0, 0.50), pt(1.0, 0.05)]).is_ok());
        assert!(validate_curve(&[pt(0.0, 0.20), pt(0.5, 0.20), pt(1.0, 0.20)]).is_ok());
        assert!(validate_curve(&[pt(0.3, 0.15)]).is_ok(), "single point");
    }

    #[test]
    fn validate_curve_rejects_a_rise_anywhere_in_the_curve() {
        // The rise is between the 2nd and 3rd points, not at the ends.
        let err = validate_curve(&[pt(0.0, 0.50), pt(0.4, 0.20), pt(0.7, 0.35), pt(1.0, 0.05)])
            .expect_err("a mid-curve rise must be refused");
        assert!(err.contains("point 2"), "{err}");
    }

    #[test]
    fn test_validate_curve_accepts_monotonic_bounded() {
        assert!(validate_curve(&[pt(0.5, 0.40), pt(0.8, 0.25), pt(1.0, 0.10)]).is_ok());
    }

    #[test]
    fn test_validate_curve_rejects_bad_input() {
        assert!(validate_curve(&[]).is_err(), "empty");
        assert!(
            validate_curve(&[pt(0.8, 0.2), pt(0.5, 0.3)]).is_err(),
            "non-monotonic fill"
        );
        assert!(
            validate_curve(&[pt(0.5, 0.2), pt(0.5, 0.3)]).is_err(),
            "duplicate fill"
        );
        assert!(validate_curve(&[pt(1.2, 0.2)]).is_err(), "fill > 1");
        assert!(validate_curve(&[pt(0.5, -0.1)]).is_err(), "negative bid");
        assert!(validate_curve(&[pt(0.5, 99.0)]).is_err(), "bid unbounded");
        assert!(validate_curve(&[pt(f64::NAN, 0.2)]).is_err(), "NaN");
    }

    #[test]
    fn test_effective_comfort_rates_prefers_override() {
        let mut overrides = HashMap::new();
        overrides.insert("ev".to_string(), vec![pt(0.9, 0.50)]);
        let default_rates = vec![pt(0.8, 0.30)];

        let eff = effective_comfort_rates(&overrides, "ev", default_rates.clone());
        assert!(
            (eff[0].max_marginal_price_eur_kwh - 0.50).abs() < 1e-9,
            "override wins"
        );

        let eff = effective_comfort_rates(&overrides, "heater", default_rates);
        assert!(
            (eff[0].max_marginal_price_eur_kwh - 0.30).abs() < 1e-9,
            "no override → built-in default"
        );
    }

    #[test]
    fn an_empty_override_is_still_the_override() {
        let mut overrides = HashMap::new();
        overrides.insert("ev".to_string(), Vec::new());
        assert!(effective_comfort_rates(&overrides, "ev", vec![pt(0.8, 0.30)]).is_empty());
    }

    #[test]
    fn comfort_curve_source_names_override_or_default() {
        let mut overrides = HashMap::new();
        overrides.insert("ev".to_string(), vec![pt(0.9, 0.50)]);
        assert_eq!(
            comfort_curve_source(&overrides, "ev"),
            ComfortCurveSource::Override
        );
        assert_eq!(
            comfort_curve_source(&overrides, "heater"),
            ComfortCurveSource::Default
        );
    }

    #[test]
    fn comfort_curve_cost_pairs_the_maximum_with_the_plans_spend() {
        use crate::services::test_support::plans::flat_plan;
        use chrono::TimeZone;
        let start = chrono::Utc.with_ymd_and_hms(2026, 4, 11, 6, 0, 0).unwrap();
        let mut plan = flat_plan(3600, 2, start);
        plan.slots[1].import_tariff_eur_kwh = 0.25;
        plan.slots[1]
            .allocations
            .push(crate::entities::plan::AssetAllocation {
                asset_id: "ev".into(),
                power_kw: 4.0,
                surplus_power_kw: 0.0,
                grid_power_kw: 4.0,
                marginal_value: 0.0,
                cost_eur: 0.0,
                co2_g: 0.0,
            });
        let bands = [EnergyBand {
            kwh: 10.0,
            eur_per_kwh: 0.30,
        }];
        let c = comfort_curve_cost(
            &ComfortCurveBasis {
                rates: &[],
                bands: Some(&bands),
                span: None,
            },
            Some(&plan),
            "ev",
        );
        assert_eq!(c.max_cost_eur, Some(3.0));
        assert_eq!(c.energy_kwh, Some(10.0));
        assert!((c.planned_cost_eur - 1.0).abs() < 1e-9, "{c:?}");
    }

    #[test]
    fn comfort_curve_cost_is_zero_planned_without_an_allocation_and_has_no_maximum_without_bands() {
        let c = comfort_curve_cost(
            &ComfortCurveBasis {
                rates: &[],
                bands: None,
                span: None,
            },
            None,
            "heater",
        );
        assert_eq!(
            c,
            ComfortCurveCost {
                max_cost_eur: None,
                energy_kwh: None,
                planned_cost_eur: 0.0,
                spend_points: None,
                spend_from_fill: None
            }
        );
    }
}

#[cfg(test)]
mod comfort_rate_tests {
    use super::ComfortRate;

    fn curve() -> Vec<ComfortRate> {
        vec![
            ComfortRate {
                fill: 0.0,
                max_marginal_price_eur_kwh: 0.30,
                max_marginal_co2: 300.0,
            },
            ComfortRate {
                fill: 1.0,
                max_marginal_price_eur_kwh: 0.10,
                max_marginal_co2: 50.0,
            },
        ]
    }

    #[test]
    fn price_curve_bids_from_empty_to_full_without_a_co2_limit() {
        let rates = ComfortRate::price_curve(0.30, 0.10);
        assert_eq!(rates.len(), 2);
        assert_eq!((rates[0].fill, rates[1].fill), (0.0, 1.0));
        assert_eq!(ComfortRate::value_at_fill(&rates, 0.0), 0.30);
        assert_eq!(ComfortRate::value_at_fill(&rates, 1.0), 0.10);
        assert!(rates.iter().all(|r| r.max_marginal_co2 == 0.0));
    }

    #[test]
    fn value_at_fill_exact_breakpoint_returns_stored_price() {
        let rates = curve();
        assert_eq!(ComfortRate::value_at_fill(&rates, 0.0), 0.30);
        assert_eq!(ComfortRate::value_at_fill(&rates, 1.0), 0.10);
    }

    #[test]
    fn value_at_fill_mid_curve_interpolates_linearly() {
        let rates = curve();
        assert!((ComfortRate::value_at_fill(&rates, 0.5) - 0.20).abs() < 1e-9);
        assert!((ComfortRate::value_at_fill(&rates, 0.25) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn value_at_fill_out_of_range_clamps_to_nearest_breakpoint() {
        let rates = curve();
        assert_eq!(ComfortRate::value_at_fill(&rates, -0.5), 0.30);
        assert_eq!(ComfortRate::value_at_fill(&rates, 1.5), 0.10);
    }

    #[test]
    fn value_at_fill_three_point_curve_interpolates_within_bracket() {
        let rates = vec![
            ComfortRate {
                fill: 0.0,
                max_marginal_price_eur_kwh: 0.30,
                max_marginal_co2: 0.0,
            },
            ComfortRate {
                fill: 0.5,
                max_marginal_price_eur_kwh: 0.20,
                max_marginal_co2: 0.0,
            },
            ComfortRate {
                fill: 1.0,
                max_marginal_price_eur_kwh: 0.10,
                max_marginal_co2: 0.0,
            },
        ];
        assert!((ComfortRate::value_at_fill(&rates, 0.75) - 0.15).abs() < 1e-9);
    }

    // ── co2_value_at_fill: same interpolation, independent axis (BL-17 comfort bidding) ──

    #[test]
    fn co2_value_at_fill_exact_breakpoint_returns_stored_co2() {
        let rates = curve();
        assert_eq!(ComfortRate::co2_value_at_fill(&rates, 0.0), 300.0);
        assert_eq!(ComfortRate::co2_value_at_fill(&rates, 1.0), 50.0);
    }

    #[test]
    fn co2_value_at_fill_mid_curve_interpolates_linearly() {
        let rates = curve();
        assert!((ComfortRate::co2_value_at_fill(&rates, 0.5) - 175.0).abs() < 1e-9);
        assert!((ComfortRate::co2_value_at_fill(&rates, 0.25) - 237.5).abs() < 1e-9);
    }

    #[test]
    fn co2_value_at_fill_out_of_range_clamps_to_nearest_breakpoint() {
        let rates = curve();
        assert_eq!(ComfortRate::co2_value_at_fill(&rates, -0.5), 300.0);
        assert_eq!(ComfortRate::co2_value_at_fill(&rates, 1.5), 50.0);
    }

    #[test]
    fn co2_value_at_fill_three_point_curve_interpolates_within_bracket() {
        let rates = vec![
            ComfortRate {
                fill: 0.0,
                max_marginal_price_eur_kwh: 0.30,
                max_marginal_co2: 300.0,
            },
            ComfortRate {
                fill: 0.5,
                max_marginal_price_eur_kwh: 0.20,
                max_marginal_co2: 200.0,
            },
            ComfortRate {
                fill: 1.0,
                max_marginal_price_eur_kwh: 0.10,
                max_marginal_co2: 50.0,
            },
        ];
        assert!((ComfortRate::co2_value_at_fill(&rates, 0.75) - 125.0).abs() < 1e-9);
    }

    /// Price and CO2 axes are independent — a curve where they move in *opposite*
    /// directions across fill must interpolate each correctly on its own, proving
    /// `co2_value_at_fill` isn't accidentally reading the price field (or vice versa).
    #[test]
    fn price_and_co2_axes_interpolate_independently_on_a_diverging_curve() {
        let rates = vec![
            ComfortRate {
                fill: 0.0,
                max_marginal_price_eur_kwh: 0.10, // price rises with fill...
                max_marginal_co2: 300.0,          // ...while CO2 bid falls with fill
            },
            ComfortRate {
                fill: 1.0,
                max_marginal_price_eur_kwh: 0.50,
                max_marginal_co2: 20.0,
            },
        ];
        assert!((ComfortRate::value_at_fill(&rates, 0.5) - 0.30).abs() < 1e-9);
        assert!((ComfortRate::co2_value_at_fill(&rates, 0.5) - 160.0).abs() < 1e-9);
    }
}
