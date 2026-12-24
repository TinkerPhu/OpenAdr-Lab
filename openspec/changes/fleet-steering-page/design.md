# Design

## Context

See proposal.md for why. What exists and shapes the approach:

- **The Tariff page (`VTN/ui/src/pages/Tariff.tsx`):**
  - Loads an event as a pattern (`useEventPattern` → BFF `signal_workbench::pattern`).
  - Edits a `SignalDraft` (`utils/signalDraft.ts`) in a grid (`TariffGrid`), by operators (`OperatorToolbar`,
    `utils/signalOperators.ts`) and by dragging on the chart (`DraftEditLayer`, `utils/chartEdit.ts`).
  - Previews it through `POST /api/signals/preview`, which uses the receivers' own interval rule.
  - Publishes with `PublishDialog`. That builds the body only with `toEventInput`, which writes the payload
    descriptors from the registry.
  - The editable types are those in `EDITOR_FACTS` (`utils/signalRegistry.ts`): PRICE and EXPORT_PRICE.
    The wire table `lab_core::wire_contract::EVENT_QUANTITIES` already defines IMPORT_/EXPORT_CAPACITY_LIMIT
    in kW.
- **The Fleet page (`pages/Fleet.tsx`):**
  - Commands objectives per VEN (`PUT /api/fleet/vens/:ven/objective`) or for all
    (`PUT /api/fleet/objective`), through `fleet_command::{validate, fleet_targets, command_fleet}`. Those
    publish retained MQTT commands, spaced so the VENs' solves do not coincide.
  - Shows the fleet plan (`GET /api/fleet/plan?at=`, `fleet_plan::fleet_plan`, summed with
    `fleet_history::sum_over_grid`).
  - Shows the before/after comparison (`PlanComparison`, `utils/planDelta.ts`).
- **"Has the VEN replanned since the change"** is decided twice, differently:
  - In the UI, `planDelta.ts::replanProgress`: a plan adopted after the instant.
  - In the BFF, `fleet_reactions::reactions`: the first plan cycle after the VEN reported it saw the event,
    within `REPLAN_WINDOW`.

  The UI's rule also counts a periodic replan that happened before the VEN polled the event.
- **An event update in place is handled** (VTN_ARCHITECTURE §4.3): the VTN increments the version, the VEN
  notices on its next poll (30 s) and replans.
- **The BFF stores everything the advisor and the accuracy figure need:**
  - every published plan for 7 days (`lab_recorder.fleet_plan`, `PLAN_RETENTION_DAYS`);
  - 1-minute power means per VEN (`fleet_telemetry_1m`);
  - the VENs' decisions (`fleet_trace`).

  Tables are created at startup (`fleet_store`).

## Goals / Non-Goals

**Goals:**
- Every concept on the page is computed once:
  - the gap, accuracy and replan progress in the BFF;
  - series editing in one shared editor;
  - event bodies by `toEventInput`.
- The advisor is a plain feedback loop on the real fleet, explainable round by round.

**Non-Goals:**
- No what-if planning and no VEN change. The fleet is the model.
- No objective transport over OpenADR (user, 2026-12-24).
- The advisor changes only prices. Limits and objectives stay the operator's levers.
- One advisor run at a time for the whole lab.
- No learned price response beyond the per-hour sensitivity estimate in D7.

## Decisions

### D1 Steering page composed from shared components
The Tariff page's workbench (event choice, chart with draft overlay, grid, operators, publish) becomes a
component, `SignalWorkbench`, for one signal kind (D4). The Fleet page's objective controls become `ObjectiveControl`, which takes a
list of VEN names, so it serves one VEN, a ticked group and all. Tariff and Fleet then render these components,
and Steering renders them beside the target and advisor panels.
- *Alternative:* a Steering page with its own copies, or replacing the Tariff page. Rejected: the first is
  forbidden by one-concept-one-function, and the second was declined by the user.

### D2 One editable step series for drafts and the target
`DraftEditLayer`, `TariffGrid` and `chartEdit` are generalised from `SignalDraft` columns to an
`EditableSeries`: intervals, plus one value column, plus an entry giving step, min, max, label and unit. A
signal column gets its entry from the registry. The target curve gets a local entry (kW, step chosen at 1, 5
or 10 kW, no wire facts), because it is never sent to a VEN.
- The per-hour up and down controls are one more input mode on the same series. They call the same
  `setValue`.
