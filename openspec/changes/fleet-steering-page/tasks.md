# Tasks

## 1. One replan-progress rule (D8)

- [x] 1.1 Check from the Node1 `fleet_trace` and the VEN source that an in-place event update (new version)
  produces a new `OpenAdrArrived` trace and a following plan cycle. Record the answer in the journal. If it
  does not, extend D8 before 1.2 with the VEN trace change needed, and ask the user.
- [x] 1.2 Test-first: `replan_progress_counts_a_ven_after_it_saw_the_event`,
  `replan_progress_ignores_a_periodic_replan_before_the_poll` and `replan_progress_without_event_uses_plan_time`
  in `VTN/bff/src/fleet_reactions.rs`. Then implement `replan_progress`. Verify with `cargo test -p vtn-bff
  replan_progress` (WSL, `-j 2`).
- [x] 1.3 `GET /api/fleet/plan` accepts `since` and `eventID` and returns `replanProgress`. `PlanComparison`
  reads it. Delete `planDelta.ts::replanProgress` and its tests. Verify with the route test in
  `routes/fleet_tests.rs`, `npm test` and `npx tsc --noEmit` in `VTN/ui`, and the existing
  `fleet_plan_feed.feature` steps unchanged.

## 2. One editable step series (D2)

- [x] 2.1 Generalise `chartEdit.ts`, `DraftEditLayer` and the edit functions of `signalDraft.ts` to
  `EditableSeries` with `SeriesEntry` facts, with the signal draft as one caller (`TariffGrid` stays the
  signal grid: the target is edited by drag and up/down, not a grid). Port the existing unit tests unchanged in meaning, and
  add `setValue_on_a_local_entry_snaps_to_its_step`. Verify: `npm test`, and the Tariff page behaves as
  before (`tariff_editor.feature` unchanged).
- [x] 2.2 Add per-hour up and down controls as an input mode on `EditableSeries`, with unit tests
  `stepUp_raises_one_hour_by_the_step` and `stepDown_stops_at_min`.
- [x] 2.3 Add IMPORT_/EXPORT_CAPACITY_LIMIT to `EDITOR_FACTS` (D4). Test
  `buildSignalRegistry_includes_capacity_limits_with_wire_units`. Verify: a draft with a limit previews and
  `toEventInput` writes kW descriptors (unit test).

## 3. Shared workbench and objective components (D1, D5)

- [x] 3.1 Extract `SignalWorkbench` from `pages/Tariff.tsx`. The Tariff page renders it with no visible
  change. Verify: `npm test`, `npx eslint src`, and `python ci/audits/audit_duplication.py` shows no new
  cluster.
- [x] 3.2 BFF: `PUT /api/fleet/objective` accepts `vens`. Tests `fleet_targets_limits_to_the_listed_vens` and
  `fleet_targets_reports_a_listed_ven_without_the_objective_as_skipped`.
- [x] 3.3 Extract `ObjectiveControl` (one VEN, ticked group, all) from `pages/Fleet.tsx`. The Fleet page
  renders it. Unit tests for group selection. Verify: `fleet_objective_control.feature` unchanged and green in
  CI.

## 4. Target curve and gap (D3)

- [ ] 4.1 BFF `steering_target` table and `GET/PUT/DELETE /api/steering/target` with a version check. Tests:
  round trip, and a stale version refused with 409.
- [ ] 4.2 `steering::gap` with tests: hourly means against the target, an incomplete hour flagged and left
  out of the mean, and the VEN filter. `GET /api/steering/gap?vens=`.
- [ ] 4.3 Steering page, first cut: the signal workbench, objective control, VEN selection, the target
  editor (drag plus up/down, starting from the plan), and the gap table and mean. Unit tests for the page's
  rendering of gap rows. Add the route to `App.tsx` navigation.

## 5. Plan accuracy and error band (D10)

- [ ] 5.1 `plan_accuracy::refresh` (incremental, hourly, 30-day retention) and its table. Test with a
  fixture of plans and 1-minute means whose MAE and bias per lead are known by hand.
- [ ] 5.2 `GET /api/fleet/plan-accuracy?vens=` with tests: VEN subset, a band below 24 hours reported as not
  enough history.
- [ ] 5.3 The error band on the fleet plan chart (per-slot lead band, legend with window and hours, and a
  note when there is no history). UI unit tests.
- [ ] 5.4 After deploy only, with the user's go: compare the page's figures for all VENs except ven-1 with
  the 2026-12-21 analysis (1 h ≈ 2.8 kW, 24 h ≈ 4.3 kW). Record the comparison in the journal.

## 6. Advisor (D6, D7, D9)

- [ ] 6.1 `steering::suggest` as a pure function. Tests: plan above target raises both prices; range and
  Δmax clamp and mark the hour; incomplete hours unchanged; the sensitivity update only with a valid sign.
- [ ] 6.2 `steering::rewrite_values`: reads the event, checks declared units with `PayloadReader`, changes
  only values, and PUTs. Tests: a unit mismatch is refused; descriptors, timing, targets and priority stay
  byte-identical.
- [ ] 6.3 Run tables, the run task with injected clock and sleep, the stop rules, interrupted-on-start, and
  the routes (`runs`, `current`, `accept`, `stop`, `undo`). A virtual-time test runs a 3-round run against a
  mock VTN and a mock replan source: it converges, a timeout gives a partial round, and undo deletes the
  event.
- [ ] 6.4 Advisor panel on the Steering page: start a run (unfold the live tariff into the hourly draft
  through the preview, publish with `toEventInput`, create the run), the suggestion per hour, accept, run N
  rounds, stop, undo, the round table and the gap trend. UI unit tests.

## 7. Documentation, BDD and close-out

- [ ] 7.1 `tests/features/fleet_steering.feature`: set a group objective, publish a capacity limit, draw a
  target, and run one advisor round to a measured gap. Run `python ci/audits/audit_step_definitions.py`.
- [ ] 7.2 Use case in `docs/use-cases/` (new section in the file that holds the fleet operator use cases),
  and mechanism in `docs/architecture/VTN_ARCHITECTURE.md` §3 (steering, accuracy, the one replan rule).
- [ ] 7.3 Journal entry and KEY_LEARNINGS. Check `audit_debt_gate.py`, `audit_duplication.py` (`--update`
  after reductions) and `audit_file_sizes.py`. Delete this change, then hand off to CI.

## Workflow follow-up

- Deploy to Node1 (BFF, VTN UI) only on the user's go; then task 5.4.
- `fleet-objective-compare` task 7 (switch the Node2 fleet and record the numbers) can be done from the new
  page.
