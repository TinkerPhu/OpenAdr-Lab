//! When does each interval of an OpenADR event run — the one answer every
//! event parser uses (price and capacity schedules, alert/SIMPLE/dispatch/
//! charge-state windows, report activity). OpenADR 3.1 User Guide §7.3
//! ("intervalPeriod"): an interval's own `intervalPeriod` wins; an interval
//! without its own start follows the previous interval immediately, the first
//! one starting at `event.intervalPeriod.start`; an interval without its own
//! duration lasts the event-level duration.
//!
//! Where the spec leaves a gap, one project rule applies to every event type:
//! no duration anywhere → open-ended (the VTN only lists events whose lifespan
//! has not ended, so the event bounds it); no start derivable → in force for as
//! long as the VTN lists the event. A start of `0001-01-01` ("now") and a
//! `P9999Y` duration ("infinity") need no special case: parsed literally they
//! already mean what the spec says.

use chrono::{DateTime, Utc};

// The wire crate's own types: this rule reads an OpenADR event, so it takes
// one rather than a local re-description of one.
use crate::time_window::TimeWindow;
pub use openleadr_wire::event::{Event as OadrEvent, EventInterval as OadrInterval};
use openleadr_wire::interval::IntervalPeriod;

/// The start of an interval no start could be derived for.
pub const OPEN_START: DateTime<Utc> = DateTime::<Utc>::MIN_UTC;
/// The end of an interval without a duration.
pub const OPEN_END: DateTime<Utc> = DateTime::<Utc>::MAX_UTC;

/// One interval of an event with its absolute `[start, end)`.
#[derive(Debug, Clone, Copy)]
pub struct TimedInterval<'a> {
    pub interval: &'a OadrInterval,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl TimeWindow for TimedInterval<'_> {
    fn start(&self) -> DateTime<Utc> {
        self.start
    }
    fn end(&self) -> DateTime<Utc> {
        self.end
    }
}

impl TimedInterval<'_> {
    /// Neither end is open.
    pub fn is_bounded(&self) -> bool {
        self.start != OPEN_START && self.end != OPEN_END
    }
}

/// An enum's name exactly as it appears on the wire.
///
/// Derived from its own `Serialize`, so the name can never drift from what is
/// actually sent — writing the strings out by hand is how a match arm and a
/// payload end up disagreeing about `IMPORT_CAPACITY_LIMIT`. Shared because
/// the VEN matches on these names and the BFF labels bands with them.
pub fn wire_name<T: serde::Serialize + std::fmt::Debug>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(serde_json::Value::String(s)) => s,
        other => {
            debug_assert!(false, "{v:?} did not serialise to a string: {other:?}");
            String::new()
        }
    }
}

/// A payload's first value as a number.
///
/// `Integer` is matched as well as `Number` and that is not an afterthought:
/// `EventType::Simple`'s declared value kind *is* Integer, so a reader that
/// only matched `Number` drops every load-shed level and says nothing about
/// it. Lives here because both the VEN (deciding what to do) and the BFF
/// (drawing what was asked) need the same answer, and two copies of this match
/// is exactly how one of them ends up silently ignoring SIMPLE.
pub fn numeric_value(value: &openleadr_wire::values_map::Value) -> Option<f64> {
    match value {
        openleadr_wire::values_map::Value::Number(n) => Some(*n),
        openleadr_wire::values_map::Value::Integer(i) => Some(*i as f64),
        _ => None,
    }
}

/// How many intervals `event.duration` may expand to. The spec defines `"P9999Y"`
/// as infinity "as agreed to by communicating parties" (User Guide 8.x), so an
/// indefinitely repeating tariff cannot be materialised; expansion stops here.
/// The count starts at the repetition holding the caller's `from` (see
/// `timed_intervals`), so 2000 intervals cover any horizon read from now -- the
/// 288-slot 5-minute grid several times over -- however old the event is (GB-79).
pub const MAX_LOOPED_INTERVALS: usize = 2000;

