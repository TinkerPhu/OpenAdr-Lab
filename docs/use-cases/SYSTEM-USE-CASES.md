# OpenADR System – Core Use Cases

This document lists common, real-world OpenADR-style use cases that a VTN/VEN system should be able to handle. These are intentionally kept concise and implementation-oriented, so they can be directly used for lab testing.

---

## 1. Emergency Load Shed
**Description:**
A utility or grid operator requests immediate load reduction due to grid stress or contingency events.

**Characteristics:**
- Short notice (minutes)
- High priority
- Clear start and end

**Typical Signals:**
- Load reduction percentage
- kW limit
- On/off curtailment

**What to test:**
- Priority handling
- Event acknowledgment
- Correct start/stop timing

---

## 2. Renewable Export Limitation (Zero / Limited Export)
**Description:**
DERs (e.g., solar inverters) must limit or block export to the grid due to congestion or negative pricing.

**Characteristics:**
- Often group-targeted
- May include ramp-down and ramp-up phases

**Typical Signals:**
- Export capacity limit (% or kW)

**What to test:**
- Interval sequencing
- Unit interpretation
- Smooth recovery behavior

---

## 3. Time-of-Use / Dynamic Price Signal
**Description:**
The VTN publishes a price signal that varies by time interval; VENs optimize behavior locally.

**Characteristics:**
- Day-ahead or intra-day
- Many uniform intervals
- No direct control mandate

**Typical Signals:**
- Price per interval

**What to test:**
- Uniform interval handling
- Large interval counts
- Late updates or corrections

---

## 4. Planned Peak Shaving Event
**Description:**
A scheduled curtailment during predicted peak demand periods.

**Characteristics:**
- Known ahead of time
- Moderate curtailment levels
- Often recurring

**Typical Signals:**
- Load or power caps

**What to test:**
- Event lifecycle (far → near → active)
- Event modification handling

---

## 5. EV Charging Management
**Description:**
Control or limit electric vehicle charging to reduce peak demand.

**Characteristics:**
- Group-based targeting
- May overlap with other events

**Typical Signals:**
- Charging pause
- Max charging power

**What to test:**
- Overlapping events
- Priority resolution
- Group membership logic

---

## 6. Battery Dispatch Window
**Description:**
Request batteries to charge or discharge during specific time windows.

**Characteristics:**
- Directional control (charge vs discharge)
- Often irregular intervals

**Typical Signals:**
- Charge/discharge power limits

**What to test:**
- Interval timing accuracy
- Conflicting state requests

---

## 7. Program Enrollment / Connectivity Check
**Description:**
Non-operational events used to verify that VENs are reachable and responsive.

**Characteristics:**
- No real control impact
- Periodic

**Typical Signals:**
- No-op or informational payload

**What to test:**
- Acknowledgment handling
- Reporting / telemetry coupling

---

## 8. Event Cancellation
**Description:**
An active or upcoming event is withdrawn due to changing grid conditions.

**OpenADR 3 Implementation:**
In OpenADR 3 (and openleadr-rs), there is no "cancel" status field on events. Cancellation is achieved by **deleting the event** via `DELETE /events/{id}`. VENs detect cancellation when the event disappears from their next poll cycle.

**Characteristics:**
- Immediate effect (next poll cycle)
- Must override previous instructions

**Typical Signals:**
- Event deletion (no cancel payload — event simply vanishes)

**What to test:**
- VEN detects event removal on next poll
- Clean rollback behavior
- State consistency after cancel

**Demo:**
Run `python3 scripts/seed_vtn.py --vtn-url http://Node1:8200 --demo-cancel` to create a `cancel-demo-event`, wait 5 seconds for VEN polling, then delete it.

---

## 9. Reading a Report This Lab Sent
**Description:**
Anyone consuming this lab's reports — the VTN UI, `experiments/kpi.py`, a third
party — needs to know what the numbers mean. From 2026-09-20 they say so
themselves.

**What changed for a reader:**
- Every report carries `payloadDescriptors` declaring each payload type's
  `units`. It is optional in OpenADR and mandatory here.
- `USAGE` is **energy over the interval, in kWh**, and the interval states the
  window it covers. It used to be instantaneous watts with no window, which is
  what `kpi.py` compensated for by multiplying by duration.
- `STORAGE_CHARGE_LEVEL` is a number in `PERCENT`, not a formatted string.
- `programID` is gone; `eventID` is a report's only object link.

**Reading it correctly:**
Take the unit from the report's own `payloadDescriptors` rather than assuming
one. A report with no descriptor predates the cutover and carries watts;
`kpi.py` applies that default and says on stderr when it did, so a KPI computed
across the cutover is never silently mixed.

