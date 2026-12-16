# Technical Debts Register

> **Next ID: R-158.** Use this number for the next new item, then increment this line. It counts
> every ID ever issued, so never decrement it and never derive it from the highest row present: a
> removed row does not free its number. On a merge keep the higher of the two numbers.
>
> Rows verified against the source on 2026-10-09 (numbers re-measured, paths checked).
>
> **Rule:** Before adding a feature in an affected area, check this file first.
> Refactor the relevant debt before adding new behaviour if effort is Small or Trivial.
> Enforced by `python ci/audits/audit_debt_gate.py` (tests: `ci/audits/test_audit_debt_gate.py`):
> a branch that touches a Small/Trivial row's `Affected files` must delete the row or carry a
> `Debt-deferred: R-NN: <reason>` commit line. Keep `Affected files` as backticked paths.
>
> IDs are stable and never reused; gaps in the numbering are resolved items
> (resolutions live in `docs/history/project_journal.md` and git history).
>
> Every row carries **Sev** (S1 wrong output/data/wire or production failure; S2 untrustworthy
> instruments or reliability; S3 slows work or misleads readers; S4 cosmetic/future-proofing),
> **Kind** (weighted in `docs/reference/ISSUE_KINDS.md`), **Cost** (under ~1 hour is fixed, never
> filed) and **Why open** (`needs-decision`, `needs-evidence`, `too-big` with its first step, or
> `FIX` = no blocker, fix it in the next branch). Rows are sorted by Kind weight, then Sev: the
> order is the priority. `docs/BACKLOG.md` (`GB-*`, `BL-*`) uses the same fields.

---

## Open issues — sorted by kind weight, then severity

