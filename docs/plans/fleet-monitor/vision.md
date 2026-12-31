# Fleet Monitor — Vision

A dashboard and control board on the VTN side that lets an operator create simple events,
see the signals the fleet is under (tariffs, envelopes, short-term signals), and watch the
fleet react live — as a summed fleet power curve, as each VEN's own grid power, and as each
VEN's possible power and near-term capacity.

It serves three audiences with overlapping but distinct questions:

| Audience | Core question |
|---|---|
| **VTN controller** (operator) | Did my signal reach every VEN, and did they act on it? |
| **Energy provider** (market/tariff) | How much load moved, what did it cost, what flexibility can I sell? |
| **Grid controller** (DSO) | Is the fleet staying inside the grid envelope, now and in the next hours? |

This document is the full feature vision. The first delivery step and the environment it
needs are in [phase-0-foundation.md](phase-0-foundation.md).

---

## Steering experiments: goals (operator, interview 2026-12-28)

The Steering page (UC 13, UC 16 in `docs/use-cases/SYSTEM-USE-CASES.md`) is the cockpit for these.
The hour-by-hour advisor was built and removed (2026-12-31); "who designs the signal" stays a goal
for a holistic 48 h optimiser.

- **Purpose, in priority order:** (1) learn how the fleet answers signals: publish, watch how and why
  the VENs replan; (2) hit a fleet target; (3) show it to others. A designer of signals is one tool, not
  the point.
- **An experiment, in priority order:** (1) one signal, the plans before and after side by side, per
  VEN and in total; (2) the same situation under two strategies; (3) a signal pattern left in place for
  days.
- **What an experiment answers (all of them):** how much each VEN moves; why a VEN planned as it did;
  cost and side effects; whether the fleet hit the target; and above all how to design tariffs and
  envelopes that reach a goal (for example keep the maximum power below a threshold) while leaving
  the VENs as much freedom as possible.
- **Repeatability, in order:** what-if planning next; replaying a recorded day last (the freeze switch
  went with the advisor, 2026-12-31).
- **The headline goal:** keep the fleet total (the sum over the steered VENs) below a threshold.
- **"Freedom" is scored, in order, as:** (1) the widest envelope (limits as high as possible, only in
  the hours that need them); (2) the fewest hours and VENs touched; (3) the least extra cost to the
  VENs against the plan they would make without the signal.
- **Who designs the signal:** both modes. The cockpit proposes and the operator decides, and a fully
  automatic mode searches on its own.
- **Before/after details (operator, 2026-12-28, as recommended):** "before" is the plan each VEN
  published last before it saw the signal; "why" is the kW and kWh each asset moved, per VEN and hour;
  a tariff is scored by the VEN-hours it touches (hours × VENs), extra cost breaking ties.

---

## Decisions already taken

- **Two MQTT brokers, split by direction of travel** *(revised 2026-09-19; this decision
  originally read "one broker — the existing Mosquitto on Node1")*. The house broker keeps
  carrying what the physical site **measures** (`openadr-lab/measurement/<site>/*`,
  `openadr-lab/weather/<site>/*`, alongside the house's own `shellies/`, `hargassner/`,
  `weconnect/`). A lab-owned broker, `lab-mqtt`, carries what the lab
  **generates**: OpenADR 3.1 subscription notifiers (`openadr-lab/vtn/*`) and fleet telemetry
  (`openadr-lab/fleet/*`). Both keep the `openadr-lab/` root — the line is direction, not prefix.

  What changed: 3.1 makes MQTT a first-class transport (native `/notifiers/{ws,mqtt,push-mqtt}`,
  `paho-mqtt` a hard dependency of the VTN), so the lab now *publishes* over MQTT rather than
  only consuming. That needs auth the lab controls, and the house broker's `allow_anonymous true`
  cannot be tightened without risking home automation — which is also why R-54 sat unresolved.
  `lab-mqtt` runs `allow_anonymous false` with per-client credentials from the start.

  No bridge is needed and none is wanted: each VEN feed is independently addressable
  (`PV_MEASUREMENT_MQTT_HOST`, `BASE_LOAD_MEASUREMENT_MQTT_HOST`, `WEATHER_MQTT_HOST`, each with
  its own client id), so the measurement and weather feeds keep pointing at the house broker
  untouched. A relay would only add an invisible failure mode to the one system whose purpose is
  observability. The cost of the split, stated plainly: watching the whole namespace takes two
  subscriptions instead of one.

  **The port identifies the broker**: the house broker is always `:1883`, `lab-mqtt` always
  `:1884` — inside its container, on the docker network and on the host alike. An address can
  therefore be read correctly without knowing the topology, and the convention holds in the test
  stack too, where one throwaway broker listens on both ports rather than blurring them.

  It lives on Node1, not Node2, because the 3.1 VTN **panics at startup** if its broker is
  unreachable — putting the broker on the disposable build/test host would make the productive
  VTN's ability to boot depend on it.
- **Two data sources in parallel** — OpenADR reports (what a real VTN operator sees) *and* an
  MQTT side channel (what the lab can see live). Every series in the UI carries a source badge
  (`report` / `live`), so the gap between the two views is itself observable.
- **Host UI** — the fleet views live in the existing VTN UI (`VTN/ui`), fed by the VTN BFF.
- **First views** — §1 Signal timeline, §2 Fleet power chart, §5 Reaction tracing (plus the
  quick event composer they need to be driven).