**What to test:**
- `tests/features/ven_reporting_out.feature` — "A report on the wire declares
  what its values mean"
- `experiments/kpi.py --self-check` — the same run expressed both ways gives
  the same answer

---

## 10. A VEN That Was Given Nothing
**Description:**
A VEN whose VTN user exists but carries no scopes authenticates perfectly and
then sees an empty world: every request returns 200, every list comes back
empty. Indistinguishable, from outside, from a quiet grid.

**What the VEN does now:**
Reads the scopes from its own access token and reports the missing ones on
`GET /health` (`wire_conformance`) and as a notification, instead of polling
successfully for ever. Same surface shows an object the VTN sent that this VEN
refused — both are "something is wrong with what we are being given, and every
request still succeeds".

The same holds for a *value* the VEN cannot read. An event payload that declares a unit or
currency the lab profile does not read (a capacity limit in `VOLTS`, a price in `USD`) is not
used: that payload alone is dropped, `wire_conformance` turns degraded and names the event, the
payload type, what was declared and what the profile reads, and it clears when the event goes.
A payload whose unit nobody declared is legal: it is read from the profile default, health
stays ok, and the Dashboard's Health card lists it under "wire assumptions" so the assumption
is visible. Scenarios: `tests/features/ven_wire_units.feature`.

**What to test:**
- `tests/features/ven_health.feature` — health exposes wire conformance
- `VEN/src/controller/token_scopes.rs` unit tests

---

## 11. Watching the Whole Fleet Right Now
**Description:**
An operator who has just published a capacity limit to twenty sites wants to
see them react. Reports answer that eventually — they describe intervals that
have *closed*, on the report cadence — which is the right shape for a record
and the wrong shape for a live view.

**What the lab does:**
Every VEN also publishes its own state to the lab broker
(`openadr-lab/fleet/<venName>/telemetry`, the tick cadence, QoS 0 and
retained), and the BFF holds the latest message per VEN and serves it at
`GET /api/fleet/power`.

The two sources stay distinct on purpose. Reports are the record: durable,
spec-shaped, exact. Telemetry is the live feed: lossy, a few seconds old at
worst, and never the thing anything is *measured* by. Nothing a VEN publishes
here can change what it does, and grid instructions arrive as OpenADR events,
where the spec's targeting and priority rules apply. The one message the lab
sends a VEN on this channel is the operator's choice of its planner objective
(§14), the same switch the VEN UI has.

**Reading it correctly:**
- Power is signed: import positive, export negative. A fleet sum that clamped
  it would be wrong by exactly the export.
- A VEN that has said nothing contributes `null`, not zero, and the response
  reports `contributingVens` beside `knownVens` so a partial sum can be judged
  rather than trusted.
- `state` is `online`/`offline`, and `offline` is published by the broker's
  last-will when a VEN dies without saying goodbye. It is the only way to tell
  "gone" from "quiet".

**Where it is visible:**
The VTN UI dashboard health card shows the feed's state, how many VENs are
live out of how many are known, and the age of the last message. The VEN UI
diagnostics shows that VEN's own publisher.

The Fleet page (`/fleet`) draws **one line per VEN plus the fleet total** on a
shared time axis, over a window you pick (15 min / 1 h / 6 h / 24 h / 48 h). The
legend toggles individual VENs in and out, which is how you isolate two sites
worth comparing out of twenty. Each VEN keeps the same colour across refreshes
because it is derived from the name, not from position in the list.

The curves come from the **live telemetry** the BFF stored — lossy by design,
5 s resolution — not from the VTN's reports. The chart says which resolution
it drew (raw samples, or 1-minute means once the raw rows have aged out).

The page opens on 48 h, so on a freshly started VTN the store holds less than one
bucket of it. The chart then says **"N VENs are reporting, but the store is still
collecting"** rather than claiming there is no telemetry; "No telemetry stored"
means no VEN is reporting at all. Pinned by the scenario "The fleet page does not
deny telemetry while VENs are reporting" in `tests/features/fleet_telemetry.feature`.

**Asking what the fleet did about one event:**
`GET /api/fleet/reactions?eventID=…` lists every VEN that said it saw that
event, when it saw it, when it next replanned, and its mean site power over
the minute before and the minute after. The VTN UI's Fleet page takes an event
id and shows the same table.

It deliberately draws no conclusion about whether a VEN "reacted". The numbers
are reported and the judgement is the operator's: a threshold decided in the
BFF would be a second opinion about a site's own behaviour, and wrong
differently for every asset mix in the fleet. A VEN that published no power in
one of the two windows shows a dash, never a zero.

