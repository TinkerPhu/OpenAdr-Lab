use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

/// Serialized by hand (`as_str`); the UI type is derived from the variants in the same spelling,
/// pinned by `planner_objective_ts_spelling_is_the_wire_spelling`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TS)]
#[ts(rename_all = "snake_case")]
pub enum PlannerObjective {
    #[default]
    MinCost,
    MinGhg,
    MinGrid,
    MinImport,
    MaxRevenue,
    Custom,
    /// No look-ahead: the common non-planning HEMS. Dispatch absorbs PV surplus in each
    /// asset's declared order and covers import from storage; the plan is a forecast of that.
    Opportunistic,
}

/// A peak-demand penalty rule (WP6.3, BL-09): the planner keeps each fixed
/// `measurement_window_s` window's peak grid import at or below
/// `threshold_kw` via a soft penalty of `penalty_eur_per_kw` per kW over.
/// Deliberately lightweight — not the stateful, persisted billing-period
/// tracker (rolling averages, a breach flag surviving restarts).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PenaltyRuleParams {
    pub rule_id: String,
    pub threshold_kw: f64,
    pub measurement_window_s: u64,
    pub penalty_eur_per_kw: f64,
}

/// The planner's settings: the `planner:` block of a VEN profile, read straight from the YAML.
///
/// Every default is written once, in `impl Default` below; a key the YAML leaves out takes it
/// (`#[serde(default)]`). The profile's `profile::planner::PlannerConfig` embeds this struct and
/// adds only the optional zone list, from which `plan_zones` is computed (R-156).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct PlannerParams {
    /// Planning timestep in seconds (default 600 = 10 min). A profile's value is ignored when it
    /// sets `plan_zones`; the converted params then hold the first zone's step.
    pub plan_step_s: u64,

    /// Total planning horizon in hours (default 48). A profile's value is ignored when it sets
    /// `plan_zones`; the converted params then hold the zones' total.
    pub plan_horizon_h: u64,

    /// The planning grid: each zone's slot width and slot count. Computed from the profile by
    /// `From<&PlannerConfig>` (its `plan_zones`, or one uniform zone of `plan_step_s` over
    /// `plan_horizon_h`), never read from the YAML.
    #[serde(skip)]
    pub plan_zones: Vec<crate::entities::plan::PlanZone>,

    /// Seconds between periodic replanning cycles (default 300).
    pub replan_interval_s: u64,

    /// Scales the energy cost term (import tariff cost − export revenue).
    /// 1.0 = full economic optimization. 0.0 = ignore energy cost (e.g. pure GHG mode).
    pub w_energy: f64,

    /// Weight on GHG emissions: equivalent €/kgCO₂ added to objective.
    /// 0.0001 ≈ €100/tonne CO₂ — a light carbon price signal.
    pub w_ghg: f64,

    /// Penalty per kWh of total grid exchange (import + export), in €/kWh.
    /// Drives the optimizer toward self-consumption. Default: 0.0 (disabled).
    pub w_grid: f64,

    /// Battery cycling wear cost in €/kWh charged or discharged.
    /// Prevents excessive cycling when arbitrage margin is thin.
    pub c_bat_wear_eur_kwh: f64,

    /// Startup penalty per EV charging run [€/run].
    /// Breaks degeneracy: encourages one contiguous charging block rather than fragmented slots.
    pub c_ev_startup_eur: f64,

    /// Startup penalty per battery charge/discharge mode transition [€/transition].
    /// Encourages contiguous charge and discharge blocks rather than scattered spikes.
    pub c_bat_startup_eur: f64,

    /// Ramp penalty per kW of EV power change between consecutive slots [€/kW].
    /// Penalises |p_ev[t] - p_ev[t-1]|; keeps charging at a stable power level.
    pub c_ev_ramp_eur_kw: f64,

    /// Ramp penalty per kW of battery net-power change between consecutive slots [€/kW].
    /// Penalises |(p_ch[t]−p_dis[t]) − (p_ch[t−1]−p_dis[t−1])|; smooths battery power.
    pub c_bat_ramp_eur_kw: f64,

    /// Penalty per kWh of battery discharge co-occurring with EV charging in slots where
    /// PV surplus (p_pv − p_base) ≥ p_ev_min_kw [€/kWh]. Discourages unnecessary battery
    /// cycling when free PV power is available to cover the EV load.
    /// Set to 0.0 to disable. Default: 0.5.
    pub c_bat_ev_coexist_eur_kwh: f64,

    /// Scales contractual limit violation penalties. 1.0 = normal; 0.0 = disabled.
    pub w_viol: f64,

    /// Per-kWh penalty for exceeding the contractual import limit (€/kWh slack).
    /// Default: 10 000 — high enough that no realistic energy saving outweighs slack cost.
    pub pen_imp_eur_kwh: f64,

    /// Per-kWh penalty for exceeding the contractual export limit (€/kWh slack).
    /// Default: 10 000 — symmetric with import penalty.
    pub pen_exp_eur_kwh: f64,

    /// Reward per kWh of EV charging above the core energy requirement (€/kWh).
    /// Incentivises opportunistic top-up charging when tariffs are low.
    pub v_ev_extra_eur_kwh: f64,

    /// Fallback per-kWh bid for energy up to the session's target SoC, used only
    /// when the session carries no comfort curve. Default: 1.0 EUR/kWh
    /// (~3–5× typical peak tariff), overridable per-VEN in profile YAML.
    pub v_ev_core_eur_kwh: f64,

    /// Soft penalty per slot for using the heater's full power tier over mid tier [€/slot].
    /// Breaks ties in favour of mid tier (e.g. 3 kW) over full tier (e.g. 6 kW) when tariff
    /// savings are equal. Must be small relative to actual energy cost differences.
    /// Default: 0.001 EUR/slot.
    pub w_tier_penalty_eur: f64,

    /// Phase 1 penalty [€/kWh] on controllable-asset import exceeding free PV surplus.
    /// Covers all controllable assets as a group (heater + EV + net battery + shiftables).
    /// When the total controllable load exceeds `max(0, p_pv − p_base)` the excess kWh
    /// is penalised at this rate, discouraging pre-storage arbitrage beyond what PV provides.
    /// Set to ~0.20–0.25 to prefer mid-tier when PV exactly covers it.
    /// 0.0 disables it. Default: 0.22.
    pub c_ctrl_imp_malus_eur_kwh: f64,

    /// Optimization objective preset. Selects weight ratios for the MILP solver.
    /// Set to `custom` to use the individual weight fields above directly.
    pub objective: PlannerObjective,

    /// Minimum objective improvement (EUR) required to replace the current plan on a
    /// Periodic replan trigger. Hard triggers (RateChange, CapacityChange, Alert,
    /// UserRequest, AssetStateChange) always force adoption.
    /// 0.0 = always adopt. Default: 0.20 (suppress churn when improvement is marginal).
    pub plan_adoption_threshold_eur: f64,

    /// Time constant (seconds) for linear decay of `plan_adoption_threshold_eur`.
    /// As time flows the rolling planning window shifts, so a new plan cannot always
    /// beat the old one in absolute EUR even when it is genuinely optimal for current
    /// conditions. The effective threshold at the adoption gate is:
    ///   effective = threshold × max(0, 1 − elapsed_s / decay_s)
    /// After `decay_s` seconds the effective threshold reaches 0.0 and any new plan
    /// is accepted. 0.0 = no decay (full threshold always applied).
    /// Default: 1500 s (5× replan_interval_s).
    pub plan_adoption_decay_s: f64,

    /// Cost cap slack for Phase 2 lexicographic solve [EUR]. Phase 2 minimises
    /// operational friction (startup/ramp/switching/tier) subject to:
    ///   phase1_cost ≤ c_star + phase2_epsilon_eur
    /// Set to 0.0 to disable Phase 2 (single-phase solve). Default: 0.02.
    pub phase2_epsilon_eur: f64,

    /// HiGHS solver time limit for phase 1 (and the marginal-cost dual LP), in
    /// seconds. Default: 60.
    pub solver_timeout_s: u64,

    /// HiGHS solver time limit for **phase 2** in seconds, separately from phase 1
    /// because the two phases behave nothing alike (R-97). Default: 15.
    ///
    /// Phase 2 does real work — with a varying tariff at a realistic epsilon it
    /// roughly halves heater switching (58 switches over 48 h down to 32). But
    /// its value saturates almost immediately in the window that matters: with
    /// `replan_interval_s` at 300 s only a plan's first slots ever reach the
    /// relay, and there a 5 s budget and a 60 s budget are identical (2 switches
    /// at 25 min and at 1 h under both), while 5/10/20 s form an exact plateau on
    /// horizon-wide friction. The extra smoothing a full 60 s buys sits in far
    /// slots that are replaced before they run, so it costs ~55 s per cycle for
    /// nothing the hardware feels. Measured by `bench_phase2_budget_with_real_prices`
    /// and `bench_phase2_budget_executed_window`; see R-97.
    ///
    /// The budget is a **staircase, not a curve**: phase 2 achieves nothing below
    /// ~5 s, then 5/10/20 s all give identical friction, and only past 20 s does a
    /// better basin appear. 15 s buys the whole plateau with margin — it is
    /// wall-clock, not solver work, and production hosts run 85-89 % busy, so a
    /// budget pinned at the threshold would intermittently deliver no smoothing.
    ///
    /// Any benchmark of this must use a *varying* tariff — a flat one gives phase 1
    /// no reason to fragment the schedule, which makes phase 2 look inert and once
    /// produced exactly that wrong conclusion.
    pub phase2_solver_timeout_s: u64,

    /// GB-55 — how long a `RateChange`-triggered replan is held before it runs,
    /// in seconds, before jitter. A VTN rate update reaches the whole fleet at
    /// once, and hard triggers deliberately bypass the periodic replan grid
    /// (GB-54), so without this every VEN solves on the same instant.
    /// `0` disables the delay and reacts immediately, as before GB-55.
    /// Only `RateChange` is affected: `Alert` and `CapacityChange` are safety and
    /// contractual limits whose value is reacting now, and `UserRequest` has
    /// someone waiting at a UI.
    pub rate_change_trigger_delay_s: u64,

    /// GB-55 — symmetric random spread on `rate_change_trigger_delay_s`, in
    /// percent of it. The delay becomes
    /// `delay_s * (1 + (2*draw - 1) * pct/100)` for a uniform draw, floored at
    /// zero, so `100` spreads over `[0, 2*delay_s]` and `0` is a fixed delay.
    /// A fixed delay would move the fleet's collision rather than break it up,
    /// which is why the default is 100 rather than something smaller.
    pub rate_change_trigger_jitter_pct: f64,

    /// HiGHS optimality-gap tolerance, shared by all three solve call sites and
    /// persisted on `Plan.mip_gap_target`. The solver stops once the incumbent
    /// is within this fraction of the best known bound, reporting `GapLimit`;
    /// raising it is the cheapest lever against `TIME_LIMIT` (GB-40). The
    /// *achieved* gap is not observable through `good_lp` (R-65 in
    /// `docs/reference/TECHNICAL_DEBTS.md`), so tune this by offline
    /// benchmarking (`milp_planner/tests/solve_cost.rs`), not telemetry.
    ///
    /// Measured cost of loosening it (2026-08-28, `bench_heater_variants`,
    /// five heater instances): at 0.20 phase 1 stops timing out and finishes in
    /// 3–16 s instead of 54–57 s, for a mean **+3.9%** on phase 1's objective.
    /// The realized loss is far below the tolerance because branch-and-bound
    /// reaches a near-optimal incumbent early and then spends its time *proving*
    /// optimality — the gap buys out the proof, not the answer. Note this does
    /// not cure GB-40: phase 2 still burns its full budget at any gap.
    /// Default: 0.02.
    pub mip_gap_target: f64,

    /// Seconds the planning loop sleeps after startup before the first plan.
    /// Allows event polling to populate tariff rates first. Default: 5.
    pub planning_initial_delay_s: u64,

    /// Per-extra-switch surcharge [EUR] added to the effective acceptance threshold.
    /// Periodic replans that introduce more heater relay operations than the current plan
    /// must overcome this additional cost penalty before being adopted.
    /// 0.0 = disabled (default). Suggested: match `switching_penalty_eur`.
    pub gate_switch_penalty_eur: f64,

    /// WP3.2 — SIMPLE level 1 ("mild") import cap as a fraction of the
    /// contractual limit (0.0–1.0, default 0.5). Levels 2 and 3 have fixed
    /// semantics (baseline cap / zero cap) — see `entities::capacity::SimpleWindow`.
    pub simple_level1_import_cap_pct: f64,

    /// WP4.1 (BL-28) — ASAP mode lateness penalty [€/kWh per hour of delay].
    /// Large by design so ASAP is effectively cost-blind (default 10.0).
    pub asap_lateness_eur_kwh_h: f64,

    /// WP4.1 (BL-28) — reward per kWh of free-energy charging in
    /// OPPORTUNISTIC / *_FREE modes (default 0.10; must exceed the feed-in
    /// tariff so consuming PV surplus beats exporting it).
    pub v_ev_free_charge_eur_kwh: f64,

    /// WP4.4 (BL-07) — policy for slots beyond tariff coverage. One of
    /// LAST_KNOWN, HEURISTIC_FORECAST (default; stub → LAST_KNOWN until
    /// Phase 5 BL-14), DEFER_TO_FLEXIBLE, SAFE_AVERAGE.
    pub stale_rate_policy: crate::entities::design_vocabulary::StaleRatePolicy,

    /// WP4.4 — SAFE_AVERAGE percentile over the known import rates
    /// (0.0–1.0, nearest-rank; default 0.8).
    pub stale_rate_safe_pctl: f64,

    /// WP6.3 (BL-09) — active peak-demand penalty rules. Empty (default) =
    /// feature disabled, planner behavior unchanged. Validated in
    /// `Profile::validate` — see that method for the rules.
    pub penalty_rules: Vec<PenaltyRuleParams>,
}

