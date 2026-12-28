# Plan: the fleet cockpit (experiment with events, watch the replans)

> **Decided by:** the operator, 2026-12-27 (interview; "as recommended" unless noted).
> **Done:** step 1, the 0..+48 h cockpit axis on the Steering page; step 2, the "Flatten" and
> "Cap" targets (`VTN/bff/src/steering_shape.rs`); step 3, the freeze switch (a forecast pin,
> `VEN/src/entities/forecast_pin.rs`) and the run log with CSV (`VTN/bff/src/steering_run_log.rs`);
> step 4, the limits lever (`VTN/bff/src/steering_limits.rs`, the VENs' `flexibility` leaf).
> All in UC 16, `docs/use-cases/SYSTEM-USE-CASES.md`.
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
- **Repeatability, in order:** the freeze switch for now; what-if planning next; replaying a recorded
  day last.
- **The headline goal:** keep the fleet total (the sum over the steered VENs) below a threshold.
- **"Freedom" is scored, in order, as:** (1) the widest envelope (limits as high as possible, only in
  the hours that need them); (2) the fewest hours and VENs touched; (3) the least extra cost to the
  VENs against the plan they would make without the signal.
- **Who designs the signal:** both modes. The cockpit proposes and the operator decides, and a fully
  automatic mode searches on its own.
- **Next step:** a signal's before and after on the cockpit (decided 2026-12-28, replacing step 5
  as the next one).
- **Before/after details (operator, 2026-12-28, as recommended):** "before" is the plan each VEN
  published last before it saw the signal; "why" is the kW and kWh each asset moved, per VEN and hour;
  a tariff is scored by the VEN-hours it touches (hours × VENs), extra cost breaking ties.

## Scope
- The cockpit is the Steering page. It looks ahead only (now .. +48 h): every chart on it draws one
  window, `COCKPIT_WINDOW` in `VTN/ui/src/components/fleetChartWindow.ts`.
- The past 48 h (measured power, the plan as it stood, past tariffs) belongs to the Fleet page, which
  keeps its future cards as well.
- Levers: prices (soft) and limits (hard), compared as two strategies. The target is advice for the
  advisor only: it is never sent to a VEN, and the operator can still publish any tariff or limit by hand.
- What-if planning (a VEN previews a plan without adopting it) comes later; publish-and-watch first.

## Order of work
5. **A signal's before and after.** For any published signal: per VEN and in total, the plan just
   before against the plan after, the kW and kWh each asset moved (from `planned_kw_by_asset`), and
   the freedom score (envelope width for limits; VEN-hours touched for tariffs; extra cost).
   Reuses the Fleet page's plan comparison (`GET /api/fleet/plan?at=`, `replan_progress`).
6. **Proposer.** For the goal "fleet total below X", the cockpit proposes the gentlest tariff or
   envelope by the freedom score; the operator edits, publishes and compares.
7. **Advisor control** (the automatic mode). Account for load moving into neighbouring hours (a response matrix or a
   rebound penalty), damping, a minimum effective step, averaging over rounds; stop on the measured gap
   as well as the planned one.

Later: what-if planning; what held an asset back (each VEN reporting the constraint that bound an
asset, e.g. battery at its SoC floor, EV deadline), a far goal that needs an analysis first; on the Fleet page, the past plan against measured power and the tariff history
(GB-66) that makes past tariffs and advisor runs readable.

## Per step
- One branch per step, test-first, a BDD scenario in `tests/features/fleet_steering.feature` and UC 16
  updated in the same branch.
- Each step names the functions it reuses.