**Seeing what the fleet was told:**
`GET /api/fleet/signals?from&to` resolves the VTN's events into per-VEN bands —
"ven-3 was under a 3 kW import limit from 09:10 to 09:40" — using the same
interval rule (`lab-core`) the VEN plans against, so a band drawn here and the
limit actually applied there cannot disagree about when an interval runs.

The Fleet page shades those windows behind the power curves, because a dip at
09:15 means something different depending on whether a limit was in force. The
Signals page (`/signals`) draws them per VEN as a timeline: one row per site,
one block per interval, coloured by payload type. A VEN under nothing is absent
rather than an empty row — it was not targeted, and listing it would imply it
was.

An event the BFF cannot parse is counted and shown, because fewer bands than
the VTN sent must not look like a quiet grid.

Where events overlap, a VEN's bands are the **winning** ones: the feed ranks
them with the rule the VEN applies (`lab_core::event_priority`: lower priority
number first, an absent priority last, the newer event at equal priority), so a
priority-1 price for ven-3 replaces the open price for ven-3 only. The Fleet
page's **Tariffs** card draws one import curve and one export curve per
distinct tariff — VENs with identical price bands are one tariff, whichever
event carries it — each labelled with the short event name and the number of
VENs (`g3 · 6 VENs`) and listing the VENs on hover. A split of the fleet over
several tariffs (a staggering experiment) is shown, never reported as
disagreement. The card draws the VTN's events as they stand now, so hours
before a tariff change are drawn with the new tariff (GB-66). The same curves
for the **next 48 hours** sit above the Fleet plan chart as **Planned tariffs**,
and both charts span now to 48 hours ahead (the VENs' default plan horizon), so a
price step sits over the plan change it caused. Beside them, dotted, is the tariff
the VENs **plan with**, read from their plans and grouped the same way
(`assumed by the VEN · 20 VENs`): where nothing is announced, a VEN still plans
every hour at a price it filled in itself, and this is that price. Pinned by
`tests/features/fleet_tariff_groups.feature` and, for the assumed tariff,
`tests/features/fleet_steering.feature`.

**What to test:**
- `tests/features/fleet_telemetry.feature`
- `VTN/bff/src/fleet.rs`, `VTN/bff/src/fleet_reactions.rs`,
  `VTN/bff/src/fleet_signals.rs` and `VEN/src/controller/telemetry_port.rs`
  unit tests

---

## 12. Staggering a Fleet's Response
**Description:**
A VTN asks many VENs to respond to one event but does not want them all to act on the same instant, because a synchronised step is itself a grid disturbance.

**Characteristics:**
- One event, many VENs
- `intervalPeriod.randomizeStart` gives the window within which each VEN may delay its start

**Typical Signals:**
- Any event with a window: SIMPLE, capacity limit, dispatch, price

**What to test:**
- Two VENs given the same event begin at different times, each inside the declared window
- A VEN keeps its offset across polls, and says how long it delays (an Info notification)
- Reports keep their requested cadence and are not delayed
- `tests/features/ven_simple_levels.feature` — "Two VENs begin a randomized event at their own offsets"

---

## 13. Editing the Tariff and Watching the Fleet
**Description:**
An operator changes the price schedule the fleet is told about and wants to see what the fleet does with it, without writing JSON or re-seeding the lab. The VTN UI's **Tariff** page loads an existing tariff event into a draft, lets the operator edit it, shows it beside the live tariff and the fleet's power, and publishes it.

**Characteristics:**
- The most common declaration is *one day of prices that repeats forever*: the intervals are sent once and `event.duration = "P9999Y"` repeats them. `P7D` repeats for a week; a duration shorter than the day drops the surplus intervals.
- The editor writes the recurrence only through `event.duration`, never a private field.
- Publishing creates a new event with a higher priority than the ones carrying the same signal; existing events are left unchanged.
- **Copy an event** loads a stored tariff as a new draft named "Copy of …", moved to its current occurrence; the original stays as it is.
- **Publish to** picks whom the event reaches, the same picker as on Steering (UC 16): the whole fleet (no targets), a tag, or VENs ticked one by one. The publish dialog names them, and says so when a copy goes to other VENs than its original.
- Every published price declares its unit and currency (`payloadDescriptors`).
- A repeating series repeats by elapsed time, so across a clock change it no longer follows local midnight; the page says so.
- Whole-series edits are a table of operators: scale, shift (wrapping inside a repeating pattern), cap, add to a range of hours, and flat / two-tier / three-tier templates. The series can also be shaped on the chart: drag a band's value (snapped to the signal's step) or a row boundary (snapped to its interval grid). A drag on any repetition edits the one pattern, so all repetitions move.
- After publishing, the page compares the fleet's *planned* import and export from just before the publish with now, per direction (energy and peak), and says how many of the targeted VENs have replanned (a VEN counts once the plan it works to was adopted after it saw the published event, so a routine replan before its poll does not); until all have, the change is marked not final. It reads the fleet plan feed, so it is the same after a reload.
- A tariff edited in place (the same event, a new `modificationDateTime`) is a new version: each VEN traces it as an arrival and replans, so the edit reaches the plan within a poll interval (`tests/features/ven_rate_system.feature`)