impl Default for PlannerParams {
    fn default() -> Self {
        Self {
            plan_step_s: 600,
            plan_horizon_h: 48,
            plan_zones: vec![crate::entities::plan::PlanZone {
                step_s: 600,
                slots: 288,
            }],
            replan_interval_s: 300,
            w_energy: 1.0,
            w_ghg: 0.0001,
            w_grid: 0.0,
            c_bat_wear_eur_kwh: 0.03,
            c_ev_startup_eur: 0.01,
            c_bat_startup_eur: 0.01,
            c_ev_ramp_eur_kw: 0.005,
            c_bat_ramp_eur_kw: 0.005,
            c_bat_ev_coexist_eur_kwh: 0.5,
            w_viol: 1.0,
            pen_imp_eur_kwh: 10_000.0,
            pen_exp_eur_kwh: 10_000.0,
            v_ev_extra_eur_kwh: 0.10,
            v_ev_core_eur_kwh: 1.0,
            w_tier_penalty_eur: 0.001,
            c_ctrl_imp_malus_eur_kwh: 0.22,
            objective: PlannerObjective::MinCost,
            plan_adoption_threshold_eur: 0.20,
            plan_adoption_decay_s: 1500.0,
            phase2_epsilon_eur: 0.02,
            solver_timeout_s: 60,
            phase2_solver_timeout_s: 15,
            // GB-55: 30 s, spread over [0, 60 s] by the 100 % jitter. The cost is latency
            // reacting to a new tariff, bounded at 60 s and still 5x sooner than the periodic
            // replan (300 s) would pick it up. The benefit is de-correlation: 20 VENs uniform
            // over 60 s is one every ~3 s, against solves mostly under 5 s. Enabled by default
            // because the storm was measured (ven-17 and ven-19 waking at the same centisecond
            // on one broadcast). The jitter reaches zero on purpose: a fleet-wide fixed delay
            // moves the collision 30 s later instead of breaking it up. 0 reacts at once.
            rate_change_trigger_delay_s: 30,
            rate_change_trigger_jitter_pct: 100.0,
            mip_gap_target: 0.02,
            planning_initial_delay_s: 5,
            gate_switch_penalty_eur: 0.0,
            simple_level1_import_cap_pct: 0.5,
            asap_lateness_eur_kwh_h: 10.0,
            v_ev_free_charge_eur_kwh: 0.10,
            stale_rate_policy:
                crate::entities::design_vocabulary::StaleRatePolicy::HeuristicForecast,
            stale_rate_safe_pctl: 0.8,
            penalty_rules: vec![],
        }
    }
}

