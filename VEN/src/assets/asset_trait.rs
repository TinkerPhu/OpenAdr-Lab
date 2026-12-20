use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};

use super::capability_traits::{MilpParticipant, RequestResolvable, Thermostat, TickOverridable};
use super::{AssetCapability, AssetFlexibilityFloor, AssetState, ControlDescriptor, KeyFeature};
use crate::assets::{HistoryPoint, LoadWindowStats};
use crate::entities::asset::{
    AssetHistoryView, AssetKind, ComfortRate, CompletionPolicy, EmergencyWhatIfs,
};
use crate::entities::capacity_curve::{CommitmentDirection, LimitTier};
use crate::entities::comfort::EnergyBand;
use crate::entities::comfort_spend::ComfortFillSpan;
use crate::entities::device_session::EvSession;
use crate::entities::ev_usage::EvUsageSimState;

pub use super::max_power::{Trajectory, TrajectoryPoint};

/// Full Asset trait. Combines the physics interface (Phase A) with the identity and
/// history interface (Phase B/C) needed for `&dyn Asset` trait objects.
///
/// Physics types (`Battery`, `EvCharger`, etc.) implement only `step()` and `capability()`.
/// They inherit the three identity/history methods with panicking defaults — those methods
/// must only be called via `AssetHandle`, which properly implements them.
pub trait Asset: Send + Sync {
    // ── Identity / observability (Phase B/C) ──────────────────────────────────

    /// Unique asset identifier (e.g. "battery", "ev", "grid").
    /// Default panics — call via `AssetHandle`, not a bare physics type.
    fn id(&self) -> &str {
        unimplemented!("Asset::id() must be called via AssetHandle, not a bare physics type")
    }

    /// Current live state snapshot. Positive = import from grid, negative = export.
    /// Default panics — call via `AssetHandle`, not a bare physics type.
    fn current_state(&self) -> AssetState {
        unimplemented!(
            "Asset::current_state() must be called via AssetHandle, not a bare physics type"
        )
    }

    /// Slice of this asset's own ring buffer over [now − window, now].
    /// Default panics — call via `AssetHandle`, not a bare physics type.
    fn history(&self, _window: Duration, _now: DateTime<Utc>) -> Vec<HistoryPoint> {
        unimplemented!("Asset::history() must be called via AssetHandle, not a bare physics type")
    }

    // ── Physics primitives (Phase A) ──────────────────────────────────────────

    /// Pure physics step. Returns (new_state, actual_power_kw).
    /// actual_power_kw may differ from setpoint_kw (e.g. SoC ceiling clamps charge rate).
    /// Sign convention: positive = import/charge, negative = export/discharge.
    fn step(&self, state: &AssetState, setpoint_kw: f64, dt: Duration) -> (AssetState, f64);

    /// Point-in-time feasible power range given current state.
    fn capability(&self, state: &AssetState) -> AssetCapability;

    /// Lowest magnitude the asset could still be forced to right now — see
    /// `AssetFlexibilityFloor`'s doc comment. No default: every asset type must
    /// state its own answer explicitly rather than silently inherit a wrong one.
    fn flexibility_floor(&self, state: &AssetState) -> AssetFlexibilityFloor;

    /// The asset's own short list of key features for display (installed peak power,
    /// battery capacity, typical load, ...). Labels and values are the asset's to declare:
    /// no caller branches on the asset kind to build them. Default empty: an asset with
    /// nothing worth stating shows nothing.
    fn key_features(&self, _state: &AssetState) -> Vec<KeyFeature> {
        Vec::new()
    }

    /// Whether a user may still cancel what this asset is doing. Default yes; a shiftable
    /// load that has started is physically non-interruptible, so it says no.
    fn is_cancellable(&self, _state: &AssetState) -> bool {
        true
    }

    /// Whether this asset instance is done and should be dropped from
    /// `SimState`'s dynamic roster (`shiftable-load-as-asset` design.md D3a).
    /// Default `false`: every boot-fixed asset kind (Battery/EvCharger/
    /// Heater/PvInverter/BaseLoad) lives for the sim's whole lifetime and is
    /// never removed this way. `ShiftableLoadAsset` overrides this to report
    /// `true` once its run has completed, letting `SimState::tick()`'s
    /// generic post-step pass remove it with no per-kind branching.
    fn is_removable(&self, _state: &AssetState) -> bool {
        false
    }