/// The `from` that unrolls an event from its first interval, skipping nothing: for a reader that
/// wants the event's whole declared past (and tests of the declaration itself).
pub const FROM_FIRST_INTERVAL: DateTime<Utc> = DateTime::<Utc>::MIN_UTC;

/// Every interval of `event`, in order, with its absolute `[start, end)`.
///
/// OpenADR 3.1 `event.duration` "may be used to augment intervalPeriod
/// definitions to **shorten or lengthen** the temporal span of an event"
/// (User Guide, *event.duration*). It is one window, applied in both directions:
///
/// * longer than the sequence -- the intervals repeat to fill it, which is how
///   the spec expresses a persistent tariff: 24 hourly prices plus
///   `duration = "P9999Y"` repeat indefinitely, or `"P7D"` for a week.
/// * shorter than the sequence -- the surplus is dropped, and an interval
///   straddling the end is clipped. The spec's own example: 24 hourly intervals
///   with `duration = "P12H"` "effectively omits the last 12 intervals".
///
/// With no `duration`, the sequence is returned exactly as declared.
///
/// `from` is the earliest instant the caller reads (now, or the start of the window it draws).
/// Whole repetitions that end at or before it are skipped, so the expansion cap counts from the
/// repetition holding `from` rather than from the event's first interval: a daily tariff with
/// `"P9999Y"` published months ago still applies today (GB-79). `FROM_FIRST_INTERVAL` skips nothing.
pub fn timed_intervals(event: &OadrEvent, from: DateTime<Utc>) -> Vec<TimedInterval<'_>> {
    let base = base_intervals(event);
    let Some(event_end) = event_window_end(event, &base) else {
        return base;
    };

    // Trim first: this alone handles a duration shorter than the sequence.
    let mut out: Vec<TimedInterval<'_>> = base
        .iter()
        .filter(|it| it.start < event_end)
        .map(|it| TimedInterval {
            interval: it.interval,
            start: it.start,
            end: it.end.min(event_end),
        })
        .collect();

    // Then repeat, if the declared sequence does not reach the window's end.
    let (Some(first), Some(last)) = (base.first(), base.last()) else {
        return out;
    };
    if !first.is_bounded() || !last.is_bounded() || last.end <= first.start {
        return out;
    }
    let span = last.end - first.start;
    let skipped = repetitions_before(first.start, span, from);
    let mut shift = span;
    if skipped > 0 {
        out.clear();
        shift = span * skipped;
    }
    while out.len() < MAX_LOOPED_INTERVALS && first.start + shift < event_end {
        for it in &base {
            if out.len() >= MAX_LOOPED_INTERVALS {
                break;
            }
            let start = it.start + shift;
            if start >= event_end {
                break;
            }
            out.push(TimedInterval {
                interval: it.interval,
                start,
                end: (it.end + shift).min(event_end),
            });
        }
        shift += span;
    }
    out
}

/// How many whole repetitions of `span`, starting at `first_start`, end at or before `from`.
fn repetitions_before(
    first_start: DateTime<Utc>,
    span: chrono::TimeDelta,
    from: DateTime<Utc>,
) -> i32 {
    if from <= first_start || span <= chrono::TimeDelta::zero() {
        return 0;
    }
    let whole = (from - first_start).num_milliseconds() / span.num_milliseconds();
    i32::try_from(whole).unwrap_or(i32::MAX)
}

/// Where a receiver reading from `from` stops an event early: the end of the last interval it
/// unrolls when the repetition reaches `MAX_LOOPED_INTERVALS` before the end `event.duration`
/// declares. Counted from the repetition holding `from`, so a persistent tariff read from now runs
/// out only past 2000 intervals from now (at 1-minute intervals, about 33 hours). `None` when the
/// unrolled sequence reaches the declared end, or the event does not repeat.
pub fn repetition_cut_at(event: &OadrEvent, from: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let out = timed_intervals(event, from);
    if out.len() < MAX_LOOPED_INTERVALS {
        return None;
    }
    let event_end = event_window_end(event, &base_intervals(event))?;
    let last = out.last()?.end;
    (last < event_end).then_some(last)
}