#[derive(Debug, Clone)]
pub struct SimulatorParams {
    pub tick_s: u64,
    pub persist_every_s: u64,
}

impl Default for SimulatorParams {
    fn default() -> Self {
        Self {
            tick_s: 1,
            persist_every_s: 15,
        }
    }
}

impl PlannerObjective {
    /// Every objective, in the order the UI lists them. The one list the wire spelling is read
    /// back from and the VEN reports as the objectives it accepts.
    pub const ALL: [PlannerObjective; 7] = [
        Self::MinCost,
        Self::MinGhg,
        Self::MinGrid,
        Self::MinImport,
        Self::MaxRevenue,
        Self::Custom,
        Self::Opportunistic,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::MinCost => "min_cost",
            Self::MinGhg => "min_ghg",
            Self::MinGrid => "min_grid",
            Self::MinImport => "min_import",
            Self::MaxRevenue => "max_revenue",
            Self::Custom => "custom",
            Self::Opportunistic => "opportunistic",
        }
    }

    /// Whether the tick dispatches from the plan's allocations. Every objective the MILP solves
    /// does; the opportunistic objective dispatches without look-ahead, and its plan is only a
    /// forecast of that (openspec `opportunistic-objective` D1).
    pub fn dispatches_from_plan(self) -> bool {
        match self {
            Self::MinCost
            | Self::MinGhg
            | Self::MinGrid
            | Self::MinImport
            | Self::MaxRevenue
            | Self::Custom => true,
            Self::Opportunistic => false,
        }
    }
}