    /// The constant setpoint representing "go all-in on `direction`" under
    /// `tier` (`asset-max-power-primitive` D1) — e.g. charge/discharge at
    /// max rate, curtail PV to zero, turn a heater off. Default body is
    /// exactly `capability()`'s ceiling for `direction`, correct for every
    /// continuous/reservoir asset kind (Battery/EvCharger/Heater/PvInverter/
    /// BaseLoad) without a per-type override — this is what fixes PV's
    /// Import extreme and Heater's Export extreme by construction, since
    /// both already report the correct `0.0` ceiling via `capability()`.
    /// `tier` beyond `Physical` only has distinct effect for kinds that
    /// override this (today: `PvInverter` — see design.md D2's honest-scope
    /// table). `ShiftableLoadAsset` cannot answer with a single constant
    /// (its extreme is a start-time placement, not a power level) — see
    /// `max_effort_schedule`.
    fn max_effort_setpoint(
        &self,
        state: &AssetState,
        direction: CommitmentDirection,
        _tier: LimitTier,
    ) -> f64 {
        let cap = self.capability(state);
        match direction {
            CommitmentDirection::Import => cap.max_import_kw,
            CommitmentDirection::Export => cap.max_export_kw,
        }
    }

    /// The setpoint schedule representing a sustained `direction` commitment
    /// held from `t1` to `t_end`, for `Asset::simulate_forward`
    /// (`asset-max-power-primitive` D3). Default body calls through
    /// `max_effort_setpoint` (not reimplementing it) for the constant
    /// commitment value, but does **not** hand `simulate_forward` a flat
    /// two-point schedule: `step()` reports its `actual_power_kw` for
    /// whatever `dt` it's given without checking for exhaustion *within*
    /// that step (confirmed against `Battery::step_inner` — a single
    /// multi-hour `dt` past the SoC ceiling still reports the full
    /// pre-clamp rate as "actual" for the whole window, only the resulting
    /// SoC clamps). A single coarse step across a window that exhausts
    /// partway through would silently over-report both power and energy.
    /// So this builds a fine-grained schedule (60 s resolution, one live tick
    /// per step) holding the same constant setpoint throughout — small enough
    /// steps for `step()`'s own per-tick clamping to correctly detect
    /// exhaustion and drop to `0` partway through.
    fn max_effort_schedule(
        &self,
        state: &AssetState,
        direction: CommitmentDirection,
        tier: LimitTier,
        t1: DateTime<Utc>,
        t_end: DateTime<Utc>,
    ) -> Vec<(DateTime<Utc>, f64)> {
        let setpoint = self.max_effort_setpoint(state, direction, tier);
        minute_schedule(t1, t_end, |_| setpoint)
    }

    /// The power this asset will draw/produce regardless of its commanded
    /// setpoint (e.g. a heater's thermostat forcing emergency heat or a
    /// safety cutoff), or `None` while it follows its setpoint. Controllers
    /// read this (via `AssetSnapshot::forced_power_kw`) instead of
    /// re-deriving the asset's own override rules.
    fn forced_power_kw(&self, _state: &AssetState) -> Option<f64> {
        None
    }

    // ── AssetConfig-scoped methods (Spec A D4) ──────────────────────────────
    //
    // "Universal" per D4's audit means universal across `AssetConfig`'s 5
    // variants specifically (all dispatched via the delegate_asset! macros
    // today, no `_ =>` fallback) — NOT universal across every `Asset`
    // implementor. These get panicking defaults, same contract as
    // `id`/`current_state`/`history` above: real physics types override them.

    /// The setpoint a dispatcher should hold this asset at absent any explicit
    /// command (e.g. battery/EV/heater hold at 0.0 — dispatcher-controlled).
    fn default_setpoint(&self) -> f64 {
        unimplemented!("Asset::default_setpoint() only applies to AssetConfig-backed asset kinds")
    }

    /// Whether the setpoint is a quantity this asset has: `false` for one whose power does not
    /// follow a setpoint at all (PV), whose internal `default_setpoint` is then only the "no
    /// generation limit" default of its forecast. Snapshots and fleet telemetry publish the
    /// setpoint of an asset that has one and leave the field out for one that has none (R-153).
    fn publishes_setpoint(&self) -> bool {
        true
    }