| ID | Sev | Kind | Cost | Why open | Affected files | Description |
|----|-----|------|------|----------|----------------|-------------|
| R-147 | S2 | bug | Small | needs-evidence: a test with an unreachable broker and a full request queue, timing the tick | `VEN/src/fleet_telemetry.rs`, `VEN/src/tasks/sim_tick/publish.rs` | The fleet telemetry and trace publishes await `AsyncClient::publish`, which waits while rumqttc's 32-request queue is full, i.e. while the broker is down and the queue has filled. Whether that holds up the sim tick (which awaits `publish_telemetry`) is unverified. The objective and plan leaves (051) use `try_publish` from a spawned task and cannot; telemetry would follow the same path if the test shows a stall. |
| R-32 | S3 | duplication | Medium | too-big: first step: a shared OAuth client crate | `VTN/bff/src/vtn_client.rs`, `VEN/src/vtn.rs` | `VTN/bff/src/vtn_client.rs` duplicates `VEN/src/vtn.rs`'s OAuth token + 401-retry + get/put-JSON plumbing (~300 lines each). Separate crates — extraction needs a shared workspace crate; record only, don't force. |
| R-154 | S3 | duplication | Small | needs-decision: does R-25's split stay (a serde DTO in `routes::hems::sessions`, a serde-free twin in `controller::user_request`), or does `CreateUserRequestParams` take `Deserialize`/`TS` and the route DTO go | `VEN/src/routes/hems/sessions.rs`, `VEN/src/controller/user_request.rs` | POST /user-requests' body is declared twice, field for field (`CreateUserRequestBody` and `CreateUserRequestParams`, 22 fields, plus the `RequestDeadline*` and `ComfortRate*` pairs), joined by `From` impls that copy every field. The doc comments on the two already differ (e.g. `expected_return_time`). Duplication audit cluster `controller/user_request.rs|routes/hems/sessions.rs` (6 windows). |
| R-155 | S3 | duplication | Medium | too-big: first step: move the Reports table, the largest copy (17 windows), into `lab-ui/src` and render it from both Reports pages | `VEN/ui/src/pages/Reports.tsx`, `VTN/ui/src/pages/Reports.tsx`, `VEN/ui/src/pages/Dashboard.tsx`, `VTN/ui/src/pages/Dashboard.tsx`, `VEN/ui/src/pages/Metrics.tsx`, `VTN/ui/src/pages/Metrics.tsx`, `VEN/ui/src/pages/Programs.tsx`, `VTN/ui/src/pages/Programs.tsx`, `VEN/ui/src/pages/Events.tsx`, `VTN/ui/src/pages/Events.tsx`, `VEN/ui/src/main.tsx`, `VTN/ui/src/main.tsx`, `VEN/ui/src/App.tsx`, `VTN/ui/src/App.tsx` | The VEN and VTN UIs copy whole page sections: Reports 17 windows, Dashboard 11, Metrics 8, Programs 7, `main.tsx` 7, Events 6, `App.tsx` 5 (duplication audit clusters, 2026-12-16). `lab-ui/src` is the shared UI source both already import (`@lab/ui`). The CI runner does not run the UI unit tests (R-126), so each move needs `npm test` in both UIs locally. |
| R-156 | S3 | duplication | Medium | too-big: first step: one `PlannerWeights` struct (the `w_*`, `c_*`, `pen_*` and `v_*` fields with their defaults) that `PlannerConfig` takes with `#[serde(flatten)]` and `PlannerParams` holds, keeping the exhaustive destructure for the rest | `VEN/src/profile/planner.rs`, `VEN/src/entities/planner_params.rs`, `VEN/src/profile/defaults.rs` | The profile's `PlannerConfig` and the domain's `PlannerParams` list the same ~30 fields, and each of 32 defaults is declared twice (`profile::defaults::default_*` and `PlannerParams::default`); on 2026-12-16 all 32 agree. The exhaustive destructure in `From<&PlannerConfig>` catches a missing field but not a default that drifts. Duplication audit cluster `entities/planner_params.rs|profile/planner.rs` (27 windows, the largest Rust cluster). |
| R-110 | S3 | architecture | Medium | too-big: first step: split `state/mod.rs` by concern (requests/sessions, plan, controller trace, settings) behind the same `AppState` handle | `VEN/src/state/mod.rs`, `VEN/src/simulator/mod.rs`, `VEN/src/simulator/capacity_headroom.rs` | God objects: `state/mod.rs` has about 100 public items; `simulator/mod.rs` 54, plus a 1366-line `capacity_headroom.rs` holding domain-ring computations inside the infra ring. (The `AppCtx` part is done: no handler takes the whole of it since R-110's first step, audit rule 11.) |
| R-118 | S3 | architecture | Medium | too-big: first step: split `translate_to_plan` (239 lines) into one function per group of plan fields (slots, summary, cost breakdown, warnings); its whole output is already recorded per scenario by `tests/plans_golden.rs`, which must stay byte-identical | `VEN/src/controller/milp_planner/inputs.rs`, `VEN/src/controller/milp_planner/results.rs`, `VEN/src/profile/validate.rs`, `VEN/src/simulator/mod.rs`, `VEN/src/controller/timeline.rs`, `VEN/src/assets/ev_milp.rs` | **18 production functions are over 100 lines** (re-measured 2026-12-16) (`build_milp_inputs`, once the worst at 394, is done: 2026-10-10, `milp_planner/input_stages.rs`, guarded by `tests/inputs_golden.rs`) (`ci/audits/audit_duplication_baseline.json` lists them), because `audit_file_sizes.py` measures files, not functions, so a file can stay under 500 lines while one function in it does everything. The worst now: `profile::validate` 355, `translate_to_plan` 239 (its per-kind allocation blocks became one asset-declared loop, 2026-10-14), `ev_session_context::from_state` 240, `simulator::tick` 157, `spawn_event_poll` 157, `controller::timeline::build_asset_timeline` 153, `tick_once` 147. Three of them (`simulator::tick`, `build_asset_timeline`, `ev_milp::declare_vars_with` 123) were invisible to the audit until 2026-12-16: it cut a file at its first `#[cfg(test)]`, so code after a test-only item was never measured (`ci/audits/rust_source.py` now blanks only the test item). R-40 records that cap-driven file splits moved code without simplifying it. The ratchet in `ci/audits/audit_duplication.py` now refuses a new or longer one, so the count can only fall; these 18 remain to be split. |
| R-146 | S3 | duplication | Medium | too-big: first step: an equivalence test over the snapshot states both read (EV plugged/unplugged, at target, below minimum rate, surplus above/below the rate) showing where the two answers differ | `VEN/src/controller/arbiter/arbiter_levers.rs`, `VEN/src/controller/arbiter/opportunistic.rs`, `VEN/src/controller/dispatcher.rs` | "How much of a PV surplus does this EV take" is answered twice: by the planning mode's surplus overlay (`apply_ev_lever_opportunistic`, `dispatcher::apply_surplus_ev_overlay`) and by the opportunistic objective's pass (`opportunistic_pass::allocate`, from the EV's declared response). They agree on the cases the tests pin; nothing pins that they agree in general. |
| R-87 | S3 | wire-contract | Medium | too-big: first step: make intervalPeriod.start Option upstream | `openleadr-rs/openleadr-wire/src/interval.rs`, `openleadr-rs/openleadr-wire/src/event.rs`, `lab-core/src/event_timing.rs` | **This stack is stricter than the 3.1 schema about `intervalPeriod.start`.** The schema gives `intervalPeriod` no `required:` list at all (`1_OpenADR_3.1.0_20250801.yaml`, ~line 2154), so a conformant peer may omit `start`; `openleadr-wire` makes it a non-`Option` `DateTime<Utc>` and carries its own `// FIXME field not required, though, it's unclear how to interpret it if it's missing` (`interval.rs:43`). Since 3.1b the VEN parses events with those types, so it refuses such an event -- which `wire-contracts` explicitly forbids ("never reject a peer for omitting what the spec lets it omit"). Not newly introduced by the VEN: our **VTN** already parses incoming events with the same types, so it rejects them at the API boundary first, and no such event can reach a VEN in this lab. Fixing it properly means making the field `Option` upstream (their FIXME) and teaching `EventRequest::ends_at()` -- our own P-1 patch -- to cope with an unanchored period; that is an upstream PR, not a local workaround. Until then the deviation is on the VTN's side of the wire and is documented rather than hidden. |
| R-157 | S4 | architecture | Small | needs-decision: extend `ci/audits/audit_file_sizes.py`'s 500-line cap to `VTN/bff/src` (and `lab-core`, `lab-forecast`, `forecaster`), or record why they are exempt | `VTN/bff/src/fleet_store.rs`, `VTN/bff/src/routes/fleet.rs` | The file-size cap only covers `VEN/src`. In the BFF, `fleet_store.rs` has 677 production lines and `routes/fleet.rs` 508 (2026-12-16); every file in `lab-core`, `lab-forecast` and `forecaster` is under 400. |
| R-65 | S4 | ui-transparency | Medium | too-big: first step: read the achieved gap past good_lp's solve path | `VEN/src/controller/milp_planner/types.rs`, `VEN/src/controller/milp_planner/solver_phase1.rs` | Narrowed by GB-31 (2026-08-19): `Plan.solve_status` now reads `good_lp`'s real `Solution::status()` (`Optimal`/`TimeLimit`/`GapLimit`, new `SolveStatus` variants) instead of being hardcoded, so an operator can at least see when a plan wasn't certified optimal. What's still missing: the achieved gap as a *number* — `good_lp`'s public `Solution` trait exposes only that coarse status, not the underlying `highs::SolvedModel::mip_gap()` float; reaching it means bypassing `good_lp`'s solve path (which drops the `SolvedModel` after extracting the solution) and reimplementing its private `Variable`→column-index mapping by hand — confirmed by reading `good_lp` 1.15.2's and `highs` 2.4.0's source, not assumed. `Plan.mip_gap_target` therefore still persists only the *configured* tolerance, not the achieved value — and since GB-40 made that tolerance a per-profile setting (`planner.mip_gap_target`, default `0.02`) rather than a const, the missing achieved-gap number is now the *only* way to tell what a given gap setting actually bought, which has to be measured offline instead (`milp_planner/tests/solve_cost.rs::bench_mip_gap_quality_sweep`). |
| R-148 | S3 | feature-gap | Small | FIX | `VEN/src/simulator/opportunistic_forecast.rs` | The opportunistic forecast does not apply an export capacity limit: PV is never curtailed in it (`TickInputs::pv_generation_limit_override` stays unset), so in a slot under an `EXPORT_CAPACITY_LIMIT` it overstates export. Live dispatch does curtail (`comms_loss::pv_generation_limit`). Fix: resolve the limit per slot from the capacity schedule the forecast already receives, through the same function the tick uses. |
| R-21 | S2 | test-infra | Medium | needs-evidence: minimise a standalone repro of the HiGHS heap corruption | `VEN/src/controller/milp_planner/` (HiGHS FFI via `good_lp`), test harness only | `cargo test` intermittently crashes with heap corruption (SIGABRT, varying malloc messages) around the two heaviest HiGHS tests (`run_planner_n48_full_horizon`, `solve_ven3_heater_three_tier_zones_feasible`). Same tests pass clean in isolation every time; also crashes with `--test-threads=1`, so it is allocator/heap-state-dependent in the native HiGHS library, not a plain data race. Test-infra only — no production path. Workaround: run the affected module in isolation when the full suite crashes. |
| R-97 | S2 | performance | Medium | too-big: first step: treat the slack-poor heater VENs specifically (a looser `mip_gap_target` or coarser far zones per profile, a wider thermostat band where the installation allows), measured with `bench_phase1_vs_tank_slack` | `VEN/src/assets/heater_milp.rs`, `VEN/src/controller/milp_planner/solver_phase1.rs`, `VEN/src/controller/milp_planner/solver_phase2.rs` | **MILP solve time sits close to its own timeout on heater VENs** (GB-40 was the same subject and is merged here, 2026-10-09). Conclusions below; every measurement is in `docs/reference/R97_PLANNER_BENCHMARKS.md`. |
| R-149 | S3 | test-infra | Small | FIX | `VTN/bff/src/main.rs`, `VTN/bff/src/routes/fleet.rs` | BFF handlers take the whole `AppCtx`, which holds a live `VtnClient`, so no handler can be called in a unit test; the fleet objective and forecast routes are tested only through their pure functions (`fleet_command.rs`, `fleet_forecast.rs`) and E2E. Fix: a test `AppCtx` constructor (a `VtnClient` pointed at nothing) so a route can be driven with `tower::ServiceExt::oneshot`. |
| R-66 | S4 | test-infra | Trivial | needs-evidence: calibrate the pre-flight against a real degraded run | `run_all_tests.sh` | `run_all_tests.sh`'s GB-24 pre-flight capacity check (`MIN_AVAILABLE_MEM_MB=800`) is a first-pass heuristic from one live `ssh Node2 "free -m"` observation (2026-08-14: 3794 MB total, 2482–2919 MB available with the resident fleet running), not empirically calibrated against an actual degraded run's memory profile. Same class as R-27 (hard-coded tuning constants). May need tuning if it proves too strict (blocks a run that would've been fine) or too loose (still lets a degraded run through). |
| R-71 | S4 | style | Medium | too-big: first step: a parameter object for build_solve_request (20 parameters) | `VEN/src` (run `grep -rn "#\[allow(" VEN/src --include="*.rs" | grep -v tests/ | grep -v "// "`) | **Re-scoped 2026-10-03 after a measured pass: 50 unjustified `#[allow(...)]` sites down to 42, and the whole `unused_imports` class is gone.** The original entry listed 9 sites in the assets/simulator area; a repo-wide count found 50, of which 13 were `unused_imports`. Those were not a hygiene problem: `milp_planner/mod.rs`'s ten were suppressing a correct dead-code warning (most of the names were used by nothing — see the 2026-10-03 journal entry), and the rest became `#[cfg(test)]` re-exports, which makes the claim checkable instead of asserted. Three `dead_code` allows covered genuinely dead items, now deleted (`asset_max_power`, `HvacService`) or wired up (`UserRequestService::create_shiftable`). **What remains (re-measured 2026-10-09): 35 sites, 22 of them `clippy::too_many_arguments`** (re-counted 2026-10-10: `build_milp_inputs` went from 19 parameters to 6) — i.e. mostly a parameter-list problem, not a comment problem. `Simulator::tick` (25 params) and `spawn_sim_tick` (21) are discharged via `simulator::TickInputs` and `boot::World`; `MilpParticipant::build_milp_context` takes one `MilpBuildInputs` since 2026-10-14 (its four impls' allows are gone); re-measured then: 25 unjustified sites, 21 of them `too_many_arguments`, the biggest `build_solve_request` (20, in `services/planning/mod.rs`). Fix the signature where there is a real parameter object to name, and add the same-line justification only where the breadth is genuinely trait-mandated. |
| R-125 | S4 | style | Medium | too-big: first step: find the unit of the MILP's `soc_ev` / `soc_ev_init` (fraction or kWh) in `controller/milp_planner/` and suffix them | `VEN/src/controller/milp_planner/inputs.rs`, `VEN/src/controller/milp_planner/model_skeleton.rs`, `VEN/src/routes/sim.rs`, `VEN/src/simulator/inject.rs` | SoC-shaped identifiers outside the list R-115 renamed still name no unit: `soc_ev` (about 50 uses), `soc_ev_init`, `battery_soc`, `ev_soc`, `current_soc`, `soc_drops`, `soc_target_profile`, `new_soc` and smaller ones. Not a blind `_frac` sweep: `soc_ev` in the MILP may be kWh, and `battery_soc`/`ev_soc` are also JSON keys of `/sim/inject` (keep them with `#[serde(rename)]`, as R-115 did). Each needs its unit checked. |
| R-126 | S3 | test-infra | Medium | too-big: first step: a node image (or the existing UI Dockerfile build stage) the runner can run `npm test` in on Node3 | `ci/runner.sh`, `VEN/ui`, `VTN/ui` | The CI runner never runs the UI unit tests (`vitest`, `cd VEN/ui && npm test`, `cd VTN/ui && npm test`): only the E2E browser steps reach the UIs, so a UI regression a unit test would catch in seconds is found (if at all) after the ~55-minute E2E run. Found while planning `ci-suite-selection` (2026-10-17). |
| R-127 | S2 | test-infra | Medium | needs-decision: one timeout per step in `run_step` (what limit per suite, from the per-suite seconds now printed by `run_all_tests.sh`: openleadr-rs 110 s, resilience 673 s, E2E 5189 s on a loaded Node2) | `ci/runner.sh`, `run_all_tests.sh` | A hung test holds the single Node3 lane until the service limit (`TimeoutStartSec=5h`). Observed 2026-10-17 on Node2: openleadr-rs `state::test::state_from_env_var::implicit_internal_oauth` blocked for 26 minutes at about 1 CPU-second, then passed in the retry; neither `run_step` nor `run_all_tests.sh` has a timeout, and the ticket would have stayed `running` with a log that stopped growing. A per-step timeout turns it into a red ticket with the last log lines. |

---

### Watch-list (not violations)

| ID | Description | Gain |
|----|-------------|------|
| R-40 | **File-size near-cap watch (production lines, re-measured 2026-10-09).** `ci/audits/audit_file_sizes.py` is the authority; run it and do not trust this row. At the cap edge today (cap 500): `assets/shiftable_load.rs` 492, `controller/arbiter.rs` 483, `assets/pv.rs` 478, `services/planning/mod.rs` 477, `assets/ev_milp.rs` 477, `milp_planner/results.rs` 474, `assets/ev.rs` 469, `simulator/mod.rs` 464, `entities/asset.rs` 463, `state/mod.rs` 461, `entities/plan.rs` 460, `profile/schema.rs` 457; in `tasks/` (cap 200): `history_sampler/mod.rs` 182, `poll_events/mod.rs` 177, `sim_tick/tick.rs` 176, `poll_signals.rs` 172. **The lesson of the 2026-10-03 sweep belongs in this row:** a cap is met the right way by moving out what the ring does not own, and the wrong way by slicing orchestration thinner (names like `helpers`, `context`, `post_lock` say *when* code runs, not what it does). (`heater_milp.rs` was met this way on 2026-10-13: the pre-solve stage pins moved to `assets/heater_pins.rs`.) | N/A — monitoring only, not an actionable fix until a cap is crossed |

---

## R-21 — Investigate the intermittent `cargo test` heap-corruption crash

- [ ] 1.1 Try to minimize a standalone repro isolating `run_planner_n48_full_horizon` and
      `solve_ven3_heater_three_tier_zones_feasible` from the rest of the suite.
- [ ] 1.2 Check for a `good_lp`/HiGHS version bump that might already fix an allocator bug;
      try upgrading in isolation and re-running the full suite several times.
- [ ] 1.3 If still reproducible, file an upstream issue against `good_lp` or HiGHS with the
      minimized repro; link it from this entry.
- [ ] 1.4 If no upstream fix lands, formalize the existing workaround (e.g. a
      `scripts/`-level note or CI retry step) rather than leaving it tribal knowledge.
- [ ] 1.5 This item stays in the register until the crash stops reproducing across several
      full-suite runs — remove only then, not merely once a workaround is documented.

## R-97 — MILP solve time sits close to its own timeout on heater VENs

**Where:** `VEN/src/assets/heater_milp.rs` (the heater's stage integers) and the two-phase solve in
`VEN/src/controller/milp_planner/` (`solver_timeout_s` 60 s for phase 1,
`phase2_solver_timeout_s` 15 s for phase 2). Evidence, tables and the full investigation log:
`docs/reference/R97_PLANNER_BENCHMARKS.md` (and `GB40_MIP_GAP_BENCHMARK.md` for the gap sweeps).

**What is established**

- **The heater is the cost.** The same site solves in 0.19 s without its heater and hits the time
  limit with it. Heater VENs hit `TIME_LIMIT` about nine times as often as the rest of the fleet.
- **Phase 1's difficulty follows the tank's thermal slack**, a property of the installation: little
  slack (small tank, narrow band) narrows the feasible corridor until the stage integers bind.
  ven-3 (200 L, 15 K) takes 11-46 s where ven-2 (2000 L, 40 K) takes about 0.3 s; ven-20 (450 L,
  35 K) never hits a limit. Switch count does not predict it.
- **A phase-1 `TIME_LIMIT` is a quality risk**, not only CPU: the incumbent's gap is unknown and
  not observable (R-65). ven-5 and ven-17 still reach 60 s on some instances at `mip_gap_target` 0.30,
  so the gap setting does not fix it.
- **A timed-out plan can violate a capacity limit**, because the limit is a penalised slack. The
  arbiter's limit enforcement (GB-47) corrects it at execution; the planner side is still open.
- **Phase 2 works and is bounded**: it halves heater switching, its cost cap means it cannot return
  a dearer plan than phase 1, and its budget is a staircase with 15 s on the plateau (nothing below
  about 5 s, the same result at 5, 10 and 20 s). Its `TIME_LIMIT` on heater VENs is not worth chasing. The startup penalty is a per-asset-mix setting
  (`VEN/profiles/README.md`, "Planner smoothing by asset mix").
- **Heater + battery sites pulse** (ven-5, ven-17: single 5-minute heater runs through the PV
  hours). It is not a tie: it is a policy question (what a heater switch is worth in EUR) plus
  phase 2's search.
- **Three reformulations were tried and rejected**: one integer per stage (no speed-up, kept for
  other reasons), a continuous power variable bounded by the stage (fast but unsound, about 25 %
  below the true optimum) and minimum up/down times (no speed-up, worse plans).
- **Method rules**: production wall-clock cannot compare VENs (17 solvers share 4 cores), so
  compare on the bench; use a varying tariff for any phase-2 measurement.

**Open**

- Per-VEN levers that are not reformulations, which is where the last finding points: a wider
  thermostat band where the installation allows it (200 L at 15 K to 40 K roughly halves phase 1), a
  looser gap or coarser far zones only on slack-poor VENs.
- A feasibility-first step so a timed-out incumbent respects a capacity limit.
- No reformulation tested so far removes the difficulty without changing the physics: the
  relaxation is weak because the discreteness is real. The thermostat deadband (R-94, fixed
  2026-10-13) was handled by pinning the latch the heater already has, which adds no variables;
  modelling it exactly (a latch binary per slot) was rejected for this row's sake.
- ven-19 is a 10x outlier in its own class (battery + EV); `round_trip_efficiency` 0.93 is the
  suspect, untested.