- *Alternative:* a separate target editor. Rejected: it would be a second drag-and-snap implementation.

### D3 Target stored in the BFF; gap computed there
- **Storage:** table `lab_recorder.steering_target`, one current target with a version, so an edit from a
  stale page is refused rather than lost.
- **Routes:** `GET/PUT/DELETE /api/steering/target`, and `GET /api/steering/gap?vens=`.
- **The gap:** the fleet plan summed over the chosen VENs (`fleet_plan::fleet_plan` with the plan list
  filtered), resampled to hours with `lab_core::time_series`, minus the target. Each row carries
  `contributingVens`, and incomplete hours are flagged.
- **Readers:** the page and the advisor both read this one function, `steering::gap`.
- **A new target starts from** `gap`'s planned column, so it starts as the current plan.

### D4 Capacity limits in the editor: a second signal kind
`EDITOR_FACTS` gains IMPORT_CAPACITY_LIMIT and EXPORT_CAPACITY_LIMIT: step 1 kW, min 0, max 1000, 60-minute
grid. Units come from the wire as for prices, so the descriptors are right by construction.

A limit cannot be drawn on the tariff's axis, and unlike a price it ends with its interval. So the two are
declared as data in `utils/signalKinds.ts` (`TARIFF_KIND`, `LIMIT_KIND`):
- payload types;
- line labels and colours;
- axis;
- how a value holds: `until-next` or `within-band`.

The chart (`FleetSignalChart`, `SignalLinesChart`), the VEN grouping (`tariffGroups`) and the rows
(`tariffRows`: `tariffLineRows` or `bandLineRows`) take a kind and never branch on which one it is.
`SignalWorkbench` takes a kind, lists only that kind's events, and can start a new empty draft
(`newDraft`), since a first limit has no event to start from.

### D5 Objective groups
`PUT /api/fleet/objective` takes an optional `vens` list. `fleet_command::fleet_targets` filters the fleet
to it before validating, and refusals and skips are reported as today. `command_fleet` keeps its spacing.
- *Alternative:* the UI calls the per-VEN route in a loop. Rejected: it would lose the spacing.

### D6 The advisor's event: published once by the page, rewritten in place by the BFF
**Starting a run:**
- The page unfolds the live tariff over the target window into a non-repeating hourly draft. The unfolding
  is done by the BFF preview, with the receivers' rule.
- The draft targets the chosen VENs and takes the priority that supersedes the current price events
  (`supersedePriority`).
- The page publishes it with `toEventInput` and hands the new event id to `POST /api/steering/runs`.

**Each round:** `steering::rewrite_values`:
- reads the event back;
- checks with `PayloadReader` that each price is declared on the event itself in the lab's unit, and
  refuses otherwise;
- replaces the values of the hours that changed;
- `PUT`s it back reduced to the VTN's `EventRequest` fields (`objectType`, `programID`, `eventName`,
  `duration`, `priority`, `targets`, `reportDescriptors`, `payloadDescriptors`, `intervalPeriod`,
  `intervals`).

The price range and step come from the editor's `EDITOR_FACTS` entry for PRICE, handed to the run by the
page, so the BFF keeps no second copy of them.

Descriptors, timing, targets and priority are never written by the BFF.

**Undo** deletes the event, and the earlier tariff applies again.

- *Alternatives:*
  - A new event per round: rejected, because priorities would run down to 0 and tie, and the VTN would fill
    up.
  - Moving `toEventInput` to the BFF: larger, and not needed, because the advisor only changes numbers.

### D7 The suggestion rule
For each complete hour h with gap g_h (planned − target, kW):
- the change is Δp_h = clamp(k_h · g_h, ±Δmax);
- it is applied to PRICE and, if the event carries it, EXPORT_PRICE;
- it is snapped to the signal's step and clamped to its range;
- hours with |g_h| below the step's effect, or incomplete hours, are left unchanged.

**The gain:**
- k_h starts at `k0` = 0.005 EUR/kWh per kW. Δmax is 0.10 EUR/kWh per round.
- After a round, the hour's sensitivity is estimated as s_h = Δplan_h / Δp_h, but only when Δp_h was at least
  one step and s_h < 0 (higher price, less import).
- With a valid estimate, k_h = damping / |s_h| (damping 0.7), clamped to [k0/10, k0·10]. Otherwise k_h stays.

Raising both prices together moves the whole price level of the hour. That makes import and export less or
more attractive at once, which is what "more or less net import in this hour" asks.

