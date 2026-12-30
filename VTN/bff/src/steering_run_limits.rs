//! The limits lever of a steering run: which VENs a run limits, the limits its next round would
//! publish (`steering_limits::split` by the strategy's rule), and writing them onto the limit
//! events. Ordering the rounds stays `steering_run`'s.

use anyhow::{anyhow, Result};

use crate::steering_event::rewrite_limits;
use crate::steering_limits::{split, HourLimits, SplitRule};
use crate::steering_run::{ChangedEvent, Run, SteeringPorts};

pub(crate) fn limit_vens(run: &Run) -> Vec<String> {
    if run.strategy.common() {
        return run.vens.clone();
    }
    run.limit_events.iter().map(|l| l.ven.clone()).collect()
}

/// The cap an hour's limits hold `ven` to; the common cap is every VEN's.
fn limit_for(h: &HourLimits, ven: &str, common: bool) -> Option<f64> {
    if common {
        h.limits.first().map(|l| l.limit_kw)
    } else {
        h.limit_of(ven)
    }
}

/// The limits the next round would publish (none without the limits lever).
pub(crate) async fn limit_suggestion_for<P: SteeringPorts>(
    ports: &P,
    run: &Run,
) -> Result<Vec<HourLimits>> {
    if !run.strategy.limits() {
        return Ok(vec![]);
    }
    let hours = ports.flexibility(&limit_vens(run), &run.target).await?;
    let rule = if run.strategy.common() {
        SplitRule::Common
    } else {
        SplitRule::ByRoom
    };
    Ok(split(
        &hours,
        &run.target,
        &run.limits,
        run.threshold_kw,
        rule,
    ))
}

/// Write each VEN's new limits onto its event; returns the events changed.
pub(crate) async fn publish_limits<P: SteeringPorts>(
    ports: &P,
    run: &Run,
) -> Result<Vec<ChangedEvent>> {
    let mut changed = vec![];
    let common = run.strategy.common();
    for le in &run.limit_events {
        let values: Vec<_> = run
            .limit_suggestion
            .iter()
            .filter_map(|h| {
                let kw = limit_for(h, &le.ven, common)?;
                let was = run.limits.iter().find(|c| c.start == h.start);
                (was.and_then(|c| limit_for(c, &le.ven, common)) != Some(kw))
                    .then_some((h.start, kw))
            })
            .collect();
        if values.is_empty() {
            continue;
        }
        let event = ports.read_event(&le.event_id).await?;
        let body = rewrite_limits(&event, &values).map_err(|e| anyhow!(e))?;
        ports.put_event(&le.event_id, body).await?;
        changed.push(ChangedEvent {
            event_id: le.event_id.clone(),
            ven: (!common).then(|| le.ven.clone()),
        });
    }
    Ok(changed)
}