    /// This asset's runtime-controllable parameters, for `GET /sim/schema`.
    fn control_schema(&self) -> Vec<ControlDescriptor> {
        unimplemented!("Asset::control_schema() only applies to AssetConfig-backed asset kinds")
    }

    /// Apply user-edited config values (e.g. from the sim-inject UI).
    fn update_config(&mut self, _values: HashMap<String, f64>) {
        unimplemented!("Asset::update_config() only applies to AssetConfig-backed asset kinds")
    }

    /// MILP comfort-curve default (fill vs. max marginal price/CO2), used when
    /// no user-set comfort curve exists for this asset's session.
    fn default_comfort_rates(&self) -> Vec<ComfortRate> {
        unimplemented!(
            "Asset::default_comfort_rates() only applies to AssetConfig-backed asset kinds"
        )
    }

    /// The energy this asset would price by `rates`, from its current state to its limit, as
    /// bands (kWh, €/kWh): what the comfort-curve card sums into a curve's maximum cost. `None`
    /// (the default) for an asset that does not price energy by a comfort curve.
    fn comfort_bands(
        &self,
        _state: &AssetState,
        _rates: &[ComfortRate],
    ) -> Option<Vec<EnergyBand>> {
        None
    }

    /// Where this asset's priced energy starts and stops, and what a unit of fill is worth in
    /// kWh: what turns a cumulative spend into marginal bids. `None` (the default) for an asset
    /// that does not price energy by a comfort curve.
    fn comfort_fill_span(&self, _state: &AssetState) -> Option<ComfortFillSpan> {
        None
    }

    /// What happens once this asset's MILP objective is satisfied (stop vs.
    /// keep optimizing opportunistically).
    fn default_completion_policy(&self) -> CompletionPolicy {
        unimplemented!(
            "Asset::default_completion_policy() only applies to AssetConfig-backed asset kinds"
        )
    }

    /// Comfort bid applied past a missed deadline, if any.
    fn default_post_deadline_comfort_bid(&self) -> Option<f64> {
        unimplemented!(
            "Asset::default_post_deadline_comfort_bid() only applies to AssetConfig-backed asset kinds"
        )
    }

    /// This state's config-relevant values, keyed for the generic sim-inject/
    /// diagnostics UI (e.g. `{"soc": 0.6, "capacity_kwh": 10.0}`).
    fn state_values(&self, _state: &AssetState) -> HashMap<String, f64> {
        unimplemented!("Asset::state_values() only applies to AssetConfig-backed asset kinds")
    }

    /// Whether this asset keeps a summary of its trailing window of recorded power, so the
    /// window task reads its history. Only the base load does, to show.
    fn learns_observed_window(&self) -> bool {
        false
    }

    /// Receive the summary of this asset's trailing window of recorded power (`None` while the
    /// history holds no record). Default: ignore it.
    fn set_observed_window(&mut self, _window: Option<LoadWindowStats>) {}

    /// The simulated-origin charge sessions this asset's configured usage schedule predicts in
    /// `[now, now + window]` (one per trip), for the session queue. Empty for every asset
    /// without a plan-ahead schedule. Only the EV has one.
    fn planned_usage_sessions(
        &self,
        _asset_id: &str,
        _now: DateTime<Utc>,
        _window: Duration,
    ) -> Vec<EvSession> {
        Vec::new()
    }

    /// This asset's configured usage schedule as the diagnostics surface shows it
    /// (`GET /ev-usage-sim`), or `None` if it has none. Only the EV has one.
    fn usage_schedule_view(&self, _now: DateTime<Utc>) -> Option<EvUsageSimState> {
        None
    }

    /// The asset's own answers to the arbiter's emergency-mode what-ifs, or `None` if it has none.
    /// Only the heater does: its thermostat rule under Normal and under Absorb.
    fn emergency_what_ifs(&self, _state: &AssetState) -> Option<EmergencyWhatIfs> {
        None
    }

    /// Where this asset stands in claiming PV surplus without look-ahead (lower first), or
    /// `None` if it never takes surplus or covers import (PV, base load). The same constant
    /// the kind's MILP context returns, so live dispatch and plan attribution share one order.
    fn surplus_claim_rank(&self) -> Option<u8>;