impl Serialize for PlannerObjective {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str((*self).as_str())
    }
}

impl<'de> Deserialize<'de> for PlannerObjective {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        const WIRE: [&str; PlannerObjective::ALL.len()] = {
            let mut wire = [""; PlannerObjective::ALL.len()];
            let mut i = 0;
            while i < wire.len() {
                wire[i] = PlannerObjective::ALL[i].as_str();
                i += 1;
            }
            wire
        };
        let value = String::deserialize(deserializer)?;
        Self::ALL
            .into_iter()
            .find(|o| o.as_str() == value)
            .ok_or_else(|| serde::de::Error::unknown_variant(&value, &WIRE))
    }
}

#[cfg(test)]
mod tests {
    /// R-133: the generated `PlannerObjective.ts` union is the wire's own spelling.
    #[test]
    fn planner_objective_ts_spelling_is_the_wire_spelling() {
        use super::PlannerObjective::{self, *};
        let ts = <PlannerObjective as ts_rs::TS>::inline(&ts_rs::Config::default());
        for objective in PlannerObjective::ALL {
            let wire = serde_json::to_string(&objective).unwrap();
            assert!(ts.contains(&wire), "{wire} missing from the TS union {ts}");
        }
        assert_eq!(
            ts.matches('|').count() + 1,
            PlannerObjective::ALL.len(),
            "ALL must list every variant: {ts}"
        );
        let _ = (
            MinCost,
            MinGhg,
            MinGrid,
            MinImport,
            MaxRevenue,
            Custom,
            Opportunistic,
        );
    }

