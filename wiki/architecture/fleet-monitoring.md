---
title: Fleet Monitoring and Control Channel
type: architecture
created: 2026-10-21
updated: 2027-01-01
synced_commit: ee75a03d
sources: [lab-core/src/fleet_channel.rs, VTN/bff/src/fleet.rs, VTN/bff/src/fleet_command.rs, VTN/bff/src/fleet_plan.rs, VTN/bff/src/fleet_reactions.rs, VTN/bff/src/fleet_store.rs, VTN/bff/src/fleet_service.rs, VTN/bff/src/fleet_signals.rs, VTN/bff/src/fleet_history.rs, VTN/bff/src/planned_signals.rs, VTN/bff/src/replan_progress.rs, VTN/bff/src/signal_effect.rs, VTN/bff/src/steering_publish.rs, lab-core/src/event_priority.rs, docs/architecture/VTN_ARCHITECTURE.md, VTN/ui/src/pages/Fleet.tsx, VTN/ui/src/pages/Steering.tsx]
tags: [fleet, mqtt, bff, telemetry, lab-core]
---

# Fleet Monitoring and Control Channel

With N=20 VENs ([[fleet-tooling]]), the question "what is every site doing and intending right now"
cannot be answered by asking twenty VENs. The fleet channel answers it from one place: the lab's own
MQTT broker, read by the BFF ([[vtn-stack]]), shown on the VTN UI's Fleet page.

## The channel

`lab-mqtt` (Mosquitto, host port 1884) is separate from the house broker on :1883, which carries what the
site *measures* ([[real-measurement-mqtt]]); the lab broker carries what the lab *generates*. Topic shape
`openadr-lab/fleet/<venName>/<leaf>` is declared once in `lab-core/src/fleet_channel.rs`, used by both
the VEN publisher and the BFF subscriber:

| Leaf | Content | Delivery |
|---|---|---|
| `telemetry` | live site state | QoS 0, retained |
| `trace` | controller decisions (what it saw, when it replanned) | QoS 1 |
| `status` | `online`/`offline`; the broker publishes `offline` as the last will | retained |
| `plan` | the adopted plan, a projection of `GET /plan` | |
| `objective` / `command/objective` | the VEN's declared objectives and current one / the BFF's command | retained |

Authorisation is per client: each VEN may only read/write its own subtree through one ACL pattern
(`openadr-lab/fleet/%u/#`), the BFF may only **read** `fleet/#` plus publish the objective command, so a
spoofed reading from one VEN is impossible. Passwords are derived (HMAC of a root secret and the VEN
name) so a twenty-first VEN needs no broker edit (docs/architecture/VTN_ARCHITECTURE.md §6).

## What the BFF does with it

- **Live state** (`fleet.rs`): holds the latest message per VEN. Deliberately lossy; the VTN's reports
  remain the durable record. It stores what a VEN said and interprets nothing — a site's capability or
  forecast is the site's to state (`asset-competence-assurance`, see [[asset-layer]]).
- **Storage** (`fleet_store.rs`, read back by `fleet_history.rs`): telemetry, trace and plan writers
  share one batch loop and write to `lab_recorder.*` ([[history-store]]); telemetry is rolled up per
  minute, plans are kept 7 days.
- **Reactions** (`fleet_reactions.rs`): for one published event, when each VEN said it saw it, when it
  next replanned, and its mean power a minute before and after. No threshold decides "reacted" — the
  reader judges.
- **Plan feed** (`fleet_plan.rs`): the fleet's *intended* import/export as of any instant, summed over
  the latest plan per VEN with `lab_core::time_series`; "now" and "an earlier instant" are one function so
  the Steering page's before/after comparison cannot add the two sides differently. A VEN is absent past
  its plan's horizon, never zero.
- **Planned signals** (`planned_signals.rs`, `GET /api/fleet/planned-signals`): every plan slot carries
  the price the VEN planned with and the capacity limit it held to; this turns them into bands shaped
  like the announced ones, so "what the fleet assumes" is drawn beside "what it was told". Where the VTN
  announced nothing, the price is the one the VEN filled in itself (its stale-rate policy,
  [[tariffs-and-capacity]]). With `since`, the same route answers **replan progress**
  (`replan_progress.rs`): a VEN counts once the plan it works to was adopted after it saw the event.