    /// Seconds this asset needs at full effort to reach the target it currently holds, or
    /// `None` if it cannot say (heater: needs its thermal model) or has nothing to reach (EV
    /// not plugged in). The one place energy becomes time, so the arbiter's latest start
    /// (`opportunistic::request_regime`) converts nothing itself.
    fn full_effort_time_to_target_s(&self, _state: &AssetState) -> Option<f64> {
        None
    }

    /// Electric-equivalent energy \[kWh\] this asset owes and has not delivered right now: a level
    /// (what is missing), not an event stream. `None` when it declares none (a battery's minimum
    /// state of charge is a limit it holds itself, so it never misses it). The fleet report adds
    /// the increases of this level between stored samples, so a departure, a comfort breach and a
    /// missed deadline are counted the same way (openspec `fleet-service-level` D1-D3). Not the
    /// planner's plan-time warnings, which predict.
    fn unserved_energy_kwh(&self, _state: &AssetState) -> Option<f64> {
        None
    }

    /// Electric-equivalent energy \[kWh\] held in this asset's store, against a reference of the
    /// asset's own choosing (the fleet report takes a difference, so the reference cancels).
    /// `None` when it has no store.
    fn stored_energy_kwh(&self, _state: &AssetState) -> Option<f64> {
        None
    }

    /// How this asset is served when it holds no request, or `None` to leave it to the surplus
    /// pass. Only the EV answers: a plugged-in EV below its target is an implicit ASAP request.
    fn dispatch_without_request(
        &self,
        _state: &AssetState,
    ) -> Option<crate::entities::design_vocabulary::NonPlanningDispatch> {
        None
    }

    /// The lever this asset offers the deviation arbiter, or `None` if it offers none.
    fn arbiter_lever(&self) -> Option<crate::entities::asset::ArbiterLever> {
        None
    }

    /// The asset's AC output ceiling [kW], or `None` if it has none. Only the PV inverter does;
    /// comms-loss curtailment is a percentage of it.
    fn ac_ceiling_kw(&self) -> Option<f64> {
        None
    }

    /// What a user request against this asset becomes, or `None` if it takes none. Request
    /// routing asks this instead of matching asset ids (R-128).
    fn request_kind(&self) -> Option<crate::entities::asset_params::RequestKind> {
        None
    }

    /// Lifecycle/embodied carbon of the energy this asset generates [gCO2eq/kWh], or `None`
    /// if it generates none. Only the PV inverter does (BL-17); the ledger reads it from the
    /// snapshot instead of deciding by asset id which asset that is (R-128).
    fn embodied_co2_g_kwh(&self) -> Option<f64> {
        None
    }

    /// What this asset tells the history recorder about itself at this state, typed — the
    /// recorder must not read `state_values()` keys or decode them. Default: nothing to
    /// report (base load, grid, shiftable load).
    fn history_view(&self, _state: &AssetState) -> AssetHistoryView {
        AssetHistoryView::default()
    }

    /// Check user-supplied values (for `reset` or `update_config`) against this asset's own
    /// limits before they are applied; the first broken limit is refused with the asset's own
    /// message. Default: accept - an asset with no limits to state keeps its current behaviour.
    fn validate_values(
        &self,
        _asset_id: &str,
        _values: &HashMap<String, f64>,
    ) -> Result<(), crate::entities::DomainError> {
        Ok(())
    }

    /// Overwrite mutable state fields from user-supplied key/value pairs (the
    /// inverse of `state_values`, for the sim-inject UI).
    fn reset(&self, _state: &mut AssetState, _values: HashMap<String, f64>) {
        unimplemented!("Asset::reset() only applies to AssetConfig-backed asset kinds")
    }

    /// The energy this asset stores when full [kWh], if it stores energy (battery, EV) — the
    /// weight of its state of charge in a site-wide one.
    fn storage_capacity_kwh(&self) -> Option<f64> {
        None
    }

    /// This asset's kind (`AssetKind`), declared by the asset — the one answer to "what type of
    /// asset is this", whatever its id. Required: every asset knows what it is.
    fn kind(&self) -> AssetKind;