    /// Every objective reads back from its own wire spelling, and the deserializer's list of
    /// expected values (its error message) is that same spelling.
    #[test]
    fn planner_objective_round_trips_through_its_wire_spelling() {
        use super::PlannerObjective;
        for objective in PlannerObjective::ALL {
            let wire = serde_json::to_string(&objective).unwrap();
            let back: PlannerObjective = serde_json::from_str(&wire).unwrap();
            assert_eq!(back, objective, "{wire}");
        }
        let err = serde_json::from_str::<PlannerObjective>("\"nope\"").unwrap_err();
        for objective in PlannerObjective::ALL {
            assert!(err.to_string().contains(objective.as_str()), "{err}");
        }
        assert_eq!(
            serde_json::from_str::<PlannerObjective>("\"opportunistic\"").unwrap(),
            PlannerObjective::Opportunistic
        );
    }

    /// Only the opportunistic objective dispatches without the plan's allocations.
    #[test]
    fn only_the_opportunistic_objective_dispatches_without_the_plan() {
        use super::PlannerObjective;
        for objective in PlannerObjective::ALL {
            assert_eq!(
                objective.dispatches_from_plan(),
                objective != PlannerObjective::Opportunistic,
                "{objective:?}"
            );
        }
    }

    use super::*;

    #[test]
    fn test_planner_params_default_has_single_zone() {
        let p = PlannerParams::default();
        assert_eq!(p.plan_zones.len(), 1);
        assert_eq!(p.plan_zones[0].step_s, 600);
        assert_eq!(p.plan_zones[0].slots, 288);
    }
}