---

## Data sources

| Source | Latency | Content | Realism |
|---|---|---|---|
| OpenADR reports (VEN → VTN → BFF poll) | minutes (report frequency + polling) | only what the program's `reportDescriptors` request | what a real VTN sees |
| MQTT side channel (VEN → broker → BFF) | seconds | anything the VEN knows: grid power, plan, capability, per-asset state | lab-only view |
| VTN objects (programs, events, VENs) | BFF poll | signals, targets, versions | real |

Design principle: the report view is the reference; the live view shows what the reference
misses. A future "report-only mode" toggle hides everything the operator could not see
through OpenADR alone.

---

## Core views (all audiences)

1. **Signal timeline** — one time axis showing every active and upcoming event as a band:
   tariff steps, GHG, import/export capacity limits, alerts, dispatch setpoints. Each band
   shows its program, target (fleet / group / single VEN) and version. Scrubbable into the
   past as well as forward.
2. **Fleet power chart** — summed grid power of all VENs, stackable by VEN or by asset type,
   with the active limits and setpoints drawn over it, so a breach is visible at a glance.
3. **Per-VEN small multiples** — one tile per VEN: grid power, a short plan preview, the
   flexibility band, SoC/temperature mini-gauges, connection health and time since the last
   report.
4. **Flexibility envelope** — per VEN and summed over the fleet: how far power can still move
   up or down now and over the next ~15 min to 4 h, against the planned power. The assets and
   the planner already know this (`/flexibility`, the capacity curves); the monitor must read
   it from them, never recompute it.
5. **Reaction tracing** — pick an event and see its chain: created → first poll per VEN →
   replan → power change → report. Measures latency and response magnitude per VEN.
6. **Replay** — record a session (signals + fleet response) and play it back at a chosen speed;
   useful for experiment windows and for comparing planner versions.

---

## VTN controller (operator view)

- **Quick event composer** — one-click templates ("price spike 18–20 h", "import cap 5 kW for
  1 h", "grid emergency now") with a live preview of the intervals on the signal timeline
  before publishing.
- **Targeting** — whole fleet, a VEN group, or a single VEN; the affected VENs are shown before
  publishing.
- **Event lifecycle** — edit (version bump), cancel (DELETE), duplicate, shift in time, with a
  diff between versions.
- **Delivery status per VEN** — seen (inferred from polls) / acted on (replanned) / report
  overdue.
- **Program/enrollment matrix** — VENs × programs: enrollment, credentials, report obligations.

## Energy provider (market / tariff view)

- **Tariff and GHG curves over fleet consumption** — how much load moved into cheap or green
  windows, estimated cost and CO₂ against baseline.
- **Baseline vs. actual vs. plan** — fleet and per VEN, with shifted energy (kWh) and effective
  price elasticity (Δ kW per Δ EUR/kWh).
- **What-if price signal** — send a draft tariff as a test event to a subset of VENs and compare
  against a control group (A/B).
- **Portfolio position** — planned fleet energy per 15-min slot as a forecast, with the
  after-the-fact deviation (an imbalance view).
- **Flexibility offer book** — summed up/down flexibility per time slot, ranked by the planners'
  marginal cost; what the fleet could sell.

## Grid controller (DSO view)

- **Capacity envelope view** — import/export limits, reservations and subscriptions as a band
  per VEN and aggregated; violations highlighted, with a `CAPACITY_VIOLATION` alarm list.
- **Feeder/transformer grouping** — assign VENs to a virtual feeder with a rating and show its
  loading %; makes coincident peaks visible (everyone charging at the start of a cheap window).
- **Rebound detection** — mark the load recovery after an event ends; flag new peaks caused by a
  price signal.
- **Emergency panel** — the red button (`ALERT_GRID_EMERGENCY` / `ALERT_BLACK_START`), then the
  fleet response curve and time-to-comply per VEN.
- **Headroom forecast** — how far below the limit the fleet will stay in the next hours,
  including plan uncertainty; early warning before intervention is needed.
- **Conflict view** — when a price signal and a capacity limit pull in opposite directions,
  which one each VEN honoured.

---

## Nice-to-haves

- **KPI strip** — fleet kW now, compliance %, flexibility up/down, response latency, report
  freshness.
- **Annotations** on the timeline ("heater profile changed here").
- **Export** of a time window as CSV/JSON for the experiment KPIs in
  `docs/plans/strategic_roadmap.md` §4.
- **Fleet-scale mode** — multiply simulated VENs to test aggregation and UI performance.

---

## Constraints from the project rules

- **DTO passthrough** — OpenADR field names (`payloadType`, `intervalPeriod`, `clientName`, …)
  end to end: VEN, MQTT payloads, BFF, UI.
- **One concept, one function** — "when does interval i run" and "which limit applies at t" come
  from the existing shared rules (`entities::time_window::TimeWindow`,
  `controller::event_timing`, `tightest_capacity_limit`); the UI must not grow a third copy.
  Where the UI needs the same rule in TypeScript, the BFF delivers the resolved answer instead.
- **Asset competence** — possible power, flexibility and capacity are the assets' answer,
  published by the VEN; the monitor displays, never derives.
- **UI transparency / no half-built features** — every new feed (MQTT topic, report type, BFF
  stream) ships with its visible surface in the same piece of work.
- **Use-case BDD** — each view gets a scenario in `tests/features/` that exercises what its user
  does.
