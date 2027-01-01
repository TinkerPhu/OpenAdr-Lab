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
An operator changes the price schedule the fleet is told about and wants to see what the fleet does with it, without writing JSON or re-seeding the lab. The editor on the VTN UI's **Steering** page (UC 16) holds a 24-hour pattern that repeats every day, draws it beside what is in force and what the VENs plan with, and publishes it in place of the tariff in force.

**Characteristics:**
- The editor edits only *one day of prices that repeats forever*: the intervals are sent once and `event.duration = "P9999Y"` repeats them. The recurrence is written only through `event.duration`, never a private field.
- **The pattern moves with time.** The rows hold the day once, starting at the interval that holds now: as an hour passes, it moves from the front to the end (the same time tomorrow). The chart shows the next 48 h with the pattern drawn twice.
- **60 or 15 minutes** per interval. Switching to 15 minutes splits each hour into four equal quarters; switching back takes the mean of the quarters, and refuses while a quarter is empty. At 15 minutes the rows scroll sideways, and a drag on the chart scrolls them to the edited column.
- **A price step** of 0.01 or 0.001 EUR/kWh for typing and dragging (1 or 0.1 kW for limits).
- **Selection like a spreadsheet:** the last edited cells stay selected; click, Shift-click (a range), Ctrl-click (add or remove); Enter writes the typed value into every selected cell, the arrow keys move, Esc clears. A paste fills along the intervals, one line per signal. The selection is the page's: it is shaded on the editor's chart and on the fleet plan, on both days.
- **Load current…** loads the tariff in force for the chosen VENs. When they have different tariffs, it asks which one, listing each with its VENs; where the VTN announces nothing, it offers what the VENs plan with.
- **Set, Add, Gain ×** under the rows change the selected columns at once: of one row (import or export price, import or export limit) or of all rows, each result snapped to the step and kept inside the range; an empty cell stays empty unless it is set (`cellOperations.test.ts`, `CellOperations.test.tsx`; `tariff_editor.feature` "An amount added to the selected columns …").
- **Saved drafts** are kept by the BFF by name: **Save as…** and the **Saved ▾** list (load, delete). Save as on a pattern loaded from a Published tile, unedited, also names that tile: the tile stays and shows the saved name (user decision 2027-01-01).
- **Publish** starts the pattern at the interval holding now and removes, for the chosen VENs, every still-active event of the same kind (tariff or limits); expired events stay as history. An event that also reaches VENs not chosen stays, and the new one wins over it by priority. The dialog names what it removes and how far ahead receivers read it today: each VEN unrolls a repeating event at most 2000 intervals ahead of its now (83 days at 60 min, 20 days at 15 min), so a persistent pattern applies for as long as it is declared.
- **No banners:** what keeps Publish disabled (an empty cell, a value out of range) is marked on the cell and named beside the button.
- Every published price declares its unit and currency (`payloadDescriptors`).
- A repeating series repeats by elapsed time, so across a clock change it no longer follows local midnight.
- A tariff edited in place (the same event, a new `modificationDateTime`) is a new version: each VEN traces it as an arrival and replans, so the edit reaches the plan within a poll interval (`tests/features/ven_rate_system.feature`)

**Typical Signals:**
- `PRICE`, `EXPORT_PRICE` (`IMPORT_CAPACITY_LIMIT` / `EXPORT_CAPACITY_LIMIT` on the editor's Limits tab under the same rules; `GHG` later)

**What to test:**
- The wire profile declares `PRICE` as per-kWh in EUR (`GET /api/signals/registry`)
- A draft that repeats forever previews as repeating, resolved by the interval rule the VEN uses
- A tariff published with a recurrence is in force on the second day on the VEN
- The fleet plan: after a VEN adopts a plan it is on `GET /api/fleet/plan`; after a replan, "now" follows and an instant before the new price still answers with the earlier plan (`tests/features/fleet_plan_feed.feature`)
- In a browser, for one VEN: Load current loads the published pattern, a price dragged up on the chart changes one row price to the value the drag readout showed, publishing creates an event from the current hour carrying that price and `P9999Y` for that VEN, the VEN's `/tariffs` shows it, and the fleet plan holds a plan the VENs adopted after the publish that the plan of a second before it did not (`@ui` scenario in `tests/features/tariff_editor.feature`)
- Publishing replaces the active tariff of the chosen VENs and keeps their limits; a draft saved by name is listed and deleted (`tests/features/fleet_steering.feature`)
- Unit behaviour: `VTN/ui/src/__tests__/dayPattern.test.ts` (the pattern, its turning with time, 60/15 min, the selection), `PatternRows.test.tsx` (selection, Enter, arrows, paste), `SignalEditor.test.tsx` (load current, 15 min, the publish body, the disabled Publish), `signalDraft.test.ts`, `DraftEditLayer.test.tsx`; `VTN/bff/src/steering_publish.rs` and `routes/steering_publish.rs` (what a publish removes)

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
  changed) with the plan now, the way the Steering page compares a published tariff: which VENs
  have replanned, the planned import and export energy and peak before against now, and a chart that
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