- *Alternatives:*
  - Import price only: weaker in export hours.
  - A model-based inverse: needs a price-response model the lab does not have (non-goal).

The rule is a pure function (`steering::suggest`) with unit tests on numbers.

### D8 Waiting for replans: one rule, in the BFF
`replan_progress::replan_progress` decides it for both readers. A VEN counts once the plan it works to was
adopted after its reference instant:
- **With an event:** the instant it reported seeing the event at or after the change (`seen_since`, the
  first `OpenAdrArrived` trace since then). The VEN traces an event again for each new version (GB-63;
  checked on Node1 2026-12-24: one event seen in 2 versions by all 20 VENs), so this is the current version.
  A routine replan before the poll does not count.
- **Without an event** (an objective switch): the change instant.

`GET /api/fleet/plan` returns it as `replanProgress` when asked with `since` (plus `eventID` and `vens`).
`PlanComparison` reads it, and `planDelta.ts::replanProgress` and its tests are deleted.

The advisor waits on the same function. It polls every 10 s, and times out after 5 minutes by default.

### D9 Runs as a BFF task with stored state
**Storage:** one row per run in `lab_recorder.steering_run`: the state in a column, the whole run (target snapshot, VENs, settings, event id, baseline gap, gains, pending suggestion, rounds with published values, replan progress and gap) as JSON. Every step is saved before the next begins.

**Running:**
- One tokio task per active run. Clock and sleep are injected (determinism rule), so tests run a whole run
  in virtual time against a mock VTN client and a test database.
- When the BFF starts, any run left in `suggesting` or `waiting` is marked `interrupted`. It is not resumed
  silently.

**Routes:** `POST /api/steering/runs`, `GET /api/steering/runs/current`, `POST …/accept`, `POST …/stop`,
`POST …/undo`.

**Stop rules:** rounds used up, mean gap below the threshold, or no improvement for two rounds.

### D10 Plan accuracy as stored hourly comparisons
**An hourly job, `plan_accuracy::refresh`, writes `lab_recorder.fleet_plan_accuracy`.** For each VEN, each
finished hour h and each lead L ∈ {0, 1, 6, 24} h, it stores:
- the mean of the plan that was current at h − L over that hour;
- the measured mean, from `fleet_telemetry_1m`, needing ≥ 50 minutes of data.

Rows are kept 30 days. The plan "current at h − L" is found with the same query rule as
`fleet_plan::latest_plans_at`, extended to a batch of instants. The hour mean of a plan reuses `parse_slots`
and `lab_core::time_series`.

**`GET /api/fleet/plan-accuracy?vens=`** sums plan and measurement over the chosen VENs for hours where every
one of them has both. It returns MAE, bias and hour count per lead band, and marks a band with fewer than 24
hours as not enough history.

**The chart** maps each slot's lead (slot start − now) to its band.

This is the method of the 2026-12-21 analysis, so the page reproduces that week's figures (test fixture).

## Risks / Trade-offs

- **Hours are coupled.** Raising 18:00 pushes load into 17:00 or 19:00. → The loop corrects the neighbours in
  the next round, damping limits overshoot, and "no improvement for two rounds" stops oscillation.
- **Solves pile up.** Every targeted VEN replans after each update. → The VENs' polls are already 30 s apart
  per VEN and not aligned. The round waits for all of them. Rounds are capped at 10.
- **Noise.** A periodic replan or a PV forecast update moves the plan between rounds independently of the
  price. → The gap is always measured on the current plan, so the loop tracks it. The sensitivity estimate
  is skipped when its sign is wrong.
- **Abandoned runs.** A run left behind by a crash keeps its event live. → It is shown as `interrupted`, with
  Undo.
- **A stale target edit** from another device. → The version check in D3.
- **The accuracy job's cost on Node1.** About 20 VENs × 24 hours × 4 leads of plan lookups an hour.
  → The job runs incrementally, only over hours not yet stored.

## Migration Plan

New tables are created at BFF start (`CREATE TABLE IF NOT EXISTS`, as in `fleet_store`). The accuracy table
fills hour by hour; a first run backfills the 7 days of plans still stored. No data migration. Rollback is a
redeploy of the previous BFF and UI. The new tables stay unused.

## Open Questions

- The default gain `k0` and Δmax are first guesses. The first runs on the lab fleet tune them, and the values
  stay settable per run.