/// Where `event.duration` puts the end of the event, or `None` when the event
/// declares no duration or nothing to anchor it to. Unlike the looping-only
/// reading, this is returned whether it falls before or after the sequence ends.
fn event_window_end(event: &OadrEvent, base: &[TimedInterval<'_>]) -> Option<DateTime<Utc>> {
    let duration = event.content.duration.as_ref()?;
    let first = base.first()?;
    if !first.is_bounded() {
        return None;
    }
    // A typed duration, so no string to misparse -- and in particular no
    // `unwrap_or(3600)` for a string that does not start with `P`, which is
    // what `common::parse_iso8601_duration_secs` did for this until 3.1b.
    // Months and years are resolved against the interval's own start, which is
    // the only point at which they have a length.
    first
        .start
        .checked_add_signed(duration.to_chrono_at_datetime(first.start))
}

/// How far this VEN delays an event's declared start, out of the `window` the VTN allowed
/// (`intervalPeriod.randomizeStart`, "the absolute range of client applied offset to start").
///
/// The spec's purpose is a fleet that does not respond on one instant, so the offset must differ
/// between VENs; it must also be *stable* for one VEN and event, or a re-poll would move an event
/// that is already in force, and reproducible for the `determinism` rule, so it is a pure function
/// of `(seed, event_id)` rather than a draw from a generator. The seed is the VEN's own name.
///
/// FNV-1a rather than `std`'s `DefaultHasher`, which is not stable across Rust releases: a VEN
/// upgraded mid-event must not change its mind about when it acts.
pub fn randomized_start_offset(
    seed: &str,
    event_id: &str,
    window: chrono::Duration,
) -> chrono::Duration {
    let window_ms = window.num_milliseconds();
    if window_ms <= 0 {
        return chrono::Duration::zero();
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed
        .bytes()
        .chain(std::iter::once(0))
        .chain(event_id.bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // FNV's last multiply leaves the high bits well mixed but the low ones weak, and names that
    // differ in one character ("ven-1", "ven-2") are exactly the case that matters: finalise.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    let fraction = (h >> 11) as f64 / (1u64 << 53) as f64; // [0, 1)
    chrono::Duration::milliseconds((window_ms as f64 * fraction) as i64)
}

/// `event` as this VEN should act on it: every `intervalPeriod` that declares a `randomizeStart`
/// starts later by this VEN's own [`randomized_start_offset`].
///
/// Only the start moves, but each interval's end is `start + duration`, so the whole window moves
/// and the response unwinds staggered as well as begins staggered. The same offset applies to every
/// period of one event, which keeps a sequence of intervals contiguous.
///
/// The declared event is left alone. It is what the VTN said, and what the UI and the BFF show;
/// only the copy a VEN *parses to decide when to act* is shifted. Reports are not parsed from it:
/// they keep the cadence the VTN asked for (a request is a guarantee).
pub fn with_randomized_start(event: &OadrEvent, seed: &str) -> OadrEvent {
    let mut out = event.clone();
    let id = event.id.to_string();
    let shift = |period: &mut IntervalPeriod| {
        if let Some(window) = period.randomize_start.as_ref() {
            let window = window.to_chrono_at_datetime(period.start);
            period.start += randomized_start_offset(seed, &id, window);
        }
    };
    if let Some(period) = out.content.interval_period.as_mut() {
        shift(period);
    }
    for interval in out.content.intervals.iter_mut().flatten() {
        if let Some(period) = interval.interval_period.as_mut() {
            shift(period);
        }
    }
    out
}

/// The interval list exactly as the event declares it, before any looping.
///
/// Public for the signal workbench, which edits the *pattern* of a repeating event and so needs
/// the declared intervals timed by this one rule, not an expansion of them.
pub fn base_intervals(event: &OadrEvent) -> Vec<TimedInterval<'_>> {
    let event_period = event.content.interval_period.as_ref();
    let default_duration = event_period.and_then(|p| p.duration.as_ref());
    // Where the next interval starts unless it says otherwise.
    let mut cursor = event_period.map(|p| p.start);

    event
        .content
        .intervals
        .iter()
        .flatten()
        .map(|interval| {
            let own = interval.interval_period.as_ref();
            // `start` is non-optional on the wire type, so an interval that
            // declares a period declares a start -- the `(None, _)` arm below
            // is now reachable only when *neither* the interval nor the event
            // declares one at all.
            let start = own.map(|p| p.start).or(cursor);
            let duration = own.and_then(|p| p.duration.as_ref()).or(default_duration);
            let (start, end) = match (start, duration) {
                (None, _) => (OPEN_START, OPEN_END),
                (Some(start), None) => (start, OPEN_END),
                (Some(start), Some(d)) => {
                    let end = start.checked_add_signed(d.to_chrono_at_datetime(start));
                    (start, end.unwrap_or(OPEN_END))
                }
            };
            cursor = Some(end);
            TimedInterval {
                interval,
                start,
                end,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    /// Every timing fixture routes through here, so the fields 3.1 requires
    /// but no timing test is about (`id`, `createdDateTime`,
    /// `modificationDateTime`, `interval.id`) are filled in one place rather
    /// than spelled out eighteen times.
    fn event(value: serde_json::Value) -> OadrEvent {
        crate::test_fixtures::events_from_json(value).remove(0)
    }

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2023, 2, 10, h, m, 0).unwrap()
    }

    fn spans(e: &OadrEvent) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
        timed_intervals(e, FROM_FIRST_INTERVAL)
            .iter()
            .map(|t| (t.start, t.end))
            .collect()
    }

    fn limit_interval(id: i64, kw: f64) -> serde_json::Value {
        json!({"id": id, "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [kw]}]})
    }

    // ── randomizeStart (R-86) ──────────────────────────────────────────────

    fn randomized(id: &str, window: &str) -> OadrEvent {
        event(json!({
            "id": id, "programID": "p",
            "intervalPeriod": {
                "start": "2023-02-10T10:00:00Z", "duration": "PT1H", "randomizeStart": window
            },
            "intervals": [limit_interval(0, 4.0)]
        }))
    }

    #[test]
    fn randomized_start_offset_is_inside_the_window_and_stable() {
        let window = chrono::Duration::minutes(10);
        let first = randomized_start_offset("ven-1", "evt-a", window);
        assert!(
            first >= chrono::Duration::zero() && first < window,
            "{first}"
        );
        assert_eq!(first, randomized_start_offset("ven-1", "evt-a", window));
    }

    /// The whole point of the field: a fleet told to stagger must not all act at once.
    #[test]
    fn randomized_start_offsets_differ_between_vens() {
        let window = chrono::Duration::minutes(10);
        let distinct: std::collections::HashSet<_> = (1..=20)
            .map(|n| randomized_start_offset(&format!("ven-{n}"), "evt-a", window))
            .collect();
        assert!(
            distinct.len() >= 18,
            "20 VENs gave only {} offsets",
            distinct.len()
        );
    }

    #[test]
    fn randomized_start_offset_differs_between_events_for_one_ven() {
        let window = chrono::Duration::minutes(10);
        assert_ne!(
            randomized_start_offset("ven-1", "evt-a", window),
            randomized_start_offset("ven-1", "evt-b", window)
        );
    }

    #[test]
    fn no_window_means_no_offset() {
        assert_eq!(
            randomized_start_offset("ven-1", "evt-a", chrono::Duration::zero()),
            chrono::Duration::zero()
        );
        assert_eq!(
            randomized_start_offset("ven-1", "evt-a", chrono::Duration::minutes(-5)),
            chrono::Duration::zero()
        );
    }

    #[test]
    fn with_randomized_start_moves_the_whole_window_and_keeps_its_width() {
        let e = randomized("evt-a", "PT10M");
        let moved = with_randomized_start(&e, "ven-1");
        let offset = randomized_start_offset("ven-1", "evt-a", chrono::Duration::minutes(10));
        assert_eq!(
            spans(&moved),
            vec![(at(10, 0) + offset, at(11, 0) + offset)],
            "start and end move together: the response unwinds staggered too"
        );
        // The declared event is untouched: it is what the VTN said, and what the UI shows.
        assert_eq!(spans(&e), vec![(at(10, 0), at(11, 0))]);
    }

    #[test]
    fn an_event_without_randomize_start_is_returned_unchanged() {
        let e = event(json!({
            "id": "evt-plain", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT1H"},
            "intervals": [limit_interval(0, 4.0)]
        }));
        assert_eq!(with_randomized_start(&e, "ven-1"), e);
    }

    #[test]
    fn an_interval_with_its_own_randomized_period_shifts_by_the_same_offset() {
        let e = event(json!({
            "id": "evt-own", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT30M", "randomizeStart": "PT10M"},
            "intervals": [
                limit_interval(0, 4.0),
                {"id": 1,
                 "intervalPeriod": {"start": "2023-02-10T12:00:00Z", "duration": "PT30M", "randomizeStart": "PT10M"},
                 "payloads": [{"type": "IMPORT_CAPACITY_LIMIT", "values": [2.0]}]}
            ]
        }));
        let offset = randomized_start_offset("ven-3", "evt-own", chrono::Duration::minutes(10));
        let s = spans(&with_randomized_start(&e, "ven-3"));
        assert_eq!(s[0].0, at(10, 0) + offset);
        assert_eq!(s[1].0, at(12, 0) + offset);
    }

    #[test]
    fn timed_intervals_follow_the_event_period_contiguously() {
        // User Guide Example 8.10.1-1: one event-level period, intervals without their own.
        let e = event(json!({
            "id": "doe", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T00:00:00.000Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        assert_eq!(
            spans(&e),
            vec![(at(0, 0), at(0, 30)), (at(0, 30), at(1, 0))]
        );
    }

    #[test]
    fn timed_intervals_cover_a_day_of_48_half_hours() {
        let intervals: Vec<_> = (0..48).map(|i| limit_interval(i, 5.0)).collect();
        let e = event(json!({
            "id": "doe-day", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": intervals
        }));
        let s = spans(&e);
        assert_eq!(s.len(), 48);
        assert_eq!(s[0].0, at(0, 0));
        assert_eq!(s[47].1, at(0, 0) + chrono::Duration::days(1));
        assert!(s.windows(2).all(|w| w[0].1 == w[1].0), "contiguous");
    }

    #[test]
    fn timed_intervals_own_period_wins_and_the_next_follows_it() {
        let e = event(json!({
            "id": "mixed", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT1H"},
            "intervals": [
                {"id": 0, "intervalPeriod": {"start": "2023-02-10T12:00:00Z", "duration": "PT30M"}, "payloads": []},
                {"id": 1, "payloads": []}
            ]
        }));
        assert_eq!(
            spans(&e),
            vec![(at(12, 0), at(12, 30)), (at(12, 30), at(13, 30))]
        );
    }

    #[test]
    fn timed_intervals_single_interval_takes_the_event_period() {
        let e = event(json!({
            "id": "single", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT10M"},
            "intervals": [limit_interval(0, 1.5)]
        }));
        assert_eq!(spans(&e), vec![(at(10, 0), at(10, 10))]);
    }

    #[test]
    fn timed_intervals_own_duration_without_own_start_starts_at_the_cursor() {
        let e = event(json!({
            "id": "dur-only", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT1H"},
            "intervals": [
                // The wire `IntervalPeriod` requires `start`, so "own duration,
                // inherited start" is stated as an interval period that repeats
                // the cursor's start rather than omitting it. Same meaning, and
                // the only form this stack can carry -- see R-87.
                {"id": 0,
                 "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT15M"},
                 "payloads": []},
                {"id": 1, "payloads": []}
            ]
        }));
        assert_eq!(
            spans(&e),
            vec![(at(10, 0), at(10, 15)), (at(10, 15), at(11, 15))]
        );
    }

    #[test]
    fn timed_intervals_without_any_duration_are_open_ended() {
        let e = event(json!({
            "id": "no-dur", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z"},
            "intervals": [limit_interval(0, 3.0)]
        }));
        assert_eq!(spans(&e), vec![(at(10, 0), OPEN_END)]);
    }

    #[test]
    fn timed_intervals_without_any_timing_are_in_force_while_listed() {
        let e = event(json!({
            "id": "untimed", "programID": "p",
            "intervals": [limit_interval(0, 10000.0)]
        }));
        let t = timed_intervals(&e, FROM_FIRST_INTERVAL);
        assert_eq!((t[0].start, t[0].end), (OPEN_START, OPEN_END));
        assert!(t[0].covers(Utc::now()));
        assert!(!t[0].is_bounded());
    }

    /// A duration alone cannot place an interval in time. Since 3.1b the
    /// *shape* that used to express this -- an `intervalPeriod` carrying a
    /// duration and no `start` -- cannot be built at all: the wire type makes
    /// `start` mandatory even though the schema does not (R-87). What remains
    /// reachable, and what this now pins, is an event with no interval period
    /// anywhere: nothing to anchor the interval to, so it is open at both ends.
    #[test]
    fn timed_intervals_are_untimed_when_nothing_anchors_them() {
        let e = event(json!({
            "id": "no-anchor", "programID": "p",
            "intervals": [limit_interval(0, 2.0)]
        }));
        let t = timed_intervals(&e, FROM_FIRST_INTERVAL);
        assert_eq!((t[0].start, t[0].end), (OPEN_START, OPEN_END));
    }

    #[test]
    fn timed_intervals_do_it_now_with_infinity_covers_now() {
        let e = event(json!({
            "id": "alert", "programID": "p",
            "intervalPeriod": {"start": "0001-01-01T00:00:00Z", "duration": "P9999Y"},
            "intervals": [{"id": 0, "payloads": []}]
        }));
        assert!(timed_intervals(&e, FROM_FIRST_INTERVAL)[0].covers(Utc::now()));
    }

    #[test]
    fn timed_intervals_covers_is_half_open() {
        let e = event(json!({
            "id": "edge", "programID": "p",
            "intervalPeriod": {"start": "2023-02-10T10:00:00Z", "duration": "PT1H"},
            "intervals": [{"id": 0, "payloads": []}]
        }));
        let t = timed_intervals(&e, FROM_FIRST_INTERVAL)[0];
        assert!(t.covers(at(10, 0)) && t.covers(at(10, 59)) && !t.covers(at(11, 0)));
        assert!(t.is_bounded());
    }

    // ── OpenADR 3.1 looping intervals (User Guide, "Looping intervals") ──────
    //
    // "An event's intervals may be repeated by setting event.duration to a value
    // greater than the sum of all interval durations."

    #[test]
    fn event_duration_shorter_than_the_sequence_omits_the_surplus() {
        // The User Guide's own example under *event.duration*: "24 hourly price
        // intervals but duration = \"P12H\" effectively omits the last 12 intervals".
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, 5.0)).collect();
        let e = event(json!({
            "id": "tariff-12h", "programID": "p",
            "duration": "PT12H",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }));
        let s = spans(&e);
        assert_eq!(
            s.len(),
            12,
            "the last 12 of 24 hourly intervals are omitted"
        );
        assert_eq!(s[0], (at(0, 0), at(1, 0)));
        assert_eq!(s[11], (at(11, 0), at(12, 0)));
    }

    #[test]
    fn an_interval_straddling_the_event_end_is_clipped() {
        let e = event(json!({
            "id": "clip", "programID": "p",
            "duration": "PT45M",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        // The second interval would run to 01:00; the event stops at 00:45.
        assert_eq!(
            spans(&e),
            vec![(at(0, 0), at(0, 30)), (at(0, 30), at(0, 45))]
        );
    }

    #[test]
    fn repetition_cut_at_names_where_a_persistent_tariff_runs_out_and_none_otherwise() {
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, 5.0)).collect();
        let forever = event(json!({
            "id": "tariff-forever", "programID": "p",
            "duration": "P9999Y",
            "intervalPeriod": {"start": "2026-09-23T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }));
        // 2000 hourly intervals from 2026-09-23 00:00 end on 2026-12-15 08:00.
        assert_eq!(
            repetition_cut_at(&forever, FROM_FIRST_INTERVAL),
            Some(
                DateTime::parse_from_rfc3339("2026-12-15T08:00:00Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, 5.0)).collect();
        let week = event(json!({
            "id": "tariff-week", "programID": "p",
            "duration": "P7D",
            "intervalPeriod": {"start": "2026-09-23T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }));
        assert_eq!(repetition_cut_at(&week, FROM_FIRST_INTERVAL), None);
    }

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn daily_forever_from_2026_09_23() -> OadrEvent {
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, i as f64)).collect();
        event(json!({
            "id": "tariff-forever", "programID": "p",
            "duration": "P9999Y",
            "intervalPeriod": {"start": "2026-09-23T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }))
    }

    #[test]
    fn timed_intervals_from_now_keeps_an_old_persistent_tariff_applying() {
        // GB-79: unrolled from its first interval this tariff ran out on 2026-12-15; read from
        // 2027-01-01 10:20 it starts at that day's repetition and still holds hour 10 then.
        let e = daily_forever_from_2026_09_23();
        let now = utc("2027-01-01T10:20:00Z");
        let t = timed_intervals(&e, now);
        assert_eq!(t.len(), MAX_LOOPED_INTERVALS);
        assert_eq!(t[0].start, utc("2027-01-01T00:00:00Z"));
        let holding = t
            .iter()
            .find(|i| i.covers(now))
            .expect("an interval holds now");
        assert_eq!(holding.start, utc("2027-01-01T10:00:00Z"));
        assert_eq!(holding.interval.id, 10);
    }

    #[test]
    fn repetition_cut_at_counts_from_the_repetition_holding_from() {
        let e = daily_forever_from_2026_09_23();
        // 2000 hours from 2027-01-01 00:00 end on 2027-03-25 08:00.
        assert_eq!(
            repetition_cut_at(&e, utc("2027-01-01T10:20:00Z")),
            Some(utc("2027-03-25T08:00:00Z"))
        );
    }

    #[test]
    fn timed_intervals_from_before_the_first_interval_skips_nothing() {
        let e = daily_forever_from_2026_09_23();
        let early = timed_intervals(&e, utc("2026-01-01T00:00:00Z"));
        let all = timed_intervals(&e, FROM_FIRST_INTERVAL);
        assert_eq!(early.len(), all.len());
        assert_eq!(early[0].start, all[0].start);
    }

    #[test]
    fn timed_intervals_from_after_a_finite_event_ended_is_empty() {
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, 5.0)).collect();
        let week = event(json!({
            "id": "tariff-week", "programID": "p",
            "duration": "P7D",
            "intervalPeriod": {"start": "2026-09-23T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }));
        assert!(timed_intervals(&week, utc("2026-10-01T00:00:00Z")).is_empty());
        // Inside the week, the day holding `from` and the rest of the week remain.
        let mid = timed_intervals(&week, utc("2026-09-26T05:00:00Z"));
        assert_eq!(mid[0].start, utc("2026-09-26T00:00:00Z"));
        assert_eq!(mid.last().unwrap().end, utc("2026-09-30T00:00:00Z"));
    }

    #[test]
    fn a_persistent_daily_tariff_repeats_indefinitely() {
        // The spec's motivating case: "a tariff that defines 24 hourly prices
        // that persist indefinitely" -- 24 hourly intervals plus P9999Y.
        let intervals: Vec<_> = (0..24).map(|i| limit_interval(i, 5.0)).collect();
        let e = event(json!({
            "id": "tariff-forever", "programID": "p",
            "duration": "P9999Y",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT1H"},
            "intervals": intervals
        }));
        let s = spans(&e);
        assert_eq!(s.len(), MAX_LOOPED_INTERVALS);
        // Day two repeats day one's shape, hour for hour.
        assert_eq!(s[24].0, s[0].0 + chrono::Duration::days(1));
        assert_eq!(s[24].1, s[0].1 + chrono::Duration::days(1));
    }

    #[test]
    fn event_duration_no_longer_than_the_sequence_does_not_loop() {
        let e = event(json!({
            "id": "no-loop", "programID": "p",
            "duration": "PT1H",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        // Two half-hours already fill the hour, so there is nothing to repeat.
        assert_eq!(
            spans(&e),
            vec![(at(0, 0), at(0, 30)), (at(0, 30), at(1, 0))]
        );
    }

    #[test]
    fn event_duration_longer_than_the_sequence_repeats_it() {
        let e = event(json!({
            "id": "loop-2h", "programID": "p",
            "duration": "PT2H",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        // One hour of intervals repeated to fill two hours.
        assert_eq!(
            spans(&e),
            vec![
                (at(0, 0), at(0, 30)),
                (at(0, 30), at(1, 0)),
                (at(1, 0), at(1, 30)),
                (at(1, 30), at(2, 0)),
            ]
        );
    }

    #[test]
    fn a_looping_repetition_is_truncated_at_the_event_end() {
        let e = event(json!({
            "id": "loop-90m", "programID": "p",
            "duration": "PT1H45M",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        let s = spans(&e);
        assert_eq!(s.len(), 4, "two full hours' worth, the last one clipped");
        // The final interval starts inside the event and ends where the event does.
        assert_eq!(s[3], (at(1, 30), at(1, 45)));
    }

    #[test]
    fn looping_forever_is_bounded_rather_than_materialised() {
        // "To loop indefinitely, set event.duration as: P9999Y". Expanding that
        // literally would be tens of millions of intervals; the cap keeps it finite
        // while still covering any horizon the planner asks about.
        let e = event(json!({
            "id": "loop-forever", "programID": "p",
            "duration": "P9999Y",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z", "duration": "PT30M"},
            "intervals": [limit_interval(0, 10.0), limit_interval(1, 8.0)]
        }));
        let s = spans(&e);
        assert_eq!(s.len(), MAX_LOOPED_INTERVALS);
        // Still contiguous, and far past any planning horizon: 2000 half-hours
        // is roughly 41 days, so the last interval ends well beyond this day.
        assert_eq!(s[0].0, at(0, 0));
        assert!(s.last().unwrap().1 > at(23, 30));
    }

    #[test]
    fn an_open_ended_sequence_is_never_looped() {
        // Without a duration the sequence has no span to repeat, so the event
        // duration cannot be filled by repetition and the list stays as declared.
        let e = event(json!({
            "id": "loop-open", "programID": "p",
            "duration": "PT4H",
            "intervalPeriod": {"start": "2023-02-10T00:00:00Z"},
            "intervals": [limit_interval(0, 10.0)]
        }));
        assert_eq!(spans(&e).len(), 1);
    }
}
