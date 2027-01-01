---
title: Notification Feed
type: component
created: 2026-07-12
updated: 2027-01-01
synced_commit: ee75a03d
sources: [VEN/src/services/notify.rs, VEN/src/entities/notification.rs, VEN/src/routes/notifications.rs, VEN/src/history_store/notifications.rs, VEN/ui/src/components/NotificationsBell.tsx, VEN/src/tasks/poll_signals.rs, VEN/src/tasks/poll_events/, VEN/ui/src/pages/Notifications.tsx]
tags: [notifications, ux, phase4]
---

# Notification Feed

Phase 4's WP4.3 (`docs/BACKLOG.md` BL-20): the first user-facing surface for
"things the resident should know" — grid emergencies, VTN outages, plan
warnings. Before this, `UserNotificationSeverity` existed only as vocabulary
(`entities/design_vocabulary.rs`).

## Pipeline

One `UserNotification` (`entities/notification.rs`: severity from the existing
enum, message, optional asset/event refs) fans out from the application-layer
`Notifier` (`services/notify.rs`) to three consumers:

1. **In-memory ring** on `AppState` (cap 200, mirrors the `/trace/events`
   pattern) — serves `GET /notifications?since=`.
2. **SSE broadcast** — `GET /notifications/events` bridges a tokio broadcast
   to SSE exactly like `/plan/events` (lagged clients never poison the sender).
3. **History store** — `notifications` table (schema v2, [[history-store]]);
   the ring is re-seeded from it at startup so the feed survives restarts.

## Dedup (030: ven-notification-dedup-viewer)

`Notifier::notify` takes an optional `dedup_key`; a repeat within `dedup_window()` (30 min) of an
existing notification carrying the same key updates that row's `count`/`last_seen_at`
(`state.bump_notification_seen`) and re-broadcasts it — clients reconcile by id over SSE — instead
of creating a new row. Notifications without a `dedup_key` never dedup. History schema bumped to
v4 to persist `count`/`last_seen_at`. `GET /notifications/history` adds a severity filter and
backs a dedicated `Notifications.tsx` page (`xN` badges, bell "view all" link) distinct from the
bell popover's live ring. A storage-error `ALERT` producer at the history-sampler boundary uses a
stable `dedup_key` so repeated storage failures collapse into one escalating badge rather than
flooding the feed.

Producers depend on the `Notifier` service only — inner rings gain no outward
deps ([[ven-hexagonal-architecture]]).

## Producers (edge-triggered, never per-poll)

| Trigger | Severity | Where |
|---|---|---|
| Newly-appearing grid-alert window | Alert | `tasks/poll_signals.rs` (once per window) |
| VTN reachable → unreachable / back | Warn / Info | `tasks/poll_events/mod.rs` via `notify::outage_transition` |
| New warning on an **adopted** plan | Warning→Warn, Critical→Alert, Info suppressed | `services/notify.rs::notify_new_plan_warnings` (called from the plan cycle) |
| Reactive correction starts / clears (a lever begins or stops adjusting a setpoint for a sustained deviation; a handoff between levers is not an edge) | Warn / Info, dedup keys `arbiter-correction-active` / `-cleared` | `notify_correction_edge`, from `sim_tick/arbiter_glue.rs::record_arbiter_outcome` ([[deviation-arbiter]]) |
| The VTN sent objects the VEN refused (malformed events, programs or reports) | Warn, one per resource per dedup window (`wire-reject-<resource>`) | `notify_wire_rejections`, from the three pollers; also a counter and a degraded `/health` entry |
| An event declares a unit the profile does not read | Warn, as a wire rejection under `events:units` | `notify_unit_audit` (GB-50); an *assumed* unit (nothing declared) is recorded on `/health` and the Dashboard, not notified ([[wire-contract]]) |

The plan-warning channel is the backbone: WP4.4's stale-rate warning and
WP4.1-c's MAX_COST budget warning ride it without their own producer wiring.
**Dedup contract:** producers must use *stable* warning text — the diff against
the previous plan's messages is what makes each condition notify exactly once
([[milp-planner]]).

Producers named in the enum's doc comments but *not yet* wired: tier fallback,
deadline-at-risk, packet abandoned — they belong to the Stage-5 tier machinery
that doesn't exist yet (BL-09-adjacent).

## UI

`NotificationsBell` (VEN/ui, app bar next to the health chip): badge count +
popover feed, newest first, severity chips; polls every 10 s ([[ven-ui]]).