/// GB-54 — when the next periodic replan is due.
///
/// Two properties, both of which the previous `sleep(replan_interval_s)` after
/// each cycle lacked:
///
/// 1. **The period is the interval, not the interval plus the solve.** Sleeping
///    *after* a cycle makes a VEN's real period `replan_interval_s + solve_time`,
///    so a VEN whose solve takes 34 s runs on ~334 s. Measured on ven-17:
///    completions 329 s, 376 s and 339 s apart against a nominal 300 s. Different
///    VENs therefore drift at different rates, wander into each other, and — once
///    collided, because collided VENs are all slowed equally and keep their
///    offset — stay collided. On a 4-core host with 17 VENs that burst is what
///    produces `TimeLimit` terminations, not model difficulty: fleet solver
///    wall-time is only ~17 % of the host's core-seconds, yet six solves once
///    landed inside one 90 s window. Anchoring to a grid of absolute time keeps
///    the period at exactly `replan_interval_s` however long a cycle takes.
///
/// 2. **A per-VEN phase, so the grid does not put everyone in lockstep.** A
///    shared absolute grid alone would be strictly worse than the status quo —
///    every VEN would fire on the same instant. `replan_phase_offset_s` spreads
///    them, and being derived from the VEN's name rather than from start-up time
///    is the whole point: a restart must not re-align the fleet. Recreating eight
///    containers in a tight loop is exactly how GB-54 was found.
///
/// A cycle that overruns a whole interval **skips** to the next grid point rather
/// than firing immediately: a VEN that is already too slow is the last one that
/// should be asked to replan back-to-back.
pub fn next_replan_at(
    now: chrono::DateTime<chrono::Utc>,
    replan_interval_s: u64,
    replan_phase_offset_s: u64,
) -> chrono::DateTime<chrono::Utc> {
    let interval = replan_interval_s.max(1) as i64;
    let offset = (replan_phase_offset_s as i64).rem_euclid(interval);
    let now_s = now.timestamp();
    // Grid points are `k * interval + offset`; take the first strictly after now
    // so a cycle finishing exactly on a grid point waits a full interval rather
    // than re-firing instantly.
    let k = (now_s - offset).div_euclid(interval) + 1;
    chrono::DateTime::from_timestamp(k * interval + offset, 0).unwrap_or(now)
}

/// GB-54 — this VEN's stable phase within the replan grid, in seconds.
///
/// Derived from the VEN's name with FNV-1a so it is identical on every start of
/// every build: an offset that moved on restart would re-shuffle the fleet
/// exactly when a deploy has just restarted all of it. FNV is spelled out rather
/// than taken from `DefaultHasher`, whose values Rust does not promise to keep
/// stable across versions.
pub fn replan_phase_offset_s(ven_name: &str, replan_interval_s: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in ven_name.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h % replan_interval_s.max(1)
}

/// GB-55 — how long to hold a `RateChange`-triggered replan before running it.
///
/// A VTN rate update reaches the whole fleet at once: ven-17 and ven-19 were
/// observed waking at the same centisecond (2026-10-02T04:18:56.86) on one
/// broadcast. Hard triggers deliberately bypass the periodic grid GB-54 installed,
/// so the grid does nothing for them and 20 VENs solve simultaneously on a host
/// with 4 cores. Spreading the *reaction* is what the grid does for periodic
/// replans, done per-event instead of per-VEN.
///
/// `draw` is a uniform sample in `[0, 1)`, passed in rather than drawn here so the
/// mapping is a pure function the tests can pin at both ends of the range (the
/// project's `determinism` rule, applied to randomness rather than to the clock).
///
/// The delay is `base_s` scaled by a symmetric jitter of `jitter_pct` percent:
/// `base_s * (1 + (2*draw - 1) * jitter_pct/100)`, floored at zero. So
/// `jitter_pct = 100` spreads uniformly over `[0, 2*base_s]` and reaches zero,
/// which matters — a fleet-wide fixed delay would move the collision rather than
/// break it up, and some VENs should still react at once.
///
/// `base_s = 0` disables the feature and is **not** the shipped default; see
/// `PlannerParams::default` for why 30 s / 100 %.
///
/// The base is capped at `replan_interval_s / 2`, so the hold can never outlive the
/// periodic replan that would make it redundant.
///
/// Only `RateChange` is delayed. `Alert` and `CapacityChange` are safety and
/// contractual limits whose whole value is reacting now, and `UserRequest` is
/// someone waiting at a UI.
pub fn rate_change_delay_s(base_s: u64, jitter_pct: f64, replan_interval_s: u64, draw: f64) -> u64 {
    if base_s == 0 {
        return 0;
    }
    // A hold at or beyond the replan interval is self-defeating: the periodic grid
    // fires first, the rate change is picked up by a Periodic cycle, and the held
    // RateChange replan is redundant. Clamped here rather than rejected in
    // `validate.rs` because the operator usually did not choose this number - they
    // inherited a default sized for production's 300 s interval, and a profile with
    // a short interval (the test fixtures run 20 s) should not be *invalid* for
    // that. Making the bound structural also means it cannot be forgotten.
    let base_s = base_s.min((replan_interval_s / 2).max(1));
    let spread = jitter_pct.max(0.0) / 100.0;
    let factor = 1.0 + (2.0 * draw.clamp(0.0, 1.0) - 1.0) * spread;
    (base_s as f64 * factor.max(0.0)).round() as u64
}