    /// Whether this asset's future state follows from what it is told to do.
    ///
    /// False for an asset whose state is driven from outside — PV's output
    /// tracks irradiance, so walking it forward through a dispatch schedule
    /// produces a number that means nothing. Such an asset's "state later" is
    /// its state now; its future comes from `max_effort_schedule` instead.
    ///
    /// A trait question rather than `cfg.kind() == AssetKind::Pv` at the one
    /// call site that cares: whether simulating an asset forward is
    /// meaningful is a fact about the asset, and the next exogenous asset
    /// kind should not need that call site to be edited
    /// (`declare-dont-branch`).
    fn state_follows_dispatch(&self) -> bool {
        true
    }

    /// Whether the planner may pin this asset's near-term dispatch to the
    /// current plan (`services::planning::build_heater_anchor`). Only the
    /// heater has an anchor today; the call site used to ask
    /// whether the asset was the heater.
    fn accepts_dispatch_anchor(&self) -> bool {
        false
    }

    /// Recover this asset's concrete type from a `&dyn Asset`/`Box<dyn Asset>`
    /// — for the handful of call sites that need one specific asset kind
    /// (e.g. a PV-only sim-inject handler), not a generic `Asset` operation.
    /// Deliberately narrow: prefer a real trait method for anything more
    /// than a one-off, narrowly-scoped need.
    ///
    /// No default body: `self` inside a default method is `Self`-generic and
    /// unsized from the trait's own point of view, so coercing it to
    /// `&dyn Any` would require a `Self: Sized` bound — which would make this
    /// method uncallable through `dyn Asset` at all, defeating the purpose.
    /// Each concrete type's `impl Asset` provides the one-line body instead
    /// (trivially `self`, since every type is already `Sized`).
    fn as_any(&self) -> &dyn std::any::Any;

    /// Mutable counterpart of `as_any` — see its doc comment.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;

    /// Clone this asset into a new heap-allocated trait object. Needed
    /// because `SimState` (which owns `Vec<Box<dyn Asset>>`) derives `Clone`
    /// (for `clone_sim_snapshot`'s cheap-copy-then-release-the-lock
    /// pattern), but `Clone::clone(&self) -> Self` itself isn't object-safe
    /// — `Self` is erased by the time you're holding `&dyn Asset`. Each
    /// concrete type's one-line body (`Box::new(self.clone())`) just reuses
    /// its own `#[derive(Clone)]`; `Box<dyn Asset>`'s `Clone` impl (below)
    /// calls through this.
    fn clone_box(&self) -> Box<dyn Asset>;

    // ── Optional capabilities (Spec A D4) ───────────────────────────────────
    //
    // Unlike the universal methods above, these three have a safe, meaningful
    // default: `None`, "this asset kind doesn't do that." Each is implemented
    // only by the asset kinds D4's audit found already have real (non-`_ =>
    // None`) behavior for it. A type simply doesn't implement the trait if it
    // has no such capability, rather than implementing a stub that returns
    // `None` — see design.md Decision D4's rationale.

    /// This asset's MILP planning context, if it participates in MILP
    /// scheduling at all (Battery/EV/Heater today; PV/BaseLoad do not).
    fn as_milp_participant(&self) -> Option<&dyn MilpParticipant> {
        None
    }

    /// Whether a user can issue a direct request against this asset (target
    /// SoC, surplus absorption) — storage-shaped assets only (Battery/EV
    /// today).
    fn as_request_resolvable(&self) -> Option<&dyn RequestResolvable> {
        None
    }

    /// Whether this asset has thermostat-shaped behavior (Heater only today).
    fn as_thermostat(&self) -> Option<&dyn Thermostat> {
        None
    }

    /// Whether this asset accepts tick-time environment/Behaviour-C overrides
    /// (irradiance, ambient temp, plugged-state, etc.) from `SimState::tick()`
    /// — Pv/Heater/BaseLoad/Ev today, not Battery (design.md Decision D5).
    /// `&mut self` (unlike the other three capability accessors) because
    /// every implementor mutates.
    fn as_tick_overridable(&mut self) -> Option<&mut dyn TickOverridable> {
        None
    }

