use super::grid::GridConfig;
use super::heuristics::HeuristicsConfig;
use super::polling::PollConfig;
use super::schema::SimulatorConfig;

pub(super) fn default_ev_usage_sim_min_soc_after_drop_pct() -> f64 {
    5.0
}

pub(super) fn default_history_enabled() -> bool {
    true
}
pub(super) fn default_history_retention_days() -> u32 {
    90
}

pub(super) fn default_comms_loss_max_power_pct() -> f64 {
    0.7
}
/// R-59: several consecutive failed VTN polls (backoff already absorbs
/// transient blips) before curtailment engages.
pub(super) fn default_comms_loss_debounce_s() -> u64 {
    60
}

impl Default for SimulatorConfig {
    fn default() -> Self {
        Self {
            tick_s: default_tick(),
            persist_every_s: default_persist_every(),
        }
    }
}

pub(super) fn default_tick() -> u64 {
    1
}
pub(super) fn default_persist_every() -> u64 {
    15
}

pub(super) fn default_max_import_kw() -> f64 {
    25.0
}
pub(super) fn default_max_export_kw() -> f64 {
    10.0
}

impl Default for GridConfig {
    fn default() -> Self {
        Self {
            max_import_kw: default_max_import_kw(),
            max_export_kw: default_max_export_kw(),
        }
    }
}

// Each delegates to the single canonical `services::heuristics::HeuristicsConfig::default()`
// so the numeric literals live in exactly one place, not duplicated across
// the profile-layer and runtime defaulting mechanisms.
pub(super) fn default_heuristics_rolling_window_days() -> u32 {
    crate::services::heuristics::HeuristicsConfig::default().rolling_window_days
}
pub(super) fn default_heuristics_ewma_halflife_days() -> f64 {
    crate::services::heuristics::HeuristicsConfig::default().ewma_halflife_days
}
pub(super) fn default_heuristics_shrinkage_k_days() -> f64 {
    crate::services::heuristics::HeuristicsConfig::default().shrinkage_k_days
}
pub(super) fn default_heuristics_min_samples_for_confidence() -> usize {
    crate::services::heuristics::HeuristicsConfig::default().min_samples_for_confidence
}

impl Default for HeuristicsConfig {
    fn default() -> Self {
        Self {
            rolling_window_days: default_heuristics_rolling_window_days(),
            ewma_halflife_days: default_heuristics_ewma_halflife_days(),
            shrinkage_k_days: default_heuristics_shrinkage_k_days(),
            min_samples_for_confidence: default_heuristics_min_samples_for_confidence(),
        }
    }
}

pub(super) fn default_poll_events_secs() -> u64 {
    30
}
pub(super) fn default_poll_programs_secs() -> u64 {
    30
}
pub(super) fn default_poll_reports_secs() -> u64 {
    60
}

impl Default for PollConfig {
    fn default() -> Self {
        Self {
            events_secs: default_poll_events_secs(),
            programs_secs: default_poll_programs_secs(),
            reports_secs: default_poll_reports_secs(),
            startup_jitter_fixed_pct: 0.0,
            startup_jitter_random_max_pct: 0.0,
        }
    }
}
