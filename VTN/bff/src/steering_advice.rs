//! What the steering advisor suggests, round by round (openspec `fleet-steering-page` D7): pure
//! arithmetic on numbers, so every rule here is tested without a fleet.
//!
//! For each complete hour with a gap (planned − target, kW), both prices of the hour move by
//! `gain × gap`, capped per round, snapped to the price step and kept in range. A higher price
//! makes import dearer and export more rewarding at once, which is what "less net import in this
//! hour" asks. The gain starts at `k0` and is re-estimated from how the hour answered the last
//! change. The price range and step are the editor's (`EDITOR_FACTS` in the UI), handed in by the
//! page, so the advisor cannot write a price the editor would refuse.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::steering_gap::Gap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorSettings {
    /// The starting gain, EUR/kWh of price change per kW of gap.
    pub k0_eur_per_kwh_per_kw: f64,
    /// The largest price change one round may make, EUR/kWh.
    pub max_step_eur_per_kwh: f64,
    /// The share of a re-estimated full correction taken per round (0..1).
    pub damping: f64,
    pub price_min_eur_per_kwh: f64,
    pub price_max_eur_per_kwh: f64,
    pub price_step_eur_per_kwh: f64,
}

impl Default for AdvisorSettings {
    fn default() -> Self {
        Self {
            k0_eur_per_kwh_per_kw: 0.005,
            max_step_eur_per_kwh: 0.10,
            damping: 0.7,
            price_min_eur_per_kwh: -1.0,
            price_max_eur_per_kwh: 5.0,
            price_step_eur_per_kwh: 0.01,
        }
    }
}

/// The advisor event's prices for one hour, as the VTN holds them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HourPrices {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub import_eur_per_kwh: f64,
    /// `None` when the event carries no export price.
    pub export_eur_per_kwh: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedHour {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub gap_kw: Option<f64>,
    pub gain: f64,
    pub from: HourPrices,
    pub to: HourPrices,
    /// The change was cut by the per-round cap or the price range.
    pub limited: bool,
}

impl SuggestedHour {
    pub fn changed(&self) -> bool {
        self.from != self.to
    }
}

fn snap(v: f64, s: &AdvisorSettings) -> f64 {
    let clamped = v.clamp(s.price_min_eur_per_kwh, s.price_max_eur_per_kwh);
    let step = s.price_step_eur_per_kwh;
    // Rounded to the step's decimals as well, so 0.30 + 0.07 is 0.37 and not 0.37000000000000005.
    let snapped = (clamped / step).round() * step;
    let decimals = (-step.log10()).ceil().max(0.0) as i32;
    let scale = 10f64.powi(decimals);
    (snapped * scale).round() / scale
}

/// The suggestion for every hour of `prices`. `gains[i]` is hour i's gain (missing: `k0`).
pub fn suggest(
    prices: &[HourPrices],
    gap: &Gap,
    gains: &[f64],
    s: &AdvisorSettings,
) -> Vec<SuggestedHour> {
    prices
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let gain = gains.get(i).copied().unwrap_or(s.k0_eur_per_kwh_per_kw);
            let row = gap
                .rows
                .iter()
                .find(|r| r.start == p.start && r.complete);
            let gap_kw = row.and_then(|r| r.gap_kw);
            let Some(g) = gap_kw else {
                return SuggestedHour {
                    start: p.start,
                    end: p.end,
                    gap_kw: None,
                    gain,
                    from: p.clone(),
                    to: p.clone(),
                    limited: false,
                };
            };
            let wanted = gain * g;
            let delta = wanted.clamp(-s.max_step_eur_per_kwh, s.max_step_eur_per_kwh);
            let move_price = |v: f64| snap(v + delta, s);
            let to = HourPrices {
                import_eur_per_kwh: move_price(p.import_eur_per_kwh),
                export_eur_per_kwh: p.export_eur_per_kwh.map(move_price),
                ..p.clone()
            };
            let reached = |from: f64, to: f64| (to - (from + wanted)).abs() > s.price_step_eur_per_kwh / 2.0;
            let limited = reached(p.import_eur_per_kwh, to.import_eur_per_kwh)
                || matches!((p.export_eur_per_kwh, to.export_eur_per_kwh), (Some(f), Some(t)) if reached(f, t));
            SuggestedHour {
                start: p.start,
                end: p.end,
                gap_kw,
                gain,
                from: p.clone(),
                to,
                limited,
            }
        })
        .collect()
}

