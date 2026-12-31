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
- **Next step:** one editor card (step 5); a signal's before and after is built (UC 16).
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
5. **One editor card (operator, 2026-12-31).** The page was hard to work with: three plan views, the
   effect card twice, many banners. A user edits or loads the current tariff and sees its effect against
   before; that is the page. Decided by the operator:
   - the advisor is removed (UI, run log, BFF code, its limits): two live runs diverged, and steering
     each hour on its own cannot work while every VEN plans all 48 h at once and reacts alike; without a
     holistic 48 h optimiser it is not rebuilt;
   - the target line is removed with it;
   - the freeze switch (forecast pin) goes everywhere, VEN included: only an advisor run could set it
     (operator, 2026-12-31);
   - the Tariff page retires: Steering is the one place to edit tariffs, and the free-pattern parts of
     the editor go (operator, 2026-12-31);
   - the operators toolbar is removed; the editor is the chart plus the two rows of numbers;
   - the editor edits only 24 h repeating patterns; every chart shows 48 h, the pattern drawn twice
     (operator, 2026-12-31);
   - Publish always repeats the pattern forever; it first removes every event still active (expired
     ones stay) and publishes the new one starting at the closest possible past moment, the start of the
     current interval, so it is in force at once and exactly one is in force (operator, 2026-12-31;
     the same kind only, tariff or limits, for the chosen VENs: operator, 2026-12-31);
   - banners go; problems that block Publish show on the cell and on the disabled button;
   - one effect view, in its own card: the plan before the last publish against the plan now, with
     totals. Behind them, as faint lines (no filled area), the import and export tariff and the import
     and export limit each plan was made with, read from the plan's own slots (`PlanTimeSlot`
     `import_tariff_eur_kwh`, `export_tariff_eur_kwh`, `import_cap_kw`, `export_cap_kw`), not from the
     events now in force; solid for the plan now, dashed for the plan before; tariff and limits can each
     be switched off. The Tariff and Limits tabs switch only the editor card above (operator,
     2026-12-31);
   - saved drafts (save, load) and the last 10 published are kept by the BFF; the last 10 published show
     as tiles (a small 24 h line, name, time, audience; the one in force marked) in a thin card under
     the VEN card, and a click loads one into the editor (operator, 2026-12-31);
   - limits stay as a second tab of the same card under the same rules: 24 h pattern, Published tiles
     of the open tab, saved drafts, Load current (operator, 2026-12-31);
   - saved drafts stay a "Saved" drop-down in the editor; only published ones are tiles (operator,
     2026-12-31).
   - the analysis (per VEN and per hour and asset, what each VEN changed) is always shown, no toggle;
     in the toggle's place a progress bar in discrete steps, one per chosen VEN, filled from the left
     in the order the VENs finish, each chip carrying its VEN's name, counts
     the VENs that have replanned since the last
     publish (operator, 2026-12-31);
   - tariffs at 15 min as well as 60 min (operator asked 2026-12-31; the VEN plans in 5 to 15 min slots
     already, only the editor is fixed at 60 min);
   - the two rows of numbers hold the 24 h pattern once, starting at now and moving with time like every
     chart; at 15 min they scroll sideways, and dragging a value on the chart scrolls the rows to that
     value's column (operator, 2026-12-31);
   - the most recently edited cells stay selected, a bit like Excel: dragging on the chart selects the
     cells it edits, click, Shift-click and Ctrl-click select in the rows, a value typed with Enter fills
     the selection, arrow keys move, Esc clears; the selected hours are shaded on the editor chart and
     on the fleet plan chart, both days, so the effect is read at the right time position; it is one
     selection for the whole page: a click or drag on the editor chart, the rows, the fleet plan chart
     or an hour of the analysis selects, and every view shows it at once
     (operator, 2026-12-31; the details are a proposal shown in the dummy page);
   - when the chosen VENs planned with different tariffs, the fleet chart draws each distinct tariff
     as its own faint line, each switched on or off in a compact drop-down with All and None
     (operator, 2026-12-31);
   - "Load current" with different tariffs in force asks which one to load, listing each with its VENs
     (operator, 2026-12-31).
   The target layout is the dummy page the operator liked (2026-12-31), with the decisions above.

Steps 6 (proposer) and 7 (advisor control) are dropped with the advisor (operator, 2026-12-31).

Later: what-if planning; what held an asset back (each VEN reporting the constraint that bound an
asset, e.g. battery at its SoC floor, EV deadline), a far goal that needs an analysis first; on the Fleet page, the past plan against measured power and the tariff history
(GB-66) that makes past tariffs and advisor runs readable.

## Per step
- One branch per step, test-first, a BDD scenario in `tests/features/fleet_steering.feature` and UC 16
  updated in the same branch.
- Each step names the functions it reuses.
