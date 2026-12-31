# Plan: the fleet cockpit (experiment with events, watch the replans)

> **Decided by:** the operator, 2026-12-27 (interview; "as recommended" unless noted).
> **Done:** steps 1 to 5; the Steering page as one editor card with the fleet plan card below it.
> All in UC 13 and UC 16, `docs/use-cases/SYSTEM-USE-CASES.md`.
> Each step below is removed once it is implemented.

## Goals (operator, interview 2026-12-28)
- **Purpose, in priority order:** (1) learn how the fleet answers signals: publish, watch how and why
  the VENs replan; (2) hit a fleet target; (3) show it to others. The advisor is one tool, not the
  point.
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

## Scope
- The cockpit is the Steering page. It looks ahead only (now .. +48 h): every chart on it draws one
  window, `COCKPIT_WINDOW` in `VTN/ui/src/components/fleetChartWindow.ts`.
- The past 48 h (measured power, the plan as it stood, past tariffs) belongs to the Fleet page, which
  keeps its future cards as well.
- Levers: prices (soft) and limits (hard), compared as two strategies.
- What-if planning (a VEN previews a plan without adopting it) comes later; publish-and-watch first.

## Order of work
Steps 1 to 5 are done. Step 5 (2026-12-31) made the page one editor card: the advisor, its target and
the forecast freeze were removed (an hour-by-hour advisor cannot work while every VEN plans all 48 h at
once and reacts alike; without a holistic 48 h optimiser it is not rebuilt), and the Tariff page
retired. Steps 6 (proposer) and 7 (advisor control) are dropped with the advisor (operator,
2026-12-31). The page as built is UC 16 (and UC 13 for the editor).

Later: what-if planning; what held an asset back (each VEN reporting the constraint that bound an
asset, e.g. battery at its SoC floor, EV deadline), a far goal that needs an analysis first; on the Fleet page, the past plan against measured power and the tariff history
(GB-66) that makes past tariffs readable.

## Per step
- One branch per step, test-first, a BDD scenario in `tests/features/fleet_steering.feature` and UC 16
  updated in the same branch.
- Each step names the functions it reuses.
