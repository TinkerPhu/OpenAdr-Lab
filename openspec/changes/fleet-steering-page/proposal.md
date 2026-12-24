# Proposal

## Why

The lab fleet is a simulation built for experiments: change the conditions (a tariff, a limit, the VENs'
objectives), every VEN replans within about a minute, and the sum of their plans is the fleet's forecast.
Today the parts of that experiment are spread over two pages (Tariff for prices, Fleet for objectives). There
is no way to state what the fleet *should* do, and nothing helps the operator find the conditions that get it
there. A history comparison (2026-12-21, 19 VENs, one week) showed the summed plan is a usable forecast:
about 9 % mean error per hour one hour ahead and 14 % a day ahead. That is good enough to steer by, provided
the page shows how far to trust it.

## What Changes

- A new VTN UI page **Steering**. The Tariff and Fleet pages stay. The parts they share with Steering become
  shared components, so none of it is copied.
- **Signals on Steering:**
  - Import and export price, edited as on the Tariff page today.
  - Import and export capacity limits, which the editor cannot draft today.
- **Objectives on Steering:**
  - Set for one VEN, for a ticked group of VENs, or for all of them.
  - They travel over the existing MQTT command path. There is no OpenADR change (user decision, 2026-12-24).
  - The fleet objective route gains an optional list of VENs.
- **A target fleet curve:**
  - Drawn on the chart by hand, or nudged hour by hour with up and down controls (user decision,
    2026-12-24).
  - Shown over the fleet plan, with the gap per hour.
  - Kept by the BFF, so a reload, another device or a running advisor sees the same curve.
- **An error band on the fleet plan:**
  - Shows how far the summed plan has historically been from the measured power, by how far ahead the plan
    was made.
  - Computed by the BFF from the plans and telemetry it already stores (user decision, 2026-12-24: include).
- **An advisor that runs in the BFF (user decision, 2026-12-24, as recommended).** In each round it:
  - reads the gap;
  - suggests per-hour changes to the import and export price;
  - publishes them once the operator accepts (or by itself for a chosen number of rounds);
  - waits until the targeted VENs have replanned on the new tariff;
  - measures again.

  It updates one event of its own in place instead of adding an event per round. Every round is recorded and
  shown on the page. Stop and undo are always available.
- **One home for a concept the advisor also needs:** "how many targeted VENs have replanned since a change"
  (`replanProgress` in the UI) moves to the BFF. There it also uses the VENs' own "seen this event" trace.
  The UI copy is retired.
- **Event bodies stay built only by the UI** (`toEventInput`). The advisor's event is first published by the
  page. The advisor then only rewrites its payload values, keeping the descriptors the UI wrote.

## Capabilities

### New Capabilities
- `fleet-steering`: The Steering page. It edits the signals (prices and capacity limits) and the VEN
  objectives (one VEN, a group, all), and holds the target fleet curve with its per-hour gap against the
  fleet plan.
- `fleet-steering-advisor`: The tuning loop that brings the fleet plan toward the target curve by adjusting
  the published tariff round by round, with every round recorded and visible.
- `fleet-plan-accuracy`: How far the summed fleet plan has been from the measured fleet power, by lead time,
  shown as an error band on the fleet plan.

### Modified Capabilities
<!-- None: openspec/specs/ holds no capability yet; the implemented fleet features are documented in
docs/architecture/VTN_ARCHITECTURE.md and docs/use-cases/. -->

## Impact

- **VTN UI:**
  - A new page, `pages/Steering.tsx`.
  - Shared components carved out of `pages/Tariff.tsx` and `pages/Fleet.tsx`.
  - `DraftEditLayer`, `TariffGrid` and `chartEdit` generalised from "a signal draft" to "an editable step
    series", which the target curve also is.
  - `utils/signalRegistry.ts` gains the two capacity-limit types.
  - `replanProgress` is retired in favour of the BFF's count.
- **BFF:**
  - New modules for the target curve, the advisor and plan accuracy, with new tables in the `lab_recorder`
    schema.
  - New routes under `/api/steering/` and `/api/fleet/plan-accuracy`.
  - `PUT /api/fleet/objective` takes an optional `vens` list.
  - `GET /api/fleet/plan` reports replan progress.
- **VEN:** no change. The VENs already read prices, capacity limits, event updates and objective commands.
- **Protocol:** no change to OpenADR or to the MQTT command format.
- **Docs and tests:**
  - `docs/architecture/VTN_ARCHITECTURE.md` and a use case under `docs/use-cases/`.
  - A BDD feature `tests/features/fleet_steering.feature`.
  - Unit tests in the BFF and the UI.