    /// Project state forward over an explicit setpoint schedule (default impl).
    /// `setpoints` is a list of (slot_start, setpoint_kw) pairs in ascending time order.
    fn simulate_forward(
        &self,
        initial: &AssetState,
        setpoints: &[(DateTime<Utc>, f64)],
    ) -> Trajectory {
        let mut state = initial.clone();
        let mut points = Vec::new();
        for window in setpoints.windows(2) {
            let (ts, sp) = window[0];
            let dt = window[1].0 - ts;
            let (next, actual_kw) = self.step(&state, sp, dt);
            points.push(TrajectoryPoint {
                ts,
                power_kw: actual_kw,
                state: state.clone(),
            });
            state = next;
        }
        if let Some(&(ts, sp)) = setpoints.last() {
            let (_, actual_kw) = self.step(&state, sp, Duration::seconds(0));
            points.push(TrajectoryPoint {
                ts,
                power_kw: actual_kw,
                state,
            });
        }
        Trajectory { points }
    }
}

impl Clone for Box<dyn Asset> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// The one sampling of a commitment window for `Asset::simulate_forward`: `value_at` at `t1` and
/// every 60 s after it, then at `t_end` (the trait default `Asset::max_effort_schedule` says why
/// the steps are this fine). A zero-length window (`t_end <= t1`) is two points at `t1`.
pub(crate) fn minute_schedule(
    t1: DateTime<Utc>,
    t_end: DateTime<Utc>,
    value_at: impl Fn(DateTime<Utc>) -> f64,
) -> Vec<(DateTime<Utc>, f64)> {
    if t_end <= t1 {
        let v = value_at(t1);
        return vec![(t1, v), (t1, v)];
    }
    let mut schedule = Vec::new();
    let mut t = t1;
    while t < t_end {
        schedule.push((t, value_at(t)));
        t += Duration::seconds(60);
    }
    schedule.push((t_end, value_at(t_end)));
    schedule
}

#[cfg(test)]
mod handle_tests {
    use super::*;
    use crate::assets::battery::{Battery, BatteryState};
    use crate::assets::{AssetHandle, AssetHistoryBuffer};

    fn make_battery_state(soc_frac: f64, power_kw: f64) -> AssetState {
        AssetState::Battery(BatteryState {
            soc_frac,
            actual_power_kw: power_kw,
        })
    }

    fn make_battery_config(capacity_kwh: f64, max_kw: f64) -> Battery {
        Battery {
            capacity_kwh,
            max_charge_kw: max_kw,
            max_discharge_kw: max_kw,
            round_trip_efficiency: 1.0,
            min_soc_frac: 0.1,
        }
    }

    #[test]
    fn handle_id_returns_given_id() {
        let state = make_battery_state(0.5, 0.0);
        let config = make_battery_config(10.0, 5.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat-01",
            state: &state,
            history: &history,
        };
        assert_eq!(handle.id(), "bat-01");
    }

    #[test]
    fn handle_current_state_returns_state() {
        let state = make_battery_state(0.7, 2.0);
        let config = make_battery_config(10.0, 5.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &state,
            history: &history,
        };
        match handle.current_state() {
            AssetState::Battery(s) => {
                assert!((s.soc_frac - 0.7).abs() < 1e-9);
                assert!((s.actual_power_kw - 2.0).abs() < 1e-9);
            }
            _ => panic!("expected Battery state"),
        }
    }

