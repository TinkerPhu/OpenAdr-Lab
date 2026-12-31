//! How far a VEN could move its power: the flexibility it publishes (`flexibility` leaf, the VEN's
//! headroom trajectory, kept in `fleet::VenLiveState`), and its mean reach over an interval.
//! Computes nothing of its own about the VEN: it averages what the VEN published.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// One slot of a VEN's flexibility message, with the VEN's field names (`dto`): `up_kw` is the net
/// power under a sustained export commitment, so the lowest it can reach; `down_kw` the highest.
/// Signed, import positive.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FlexibilitySlot {
    pub ts: DateTime<Utc>,
    pub up_kw: f64,
    pub down_kw: f64,
}

/// A VEN's `flexibility` leaf as it published it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Flexibility {
    pub published_at: DateTime<Utc>,
    pub plan_id: String,
    pub slots: Vec<FlexibilitySlot>,
}

/// The mean lowest and highest reachable power over the slots starting in `[start, end)`.
pub fn reach(
    flex: &Flexibility,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (Option<f64>, Option<f64>) {
    let inside: Vec<_> = flex
        .slots
        .iter()
        .filter(|s| s.ts >= start && s.ts < end)
        .collect();
    if inside.is_empty() {
        return (None, None);
    }
    let n = inside.len() as f64;
    (
        Some(inside.iter().map(|s| s.up_kw).sum::<f64>() / n),
        Some(inside.iter().map(|s| s.down_kw).sum::<f64>() / n),
    )
}

#[cfg(test)]
#[path = "steering_flexibility_tests.rs"]
mod tests;