#[cfg(test)]
mod rate_change_delay_tests {
    use super::rate_change_delay_s;

    #[test]
    fn a_zero_base_disables_the_delay_whatever_the_jitter() {
        for draw in [0.0, 0.5, 0.999] {
            assert_eq!(rate_change_delay_s(0, 100.0, 300, draw), 0);
        }
    }

    #[test]
    fn zero_jitter_is_a_fixed_delay() {
        for draw in [0.0, 0.5, 0.999] {
            assert_eq!(rate_change_delay_s(30, 0.0, 300, draw), 30);
        }
    }

    #[test]
    fn full_jitter_spans_zero_to_twice_the_base() {
        // The shipped default's shape: 30 s at 100 % must reach 0 and ~60.
        assert_eq!(rate_change_delay_s(30, 100.0, 300, 0.0), 0);
        assert_eq!(rate_change_delay_s(30, 100.0, 300, 0.5), 30);
        assert_eq!(rate_change_delay_s(30, 100.0, 300, 1.0), 60);
    }

    #[test]
    fn the_delay_is_monotone_in_the_draw_and_stays_in_range() {
        let mut prev = 0;
        for i in 0..=20 {
            let d = rate_change_delay_s(30, 50.0, 300, i as f64 / 20.0);
            assert!(d >= prev, "must not go backwards: {d} after {prev}");
            assert!((15..=45).contains(&d), "50 % jitter on 30 s gave {d}");
            prev = d;
        }
    }

    #[test]
    fn jitter_over_100_percent_cannot_produce_a_negative_delay() {
        // 200 % would mathematically give -30 s at draw 0; the floor catches it
        // rather than wrapping the u64 cast into something enormous.
        assert_eq!(rate_change_delay_s(30, 200.0, 300, 0.0), 0);
        assert_eq!(rate_change_delay_s(30, 200.0, 300, 1.0), 90);
    }

    #[test]
    fn a_negative_jitter_is_treated_as_none_not_as_a_reversed_range() {
        assert_eq!(rate_change_delay_s(30, -50.0, 300, 0.0), 30);
    }

    /// The default base (30 s) is sized for production's 300 s replan interval, but
    /// the test profiles run a 20 s interval, where a 30 s hold would be overtaken
    /// by the periodic replan that makes it pointless. The cap keeps those profiles
    /// *valid* — the operator inherited the 30 from a default rather than choosing
    /// it, so rejecting the profile would punish them for not overriding something
    /// they never set. This started as a `validate.rs` error that failed three
    /// shipped-profile validation tests, which were right and the rule was wrong.
    #[test]
    fn the_hold_is_capped_at_half_the_replan_interval() {
        // 20 s interval: the 30 s default is capped to 10 s, so full jitter spans
        // [0, 20] and the hold can never outlive the cycle that supersedes it.
        assert_eq!(rate_change_delay_s(30, 0.0, 20, 0.5), 10);
        assert_eq!(rate_change_delay_s(30, 100.0, 20, 1.0), 20);
        for i in 0..=10 {
            let d = rate_change_delay_s(30, 100.0, 20, i as f64 / 10.0);
            assert!(d <= 20, "hold {d} exceeds the 20 s replan interval");
        }
        // Production's 300 s interval leaves the default untouched.
        assert_eq!(rate_change_delay_s(30, 0.0, 300, 0.5), 30);
        // A degenerate interval must not produce a zero-width cap or a panic.
        assert_eq!(rate_change_delay_s(30, 0.0, 1, 0.5), 1);
        assert_eq!(rate_change_delay_s(30, 0.0, 0, 0.5), 1);
    }
}

#[cfg(test)]
mod replan_schedule_tests {
    use super::*;
    use chrono::{DateTime, TimeZone, Utc};

    fn at(epoch_s: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(epoch_s, 0).unwrap()
    }

    const INTERVAL: i64 = 300;
    const OFFSET: i64 = 47;

    /// A point on this VEN's replan grid, `k` steps from the epoch.
    ///
    /// These tests state their expectations through this helper rather than
    /// through hand-written epoch constants. The first version of them did the
    /// arithmetic by hand and encoded a false premise — that 1_000_000 lies on a
    /// 300 s grid, when 1_000_000 / 300 = 3333.33 — so four of them failed
    /// against a `next_replan_at` that was answering correctly. The properties
    /// asserted below are unchanged; only the way the expected instants are
    /// derived is, so that the test cannot disagree with the grid it is checking.
    fn grid(k: i64) -> i64 {
        k * INTERVAL + OFFSET
    }