**Typical Signals:**
- `PRICE`, `EXPORT_PRICE` (`IMPORT_CAPACITY_LIMIT` / `EXPORT_CAPACITY_LIMIT` use the same workbench on the Steering page, UC 16; `GHG` later)

**What to test:**
- The wire profile declares `PRICE` as per-kWh in EUR (`GET /api/signals/registry`)
- A draft that repeats forever previews as repeating, resolved by the interval rule the VEN uses
- A tariff published with a recurrence is in force on the second day on the VEN
- A stored repeating tariff loads as its 24-interval pattern, not as an expansion
- The fleet plan: after a VEN adopts a plan it is on `GET /api/fleet/plan`; after a replan, "now" follows and an instant before the new price still answers with the earlier plan (`tests/features/fleet_plan_feed.feature`)
- A price dragged up on the chart in a browser changes one grid price to the value the drag readout showed; publishing it creates a second event carrying that price and `P9999Y`, the VEN's `/tariffs` shows it, and the fleet plan holds a plan the VENs adopted after the publish that the plan of a second before it did not (`@ui` scenario in `tests/features/tariff_editor.feature`)
- `tests/features/tariff_editor.feature`; the unit behaviour is in `VTN/ui/src/__tests__/signalDraft.test.ts`, `recurrence.test.ts` and `Tariff.test.tsx`

---

## 14. Comparing the Fleet With and Without Planning
**Description:**
A lab operator wants to see what planning is worth: the same fleet, the same day, once planning
and once dispatching like a HEMS that does not plan. That needs one switch for the whole fleet,
a view of what the fleet expects to draw either way, and a way back.

**What the lab does:**
- **Switch** on the VTN UI's Fleet page: per VEN (the Fleet command column) or for all (Fleet
  objective, Apply to all; one VEN every 10 s, so their replans do not solve at once). The BFF
  publishes a retained command on the VEN's `command/objective` leaf; the VEN applies it and
  reports the objective, its source ("fleet") and the accepted objectives back on its
  `objective` leaf. The Objective column shows what each VEN reports, and "pending" until it
  reports the command applied.