- **Signal effect** (`signal_effect.rs`, `GET /api/steering/effect`): what one event did to each
  targeted VEN — per hour its plan stored just before the event against its plan now, the kWh each
  asset moved, the extra cost at each plan's own tariffs, and the freedom the signal took.
- **Service level** (`fleet_service.rs`, `GET /api/fleet/service`): plans say what was intended, this says what
  owners received. Every asset declares `unserved_energy_kwh` and `stored_energy_kwh` on its snapshot; the
  report reduces the stored raw telemetry to one sample per VEN, asset and minute (`fleet_store::asset_samples`)
  and sums the *increases* of the unserved level, so an EV leaving short, a tank under its floor and a missed
  deadline count alike. It names no asset kind. A sample without the figure is skipped, never read as zero,
  and a window older than the raw horizon answers `available: false`.
- **Signal bands** (`fleet_signals.rs`, `GET /api/fleet/signals`): the VTN's events resolved per VEN, using
  `lab_core::event_priority::resolve` — the same ranking the VEN applies — so a band is the one a VEN acts on
  and a payload refused for its unit stays visible with `refused` set.
- **Objective command** (`fleet_command.rs`): publishes `command/objective` retained; the VEN applies it
  through its own setter and reports back on `objective`, so "commanded" and "reported" both come from the
  broker. A command is valid only against the objectives the VEN itself declares. This is how the fleet is
  switched between planning and the [[opportunistic-objective]].

## UI surface

The **Fleet page** (`VTN/ui/src/pages/Fleet.tsx`) looks 48 h back and 48 h ahead: per-VEN power curves
on one axis, a **Planned tariffs** card (one import and one export curve per distinct tariff, labelled
like `g3 · 6 VENs`, with the tariff each group *plans with* dotted beside the announced one), day/night
shading, the dashboard health card for the feed, a before/after plan comparison for the newest
fleet-wide objective switch (`PlanComparison`, the component the Steering page uses) and a **Service
delivered** card. Scenarios: `tests/features/fleet_telemetry.feature`, `fleet_plan_feed.feature`,
`fleet_objective_control.feature`, `fleet_tariff_groups.feature`, `ven_service_level.feature`.

The **Steering page** (`VTN/ui/src/pages/Steering.tsx`, the "fleet cockpit") is the one place a
tariff or a limit is edited, and it only looks ahead: every chart on it draws the same next 48 h in
local time. Four cards top to bottom: the VENs (whole fleet, a tag or single VENs, kept in `?scope=`,
with the objective control), the last 10 published patterns as tiles, the editor (Tariff and Limits
tabs: a 24 h pattern repeating forever, drawn twice over 48 h and held once in rows, 15 or 60 min
intervals, drag on the chart or type in the rows), and the fleet plan card (the plan before the chosen
event, dashed, against the plan now, with the signals each was made with drawn faint behind, one chip
per targeted VEN as it replans, and the per-VEN effect table; a row click scopes the page to that VEN).
One selection of time is shared by every chart and table on the page. Publish replaces the active
events of the same kind for the chosen VENs and repeats forever; there is no advisor or target any more
(removed in 074, 2026-12-31, after the operator found it made plans worse). Use case and tests:
docs/use-cases/SYSTEM-USE-CASES.md (the Steering section), `tests/features/fleet_steering.feature`,
`tests/features/tariff_editor.feature`. How a publish reaches a VEN: [[vtn-stack]],
[[openadr-interface]].

## lab-core: one rule for both services

`lab-core/` is the crate the VEN and the BFF both depend on, holding rules that are *the same question on
both sides*: `event_timing` (when does interval i of an event run), `event_priority` (which event wins where events overlap), `time_series`/`time_window`,
`units`, `vtn_auth` (`ClientCredentials`, the only code that attaches a token), `wire_contract`
([[wire-contract]]) and `fleet_channel`. It exists because GB-48 found that question decided in seven
parsers with four rules. What does not belong: anything either side is sole authority for.