/// The hour's gain after it answered a price change of `price_delta` (EUR/kWh) with a planned
/// change of `planned_delta` (kW). Kept as it was when the change was below one step or the
/// answer had the wrong sign (a higher price should mean less import): noise, not a response.
pub fn update_gain(gain: f64, price_delta: f64, planned_delta: f64, s: &AdvisorSettings) -> f64 {
    if price_delta.abs() < s.price_step_eur_per_kwh * 0.999 {
        return gain;
    }
    let sensitivity = planned_delta / price_delta;
    if sensitivity >= 0.0 {
        return gain;
    }
    let k0 = s.k0_eur_per_kwh_per_kw;
    (s.damping / sensitivity.abs()).clamp(k0 / 10.0, k0 * 10.0)
}

/// Why a run stops after a measured round, if it does.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The mean gap fell below the threshold.
    TargetReached,
    /// Two rounds in a row without the mean gap falling.
    NoImprovement,
    /// The rounds asked for are used up.
    RoundsUsed,
    /// No hour has a gap to act on (none complete).
    NothingToSteer,
}

/// `means[0]` is the gap before the first round, then one per measured round.
pub fn stop_reason(
    means: &[Option<f64>],
    threshold_kw: f64,
    rounds_done: usize,
    rounds_asked: usize,
) -> Option<StopReason> {
    let last = *means.last()?;
    let Some(last) = last else {
        return Some(StopReason::NothingToSteer);
    };
    if last < threshold_kw {
        return Some(StopReason::TargetReached);
    }
    let improved = |a: Option<f64>, b: Option<f64>| matches!((a, b), (Some(a), Some(b)) if b < a);
    if means.len() >= 3 {
        let n = means.len();
        if !improved(means[n - 3], means[n - 2]) && !improved(means[n - 2], means[n - 1]) {
            return Some(StopReason::NoImprovement);
        }
    }
    (rounds_done >= rounds_asked && rounds_asked > 0).then_some(StopReason::RoundsUsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steering_gap::GapRow;

    fn h(n: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_766_570_400 + n * 3600, 0).unwrap()
    }

    fn prices(import: f64, export: Option<f64>) -> HourPrices {
        HourPrices {
            start: h(0),
            end: h(1),
            import_eur_per_kwh: import,
            export_eur_per_kwh: export,
        }
    }

    fn gap_of(gap_kw: Option<f64>, complete: bool) -> Gap {
        Gap {
            rows: vec![GapRow {
                start: h(0),
                end: h(1),
                target_kw: 45.0,
                planned_kw: gap_kw.map(|g| 45.0 + g),
                gap_kw,
                contributing_vens: 19,
                complete,
            }],
            mean_abs_gap_kw: gap_kw.map(f64::abs),
            complete_rows: complete as usize,
            steered_vens: 19,
        }
    }

    #[test]
    fn suggest_raises_both_prices_where_the_plan_is_above_the_target() {
        let s = AdvisorSettings::default();
        let out = suggest(
            &[prices(0.30, Some(0.08))],
            &gap_of(Some(8.0), true),
            &[],
            &s,
        );
        // 0.005 EUR/kWh per kW × 8 kW = 0.04.
        assert_eq!(out[0].to.import_eur_per_kwh, 0.34);
        assert_eq!(out[0].to.export_eur_per_kwh, Some(0.12));
        assert!(!out[0].limited);
    }

    #[test]
    fn suggest_lowers_the_prices_where_the_plan_is_below() {
        let s = AdvisorSettings::default();
        let out = suggest(&[prices(0.30, None)], &gap_of(Some(-4.0), true), &[], &s);
        assert_eq!(out[0].to.import_eur_per_kwh, 0.28);
        assert_eq!(out[0].to.export_eur_per_kwh, None);
    }

    #[test]
    fn suggest_caps_a_round_and_marks_the_hour_limited() {
        let s = AdvisorSettings::default();
        let out = suggest(&[prices(0.30, None)], &gap_of(Some(100.0), true), &[], &s);
        assert_eq!(out[0].to.import_eur_per_kwh, 0.40);
        assert!(out[0].limited);
    }

    #[test]
    fn suggest_keeps_the_price_range_and_marks_the_hour_limited() {
        let s = AdvisorSettings::default();
        let out = suggest(&[prices(4.95, None)], &gap_of(Some(20.0), true), &[], &s);
        assert_eq!(out[0].to.import_eur_per_kwh, 5.0);
        assert!(out[0].limited);
    }

    #[test]
    fn suggest_leaves_an_incomplete_hour_and_a_small_gap_unchanged() {
        let s = AdvisorSettings::default();
        let incomplete = suggest(&[prices(0.30, None)], &gap_of(Some(7.0), false), &[], &s);
        assert!(!incomplete[0].changed());
        assert_eq!(incomplete[0].gap_kw, None);
        let small = suggest(&[prices(0.30, None)], &gap_of(Some(0.5), true), &[], &s);
        assert!(!small[0].changed());
    }

    #[test]
    fn suggest_uses_the_hour_s_own_gain() {
        let s = AdvisorSettings::default();
        let out = suggest(&[prices(0.30, None)], &gap_of(Some(2.0), true), &[0.02], &s);
        assert_eq!(out[0].to.import_eur_per_kwh, 0.34);
        assert_eq!(out[0].gain, 0.02);
    }

    #[test]
    fn update_gain_takes_the_damped_inverse_of_a_response_with_the_right_sign() {
        let s = AdvisorSettings::default();
        // +0.04 EUR/kWh took 10 kW off: sensitivity −250 kW per EUR/kWh, gain 0.7/250.
        let k = update_gain(0.005, 0.04, -10.0, &s);
        assert!((k - 0.0028).abs() < 1e-12);
    }

    #[test]
    fn update_gain_keeps_the_gain_for_noise() {
        let s = AdvisorSettings::default();
        assert_eq!(update_gain(0.005, 0.04, 3.0, &s), 0.005, "wrong sign");
        assert_eq!(update_gain(0.005, 0.0, -3.0, &s), 0.005, "no price change");
        assert_eq!(
            update_gain(0.005, 0.01, -1000.0, &s),
            0.0005,
            "clamped to k0/10"
        );
    }

    #[test]
    fn stop_reason_reaches_the_target_below_the_threshold() {
        assert_eq!(
            stop_reason(&[Some(6.0), Some(1.5)], 2.0, 1, 3),
            Some(StopReason::TargetReached)
        );
    }

    #[test]
    fn stop_reason_stops_after_two_rounds_without_improvement() {
        let means = [Some(6.0), Some(4.0), Some(4.5), Some(4.6)];
        assert_eq!(
            stop_reason(&means, 1.0, 3, 10),
            Some(StopReason::NoImprovement)
        );
        let one_bad = [Some(6.0), Some(4.0), Some(4.5)];
        assert_eq!(stop_reason(&one_bad, 1.0, 2, 10), None);
    }

    #[test]
    fn stop_reason_stops_when_the_rounds_are_used_and_never_for_a_manual_run() {
        assert_eq!(
            stop_reason(&[Some(6.0), Some(5.0)], 1.0, 1, 1),
            Some(StopReason::RoundsUsed)
        );
        assert_eq!(stop_reason(&[Some(6.0), Some(5.0)], 1.0, 1, 0), None);
    }

    #[test]
    fn stop_reason_stops_when_nothing_can_be_steered() {
        assert_eq!(
            stop_reason(&[None], 1.0, 0, 3),
            Some(StopReason::NothingToSteer)
        );
    }
}