- **Before and after:** the Fleet plan card (the fleet's adopted plans summed, `GET
  /api/fleet/plan`) names the objectives the fleet runs under and compares the plan as of just
  before the first VEN of the newest switch changed (the BFF notes when each VEN's objective
  changed) with the plan now, the way the Tariff page compares a published tariff: "n of m VENs
  replanned", the planned import and export energy and peak before against now, and a chart that
  opens on the planned power (kW), the quantity the tariffs above it act on, with the faint "before"
  curve beside it, accumulated energy (kWh) one click away. Accumulated energy is the quickest
  reading of a total: each VEN's plan shows its effect the moment that VEN has replanned. The experiment is the same fleet under one objective and then the
  other, one after the other. Every
  VEN also reports a `USAGE_FORECAST` to the VTN, ad hoc: at once when its plan's objective
  changes, else every 15 minutes (`WIRE_PROFILE.md` v3).
- **Reading the comparison:** the opportunistic baseline serves the same demand: an EV left
  plugged in is charged at once (no request) or by its deadline (`BY_DEADLINE`), never left idle.
  Its saving against the planners is the tariff's shape, not knowledge: the latest start is
  price-blind. Planned import energy alone does not say whether the owners got the charge they
  needed; the **Service delivered** card beside it does: over the span since the switch and the
  equal span before, the unserved energy (an EV that left below its target, a tank below its
  comfort floor, a job past its deadline, summed over the fleet and per VEN and asset) and the
  carry-over (the change in energy held in batteries, EVs and tanks), with how many VENs each side
  is built from. A window older than the raw telemetry (seven days) is shown as unavailable, never
  as zero. Carry-over depends on where in the day each window starts and ends.
- **Drill-down:** a row opens to that VEN's adopted plan (net and per-asset power, from the same
  plan store, `GET /api/fleet/vens/:ven/plan`); under the opportunistic objective it is a
  simulated forecast.
- **Release:** Release (per row) or Release all withdraws the command and each VEN returns to its
  profile objective. A change made on the VEN UI afterwards stays.
- **Restart:** a VEN restarted while commanded applies the retained command again; after a
  release it starts on its profile objective.

**What to test:**
- `tests/features/fleet_objective_control.feature`: one VEN and the fleet switched, the VEN
  reporting the fleet as source, release, a refused objective, the plan from before a switch and
  the VEN's new plan, the ad hoc usage forecast, the Fleet page's comparison and accumulated chart
  (`@ui`), restart (`@resilience`)
- The VEN side of the same objective: UC-19 in `HEMS-USE-CASE-OBSERVATION-MANUAL.md`

---

## 15. Reading the Site's Forecasts From the Broker
**Description:**
Something outside the VEN (a digest, an advisor that picks the best hour for a load) wants to know
what the PV array will produce over the next two days. It should read that from the broker like any
other feed, without a VEN's REST plan and without a database.

**What the lab does:**
The `lab-forecaster` container reads the site's weather forecast and PV measurement from the broker
and the array geometry from the VEN profile, and publishes retained messages under
`<root>/forecast/<site>/`: `pv/<array_id>/power_kw` for each array, `pv/total/power_kw` for their sum,
and `status`. A reader that subscribes late gets them at once.

- **What a payload says:** the series (`values`, average kW per `step_s` from `start`), who made it
  (`producer_id`, `model_version`), when (`generated_at`) and until when it holds (`valid_until`; the
  freshness limit is `valid_until - generated_at`, 90 minutes). It declares that it is power in kW,
  positive for generation, natural (uncurtailed) generation, read as the average over each step. The
  horizon is what the weather feed provides (`coverage_h`), never padded.
- **Heartbeat:** every recompute republishes, also when nothing changed, so a reader judges freshness by
  `valid_until`, not by whether the numbers moved.
- **Health:** the retained `status` carries `state` (`ok`, `cold_start`, `weather_stale`, `degraded`,
  `offline` by last will), the age of each input and, per array, whether snow cover is observed from a
  PV measurement. When the weather is stale the forecasts are not refreshed.
- **One producer per site:** a second forecaster refuses to start while another producer's status is live.
- **Snow:** with a PV measurement configured, a panel that produces far less than the weather predicts in
  the cold is forecast covered, the same conclusion the VEN's PV asset reaches.

Contract: `docs/architecture/forecast_publication.md` and `docs/reference/WIRE_PROFILE.md#v4`.
`base_load/power_kw` (hourly, 48 h, learned from the base-load measurement, a labelled flat cold-start series until there is history) is published too. A VEN with `FORECAST_MQTT_HOST` set (ven-1) plans on these series while they are fresh and on its own computation otherwise; its Weather page shows, per series, the source in use, the model, the age of the newest message and why one was refused, and its forecast-accuracy samples name the forecaster's `model_version`. Beyond the hourly series, a far PV series for the site (`pv_far/total/power_kw`, 3 h steps, as far as the weather's three-hour forecast reaches, about 9 days) is published for display, e.g. the home console's 9-day curve; the VEN does not plan on it.

**What to test:**
- `tests/features/forecast_publication.feature`: a weather forecast becoming a declared retained PV
  forecast, the status, a stale weather forecast, the base load from the first measurement, the far
  PV series from the three-hour samples
- `tests/features/ven_forecast_feed.feature`: a VEN planning on a fresh PV and base-load forecast, refusing
  a message without its unit while keeping the last valid one, and computing the series itself once the
  received one has expired; `GET /weather` names the source each time
- The payload and engine rules at unit level: `lab-forecast/src/forecast_payload.rs`,
  `forecaster/src/engine.rs`, `forecaster/src/dispatch.rs`

---

## 16. Steering the Fleet Toward a Curve
**Description:**
The lab fleet is a simulation built for experiments: an operator wants a fleet that draws a
certain total curve over the next hours and needs to find the conditions that get it there. The
VTN UI's **Steering** page puts every lever on one page and an advisor beside them that tunes the
tariff toward the curve, using the fleet itself as the model. The page is the fleet cockpit: it looks
ahead only, and every chart on it draws the same window, the next 48 h, so a price or limit step sits
above the plan change it causes. What already happened is on the Fleet page.