## 16. Steering the Fleet From One Page
**Description:**
The lab fleet is a simulation built for experiments: an operator edits or loads the tariff (or the
site limits) the fleet plans under, publishes it, and wants to see its effect and how the plans
differ from before. The VTN UI's **Steering** page is that one place, the fleet cockpit. It looks
ahead only, and every chart on it draws the same window, the next 48 h. What already happened is on
the Fleet page.

**What the lab does:**
- **One clock and one time axis:** every time on the page is local time on a 24-hour clock (chart
  ticks, hour tables, rows, drag labels, messages); every chart draws the same 48 h with ticks every
  6 h at 00, 06, 12 and 18 local (`lab-ui/src/localTime.ts`; tests `localTime.test.ts`). The wire
  stays UTC.
- **Four cards, top to bottom:**
  1. **VENs**, kept in view while scrolling: whom the page steers and their objective.
  2. **Published**: the last 10 published patterns of the open tab as small tiles: a 24 h line,
     the name (the name it was saved as, if it was), **the lowest peak import** the fleet planned
     with it, then time and audience. The lowest peak is the smallest peak import over the fleet
     plans made while the pattern was the newest publish, counted only once every VEN it reached had
     replanned on it, from each plan's adoption onward ("Lowest peak: not yet" until then). The one
     still in force has a green border. A **double click** loads it into the editor and selects the
     tile until another is loaded; a single click does nothing (user decisions 2027-01-01;
     `PublishedTiles.test.tsx`, `published_peak.rs`, `fleet_steering.feature` "A published tariff
     saved by name keeps its tile …").
  3. **The editor** (UC 13), with a Tariff and a Limits tab. The tabs switch only this card and
     are kept in the address (`?lever=`).
  4. **The fleet plan**: the plan before the last publish against the plan now, then what each VEN
     changed.
- **VENs:** **Whole fleet** (the default), a **tag**, or VENs ticked one by one, kept in the address
  (`?scope=`). Tags are named on the **Vens** page; an event published to a tag reaches every VEN
  carrying it, including one tagged later. A VEN's name cannot be a tag. The objective control
  commands the chosen VENs (Apply to n selected / Release n selected) under the fleet's rule: all
  or nothing, a VEN that does not accept the objective refuses and is named, one that has not
  declared its objectives is skipped and named. The editor publishes to the same choice (the tag
  itself, for a tag). Tests: `VTN/ui/src/__tests__/steeringScope.test.ts`, `Steering.test.tsx`,
  `tests/features/fleet_steering.feature` ("A tariff published to a tag …").
- **One selection of time for the page:** a cell or a drag in the editor, a click or drag on the
  fleet plan, or an hour of the analysis selects that time of day everywhere, shaded on both charts
  and on both days. The editor's rows scroll sideways to bring a selection made elsewhere into view
  (`PatternRows.test.tsx`).
- **A repeating tariff applies for as long as it is declared:** a VEN unrolls a repeating event
  from the repetition holding its now, for at most 2000 intervals, so a `P9999Y` tariff published
  months ago still gives today's and tomorrow's prices (GB-79). Only a chart
  window reaching further than 2000 intervals ahead shows where the receivers stop; the fleet
  signals list such events (`repetitionsEnded`) and the chart names them, past which the VENs plan
  with the tariff they assume (dotted). Tests: `tariff_editor.feature` ("A daily tariff published
  months ago still applies tomorrow"), `fleet_steering.feature` ("A repeating tariff is named where
  receivers stop unrolling it …"), `lab-core/src/event_timing.rs`, `FleetSignalChart.test.tsx`.
- **The fleet plan card:** "Fleet plan: before “…” (time) against now", the page's one plan chart,
  drawn tall. The plan as of one second
  before the newest publish (dashed) against the plan now (solid), with the totals: peak import,
  import energy and the same for export, each with what it was. Faint lines behind the plans show
  the import and export tariff and the import and export limit each plan was made with, read from the
  plans' own slots (solid for now, dashed for before). VENs on different tariffs draw one pair each;
  **Signals ▾** switches each tariff group and each limit on or off, with All and None. The kW axis
  fits the plan, not the limits: a limit far above the plan is cut off at the plot's top edge
  (user decision 2027-01-01; `FleetPlanChart.test.tsx`). Any earlier event can be picked instead of
  the newest. **An objective switch counts as a change like a publish** (user request 2027-01-01): the
  card opens on whichever is newer, the newest publish or the newest switch of the VENs' objectives
  (changes no more than 10 minutes apart form one switch), titled "before “objective switch: min_cost 11
  · opportunistic 9”"; the plan from just before the switch is the old plan, the switched VENs get
  progress chips, and the change table compares them the same way (`SignalEffectCard.test.tsx`,
  `fleet_objective_control.feature` "An objective switch is compared like a publish …").
- **Progress:** one chip per targeted VEN, carrying its name, filled from the left in the order the
  VENs replanned, the rest in number order (ven-2 before ven-10), with the count. A VEN counts once
  the plan it works to was adopted after it saw the event. **A new publish keeps the card:** the
  chart, the totals and the change table of the previous publish stay until the new one's arrive;
  only the bar starts over, empty. A failed refresh keeps what is shown as well
  (`PlanComparison.test.tsx`, `ReplanChips.test.tsx`).
- **What each VEN changed** (always shown): one row per targeted VEN, in number order, with its
  change of planned kW per hour (red: more import, green: less; `·` a change under 0.05 kW; an empty
  cell an hour not in both plans), whether it replanned, its net energy change, the energy
  each asset planned more and less of (e.g. `ev +7.0 / −7.0 kWh`) and the extra cost at each plan's
  own tariffs (`—`: not known, e.g. no hour compared yet, or nothing moved). An hour is compared over
  every plan slot inside it, weighted by the part inside: a plan's 10- and 15-minute slots start at
  the minute it was made, so they cross the hour's edges (`signal_effect_tests.rs`). Above the rows, the freedom the signal took: the reachable import limits cut away
  (kWh), the VEN-hours touched, the extra cost. A click on a row shows only that VEN on the page
  (`?scope=`), so the plan chart above becomes that VEN's plan; there is no second per-VEN chart
  (user decision 2027-01-01). "Before" is the plan each VEN had stored just before the signal, so
  a replan it would have made anyway counts too.

  How the page is used, as stories:
  1. *Try a tariff on the fleet*: open the page, Load current…, change some hours, Publish; watch
     the chips fill and the plan change against the dashed plan before.
  2. *Try it on a few VENs*: tick them; Publish replaces only their tariff, the rest keep theirs.
  3. *Go back*: double-click an earlier tile in Published, Publish again.
  4. *Keep an idea*: Save as… a draft, and load it later from Saved ▾; a published one keeps its
     tile under that name.
  5. *Compare tries*: read the lowest peak under each tile.

**What to test:**
- `tests/features/fleet_steering.feature`: a group objective, a capacity limit reaching the VEN
  declared, a tariff published to a tag, a repetition receivers stop early, a published tariff's
  effect showing the targeted VEN replanned and the VEN-hours it touched, a publish that replaces the
  chosen VENs' tariff and keeps their limits, saved drafts; `tariff_editor.feature` (the editor in a
  browser)
- Unit behaviour: `VTN/bff/src/signal_effect_tests.rs`, `replan_progress.rs` (the finishing order),
  `planned_signals.rs` (the limits a plan held to), `fleet_plan.rs`, `steering_publish.rs`,
  `routes/steering_publish.rs`, `plan_accuracy.rs`; the SQL against a throwaway Postgres in
  `steering_sql_tests.rs` (ignored unless `STEERING_TEST_DATABASE_URL` names a `steering_test`
  database); the VEN's `controller/telemetry_port.rs` (the caps in the plan message); the UI in
  `VTN/ui/src/__tests__/Steering.test.tsx`, `SignalEditor.test.tsx`, `PublishedTiles.test.tsx`,
  `PlanComparison.test.tsx`, `planSignals.test.ts`, `SignalEffectCard.test.tsx`,
  `SignalEffectTable.test.tsx`, `fleetTariff.test.ts`, `Fleet.test.tsx`

---

## Notes
If the system can reliably handle all use cases above, it already matches the majority of real-world OpenADR deployments. More complex scenarios (stacked markets, transactive energy, multi-program arbitration) typically build on these fundamentals.