    /// Is this instant on the grid at all?
    fn on_grid(epoch_s: i64) -> bool {
        (epoch_s - OFFSET).rem_euclid(INTERVAL) == 0
    }

    #[test]
    fn next_replan_at_lands_on_the_grid_point_for_this_vens_phase() {
        // From anywhere strictly inside a step, the answer is that step's end:
        // on the grid, in the future, and at most one interval away.
        for probe in [grid(3333) + 1, grid(3333) + 150, grid(3333) + INTERVAL - 1] {
            let next = next_replan_at(at(probe), INTERVAL as u64, OFFSET as u64).timestamp();
            assert!(on_grid(next), "{next} is not on the grid");
            assert!(next > probe, "{next} must be after {probe}");
            assert!(
                next - probe <= INTERVAL,
                "{next} is more than one interval after {probe}"
            );
            assert_eq!(next, grid(3334), "the next grid point after {probe}");
        }
    }

    #[test]
    fn next_replan_at_keeps_the_period_at_the_interval_however_long_a_cycle_took() {
        // The drift GB-54 is about: whatever a cycle that woke on a grid point
        // spends solving, the next replan is one interval after it WOKE, not one
        // interval after it finished. Checked across a range of solve durations
        // precisely because the old flat sleep was correct only at 0.
        let woke = grid(3334);
        for solve_s in [0, 1, 34, INTERVAL - 1] {
            let next =
                next_replan_at(at(woke + solve_s), INTERVAL as u64, OFFSET as u64).timestamp();
            assert_eq!(
                next - woke,
                INTERVAL,
                "a {solve_s}s solve must not stretch the period"
            );
        }
    }

    #[test]
    fn next_replan_at_skips_rather_than_catches_up_after_an_overrun() {
        // A cycle that ate more than a whole interval gets the NEXT grid point,
        // not an immediate re-fire — the slowest VEN is the last one that should
        // be asked to solve back-to-back.
        let woke = grid(3334);
        let finished = woke + 700; // 2.33 intervals
        let next = next_replan_at(at(finished), INTERVAL as u64, OFFSET as u64).timestamp();
        assert!(
            next > finished,
            "must be in the future, not a catch-up burst"
        );
        assert!(
            next - finished <= INTERVAL,
            "must not idle past one interval"
        );
        assert_eq!(
            next,
            grid(3337),
            "the next grid point, skipping the missed ones"
        );
    }

    #[test]
    fn next_replan_at_on_an_exact_grid_point_waits_a_full_interval() {
        let point = grid(3334);
        assert_eq!(
            next_replan_at(at(point), INTERVAL as u64, OFFSET as u64).timestamp(),
            point + INTERVAL,
            "landing exactly on a grid point must not re-fire instantly"
        );
    }

    #[test]
    fn replan_phase_offset_is_stable_for_a_name_and_inside_the_interval() {
        for name in ["ven-1", "ven-19", "ven-20"] {
            let a = replan_phase_offset_s(name, 300);
            assert_eq!(a, replan_phase_offset_s(name, 300), "{name} must not move");
            assert!(a < 300, "{name} offset {a} must be inside the interval");
        }
    }

    #[test]
    fn replan_phase_offset_spreads_the_fleet_across_the_interval() {
        // The property that matters: 20 VENs must not cluster. With 20 names in a
        // 300 s grid, require them to occupy at least 4 of 6 fifty-second buckets
        // — a weak bound that a constant or near-constant hash would fail.
        let mut buckets = [0_usize; 6];
        for i in 1..=20 {
            buckets[(replan_phase_offset_s(&format!("ven-{i}"), 300) / 50) as usize] += 1;
        }
        let used = buckets.iter().filter(|&&c| c > 0).count();
        assert!(
            used >= 4,
            "offsets cluster into {used} of 6 buckets: {buckets:?}"
        );
    }

    #[test]
    fn a_zero_interval_cannot_panic_or_divide_by_zero() {
        // Defensive: validate.rs rejects 0, but these are pure functions that
        // must not be a panic site if that ever changes.
        assert_eq!(replan_phase_offset_s("ven-1", 0), 0);
        assert!(next_replan_at(at(1_000_000), 0, 0).timestamp() > 1_000_000);
    }
}