**What the lab does:**
- **One clock and one time axis:** every time on the page is local time on a 24-hour clock: chart
  ticks, hour tables, the tariff grid and its hour operators, drag labels, messages and the names
  the advisor gives its events ("steering 2026-12-30 21:13 UTC+1"). Every chart, including the
  Outcome section's, draws the same 48 h window with ticks every 6 h at 00, 06, 12 and 18 local
  (`lab-ui/src/localTime.ts`; tests `localTime.test.ts`). The wire stays UTC.
- **The page reads in the order of a visit,** five numbered sections:
  1. **Whom**: the scope chips and the objective. This bar stays in view while scrolling, and the
     VEN checkboxes open only on "Single VENs…".
  2. **The next 48 h**: the signals, the plan and the target.
  3. **Act**: one tab each for the Advisor, Tariff by hand and Limits by hand. The tab is kept in
     the address (`?lever=`).
  4. **Outcome**: a signal's effect.
  5. **Review**: the run log and how far to trust the plan, folded.

  Every per-hour table is a horizontal hour strip: hours left to right, the same order as the charts,
  a heavier rule and the day's name where a day starts, and the quantities as rows. These are the
  target's planned/target/gap, the tariff grid, the advisor's suggested prices and limits, and a
  signal's effect per VEN. Tests: `VTN/ui/src/__tests__/HourStrip.test.tsx`, `Steering.test.tsx`.