    #[test]
    fn handle_history_delegates_to_buffer() {
        let state = make_battery_state(0.5, 0.0);
        let config = make_battery_config(10.0, 5.0);
        let mut history = AssetHistoryBuffer::new(3600);
        let now = Utc::now();
        history.push(HistoryPoint {
            ts: now,
            power_kw: 3.0,
            state: make_battery_state(0.5, 3.0),
        });
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &state,
            history: &history,
        };
        let hist = handle.history(Duration::seconds(60), now);
        assert_eq!(hist.len(), 1);
        assert!((hist[0].power_kw - 3.0).abs() < 1e-9);
    }

    #[test]
    fn handle_capability_delegates_to_config() {
        let state = make_battery_state(0.5, 0.0);
        let config = make_battery_config(10.0, 5.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &state,
            history: &history,
        };
        let cap = handle.capability(&state);
        // mid-SoC battery (soc=0.5, min_soc=0.1): can charge up to 5 kW and discharge up to 5 kW
        assert!((cap.max_import_kw - 5.0).abs() < 1e-9);
        assert!((cap.max_export_kw + 5.0).abs() < 1e-9); // -5.0
    }

    #[test]
    fn handle_step_delegates_to_config() {
        let state = make_battery_state(0.5, 0.0);
        let config = make_battery_config(10.0, 5.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &state,
            history: &history,
        };
        let (new_state, actual_kw) = handle.step(&state, 5.0, Duration::seconds(3600));
        // 1 hour at 5 kW on 10 kWh battery → SoC goes from 0.5 to 1.0 (full)
        match new_state {
            AssetState::Battery(s) => assert!((s.soc_frac - 1.0).abs() < 1e-6),
            _ => panic!("expected Battery state"),
        }
        assert!(actual_kw > 0.0);
    }

    fn soc_of(state: &AssetState) -> f64 {
        match state {
            AssetState::Battery(s) => s.soc_frac,
            other => panic!("expected Battery state, got {other:?}"),
        }
    }

    // ── Asset trait defaults: simulate_forward ──
    //
    // AssetHandle doesn't override these -- they're the trait's own default
    // implementations (real accumulation/projection logic used by lookahead
    // precompute), exercised here via a battery-backed handle rather than tested
    // in isolation, since they only make sense in terms of a concrete Asset.

    #[test]
    fn simulate_forward_reports_pre_step_state_paired_with_post_step_actual_power() {
        // capacity=10kWh, max_charge=5kW, RTE=1.0, min_soc=0.1, initial soc=0.2.
        // Three setpoints (two 1h windows + a trailing zero-duration point) at a
        // constant 3 kW charge -- deliberately picks a non-obvious contract: each
        // TrajectoryPoint pairs the state *before* its window's step with the
        // *actual* (possibly clamped) power achieved *during* that step, not the
        // state after. Getting this backwards would silently corrupt every lookahead
        // precompute consumer.
        let config = make_battery_config(10.0, 5.0);
        let t0 = Utc::now();
        let initial = make_battery_state(0.2, 0.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &initial,
            history: &history,
        };

        let setpoints = [
            (t0, 3.0),
            (t0 + Duration::hours(1), 3.0),
            (t0 + Duration::hours(2), 3.0),
        ];
        let traj = handle.simulate_forward(&initial, &setpoints);

        assert_eq!(traj.points.len(), 3);

        assert_eq!(traj.points[0].ts, t0);
        assert!((traj.points[0].power_kw - 3.0).abs() < 1e-9);
        assert!((soc_of(&traj.points[0].state) - 0.2).abs() < 1e-9); // pre-step SoC

        assert_eq!(traj.points[1].ts, t0 + Duration::hours(1));
        assert!((traj.points[1].power_kw - 3.0).abs() < 1e-9);
        assert!((soc_of(&traj.points[1].state) - 0.5).abs() < 1e-9); // 0.2 + 3kWh/10kWh

        assert_eq!(traj.points[2].ts, t0 + Duration::hours(2));
        assert!((soc_of(&traj.points[2].state) - 0.8).abs() < 1e-9); // 0.5 + 3kWh/10kWh
    }

    #[test]
    fn simulate_forward_reports_clamped_actual_power_not_the_requested_setpoint() {
        // Requesting 20 kW on a battery whose max_charge_kw is 5.0 must show up in
        // the trajectory as the clamped 5.0, not the raw (infeasible) request --
        // this is the whole reason simulate_forward reports "actual", not "requested".
        let config = make_battery_config(10.0, 5.0);
        let t0 = Utc::now();
        let initial = make_battery_state(0.2, 0.0);
        let history = AssetHistoryBuffer::new(3600);
        let handle = AssetHandle {
            config: &config,
            id: "bat",
            state: &initial,
            history: &history,
        };

        let setpoints = [(t0, 20.0), (t0 + Duration::hours(1), 20.0)];
        let traj = handle.simulate_forward(&initial, &setpoints);

        assert_eq!(traj.points.len(), 2);
        assert!(
            (traj.points[0].power_kw - 5.0).abs() < 1e-9,
            "power must be clamped to max_charge_kw, got {}",
            traj.points[0].power_kw
        );
    }
}
