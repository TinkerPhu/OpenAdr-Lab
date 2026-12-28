# Plan: the fleet cockpit (experiment with events, watch the replans)

> **Decided by:** the operator, 2026-12-27 (interview; "as recommended" unless noted).
> **Done:** step 1, the 0..+48 h cockpit axis on the Steering page; step 2, the "Flatten" and
> "Cap" targets (`VTN/bff/src/steering_shape.rs`); step 3, the freeze switch (a forecast pin,
> `VEN/src/entities/forecast_pin.rs`) and the run log with CSV (`VTN/bff/src/steering_run_log.rs`).
> All in UC 16, `docs/use-cases/SYSTEM-USE-CASES.md`.
> Each step below is removed once it is implemented.

## Scope
- The cockpit is the Steering page. It looks ahead only (now .. +48 h): every chart on it draws one
  window, `COCKPIT_WINDOW` in `VTN/ui/src/components/fleetChartWindow.ts`.
- The past 48 h (measured power, the plan as it stood, past tariffs) belongs to the Fleet page, which
  keeps its future cards as well.
- Levers: prices (soft) and limits (hard), compared as two strategies. The target is advice for the
  advisor only: it is never sent to a VEN, and the operator can still publish any tariff or limit by hand.
- What-if planning (a VEN previews a plan without adopting it) comes later; publish-and-watch first.

## Order of work
4. **Limits lever.**
   - Each VEN publishes its flexibility (the headroom and capacity curves behind its `GET /flexibility`)
     on its lab-broker fleet telemetry topic (`VEN/src/fleet_telemetry.rs`), so the VTN side can read it.
   - The advisor gets a strategy switch (prices / limits / both). A fleet cap is split into per-VEN
     import limits by flexibility (planned load minus what the VEN can shift); unserved energy is
     reported per round; the run log and its CSV gain the strategy, the limits and the unserved energy.
5. **Advisor control.** Account for load moving into neighbouring hours (a response matrix or a
   rebound penalty), damping, a minimum effective step, averaging over rounds; stop on the measured gap
   as well as the planned one.

Later: what-if planning; on the Fleet page, the past plan against measured power and the tariff history
(GB-66) that makes past tariffs and advisor runs readable.

## Per step
- One branch per step, test-first, a BDD scenario in `tests/features/fleet_steering.feature` and UC 16
  updated in the same branch.
- Each step names the functions it reuses; step 4 gets a light OpenSpec change first.