- **A tariff that stopped repeating** is named above its chart. Receivers unroll a repeating event for
  at most 2000 intervals from its first one, so a `P9999Y` daily tariff started months ago stops
  applying, and the VENs fall back to the tariff they assume (dotted). The fleet signals list such
  events (`repetitionsEnded`; GB-79). Tests: `fleet_steering.feature` ("A repeating tariff that
  receivers stop early …"), `FleetSignalChart.test.tsx`.
- **The next 48 h:** one card stacks the tariff in force, the limits in force and the plan of the
  steered VENs against the target, on one time axis. The plan is drawn hour by hour over all 48 hours
  even before there is a target.
- **VENs:** whom the page steers is one choice, shown at the top: **Whole fleet** (the default), a
  **tag**, or VENs ticked one by one. It is kept in the address (`?scope=`), so a reload or a shared
  link keeps it. Tags are groups the operator names on the **Vens** page (a chip per tag, "add tag"
  to add one); an event published to a tag reaches every VEN carrying it, including one tagged
  later, because the VTN matches the tag itself. A VEN's name cannot be a tag. The objective
  control commands the chosen VENs (Apply to n selected / Release n selected) under the fleet's rule:
  all or nothing, a VEN that does not accept the objective refuses the command and is named, one
  that has not declared its objectives is skipped and named. The target, the advisor and both
  workbenches use the same choice: the workbenches publish to its targets (the tag itself, for a
  tag). Tests: `VTN/ui/src/__tests__/steeringScope.test.ts`, `Steering.test.tsx`,
  `tests/features/fleet_steering.feature` ("A tariff published to a tag …").

  How the page is used, as stories:
  1. *Steer the whole fleet* (the usual case): open the page; Whole fleet is chosen; set the
     objective, shape the target, run the advisor or publish a tariff, and all of it reaches every VEN.
  2. *Steer a group*: tag the VENs once on the Vens page (`feeder-east`), pick the tag's chip here;
     everything on the page then reads and reaches those VENs only.
  3. *Try a tariff on a few VENs*: tick them, copy the tariff in force in the tariff workbench, change
     it and publish it: it reaches the ticked VENs, and the original keeps reaching the rest.
  4. *Come back later*: the address keeps the choice, so a bookmark opens on the same group.
- **Target curve:** while no target is saved, the editor opens on the plan of the steered VENs as an
  unsaved target, so there is a line to drag at once; it is stored only by Save, and Discard returns
  it to the current plan (a saved default would go stale as the fleet replans, and would read as a
  decision nobody made). "Start from the plan" makes a target of the next 48 hours that equals the plan of
  the steered VENs, hour by hour. "Flatten" makes every planned hour the plan's mean. "Cap" with a
  value in kW keeps every hour at or below it and moves the energy the plan has above the cap into
  the lowest hours, raised evenly and never above the cap, so the target asks for the same energy
  (a fleet can move load but not drop it); with a cap below the plan's mean every hour ends at the
  cap. Hours the plan does not cover take no part and start at 0. The target is advice for the
  advisor only; tariffs and limits can still be published by hand. Then drag the green line on the chart or press an hour's up and down
  arrows (step 1, 5 or 10 kW), then save. The BFF keeps the one target, versioned: a save from a
  page that missed another save is refused and shows the current one; clearing saves an empty curve.
- **Gap:** per hour the planned net power of the steered VENs (positive = import), the target and
  the gap, and the mean gap over the complete hours. An hour not every steered VEN plans is marked
  "n of m VENs" and left out. While edits are unsaved the gap is not shown: it is always the
  BFF's, measured on the saved target.
- **How far to trust the plan:** the chart shades ± the plan's mean error for each hour's lead
  time (under 1 h, 1–6 h, 6–24 h, 24–48 h), from plan-against-measured history of the same VENs;
  a table lists each band's error, bias and hours, and a band with less than 24 hours of history
  says so instead of showing a figure.
- **Signals:** a tariff workbench and a limits workbench (import and export capacity limit in kW,
  drawn on their own axis and ending with their interval). Both look the same 48 h ahead and no
  hours back; "New tariff" and "New limit" start 48 empty hourly rows from the next hour; publishing
  works as on the Tariff page (which keeps its 6 h back, 18 h ahead and 24 new rows). **Pattern (hours)**
  sets the length a repetition shifts by: 24 for a daily tariff, also from a 48-hour new draft
  (the hours past it are dropped; a longer pattern adds empty hours). An event
  loaded whose pattern began in the past (a daily tariff from September) is moved forward by whole
  periods to the occurrence current now, and a note says where it began: receivers expand a
  repetition from its first interval for at most 2000 intervals, so an old start would spend them on
  the past. The tariff chart draws, dotted, what the largest group of VENs plans with.
- **Advisor:** above Start, a checklist says what Start needs and what is there: a saved target, a
  tariff to start from, and for limits each VEN's reach. Where the VTN announces no tariff to the
  steered VENs (e.g. a repeating tariff that stopped, GB-79), the advisor starts from the tariff they
  plan with, read from their plans. Start advisor publishes one event of its own: the steered VENs' tariff held hour by
  hour over the target, targeted at them, winning over the price events in force. Each round
  raises both prices of an hour whose plan is above the target and lowers them where it is below
  (gain × gap, capped per round, on the price step, within the editor's range), updates that one
  event in place, waits until every steered VEN has a plan adopted after it saw the update (at most
  5 minutes, else the round is marked partial), and measures the gap again. After a round it
  estimates how strongly each hour answered and adjusts that hour's gain. Accept and publish runs
  one round; Run n rounds (1 to 10) runs them by themselves. A run stops when the mean gap falls
  below the threshold, after two rounds without improvement, or when its rounds are used up; Stop
  ends it between steps. Undo deletes its event, so the tariff in force before applies again.
  Every round is shown (hours changed, replans, mean gap) and kept by the BFF: a reload shows the
  run as it stands, a closed browser does not stop it, and a run waiting when the BFF restarts is
  shown interrupted, its event still on the VTN for Undo.
- **Steer with** prices (as above), import limits, or both. With limits, Start also publishes one
  import-limit event per steered VEN over the target, each hour at the most the VEN reports it could
  import, so publishing it changes nothing. Each round then gives every hour whose plan is above the
  target (by more than the threshold) limits that add up to the target: the excess is shared by each
  VEN's room (its planned import minus the lowest it can reach, never below zero import), no VEN is
  limited below what it can reach, and what no VEN has room for is shown as "No room for". Limits only
  tighten within a run. After the round the run shows the unserved energy: the planned import above
  each VEN's limit, in kWh. With limits only the tariff event is published but never changed. Undo
  deletes the tariff event and every limit event.
- **Common import limit** is the fourth choice: one import-limit event for every steered VEN, with
  one cap per hour instead of a share per VEN. Start publishes it at the most any of them could
  import; each round sets the highest cap (0.1 kW steps) under which the VENs' imports, each its plan
  held to the cap but never below what it can reach, add up to the target, and never below the lowest
  reach among them. A VEN that cannot come down to the cap is "No room for" and unserved energy. It is
  one line on the charts and the same rule for every site; the per-VEN split meets the target more
  exactly and leaves VENs without flexibility alone.
- **Fleet envelope.** The limits chart and the plan chart draw the fleet's import limit as a wide
  line: the sum of the chosen VENs' import limits, only where every one of them has one (a VEN with
  no limit is not capped, so a partial sum is no fleet limit). The VENs' reach comes from their fleet telemetry
  (each VEN publishes its headroom along its plan on a new plan and every 5 minutes), and the target
  chart draws it as the fleet's "Lowest reachable" line under the plan. A VEN that has not reported
  its reach cannot be limited, and Start says so.
- **Freeze forecasts during the run** (ticked by default): Start pins the steered VENs' forecast
  inputs, the weather forecast and the lab-forecaster's series they hold at that moment, for at most
  6 h, so between rounds the plans change only because of the prices and limits; simulated usage is already
  the same for the same day. The run's chip says how many of its VENs report "pinned", the Fleet page
  marks each pinned VEN and the VEN's Weather page says "Pinned by the fleet until …". Every end of
  the run releases the pins (stopped, done, failed, undone); an interrupted run releases them on Undo
  or when the 6 h run out.
- **A signal's effect:** after a tariff or limit is published from the workbench, its before/after
  card shows, besides the fleet's plan before and after, one row per targeted VEN, with its change of
  planned kW per hour from left to right (red: more import, green: less) and then its totals: whether it
  replanned (or had no plan before), its net energy change, the energy each asset planned more and
  less of (e.g. `ev +7.0 / −7.0 kWh` for a shifted charge) and what its new plan costs more at the
  tariffs each plan was made with. Above the rows, the freedom the signal took: for limits the
  reachable import they cut away (kWh), the VEN-hours it touched (hours × targeted VENs), and the
  extra cost. "Before" is the plan each VEN had stored just before the signal, so a replan the VEN
  would have made anyway counts too; freezing the forecasts keeps that small. Below the rows, a
  chart draws one VEN's plan per hour after the signal, with the plan before it faint: the first
  VEN with compared hours, or the row the operator clicks.
- **The effect of any earlier event:** the Steering page's "A signal's effect" card lists every
  event on the VTN, newest first. Choosing one shows the same before/after card for it, measured
  from the event's creation. Tests: `VTN/ui/src/__tests__/SignalEffectCard.test.tsx`,
  `SignalEffectTable.test.tsx`; the effect route's BDD in `tests/features/fleet_steering.feature`.
- **Run log:** every kept run, newest first: when it started, its VENs, what it steered with, its
  state, rounds, the mean gap before and after, the last round's unserved energy, frozen or live, and
  a CSV with one row per round and hour (round 0 is the gap before the first round): published and
  measured time, strategy, target, plan, gap, the prices an hour changed from and to, the fleet limit
  and what had no room, and the round's unserved energy.

**What to test:**
- `tests/features/fleet_steering.feature`: a group objective, the versioned target and a refused
  stale save, the plan of the next 48 hours before any target, a capped target that keeps the plan's
  energy as far as the hours below the cap have room, a flattened target, a target from the plan with no gap, a capacity limit reaching the VEN declared, one
  advisor round published in place and measured after the replan, and Undo; a frozen run pinning its
  VEN until undone, and its CSV; a limits run holding the VEN to its share with its limit event, and
  Undo deleting it; a published tariff's effect showing the targeted VEN replanned and the VEN-hours
  it touched
- Unit behaviour: `VTN/bff/src/steering_shape.rs` (flatten, cap and water-fill), `steering_advice.rs`, `steering_run_tests.rs` (a whole run in
  virtual time, pins and releases), `steering_run_log_tests.rs` (list and CSV), `steering_limits_tests.rs` (the split and the
  unserved energy), `steering_flexibility_tests.rs`, `fleet.rs` (the `flexibility` leaf), `fleet_command.rs`
  (`pin_vens`); the VEN's `entities/forecast_pin_tests.rs`, `services/forecast_pin.rs`,
  `controller/weather_port.rs`, `tasks/fleet_command.rs`, `services/fleet_flexibility.rs`,
  `tasks/fleet_flexibility.rs`; `signal_effect_tests.rs`; `steering_event.rs`, `steering_gap.rs`, `plan_accuracy.rs`,
  `replan_progress.rs`; the SQL against a throwaway Postgres in `steering_sql_tests.rs`
  (ignored unless `STEERING_TEST_DATABASE_URL` names a `steering_test` database); the UI in
  `VTN/ui/src/__tests__/TargetEditor.test.tsx`, `AdvisorPanel.test.tsx`, `advisorDraft.test.ts`,
  `advisorLimits.test.ts`,
  `planAccuracy.test.tsx`, `Steering.test.tsx`, `SteeringChart.test.tsx`, `AdvisorRunLog.test.tsx`,
  `Fleet.test.tsx`, `SignalEffectTable.test.tsx`; the VEN UI's `Weather.test.tsx`

---

## Notes
If the system can reliably handle all use cases above, it already matches the majority of real-world OpenADR deployments. More complex scenarios (stacked markets, transactive energy, multi-program arbitration) typically build on these fundamentals.

