//! The advisor's run log (openspec `fleet-cockpit-freeze`): one line per kept run for the cockpit's
//! list, and one run as CSV for analysis outside the lab. Reads a `Run` as `steering_run` keeps it;
//! decides nothing about a run.

use serde_json::{json, Value};

use crate::steering_gap::Gap;
use crate::steering_run::Run;

/// One run in the list: what it steered, how it ended and how far it got.
pub fn run_summary(run: &Run) -> Value {
    let means = run.means();
    json!({
        "id": run.id,
        "createdAt": run.created_at,
        "state": run.state,
        "stopReason": run.stop_reason,
        "vens": run.vens,
        "frozen": run.frozen,
        "rounds": run.rounds.len(),
        "baselineGapKw": run.baseline.mean_abs_gap_kw,
        "lastGapKw": means.last().copied().flatten(),
    })
}

/// The CSV header, column names as `run_csv` writes them.
pub const CSV_HEADER: &str = "run_id,round,published_at,measured_at,partial,frozen,hour_start,\
target_kw,planned_kw,gap_kw,import_from_eur_per_kwh,import_to_eur_per_kwh,limited";

/// One row per round and hour of its measured gap; round 0 is the baseline before the first round.
/// The price columns are filled for the hours the round changed.
pub fn run_csv(run: &Run) -> String {
    let mut out = String::from(CSV_HEADER);
    out.push('\n');
    let opt = |v: Option<f64>| v.map(|v| format!("{v:.3}")).unwrap_or_default();
    let mut rows = |round: usize,
                    published: String,
                    measured: String,
                    partial: bool,
                    gap: &Gap,
                    changes: &[crate::steering_advice::SuggestedHour]| {
        for row in &gap.rows {
            let change = changes.iter().find(|c| c.start == row.start);
            out.push_str(&format!(
                "{},{round},{published},{measured},{partial},{},{},{:.3},{},{},{},{},{}\n",
                run.id,
                run.frozen,
                row.start.to_rfc3339(),
                row.target_kw,
                opt(row.planned_kw),
                opt(row.gap_kw),
                opt(change.map(|c| c.from.import_eur_per_kwh)),
                opt(change.map(|c| c.to.import_eur_per_kwh)),
                change.map(|c| c.limited.to_string()).unwrap_or_default(),
            ));
        }
    };
    rows(
        0,
        String::new(),
        run.created_at.to_rfc3339(),
        false,
        &run.baseline,
        &[],
    );
    for round in &run.rounds {
        if let Some(gap) = &round.gap {
            rows(
                round.n,
                round.published_at.to_rfc3339(),
                round
                    .measured_at
                    .map(|t| t.to_rfc3339())
                    .unwrap_or_default(),
                round.partial,
                gap,
                &round.changes,
            );
        }
    }
    out
}

#[cfg(test)]
#[path = "steering_run_log_tests.rs"]
mod tests;
