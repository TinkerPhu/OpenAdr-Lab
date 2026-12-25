# VEN Architecture

**Authoritative reference for VEN components, data flows, planning algorithm, simulator, and API.**
Domain vocabulary is in [docs/REQUIREMENTS.md](../REQUIREMENTS.md).
VTN/BFF architecture is in [docs/architecture/VTN_ARCHITECTURE.md](VTN_ARCHITECTURE.md).
VEN UI chart/diagram architecture is in [docs/architecture/chart_diagrams.md](chart_diagrams.md).

---

## 1. Component Overview

The VEN is a Rust/Axum application. It runs as a Docker container and communicates with the VTN
via the OpenADR 3 REST API. Internally it has two major subsystems: the **HEMS Controller**
(planner-based, multi-step scheduling) and the **Simulator** (physics-based device models).

Each VEN instance loads a per-VEN YAML profile (`profile/`) declaring its assets and their
physical parameters. The profile is validated on startup, before any task is spawned: an invalid
profile (out-of-range numeric fields, an absorber referencing an undeclared asset, an empty asset
list, an asset id used twice) exits with every violation listed at once, rather than starting
into an inconsistent state or failing piecemeal later. A VEN may hold several assets of one kind —
two EVs, an east and a west PV array — each planned, controlled, forecast and shown under its own
id (W1-W7); the profile only requires every asset id to be unique, and at most one PV and one base
load to enable a real measurement (one MQTT topic each). Shiftable loads are created by requests.
Tests: `profile/validate.rs` (`validate_accepts_two_assets_of_one_kind_with_their_own_ids`,
`validate_rejects_an_id_used_twice`), `controller/milp_planner/tests/multi_instance.rs`
(`the_multi_asset_profile_plans_every_asset_under_its_own_id`), `tests/features/ven_multi_asset.feature`
(the `test-ven-multi` E2E VEN, `VEN/profiles/multi_asset_test.yaml`).

An asset's type is one closed enum, `entities::asset::AssetKind` (`pv`, `battery`, `ev`,
`heater`, `base_load`, `shiftable_load`), declared by the asset itself (`Asset::kind`, required)
and carried on `/sim` as `asset_type`; it is never derived from the id. It is for classification,
routing and display: what an asset can do (a state of charge, a lever, a request kind) is still
asked of the asset, and the planner core knows no kind. The UI receives it as the generated union
`AssetKind`, so an unknown kind does not compile, and decides an asset's colour, label and planning
role in one place (`VEN/ui/src/components/controller/assetDisplay.ts`; a second asset of a kind is
labelled "PV · pv-west"). The site meter (`assets::Grid`) is not an asset and has no kind. Tests:
`assets/mod.rs` (`every_asset_declares_its_kind_whatever_its_id`), `entities/asset.rs`
(`asset_kind_is_spelled_lowercase_on_the_wire`), `simulator/snapshot.rs`
(`sim_snapshot_carries_the_declared_kind_not_the_id`), `VEN/ui/src/__tests__/assetDisplay.test.ts`.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│                              VEN Container                                   │
│                                                                              │
│  ┌─────────────────────────────────────────────────────────────────────────┐ │
│  │                         HEMS Controller                                 │ │
│  │                                                                         │ │
│  │  ┌──────────────┐   ┌──────────────┐   ┌───────────────────────────┐    │ │
│  │  │  OpenADR     │   │    User      │   │     Monitor               │    │ │
│  │  │  Interface   │   │   Request    │   │     (Deviation Detector)  │    │ │
│  │  └──────┬───────┘   └──────┬───────┘   └────────────┬──────────────┘    │ │
│  │         │                  │                        │                   │ │
│  │         └──────────────────┤◄───────────────────────┘                   │ │
│  │                            ▼                                            │ │
│  │                   ┌──────────────┐                                      │ │
│  │                   │   Planner    │ ← PlanTrigger channel                │ │
│  │                   └──────┬───────┘                                      │ │
│  │                          ▼                                              │ │
│  │                   ┌──────────────┐                                      │ │
│  │                   │  Dispatcher  │  (1 s tick)                          │ │
│  │                   └──────────────┘                                      │ │
│  └─────────────────────────────────────────────────────────────────────────┘ │
│                                                                              │
│  ┌─────────────────────────────────────────────────────────────────────────┐ │
│  │                     Asset Layer  (Vec<AssetEntry>)                      │ │
│  │                                                                         │ │
│  │  ┌──────────────────────────────────────────────────────────────────┐   │ │
│  │  │  Asset: step() · capability() · simulate_forward()                │   │ │
│  │  │  AssetHandle: id() · current_state() · history(window)            │   │ │
│  │  └──────────────────────────────────────────────────────────────────┘   │ │
│  │          ▲                                           ▲                  │ │
│  │  ┌───────┴────────┐                       ┌──────────┴──────────┐       │ │
│  │  │ Box<dyn Asset> │  ← physics models     │  MeasuredAsset      │       │ │
│  │  │ PV · Battery   │    per asset type     │  (future: real HW,  │       │ │
│  │  │ EV · Heater    │    (implemented)      │   not yet built)    │       │ │
│  │  │ BaseLoad       │                       └─────────────────────┘       │ │
│  │  │ ShiftableLoad  │  ← dynamic roster                                   │ │
│  │  └───────┬────────┘                                                     │ │
│  │          │ UI only                                                      │ │
│  │  ┌───────▼────────┐                                                     │ │
│  │  │ /sim endpoints │  ← simulation params, overrides, schema, reset      │ │
│  │  └────────────────┘                                                     │ │
│  └─────────────────────────────────────────────────────────────────────────┘ │
│                                                                              │
│  REST API (Axum, port 8080 internal / 821x host)                             │
└──────────────────────────────────────────────────────────────────────────────┘
                        │
                        │ OpenADR 3 REST (OAuth2 + polling, default 30 s)
                        ▼
                   ┌──────────┐
                   │   VTN    │
                   └──────────┘
```

**Source layout (current):**
```
VEN/src/
  main.rs              — four lines of orchestration: configure, assemble, spawn, serve
  boot/                — the composition root those four stages live in: ports.rs builds every
                         outbound adapter, background.rs spawns every supervised loop,
                         serve.rs owns the router and the shutdown-persist path, and mod.rs
                         holds `World`, the assembled state both stages read
  routes/              — HTTP handlers, one module per resource (adapter ring)
  tasks/               — background loops: sim_tick, planning, poll_events, poll_resources
                         (programs, reports), obligation, history, persistence, fleet bridges
                         (adapter ring)
  services/            — application logic: planning, user requests, objective, obligation,
                         forecasts, history sampling, heuristics, notifications
  controller/          — domain: dispatcher, arbiter, monitor, openadr_interface, milp_planner,
                         reporter, timeline, trace, comms_loss, and the ports (*_port.rs)
  entities/            — domain types: plan, user_request, device_session, tariff_snapshot,
                         planner_params, sim_inject, units, error, ...
  state/               — AppState: the locked sections and bounded logs, persistence
  assets/              — the asset kinds (Battery, EvCharger, Heater, PvInverter, BaseLoad, Grid,
                         ShiftableLoad): physics, forecasts, MILP declarations
  simulator/           — SimState: tick, history, site headroom, persist
  profile/             — YAML profile loading and validation; domain_params.rs turns it into
                         typed parameter structs
  history_store/       — SQLite HistoryPort adapter
  vtn.rs, vtn_reports.rs, weather.rs, forecast_feed.rs, measurement.rs, fleet_telemetry.rs
                       — the other outbound adapters (VTN HTTP, MQTT feeds, lab broker)
```

See `docs/BACKLOG.md §Refactoring` for any pending layout migrations.

---

## 2. HEMS Controller

### 2.1 Components & Responsibilities

| Component | Module | Cycle / Trigger | Owns |
|---|---|---|---|
| **OpenADR Interface** | `controller/openadr_interface` | `POLL_EVENTS_SECS` poll (default 30 s, env-configurable) + event-driven | `TariffSnapshot` / `TariffTimeSeries`, `OadrCapacityState`, `OadrReportObligation` |
| **User Request Manager** | `controller/user_request` | Event-driven (API call) | `UserRequest`, `EvSession` / `HeaterTarget` / `ShiftableLoad` |
| **Monitor** | `controller/monitor` | 1 s tick (`tasks/sim_tick`) | Per-asset energy/cost/CO₂ ledger (`state::AssetLedgerEntry`) |
| **Planner** | `controller/milp_planner`, reached via `SolverPort` | Watch channel + `replan_interval_s` periodic (default 300 s, profile-configurable) | `Plan`, `SessionFlexibility`s, `PlanWarning`s |
| **Dispatcher** | `controller/dispatcher` | 1 s tick (`tasks/sim_tick`) | Per-asset setpoints written to the simulator |
| **Entities** | `entities/` | Shared state | `Plan`, `TariffSnapshot`, `UserRequest`, `EvSession` / `HeaterTarget` / `ShiftableLoad` |

#### OpenADR Interface

Translates between VTN REST JSON and the internal domain model. The only component that
knows about OpenADR HTTP, OAuth, and event payload formats. Transport lives in `vtn.rs`
behind the `VtnPort` trait; parsing is pure functions in `controller/openadr_interface.rs`.

**Inbound events are the wire crate's types, not ours.** `OadrEvent`,
`OadrInterval` and `OadrPayload` are aliases for `openleadr_wire`'s `Event`,
`EventInterval` and `EventValuesMap`. The VEN used to describe the protocol to
itself, and a description silently drops whatever it does not mention — which
is how `event.duration`, `targets`, `payloadDescriptors` and `randomizeStart`
came to be missing at once. A type from the wire crate cannot forget a field,
because the field is in the type.

`OadrIntervalPeriod` and the report body stay the VEN's own. The rule that
divides them: **migrate a type when we construct it or when its parse must be
strict; keep a DTO when we only pass it through.** `GET /reports` serves the
VTN's reports to the UI verbatim, and `OadrReport`'s `#[serde(flatten)] extra`
is what preserves fields this VEN has never heard of.

Two consequences worth knowing when reading this code:

* An incoming number has a unit, so it is read through
  `lab_core::wire_contract::PayloadReader` and nowhere else (`audit_ven_architecture.py`
  rule 12 refuses `.numeric()`, `numeric_value(` and a `PayloadValue::Number` match in
  `VEN/src`). The reader resolves the unit from the event's `payloadDescriptors`, else the
  program's (`OadrProgram.payloadDescriptors`), else the profile default, and returns either
  the value or a `Refusal`. It also takes `Integer` as well as `Number` (`SIMPLE`'s declared
  kind is `Integer`). The event poll builds one reader from the stored programs
  (`vtn_port::payload_reader`), every parser takes it, and `PayloadReader::audit` gives that
  poll's assumptions and refusals to `services::notify::notify_unit_audit`:
  a refusal is a wire rejection under `events:units` (`/health` `wire_conformance`
  degraded, one notification), an assumed default is `GET /health` `wire_assumptions`
  (never degraded) and a line in the Dashboard's Health card. The table of what each payload
  type means is `lab_core::wire_contract` for both directions, shared with the BFF, whose
  `/fleet/signals` bands are read through the same reader. Rules:
  `docs/reference/WIRE_PROFILE.md`, "Reading what peers send".
* An event that omits a field 3.1 requires is *refused*, not defaulted.
  `controller::wire_reject` makes that refusal cost only the offending object
  and surface on `/health`. The one place this VEN is stricter than the schema
  is `intervalPeriod.start` — see R-87 in `docs/reference/TECHNICAL_DEBTS.md`.

**VTN → internal translation:**

| OpenADR EventType | Internal target | Status |
|---|---|---|
| `PRICE` / `EXPORT_PRICE` | `TariffSnapshot.import_tariff_eur_kwh` / `.export_tariff_eur_kwh` | ✅ implemented (supports looping daily-price events, e.g. `duration: P9999Y`) |
| `GHG` | `TariffSnapshot.co2_g_kwh` | ✅ implemented |
| `IMPORT_CAPACITY_LIMIT` / `EXPORT_CAPACITY_LIMIT` | `CapacitySnapshot` schedule (`/capacity/schedule`) — the planner caps each slot by it, and every other reader asks it at its own time (see *Capacity limits* below) | ✅ implemented |
| `IMPORT_CAPACITY_SUBSCRIPTION` / `IMPORT_CAPACITY_RESERVATION` | the same `CapacitySnapshot` schedule (`import_subscription_kw` / `import_reservation_kw` per segment) — a reservation applies only inside its own window | ✅ implemented |
| `EXPORT_CAPACITY_SUBSCRIPTION` / `EXPORT_CAPACITY_RESERVATION` | the export side of the same schedule; subscription+reservation form a contracted allowance per slot that binds the solver when tighter than the limit, and the default once the limit schedule is exhausted (User Guide §8.10.1) | ✅ implemented |
| `ALERT_GRID_EMERGENCY` / `ALERT_BLACK_START` | `AlertWindow` (window per the shared interval timing below); `PlanTrigger::Alert` fires on change; both types clamp planned import to 0 over the window (soft constraint — never infeasible) | ✅ implemented |
| `SIMPLE` (levels 0–3) | `SimpleWindow` — L1 caps import at a configurable % of contract, L2 at baseline, L3 at 0; highest level wins, alerts override | ✅ implemented |
| `DISPATCH_SETPOINT` | `DispatchWindow` — dispatcher steers the battery to the commanded net site power during the window, plan running underneath; alert wins precedence | ✅ implemented |
| `CHARGE_STATE_SETPOINT` | **Received, not applied** (R-100): announced once per event as an Info notification naming the reason (`controller::openadr_interface::NOT_APPLIED_PAYLOADS`, the one table); never an `EvSession`, never a planner input — see `docs/reference/WIRE_PROFILE.md` | ✅ by design |

**Internal → VTN report generation** (`controller/reporter.rs`):

Every value a report carries declares its own quantity and unit.
`controller/report_payload.rs` is the single authority: a payload is built by
naming its quantity (`energy_kwh`, `energy_from_power_kw`, `power_kw`,
`percent`, `level`, `state`), so there is no constructor that takes a bare
number and a value whose quantity nobody decided cannot be sent; and
`descriptors_for` derives the report's `payloadDescriptors` from the payloads
actually present, so an undeclared payload is not something anyone has to
remember. The quantity table is in `docs/reference/WIRE_PROFILE.md`, whose
machine-readable half is `lab_core::wire_contract` (`report_quantity_of`, re-exported here as
`quantity_of`; the same module's `event_quantity_of` is what incoming values are read by).

`USAGE` is **energy over the interval**, not instantaneous power — the spec
defines it that way — which is why every report interval states the window its
value covers, and why a report built from a single sample omits `USAGE`
entirely rather than send a power reading as an energy. Power is kW and energy
is kWh throughout, because OpenADR's `Unit` enum has no watt: a watt value is
one that cannot be declared on the wire.


| Report obligation | Source | Status |
|---|---|---|
| `USAGE` | Time-weighted mean of net site import power over the obligation interval (`TimeSeries::resample_uniform`), converted to **kWh** across that interval | ✅ implemented |
| `STORAGE_CHARGE_LEVEL` | Point-in-time SoC sampled at each obligation interval end, for every asset that has one: one resource per asset (`<ven>-<asset_id>`), or, when the descriptor asks `aggregate: true`, one resource (`<ven>-meter`) with the connected storage's energy-weighted SoC (`report_intervals::build_soc_resources`) | ✅ implemented |
| `OPERATING_STATE` | Derived from sample freshness (`reporter.rs::operating_state`: fresh ≤ 120 s → ACTIVE, stale → UNAVAILABLE) — site-level mirror of the `DeviceResponsiveness` vocabulary | ✅ implemented |
| `IMPORT_RESERVATION_CAPACITY` / `EXPORT_RESERVATION_CAPACITY` | Additional capacity this VEN is **requesting** in that direction, declared `KW` — the site's max-effort capability less its contracted allowance, floored at zero (`entities::reservation_request`). Not live headroom: the spec defines these as capacity requested beyond what the VEN is contracted for, and the inbound counterpart is the `IMPORT_CAPACITY_RESERVATION`/`*_SUBSCRIPTION` **event** that binds the planner's slot caps. `0` whenever no allowance is declared, which is this lab's normal state (R-76) | ✅ implemented |
| `DEMAND` | — | ❌ not built |
| `USAGE_FORECAST` | Plan-slot forecasts served at their native slot boundaries, descriptor-driven via the obligation machinery; `reportDescriptor.historical: false` on any usage-family payload also requests the forecast path | ✅ implemented |
| `BASELINE` (WP5.4) | The event-blind heuristic forecast (`AssetHeuristics::sample_kw`, summed across assets) sampled on the obligation's interval grid — the counterfactual "what if no event" value, submitted alongside `USAGE` so `experiments/kpi.py`'s `event_impact_kwh` can quantify an event's actual impact. Each interval carries a `DATA_QUALITY` payload tagged `"HEURISTIC"` (the forecast's provenance, not a computed confidence score — see `docs/history/project_journal.md`'s WP5.4 entry for the design rationale) | ✅ implemented |

#### User Request Manager

Translates user-facing energy requests (from `POST /user-requests`) into device-specific
session types (`EvSession`, `HeaterTarget`, `ShiftableLoad`), then emits `PlanTrigger::UserRequest`
to the Planner watch channel.

- Applies default `CompletionPolicy` per asset type
- Calculates energy requirements from SoC delta × capacity for battery-like assets

**How a request ends** (`state/user_requests.rs`; every ending goes through `UserRequest::finish`,
which stamps `updated_at`, and is announced by `services::request_submission`):

| Ending | Status | Where |
|--------|--------|-------|
| The user cancels it | `CANCELLED` | `AppState::cancel_request` |
| A newer request displaces its session (EV: the named sessions; heater: its one target) | `CANCELLED` | `replace_ev_sessions`, `replace_heater_target` |
| Its shiftable load finished running | `COMPLETED` | `complete_shiftable` |
| Its session's time passed (EV departure, heater ready-by); the session is dropped with it | `COMPLETED` | `settle_requests`, once per tick |

A finished request stays in `GET /user-requests` as history: always for
`FINISHED_REQUEST_RETENTION_DAYS` (7), and beyond that while it is among the newest
`FINISHED_REQUESTS_KEPT` (20) finished ones (`entities::user_request::prune_finished`, run by
`settle_requests`). Requests are not persisted; a restart starts with an empty list.

#### Monitor (Ledger)

Runs every 1 s via `controller::monitor::record_tick()`, called from `tasks/sim_tick/publish.rs`.
Updates the per-asset cumulative energy/cost/CO₂ ledger (`state::AssetLedgerEntry`) using the
current sim snapshot and the tariff active at `now` (Step/LOCF lookup). Only importing assets
accrue cost/CO₂; export is not credited as revenue in the ledger.

#### Dispatcher

Pure-function module (`controller/dispatcher.rs`) driven by the 1 s tick in
`tasks/sim_tick/`. `build_setpoints()` translates the current `PlanTimeSlot` into device
setpoints — narrowed to plan-allocation only:

1. Seeds every asset that has one with its `default_setpoint_kw` (`SimSnapshot::default_setpoints_kw`; a PV, whose
   power follows no setpoint, publishes none: `Asset::publishes_setpoint`, so neither `/sim` nor the fleet telemetry
   carries `f64::MAX` for it)
2. For each `AssetAllocation` in the plan slot covering `now`: overwrites that asset's setpoint
3. Caps PV export at the active capacity limit

Reactive adjustment on top of the plan's allocation — including the opportunistic
surplus-EV overlay's role — has moved to the Arbiter (below). Ledger
accounting is **not** the Dispatcher's responsibility — see Monitor above.

#### Arbiter: deviation correction and limit enforcement (BL-22, GB-47)

`controller::arbiter` is the single owner of every reactive (non-plan) actuator adjustment. It
runs two passes per tick from `tasks/sim_tick/setpoints.rs::build_tick_setpoints`, both through
**one shared lever machinery** (`apply_ranked_levers`: candidate levers → `rank_levers` by marginal
cost with preemption-margin hysteresis → greedy apply, each lever consuming what it actually
achieved). What differs between the passes is data (`LeverPolicy`), not a second code path.

Tick order: plan setpoints (`dispatcher::build_setpoints`) → **deviation correction**
(`reconcile`, when enabled; else the pre-arbiter surplus-EV overlay) → DISPATCH_SETPOINT override →
comms-loss clamp → **limit enforcement** (`limit::enforce_import_limit`, when enabled). Because the
limit pass runs last, a hard import limit also bounds a dispatch setpoint above it; it stays inside
the comms-loss clamp's per-asset bounds (`comms_loss_setpoint_bounds_kw`), reporting what it then
cannot shed.

**Shared target.** Both passes steer to `min(plan signed net, hard limit − LIMIT_MARGIN_KW)`
(`deviation_kw`, `limit::limit_target_kw`). The hard import limit is 0 during an alert window,
else the VTN capacity import limit in force at `now` from the priority-resolved capacity schedule
(`entities::capacity::tightest_capacity_limit` at the tick's `now`), else a sim-injected `grid_import_limit_kw`. Deviation
correction therefore never steers above a limit the limit pass would push back down. While a
switching lever (a heater stage, the EV's minimum-charge floor) led the limit pass last tick its
target sits `LIMIT_RELEASE_HYSTERESIS_KW` lower, so a shed stage is restored only with room to
spare; the battery, which adjusts continuously, holds import right at the target.

**Deviation correction** (`deviation_arbiter_enabled`, default off): compares a live projection
(`projected_net_kw` — this tick's `peek_pv_kw`/`peek_base_load_kw`, forced power, heater stages,
battery/EV from the setpoint map seeded with their last applied command, see
`docs/reference/KEY_LEARNINGS.md`'s Deviation Absorber section) with the target and corrects the
difference; it never touches the plan's own EV allocation and keeps `MaxRevenue`'s discharge
refusal. Because battery and EV carry their own last command forward, a correction is state the
arbiter holds, and it ends by one rule (`controller/arbiter/release.rs`, R-88): each tick it also
computes the **deviation if released** — battery and EV back at their plan values, counted at what
those values draw once the command has landed (a charger's response lag would otherwise refuse the
release forever), and PV under the generation limit that applies without the arbiter's own
tightening (`ArbiterTick::live_pv_released_kw`, from `SimState::peek_pv(..).under_limit_kw`): PV
curtailment is the arbiter's third held correction, carried through the inverter's limit rather
than a setpoint, and judged on the curtailed preview it released and re-engaged every few seconds. Inside the dead band → the cause is gone and the whole correction returns to plan
in one tick; that is the only "Reactive correction cleared". Settled but still needed → the
correction is *held*: nothing moves, the lever stays reported as active. Otherwise the levers act as
before, and a shrinking disturbance is tracked down from the carried value. A correction that holds
because something else in the site keeps differing from plan never releases on its own; that is the
**planner backstop**'s case: the held displacement from plan (kW × tick) feeds the per-asset
residual accumulator, which raises `PlanTrigger::ResidualThreshold` past a capacity fraction and
cooldown — never a per-tick trigger. The VEN UI shows "Deviation if released" next to the deviation
(Devices → arbiter settings). Pinned by `controller/tests/arbiter_tests.rs` (`reconcile_releases_*`,
`reconcile_keeps_*`, `a_held_correction_feeds_the_replan_backstop_as_energy`).

**Limit enforcement** (`limit_enforcement_enabled`, default on; off only to measure the planner
alone): memoryless — recomputed each tick from this tick's setpoint map — and it may reduce a
planned EV allocation and discharge the battery regardless of the objective. It meets a hard limit
from the next tick while the planner catches up (e.g. a timed-out MILP incumbent that put a heater
stage inside a cap, or unforecast load). Its battery/EV adjustments feed the residual accumulator
as energy over the tick, by the same shift rule the deviation pass uses for its displacement
(`release::setpoint_shift_kw`), so persistent use leads to a replan. Excess nothing can shed (forced
power, the heater's comfort floor) is reported as `unresolved_kw`, never hidden.

**Heater.** Levers command only exact stages: one quantization rule
(`entities::asset::nearest_power_step_kw`, used by the heater's own `step_inner`) and
`highest_power_step_at_or_below_kw` for shedding, from `AssetSnapshot.power_steps_kw`. No pause
capacity while the thermostat forces power. The heater's own thermostat is its safety: emergency
heat may be curtailed (`HeaterEmergencyMode::Curtail`, plus heater setpoint 0) **only during an
alert**, in either pass — a capacity limit's penalty-inflated marginal cost cannot open it.
`temp_safety_max_c` stays a hard stop.

**Heater thermostat deadband (`thermostat_delta_c`).** The thermostat rule lives in one place,
`assets/heater_thermostat.rs`, and forces power at three levels of precedence: the safety
ceiling first (`temp_safety_max_c`, reachable only in `Absorb`), then the emergency at
`temp_min_c` (comfort beats relay protection), then the ceiling deadband. The profile field
`thermostat_delta_c` (default 3.0 °C, validated to be smaller than the
`temp_min_c..temp_max_c` band) is applied at **both** ends: the emergency runs until
`temp_min_c + delta`, and once the tank reaches `temp_max_c` the relay stays open until
`temp_max_c - delta`, tracked by `HeaterState.ceiling_latched` alongside the existing
`emergency_latched`. Both the arming and the release read the same `state.temperature_c` the
forcing decision was made on, so the latch cannot disagree with it (`Heater::latches_after`, the
one latch update the live tick and the planner's forecast share). The cut-out ceiling and its
deadband follow the mode: in `Absorb` the latch arms at `temp_safety_max_c` and holds until a
delta below it, so a tank heating up from below can be taken past `temp_max_c`.

**The planner pins the latch the heater already has (R-94).** `HeaterMilpContext::from_state`
asks the heater what its thermostat will force from now (`Heater::forced_kw_ahead`: the same
rule replayed slot by slot in the MILP's own tank model, a constant `q_dem_kw`) and fixes those
slots' stages before the solve (`assets/heater_pins.rs`), over the plan in force's anchor. So
while a tank coasts down from its ceiling, or an emergency reheats it, the plan holds what the
heater will do instead of proposing dispatch it refuses. This adds no variables; it removes free
integers from the near zone. A latch the plan would cause later in the horizon is not modelled
(that needs a latch binary per slot and would cost solve time on the slack-poor heater VENs,
`R97_PLANNER_BENCHMARKS.md`); the next replan sees it within `replan_interval_s` and pins it.

A heater session's deadline is a firm target with a shortfall slack (`s_short_kwh`, priced at
`HEATER_SHORTFALL_PENALTY_EUR_KWH`), the shape R-93 gave the EV: a target the heater cannot
reach in time — the latch holds it off, or power and time are too short — still solves, and the
plan carries a `HEATER_TARGET_UNMET` warning read from the solved slack
(`assets/heater_declared.rs`). Before, such a target made the whole site's solve
infeasible. Tests: `heater.rs` (`forced_kw_ahead_*`, `absorb_keeps_heating_through_temp_max_from_below`),
`heater_pins.rs`, `heater_milp.rs::from_state_pins_the_slots_a_ceiling_latch_holds_off`,
`milp_planner/tests/heater.rs` (the R-94 block).

Before this existed the floor had a hysteresis and the ceiling had none, so a tank pinned at
`temp_max_c` re-closed its relay the moment it lost a hundredth of a degree. Because
`capability_inner` reads the same rule, that chatter reached the capacity projection: ven-2's
48 h import curve was a 647-step sawtooth swinging 0.59 ↔ 6.59 kW every few minutes. With a
3 °C deadband the same tank cycles roughly every 11.7 h (~10 h cooling, ~79 min recovering at
6 kW) — about four switch pairs across the horizon instead of ~360. The **duty cycle is
unchanged** at ~11 %: it is set by standing losses plus draw over `max_kw`, not by the
deadband. What changes is how often the relay switches to deliver it.

**Visibility.** `GET /arbiter-diagnostics` (both passes: projection, deviation, lever, the limit
pass's target/excess/adjustments/unresolved excess, and the measured net power the tick came to),
`GET/PUT /arbiter-settings` (both toggles, each optional in the PUT body), and
`ControllerEvent::ArbiterDecision` in the controller event log (`GET /trace/events`) — emitted only
when a pass's leading lever or unresolved state changes. The VEN UI shows both switches and the
readouts on the Devices page's Arbiter card and the decisions in the Planner's Decision Trace (see
`docs/use-cases/HEMS-USE-CASE-OBSERVATION-MANUAL.md`). Invariants (convergence, hysteresis, the
campaign cases, stability with both passes on) are enforced by `controller/tests/arbiter_tests.rs`
and `controller/tests/arbiter_limit_tests.rs`; the use case by
`tests/features/ven_import_limit_enforcement.feature`.

#### The opportunistic objective: dispatch without a plan

`PlannerObjective::Opportunistic` is the common non-planning HEMS, run on the same site so the
lab can compare it with planning. `PlannerObjective::dispatches_from_plan()` is the one switch:
the tick takes its opportunistic arm (`build_tick_setpoints`), the planning cycle forecasts
instead of solving (§2.3.3), and nothing a planning objective does changes.

- **One step, live and forecast.** `controller::arbiter::opportunistic_step` is the whole
  decision: `request_regime` (a start-now request runs its asset at full power and takes it out
  of the pass, a start-by request does so from its latest start; a plugged-in EV below target
  with no request is served as an implicit ASAP request; an EV without a request and with its
  opportunistic switch off stays out),
  `opportunistic_pass` (the site balance shared out open-loop in the rank each asset declares,
  `Asset::surplus_claim_rank` carried on `AssetSnapshot`: a surplus is absorbed, storage covers
  import and never exports), then `dispatch_stages`, the stages every pass goes through
  (dispatch window, comms-loss clamp, limit pass; `controller/arbiter/stages.rs`). The arm
  follows no plan allocation anywhere: no plan slot, EV overlays built without a plan.
- **Requests without look-ahead.** Each request mode declares how it is served
  (`UserRequestMode::non_planning_dispatch`, given the request's deadline): ASAP is `StartNow`,
  BY_DEADLINE is `StartBy(deadline)`, the free modes and `MAX_COST` are `SurplusOnly`. An EV
  session's target and a heater's target reach the asset as per-asset tick inputs, so the asset
  says when it is done (the heater holds the target through its own ceiling latch).
- **BY_DEADLINE: surplus first, then the latest start.** While it waits, a `StartBy` request
  takes part in the pass like a surplus-only one. It starts at full power once
  `now >= deadline - time_to_target - DEADLINE_MARGIN_S`, the time to target being the asset's
  own declaration (`Asset::full_effort_time_to_target_s` on `AssetSnapshot`: the EV from its
  state of charge, the shiftable load from its remaining run, the heater from its temperature
  and its own loss: `(C/k) ln((eq - T) / (eq - target))` with `eq = ambient + (P - draw)/k`, `None`
  when full power never reaches the target; an asset that declares none starts at once). The margin (15 minutes) is additive on purpose: once the asset runs, its time
  to target falls with the clock, the slack stays put and the request stays started with nothing
  stored; a proportional margin would grow the slack while running and stop it again. Surplus
  taken while waiting shortens the time to target and so moves the start later. A deadline that
  cannot be met starts at once. The rule reads no tariff and no forecast: it is price-blind, and
  saves money only where the evening is dear and the early morning cheap, so it is not cost
  optimisation. A fleet with similar deadlines starts within the same hour: a tariff-blind peak
  that ASAP does not have. Required-rate charging (`remaining / time left`) was rejected: it
  charges slowly through the evening peak.
- **An unrequested EV.** `Asset::dispatch_without_request` (EV: `StartNow` while plugged and
  below its target) makes a plugged-in EV an implicit ASAP request; its opportunistic switch
  (`PUT /ev-settings`, default on) turns this off. A predicted departure (`usage_forecast`) is
  not a deadline, which is why the implicit request is ASAP, not BY_DEADLINE. The fleet's first
  opportunistic day (EVs left to surplus only: 0 kWh charged, import planned 36 % lower but
  unserved) is why.
- **Service level: what the owner is missing and what the store holds.** Every asset declares two
  electric-equivalent energies on its `AssetSnapshot` (`Asset::unserved_energy_kwh`,
  `Asset::stored_energy_kwh`, both `Option`, absent when the asset has none), so they reach `/sim`,
  the VEN UI's Device Specs table and the fleet telemetry with the rest of the snapshot. The level
  is what is missing against what the asset's own rules say is due: an EV owes nothing while
  plugged in and, from the tick it leaves, the energy to its target at that instant
  (`EvState::unserved_at_departure_kwh`, latched at the plugged-to-away transition in
  `apply_usage_sim_tick`, cleared at plug-in); a heater owes the energy to lift the tank back to
  its comfort floor (zero inside `SHORTFALL_TOLERANCE_KWH`); a shiftable load owes the rest of its
  run once `latest_end` has passed (`ShiftableLoadState::past_deadline`); a battery owes none, its
  minimum state of charge being a limit it holds itself. Stored energy is the reference-free
  quantity a difference of two samples uses: state of charge times capacity (battery, EV also
  while away) and the energy above the comfort floor for a tank. `EvCharger::energy_to_soc_kwh`
  is the one product behind the time to target, a session's core energy and the unserved energy.
  This is not the planner's plan-time warnings (`EvCoreEnergyUnmet`, `HeaterTargetUnmet`,
  `BudgetShortfall`), which predict a shortfall from a solve and are absent under the opportunistic
  objective; the declarations are what a site delivered. The fleet report that reads them is in
  `VTN_ARCHITECTURE.md`. Tests: `assets/ev.rs`, `assets/heater.rs`, `assets/shiftable_load.rs`,
  `assets/battery.rs`, `simulator/snapshot.rs`, `tests/features/ven_service_level.feature`.
- **Where commands land.** After the limit pass the shared stages also cut a lagging lever
  (the EV charger applies a command a tick late) so its command lands under the limit
  (`limit::hold_where_commands_land`, in `stages::dispatch_stages`, so for every objective);
  judged on this tick alone the pass released a cut charger and import alternated above the
  limit (`tasks/sim_tick/tests/limit_lag.rs`).
- **Switching back.** The opportunistic arm writes no deviation lever, displacement or
  deviation figure, so the first planned tick decides as a fresh planning VEN does
  (`tasks/sim_tick/tests/switch_back.rs`).

Pinned by `controller/arbiter/tests/opportunistic_tests.rs`, the planning-mode tick golden
(`tasks/sim_tick/tests/setpoints_golden.rs`, which must not change), and
`tests/features/ven_opportunistic_objective.feature`. `GET /arbiter-diagnostics` carries the pass's
outcome (`opportunistic`: site balance, leading asset, unresolved excess, and the assets
`waiting` for their latest start with that start); the VEN UI's Arbiter card shows it.

### 2.2 Two-Speed Loop

The controller operates at two timescales:

| Loop | Period | Driver | Purpose |
|---|---|---|---|
| **Fast** (Dispatcher + Monitor) | 1 s | `tasks/sim_tick` Tokio interval | Execute current plan slot; accumulate ledger |
| **Slow** (Planner) | `replan_interval_s` periodic (default 300 s, profile-configurable) + watch channel | `PlanTrigger` watch channel | Produce new Plan from current rates, sessions, and asset state |

The watch channel (`PlanTrigger`) decouples triggering from execution: any component can emit
a trigger; the Planner processes them in order. This prevents redundant replanning while ensuring
every relevant event causes exactly one new plan.

Trigger senders in code today: HTTP routes (`PlanTrigger::UserRequest`), `POST /plan/trigger`
and sim state injection (`PlanTrigger::AssetStateChange`), the event poll loop, and
shiftable-load completion (`PlanTrigger::UserRequest`). The event poll sends
`PlanTrigger::CapacityChange` when any capacity limit, reservation or subscription — in force or
scheduled — appeared, moved or lifted, otherwise `PlanTrigger::RateChange`
(`EventChanges::plan_trigger` in `tasks/poll_events/detect.rs`); alert windows send
`PlanTrigger::Alert` and SIMPLE windows `PlanTrigger::CapacityChange` (`tasks/poll_signals.rs`).
Only `RateChange` is held by GB-55 (`ven_milp_planner.md`).
The poll knows each event as `(id, modificationDateTime)` (`KnownEvents`, `tasks/poll_events/known_events.rs`): an
event whose id is new or whose version differs from the previous poll arrives (trace `OpenAdrArrived` with that version,
a record in `events_received`, the id among the replan's causes), so a tariff, limit or signal the VTN edits in place
reaches the plan within a poll interval (`tests/features/ven_rate_system.feature`, unit tests in `detect.rs`).

### 2.3 Planning Algorithm

The Planner is a **3-tier, two-phase MILP solver** (`controller/milp_planner/`), reached
through the `SolverPort` trait (`controller/solver_port.rs`) — `services/planning/` is
the only caller of `SolverPort::solve`, so nothing outside the planner module touches
HiGHS or `run_planner` directly.

**Full design reference:** [`docs/architecture/ven_milp_planner.md`](ven_milp_planner.md)

**Key concepts:**

- **Three tiers** with variable step sizes: fine-grained near-horizon (e.g. 5 min slots),
  coarser mid-horizon, sparse far-horizon. Controlled by `PlannerParams.plan_zones`.
- **Assets declare their own part**: each asset declares its variables, its net power in the
  site balance, its cost and friction terms and its plan result through `AssetMilpContext`
  (EV continuous power and SoC, heater stage index and tank energy, battery legs and stored
  energy); the planner core names no asset kind. See "How assets take part" in the design
  reference.
- **Session intent as constraints**: `EvSession`/`HeaterTarget`/`ShiftableLoad` provide
  energy target, deadline, and mode; the solver iterates over asset variables, not session
  objects. See §2.3.1 below.
- **Adoption gate**: a new plan is adopted only if it beats the current plan's cost+friction
  by the effective threshold (which decays over the current plan's age), or if the current
  plan's slots have all expired, or on any non-periodic trigger — prevents churn from noise
  replans.

**Stale-rate handling (slots beyond the last known tariff data):** the planner
applies the profile-configured `StaleRatePolicy`
(`planner.stale_rate_policy`, default `HEURISTIC_FORECAST`;
`controller/milp_planner/stale_rates.rs`) to price stale import slots —
`LAST_KNOWN` carries the last rate forward, `SAFE_AVERAGE` takes a percentile of
known rates, `DEFER_TO_FLEXIBLE` prices stale slots at the max known rate so firm
load avoids them, and `HEURISTIC_FORECAST` is a documented stub behaving like
`LAST_KNOWN` until learned rate patterns land (BL-14). Stale slots set
`PlanTimeSlot.rate_estimated = true` and raise a stable-text plan warning
(feeds the notification dedup). The grid CO₂ signal (`GHG` events,
`TariffTimeSeries.co2_coverage_end`) applies the same `apply_stale_rate_policy`
machinery independently of the import tariff — CO₂ and import data can end at
different times, so each raises its own stable-text warning
(`MilpInputs.stale_rate_warning` / `.co2_stale_rate_warning`). Export rate keeps
Step/LOCF hold; slots with no tariff data at all fall back to hardcoded defaults
(0.25 €/kWh import, 0.08 €/kWh export, 300 g/kWh CO₂).

#### 2.3.1 Session Intent in the MILP

Device sessions (`EvSession`, `HeaterTarget`, `ShiftableLoad`) provide user intent as solver
constraints — the solver does not iterate over session objects directly.

A session belongs to the asset its request named (`EvSession.asset_id`, `HeaterTarget.asset_id`),
and `AppState` keeps each EV's queue, each heater's target and each EV's settings by asset id
(W4); the planner hands an asset only its own (`simulator/plan_context.rs::build_asset_contexts`),
and the simulated usage schedule is installed for every EV that predicts one, under its own id.

An EV holds a **queue** of charging sessions (`EvSessionQueue`, `entities/device_session.rs`),
ordered by window start and never overlapping — a household EV has a sequence of departures,
not one. Each session's window is the half-open `[window_start, departure_time)`, so one
session's departure may be the next one's window start (the car leaves and comes back) without
the two conflicting. The invariant is enforced by construction: the only way in is a checked
`insert`, which returns the ids it clashes with rather than displacing anything, so an
overlapping queue is unrepresentable rather than merely untested.

Three things write that queue — a user request, the simulated usage schedule, and (disabled,
see R-100) the VTN. What to *do* about a conflict is each producer's own policy: the simulated
schedule skips and fills the gaps around a stated session, while a user's clashing submission
is refused with the clashing sessions named. Keeping that decision out of the queue is what
lets one `insert` serve them all.

A user may then resolve the clash in one step. `EvSessionQueue::replace(replace_ids, session)`
displaces exactly the named sessions and queues the candidate, all-or-nothing, with the same
checked `insert` still doing the enforcement — so this adds a precondition, never a second
copy of the overlap rule. The precondition is the ids, not a boolean "force": the instruction
must name exactly the candidate's *current* conflict set, because the queue can move between
the refusal and the confirmation (a simulated session landing, another tab submitting, a plan
expiring) and a boolean would authorise removing whatever happens to clash by then.
`EvSessionReplaceRejection` distinguishes naming an unqueued id, naming the wrong set
(`missing`/`extra`), and the unreachable guard where an insert still clashes. This is an
`If-Match` precondition in everything but name.

Both state accessors resolve the clashing ids to whole sessions **inside the write guard that
detected the clash** (`EvSessionClash`, `EvReplaceRefusal`), and `replace_ev_sessions`
additionally marks each displaced session's `UserRequest` `Cancelled` in that same guard —
the pairing `cancel_request` makes from the other direction. Reading the queue again
afterwards would make the prompt a second, independently derived account of the thing it is
explaining, free to disagree with the refusal that produced it; leaving the requests Active
would leave commitments in `GET /user-requests` pointing at sessions that no longer exist.
The `409` body declares which refusal it is in a `kind` field and quotes
`replaceable_session_ids`, so a client branches on a declared value and echoes the server's
own set rather than deriving it (`wire-contracts`). Response shaping lives in
`routes/hems/ev_conflict.rs`; the UI side is one shared `useSubmitRequest` hook, because
"closing the dialog is what success does" is a rule that belongs in one place rather than in
each device card.

| Session field | MILP use |
|---|---|
| `EvSession.soft_deadline` | `false` → the use is `firm` (an obligation); `true` → `MayRun`, priced by the curve, no obligation |
| `EvSession.window_start` | → an `ExpectedVehicleUse`'s charging window; chargeable where a window overlaps the slot, nowhere else |
| `EvSession.departure_time` | → the use's `departure_at`, hence one `EvObligation` per firm departure |
| `EvSession.expected_trip_distance_km` + `expected_return_time` | → the use's `consumption`, converted by `EvCharger::expected_trip_drop_frac` and placed at the stated return. A pair: neither half alone is planned for, and neither stated means no drop at all |
| `HeaterTarget` presence | present → `MustRun` (hard deadline); absent → `MayRun` (autonomous, no deadline) |
| `HeaterTarget.ready_by` | → horizon constraint step `t_dead_step` |
| `EvSession.target_soc` | → the use's `target_soc`, bound on `soc_ev` at that obligation's deadline |
| `HeaterTarget.target_temp_c` | → thermal requirement |

Session tracking (accumulated cost, per-slot power history, status lifecycle) is handled
by the Dispatcher and reporting layer — not by the solver.

**Comfort-curve reward (BL-19/BL-34/BL-17):** `EvSession`/`HeaterTarget.comfort_rates`
(`entities::asset::ComfortRate { fill, max_marginal_price, max_marginal_co2 }`, a
piecewise-linear willingness-to-pay curve — see `POST /assets/:id/comfort_curve`,
`POST /user-requests`) resolves via `ComfortRate::value_at_fill`/`co2_value_at_fill`
into per-asset MILP reward terms, monetizing both axes into €/kWh (the CO₂ axis via
the profile's `w_ghg` weight, €/kgCO2) before they ever reach the objective — the
solver only ever sees €. Heater rewards full-tier operation
(`comfort_full_reward_eur_kwh` / `comfort_full_co2_reward_eur_kwh` ×
`z_heat_full[t]`).

The **EV** reads the curve as a *marginal* bid over state of charge: at each `fill`, the most the
user will pay for the next kWh, where `fill` is the battery's fullness (0 = empty, 1 = full), not
progress through a task. `assets::ev_comfort::ev_energy_segments` turns the curve into
`Vec<EvEnergySegment { kwh, eur_per_kwh }>` spanning `soc_init → 1.0` — each band priced at the
curve's value over that band, subdivided at `MAX_BAND_FILL` (0.05) so a ramp is not collapsed to
its average — and `ev_milp.rs::declare_vars` emits one bounded continuous variable per band.
`ev_energy == Σ e_seg` (an equality, so no reward can be banked without moving `p_ev`), and each
band is rewarded at its own bid. Because `services::comfort::validate_curve` refuses a curve whose
bid *rises* with fill, the valuation is concave and the solver fills the valuable bands first
without being told to — no ordering constraints and **no binary**. A bid covering part of the
energy therefore buys that part; the all-or-nothing `z_ev_core` that made "not worth all of it"
mean "charge nothing" (GB-41) is gone. An empty curve falls back to a two-step default split at
`soc_target` (`planner.v_ev_core_eur_kwh` / `v_ev_extra_eur_kwh`).

The curve reaches **both** ways an EV can be asked to charge. A user/VTN request carries its own
`comfort_rates` (resolved from the override or the built-in default when the request is created).
A charge the VEN plans for itself from a *predicted* departure (`engage_charge_planning`, which
writes no `EvSession` at all) is priced by the asset's effective curve resolved at plan time:
`build_asset_contexts` calls `services::comfort::effective_comfort_rates` per asset and hands it to
`EvMilpContext::from_state`, which builds the bands on the no-session path — they depend only on
the curve, the current SoC, the target and the pack size, never on a deadline. Before this the
forecast path left `segments` empty and fell back to the flat `v_ev_extra_eur_kwh` reward, so the
fleet's own charge planning bypassed the curve entirely.

**The vehicle's charge limit bounds everything.** `EvCharger::capability_inner` reports zero
import capability at or above `soc_target`, which makes it an absolute limit rather than a
preference — ven-2 logged 10,078 samples with a maximum of 85.00 % against exactly that
configured limit. `EvMilpContext` therefore declares `soc_max` from the asset's own value, and
three things read it so the model cannot plan charge the charger will refuse:

- `declare_vars` bounds `soc_ev` by it, so above-limit charge is *unrepresentable* rather than
  merely unrewarded. The bound is held at or above `soc_init`, so a limit lowered under a fuller
  pack stays solvable instead of infeasible — a pack does not discharge itself to comply.
- `firm_required_kwh` measures an obligation against what is reachable. Without this the unpriced
  guarantee band `declare_vars` adds for an uncovered requirement would put the same energy
  straight back, and a session asking 0.95 of a 0.85 vehicle would still be planned to 0.95.
- `ev_comfort::ev_energy_segments` bounds its band range by it and clips curve breakpoints to it
  (`EvBandRange { init, target, max }` — grouped because the goal and the limit are easy to
  confuse, and the original defect was exactly that confusion: the range ran to a full pack with
  the limit demoted to a price breakpoint).

`soc_target` remains a *breakpoint* inside that range, not the range's end: a session asking for
less than the vehicle can hold still prices the gap between request and limit at
`v_ev_extra_eur_kwh`, because that energy is real and reachable. A session target *above* the
limit is reported rather than substituted — the requirement stops at the limit and the gap
surfaces through `shortfall_soc`.

A **firm** deadline is the only guarantee: `constraints` adds
`soc_ev[deadline_step + 1] + shortfall_soc >= target_soc` for each `EvObligation`, where
`shortfall_soc` is a slack priced far above any tariff or bid. A requirement the window cannot
physically hold therefore charges as far as it can and reports the remainder, instead of making
the site solve infeasible. A soft request states no obligation at all and buys only what its
bids justify. The free/opportunistic
(`reward_per_slot`) modes never read the curve at all — they are gated by PV surplus, not price,
and keep their flat per-slot rewards.

Both
reward terms are phase-gated to Phase 2 only (zeroed in Phase 1's own objective
and its Phase-2 cost cap, mirroring `w_tier_penalty_eur`) — this is deliberate:
Phase 1 finds the cost-optimal plan, Phase 2 spends a bounded epsilon budget on
friction/comfort within `phase1_cap_expr <= c_star + epsilon`, so a reward can
never make the solver pay more than the accepted slack for it. Battery has no
comfort-curve wiring (out of scope — no natural "fill" analogue).

**Phase budgets are separate (R-97).** `planner.solver_timeout_s` (default 60 s) bounds phase 1 and
the marginal-cost dual LP; `planner.phase2_solver_timeout_s` (default 5 s) bounds phase 2 alone.
Phase 2 does real work — with a varying tariff at a realistic `phase2_epsilon_eur` it roughly
halves heater switching (58 switches over 48 h down to 32) — but its value saturates almost at once
in the window that executes: 5 s and 60 s budgets give an identical near-term schedule (2 switches
at 25 min and at 1 h under both), and the extra horizon-wide smoothing a full budget buys sits in
far slots that the next replan replaces. Its cost cap is also a hard constraint in its own model, so
any incumbent it returns already respects `c_star + phase2_epsilon_eur` — truncating it can never
cost cost-optimality, only smoothing, and none of the smoothing that reaches the relay. Setting `phase2_epsilon_eur = 0.0`
disables phase 2 entirely; a zero *timeout* is rejected at validation, because it would make phase 2
fail and silently fall back to phase 1.

#### 2.3.2 Peak-Demand Penalty Threshold (WP6.3, BL-09)

A profile may declare zero or more `planner.penalty_rules` entries
(`rule_id`, `threshold_kw`, `measurement_window_s`, `penalty_eur_per_kw`;
`entities::planner_params::PenaltyRuleParams`), each keeping the planner's grid
import at or below `threshold_kw` within fixed, horizon-aligned windows of
`measurement_window_s`. Implemented as a per-solve soft-penalty MILP term
(`controller/milp_planner/penalty.rs`), mirroring the existing `s_imp_viol`
soft-constraint idiom: one shared slack variable per rule per window bounds
every slot's import in that window, penalized in the objective at
`penalty_eur_per_kw` per kW over threshold — once per window, not per slot
(a demand-charge-style peak cost, not an energy cost). The planner reschedules
flexible load away from a threshold breach whenever that costs less than the
accepted penalty; when it can't (or it's cheaper not to), the accepted cost
surfaces as `CostBreakdown.c_peak_penalty_eur` and a `PlanWarning` naming the
breached rule, window, peak, and cost. Feature is off by default
(`penalty_rules: []`); `measurement_window_s` must be a positive multiple of
the effective planning step (`PlannerConfig::effective_step_s()`), validated
at profile load in `profile::validate`.

Deliberately **not** the stateful, persisted billing-period tracker sketched in
`entities::design_vocabulary::PenaltyRule` (rolling averages,
`breached_this_period` surviving restarts, non-peak `PenaltyCondition`
variants) — each solve re-evaluates its own horizon fresh, with no
cross-restart state. The decisions and the rejected alternatives are in
`docs/history/project_journal.md` (penalty-threshold-check).

#### 2.3.3 The opportunistic objective: a forecast instead of a solve

Under `opportunistic` the cycle's one guard (`tasks/planning/plan_for.rs`) does not solve. It
builds the same inputs a solve would (`milp_planner::planner_inputs`), and
`milp_planner::plan_from_forecast` hands the slot grid and each PV array's and base load's
forecast series to `simulator::opportunistic_forecast`: a clone of the site stepped slot by slot
with `opportunistic_step`, the forecast series fed as measured readings (which bypass the assets'
smoothing), the requests in force at each slot start read by the tick's own functions
(`OverlayEnabled::at`, `opportunistic_requests`), the scheduled import limit and alert windows.
Each asset reads its part of the trace back itself (`AssetMilpContext::solution_from_trace`, in
its `*_declared.rs`), and the result goes through `translate_to_plan` like a solved plan: status
`SIMULATED`, friction 0, the trace's real cap and penalty exceedance (so a foreseen overrun warns
as it would after a solve), and marginal values per slot of the import tariff when the slot
imports or is balanced, the export tariff when it exports. A simulated plan is always adopted, and
so is the first plan after a change of `dispatches_from_plan()` either way
(`evaluate_acceptance_gate`).

One forecast step and one live tick given the same state command the same setpoints
(`tasks/sim_tick/tests/forecast_guard.rs`); the forecaster's own behaviour is pinned by
`simulator/tests/opportunistic_forecast_tests.rs` and the plan by
`controller/milp_planner/tests/forecast_plan.rs`. Coarse slots smooth what live dispatch does
second by second; that is accepted. An export capacity limit is not applied in the forecast (PV is
not curtailed in it).

### 2.4 Data Flows

**One heartbeat (5 min PlanTimeStep, steady state):**

```
t=0s     Asset Controller polls devices + grid meter
           → AssetState (power, SoC, temperature, IsConnected)
           → SiteMeter.NetImport_kW

t=0.05s  Dispatcher reads current PlanTimeSlot
           → DispatchCommand[] to Simulator
           → AccumulatedCost/CO₂ updated in asset ledger

t=0.1s   Monitor
           → AssetLedger updated (energy/cost/CO₂ per asset)

t=30s    OpenADR Interface polls VTN (POLL_EVENTS_SECS, default 30 s)
           → New events → translate to TariffSnapshot, CapacitySnapshot schedule
           → PlanTrigger::CapacityChange if the capacity picture changed, else
             PlanTrigger::RateChange if anything changed (see §2.2)

t=300s   Planner (if triggered, or on replan_interval_s timeout — default 300 s)
           → Reads all state
           → Produces new Plan
           → Emits SessionFlexibility
           → Writes PlanWarnings → UserNotifications
```

❌ **GAP** (`docs/BACKLOG.md` BL-20): the last line above overstates current behaviour —
`PlanWarning`s are written into the `Plan`, but no `UserNotifications` feed exists
anywhere in the VEN today (no queue, no route, no UI surface). `UserNotificationSeverity`
(`entities/design_vocabulary.rs`) is the only trace of this intended feature.

---

## 3. Asset Layer

### 3.0 Asset Abstraction

Each asset exposes a uniform interface to the controller. The controller never calls
physics functions directly or reads simulation parameters.

```rust
/// Physics contract for one asset type. Implemented by Battery, EvCharger, Heater,
/// PvInverter, BaseLoad (VEN/src/assets/*.rs).
trait Asset: Send + Sync {
    fn step(&self, state: &AssetState, setpoint_kw: f64, dt: Duration) -> (AssetState, f64);
    fn capability(&self, state: &AssetState) -> AssetCapability;
    fn simulate_forward(&self, initial: &AssetState, setpoints: &[(DateTime<Utc>, f64)]) -> Trajectory; // default impl
    fn simulate_free(&self, initial: &AssetState, duration: Duration) -> Trajectory;                    // default impl
    fn capability_trajectory(&self, initial: &AssetState, duration: Duration, resolution: Duration)
        -> Vec<(DateTime<Utc>, AssetCapability)>;                                                        // default impl

    // Identity/history — callable only via AssetHandle; panic on a bare physics type.
    fn id(&self) -> &str;
    fn current_state(&self) -> AssetState;
    fn history(&self, window: Duration) -> Vec<HistoryPoint>;
}
```

`SimState.asset_configs: Vec<Box<dyn Asset>>` (`VEN/src/simulator/mod.rs`) is the
concrete implementation — one physics struct per asset type (`Battery`, `EvCharger`,
`Heater`, `PvInverter`, `BaseLoad`, `ShiftableLoadAsset`, `VEN/src/assets/*.rs`), each
implementing `Asset` as a trait object rather than a closed enum variant (R-23
precedent, generalized by the `asset-dispatch-trait-objects` refactor). `AssetHandle`
wraps a `(&dyn Asset, &AssetEntry)` pair to implement the identity/history methods.
Per-asset history is a ring buffer (`AssetHistoryBuffer`, 3600 points ≈ 1 h at 1 s
tick) with LOCF lookups and time-weighted averaging.

Beyond the 9 universal `Asset` methods shown above, each type additionally
implements whichever of three optional capability traits actually applies to it —
`MilpParticipant` (Battery/EV/Heater/ShiftableLoadAsset), `RequestResolvable`
(Battery/EV), `Thermostat` (Heater only), plus a fourth, `TickOverridable`
(Pv/Heater/BaseLoad/EV), for tick-time environment/manual overrides (irradiance,
ambient temp, plugged-state). Each is reached via an `as_milp_participant()`/
`as_request_resolvable()`/`as_thermostat()`/`as_tick_overridable()` accessor on
`Asset` that defaults to `None` — a type simply doesn't implement a trait it has no
real behavior for, rather than stubbing one out. Recovering a concrete type from
`&dyn Asset` (needed by a handful of call sites — e.g. a PV-only sim-inject handler)
goes through `as_any()`/`as_any_mut()` downcasting, kept deliberately narrow.

`Battery`/`EvCharger`/`Heater`/`PvInverter`/`BaseLoad` form a **fixed roster**, built
once at startup from the profile and never resized. `ShiftableLoadAsset`
(`shiftable-load-as-asset`) is the one exception: a site can accept an arbitrary,
changing number of shiftable-load requests at runtime, so `SimState::add_asset`/
`remove_asset` support adding an instance when a request is accepted and removing one
when it's cancelled (while still pending) or finishes (detected generically via
`Asset::is_removable`, a tenth universal method defaulting to `false` — only
`ShiftableLoadAsset` overrides it). `persist::load_with_params`'s restart-reconciliation
check is split accordingly: an exact id-match requirement for the fixed roster, a
per-id reconcile-without-discarding for the dynamic one.

| Implementation | Backend | Status |
|---|---|---|
| Battery/EvCharger/Heater/PvInverter/BaseLoad (`impl Asset`) | Physics model (sin, SoC, thermal), `VEN/src/assets/` | ✅ implemented — all current VENs |
| ShiftableLoadAsset (`impl Asset`, dynamic roster) | Fixed power, non-interruptible once started, hard `[earliest_start, latest_end]` window, `VEN/src/assets/shiftable_load.rs` | ✅ implemented |
| `MeasuredAsset` | Real sensor / hardware API | Future — not yet built |

From the controller's perspective a future `MeasuredAsset` would be identical to any
of today's physics types: swapping one for the other should require no changes
outside that asset's module, since all of them are just another `impl Asset` behind
the same `Box<dyn Asset>` storage. This is a design intent for future real
deployments, not a present capability.

**Simulation parameters** (irradiation curve, initial SOC, rated power, thermal constants)
are only accessible through the `/sim` API endpoints. The controller never reads them.

**Full trait contract:** [`docs/architecture/ven_asset_interface_spec.md`](ven_asset_interface_spec.md).

### 3.0a Max-Effort Primitive & `LimitTier` (`asset-max-power-primitive`, Spec C)

Two more universal `Asset` default methods, alongside the ones in §3.0:

```rust
fn max_effort_setpoint(&self, state: &AssetState, direction: CommitmentDirection, tier: LimitTier) -> f64;
fn max_effort_schedule(&self, state: &AssetState, direction: CommitmentDirection, tier: LimitTier,
    t1: DateTime<Utc>, t_end: DateTime<Utc>) -> Vec<(DateTime<Utc>, f64)>;
```

`max_effort_setpoint` answers "what's this asset's own physical extreme for
`direction`?" Its default body is `capability(state).max_import_kw`/`max_export_kw`
— which already reports the physically-correct `0.0` for the two cases that used to
need bespoke handling elsewhere: PV's Import extreme (curtail to zero) and Heater's
Export extreme (turn off, not "current draw"). No per-kind override is needed for
Battery/EvCharger/Heater/BaseLoad; asking the asset itself was enough.

`max_effort_schedule` turns that single setpoint into a `(ts, setpoint_kw)` schedule
for `Asset::simulate_forward` to run. Its default body steps at 60-second resolution
rather than emitting a flat two-point `[(t1, s), (t_end, s)]` schedule, because
`step()` only checks exhaustion/ceiling conditions at the *start* of a `dt` window —
a single coarse step silently over-reports both power and energy once the asset would
have hit its ceiling partway through. `ShiftableLoadAsset` overrides this
method instead of `max_effort_setpoint`, since its "extreme" is a placement decision,
not a constant: Import places the run at `earliest_start` (maximize remaining
budget), Export places it at `latest_end - duration` (minimum forced import for as
long as the window allows).

`LimitTier { Physical, Contractual, UserSet }` (`entities/capacity_curve.rs`) is
deliberately scoped **honestly narrow**: only `PvInverter` has a real
Contractual/UserSet ceiling today, via `generation_limit_kw` and
`PvCurtailmentSource` (`Manual` → `UserSet`; `Plan`/`Capacity`/`Arbiter`/`CommsLoss`
→ `Contractual`; `None` → no active limit, both tiers fall back to the physical
ceiling). Every other asset kind is tier-invariant by design, not by omission — its
`max_effort_setpoint` returns the same value regardless of `tier` until a real
per-kind ceiling exists. `Physical` for PV means the true *uncurtailed* generation
ceiling, not `capability()`'s already-curtailed value.

`asset_max_power_series(asset, state, t1, t2_max, direction, tier) ->
Vec<(elapsed_s, power_kw, cumulative_energy_kwh)>` (`assets/max_power.rs`) is a thin
composition over the two methods above plus `simulate_forward` — no new simulation
logic. It returns the whole trajectory (power and cumulative energy from one pass), so a
caller sweeping many `t2` samples for a capacity curve doesn't re-walk the schedule from
scratch per sample; the `(power, energy)` at one `t2` is its last point, and there is
deliberately no second endpoint function. Conventions: positive = import, negative =
export; a consumption-only asset's "export" is its minimum forced import (shiftable load:
latest start); forecast uncertainty is resolved upstream in the plan, never inside the
primitive. Wired into the unified capacity/
envelope engine — §3.0c below — which is what actually fixes the PV/Heater bugs
described above in the live Diagnostics/Controller charts.

### 3.0b `planState(t1)` Resolver (`planstate-t1-resolver`, Spec D)

`resolve_plan_state_at(sim, plan, t1, now) -> HashMap<String, AssetState>`
(`simulator/forecast.rs`) answers "if the active plan holds, what state is
each asset in at a future `t1`?" — the starting state `asset_max_power` (§3.0a)
needs to answer "what's this asset's own extreme, held from `t1` for `t2`."

`t1` at or before `now` returns every asset's live `SimState` value exactly,
with no simulation — the one point where ground truth exists must not carry
forecast error. For a future `t1`, `resolve_plan_state_at` shares
`compute_site_headroom_forecast`'s own per-asset trajectory computation
(`simulated_trajectory`, called by both) rather than re-deriving it — the
same "never two independent implementations of the same forecast" principle
this whole master plan exists to enforce. `simulated_trajectory` appends one
trailing sentinel setpoint beyond `future_slots` itself, at the last
remaining slot's own `end` — without it, `Asset::simulate_forward`'s default
body never applies a real step for the *last* setpoint in any schedule (its
lone trailing point is a zero-duration re-evaluation, see
`KEY_LEARNINGS.md`'s 2026-09-06 entry), so the last slot's own committed
action would otherwise never be reflected in any point at all, for any plan
length. This extra point is invisible to `compute_site_headroom_forecast`'s
own bounds-check against `future_slots` (it silently skips it) — confirmed
unchanged via the pre-existing
`battery_capability_evolves_across_slots_not_flat_copied` test.
A `t1` landing between two plan slot boundaries snaps down to the latest
boundary at or before it (no interpolation); a `t1` at or past the plan's
true horizon end (the last slot's own `end`, not its `start`) returns the
genuine post-plan state from that sentinel point, held constant beyond it
rather than panicking or extrapolating. `base_load` is included here for the
same reason `assetMaxPower`'s own roster needs its state — the same generic
path already works for it (the §3.0c engine also includes base load now,
`site-capacity-seam-unification`, via its own forecast-aware path, not this
resolver — see 3.0c below).

**PV is the one exception here, by design, not oversight** (this resolver
only, not §3.0c's engine — see the PV note under 3.0c below, which retired
PV's special-casing in the unified engine itself): `resolve_plan_state_at`
always returns PV's current live state regardless of `t1`.
`PvState::curtailment_source` reflects whatever external decision is active
*right now* (manual command, plan, capacity limiter, arbiter, comms-loss) —
no model anywhere in this codebase forecasts how *that decision* will change
over a horizon (distinct from PV's *physical* ceiling, which `simulate_forward`
does now correctly project via weather/decay — see 3.0c), so running PV
through this resolver would conflate "what will the panel physically produce"
with "will today's curtailment decision still be active," the latter of
which is out of scope. A future reader should not assume this resolver
predicts PV curtailment — it doesn't, and that's documented rather than
silently wrong.

The resolver's caller is the single-`t1` slice of §3.0c,
`compute_site_capacity_curves_at` (the Controller's "Move commitment start"
curves). Its sibling `plan_state_boundary_at(plan, t1, now)` reports which
boundary the resolver snapped to, from the same boundary list, or `None` where the
resolver hands back the live state (`t1 <= now`, no remaining slot, `t1` before the
first remaining slot's start). The site-headroom sweep does not loop over the
resolver; it walks `simulated_trajectory` once per asset for the whole remaining
horizon instead of re-walking it for every slot.

### 3.0c Unified Capacity/Headroom Engine (`unified-capacity-envelope-engine`, Spec E)

`simulator/capacity_headroom.rs` (renamed from `capacity_envelope.rs` in a
2026-09-07 follow-up — see below) replaces `capacity_forecast.rs`'s sustained-
commitment curve and `envelope_forecast.rs`'s plan-driven headroom trajectory
with one engine, built on §3.0a/§3.0b's primitives — the *forecast* half of
Site Headroom and Capacity Forecast are fixed-axis slices of the same
`(t1, t2, direction, tier)` domain:

- **Capacity Forecast** (Diagnostics page) — `compute_site_capacity_curve`:
  `t1 = now` fixed, sweep `t2` to the plan's own remaining horizon (falls back
  to 48h with no active plan). Per-asset `asset_max_power_series` calls summed
  onto their shared 60s grid, deduplicated into sparse `CapacityCurveStep`s.
- **Site Headroom, forecast** (Controller/History) — `compute_site_headroom_forecast`:
  `t2 = 0` fixed, sweep `t1` across the plan's remaining slots.
  `simulated_trajectory` called once per asset; each slot is the `t2 = 0` point
  of the shared curve computation, started from that slot's trajectory states.
- **Capacity Forecast from a future start** (Controller → Site Headroom, click a
  future time — one request per click, `GET /flexibility/capacity?start=`) —
  `compute_site_capacity_curves_at`: `t1` = the remaining plan slot boundary the
  requested start snaps down to (clamped to the last remaining slot's start),
  each asset starting from `resolve_plan_state_at`'s state there, sweep `t2` to
  the plan's horizon end. Computed on demand under the `SimState` lock; `None`
  wherever the start resolves to now, where the route serves the per-tick curves
  instead. The response's `start` is the instant actually used, and the server is
  the only place that snaps: the UI sends the rested cursor time as-is.
  Measured on Node1 (ven-1, 48 h plan, 286 slots, one request per slot, over
  localhost HTTP): median 9.8 ms, p95 14.3 ms, max 29.1 ms, against 4.5 ms for the
  stored per-tick curves. The compute share is roughly 5–10 ms, negligible against
  the 1 s tick sharing the lock.

All slices go through one private function, `site_capacity_curve_from(direction,
t1, t2_max, sim, state_of, …)`. They differ only in `t1`, `t2_max`, and whether each
asset starts from its live or its plan-forecasted state; asset configs (PV's
weather series, the EV's departure, base load's heuristic) always come from the
live `SimState`. So a curve anchored at any slot touches the band there by
construction — pinned by
`a_future_start_curve_touches_the_site_headroom_forecast_at_every_slot`
(`capacity_headroom.rs`, a mixed fleet with plan-curtailed PV). A `t2 = 0`
point asks each asset's `max_effort_schedule` for a zero-length window, so
every asset must answer that window with the same value its longer schedules
start with. `ShiftableLoadAsset` does this by applying its own placement at
`t1` (drawing if its run is placed at or before `t1`).
- **Site Headroom, live/history** (same UI panel's other half, `GET
  /flexibility`/`GET /flexibility/history`) — `simulator/site_headroom.rs`'s
  `compute_site_headroom`: `t1 = now` only, `t2 = 0` (the degenerate case of
  the same domain, needed without an active plan). Originally a separate,
  differently-named function (`compute_envelope`) left on the pre-Spec-E
  relative-delta model after this module's own rewrite — a real, user-reported
  bug fixed in a 2026-09-07 follow-up that renamed both modules out of
  the "envelope" name (reserved for genuine OpenADR-spec concepts, per
  the "envelope" naming rule in `docs/reference/GLOSSARY.md`) into this
  "headroom" family, matching what the UI itself calls this panel.
  `site-capacity-seam-unification` (2026-09-11) went further: `compute_site_headroom`
  no longer has its own per-asset sum at all — it calls `compute_site_capacity_curve`
  directly with `t2 = Duration::zero()` and reads back the first step, for both
  directions. This is what actually guarantees the domain-unification claim
  above: the two touch at exactly `t = now` by construction, not because two
  independently-written formulas happen to agree (which they didn't, until
  this fix — see the 2026-09-11 journal entry).

**PV's special-casing is retired** (`pv-competence-consolidation`): both
directions flow through the same `asset_max_power_series`/`simulated_trajectory`
primitives every other asset kind uses, backed by `PvInverter`'s own
weather/decay-aware `max_effort_schedule`/`simulate_forward` overrides — PV's
own module is the sole authority for its forecast, per the
`asset-competence-assurance` rule. **PV contributes nothing to Import in all
three slices**: PV can always be curtailed to 0, so the Import commitment's
`max_effort_setpoint` is `0.0`, and `PvInverter::simulate_forward` treats each
setpoint as PV's allowed export magnitude (`|setpoint|` kW — `0.0` curtails to
0, `default_setpoint()`'s `f64::MAX` leaves generation uncapped). PV's
projections measure elapsed time from the instant its live inputs were
captured (`PvInverter::live_inputs_at`, set each tick from `TickOverrides.now`),
not from the start of whatever schedule they're handed. So Export at that
instant (`t = now`) uses the live measurement when present (`measured.or(weather)`,
exactly `max_effort_setpoint`'s Physical answer), while any later point uses the
weather forecast (or the sin model with the manual-inject offset decayed from
capture time), including the first point of a schedule starting at a future
slot. The Export side is uncurtailed in every slice, since a planned PV
curtailment can always be released. Guarded by mixed battery+PV tests
(`site_headroom.rs`, `capacity_headroom.rs`), PV's own
`*_from_a_future_*_uses_the_forecast_not_the_live_measurement` tests (`pv.rs`),
and the "PV generation never reduces the live Site Headroom import side"
scenario in `tests/features/isolated/capacity_envelope_absolute_quantities.feature`.
`simulated_trajectory` runs an asset the plan doesn't allocate at its own
`default_setpoint()`, the same fallback the live tick uses (`SimState::tick`).

**`CapacityCurve`/`CapacityCurveStep::power_kw` is SIGNED** (positive =
import, negative = export — the same convention `max_effort_setpoint`/
`capability()` use everywhere else), not the unsigned magnitude the deleted
`capacity_forecast.rs` originally used. The unsigned conversion happens only
at the actual external boundary that needs it —
`report_intervals.rs::build_capacity_forecast_intervals`, for OpenADR's
`STORAGE_MAX_CHARGE_POWER`/`STORAGE_MAX_DISCHARGE_POWER` payloads, which are
direction-tagged by name and want a magnitude, floored per-direction (not a
bare `.abs()`) so a legitimately net-importing Export-curve value reports
`0.0` discharge capability rather than a false-positive magnitude.
**`SiteHeadroom`/`SiteHeadroomForecastSlot`'s `up_kw`/`down_kw`
are SIGNED too now** (`site-capacity-seam-unification`, 2026-09-11 — previously
unsigned magnitudes, a genuinely different shape from `CapacityCurve`). This
followed directly from including base load (below): a sustained Export
commitment can legitimately report a *positive* (net-importing) value when a
non-exportable contribution (base load's draw, or a non-interruptible
`ShiftableLoadAsset` forced to keep drawing past its deadline) exceeds what's
exportable, and an unsigned always-≥0 field can't represent that. Bounded
above by `phys_imp_kw`, symmetric with Import's own ceiling, not left
unbounded — see the clamp paragraph below.

**Base load is included in all three functions now** (`site-capacity-seam-
unification`) — previously excluded from both headroom functions and
included-but-flat (a single live snapshot held constant across the whole
sweep) in the capacity curve. All three now use `BaseLoad::forecast_kw_at`'s
real learned-heuristic forecast (`base-load-competence-consolidation`),
sampled hourly (the heuristic's own bucket resolution).

**The site-wide clamp is the genuine physical/interconnection rating, not
any VTN directive** (`site-capacity-seam-unification` closed R-72): `phys_imp_kw`/
`phys_exp_kw`, sourced from `profile.grid.max_import_kw`/`max_export_kw` —
the same value already used by the MILP planner (`build_milp_inputs`'s
`phys_imp`/`phys_exp` parameters) — threaded through the tick pipeline
(`AppState`'s profile → `TickContext` → `finalize_tick_outputs`). Previously
the capacity curve alone clamped to `snapshot.grid.import_limit_kw`/
`export_limit_kw` (the VTN's *currently active, revocable* capacity-limit
directive), which both headroom functions never had, and which created a
self-referential report-to-the-VTN problem (R-72: the VTN reading its own
restriction back as newly-observed VEN capability). A VTN-restricted tier
layered on top of this physical/safety tier is deferred to a future change,
not part of this fix.

**Site Headroom's `up_kw`/`down_kw` are ABSOLUTE, not relative** — not a
delta from the plan's own chosen dispatch (a real, documented behavior
change from this type's original meaning). EV departure is handled by the
asset itself (`ev-departure-consolidation`): `EvCharger::simulate_forward`
forces `plugged=false` for any trajectory point at or after the live
`departure_time`, so `compute_site_headroom_forecast` needs no site-level
exclusion any more, and `compute_site_capacity_curve` gets the same
correctness automatically via the same primitive — was previously a
site-level `ev_session` parameter re-deriving the fact independently. The
same override stages each window's command before integrating it, because
`step_inner`'s BL-12 response delay is a one-*step* lag: 1 s live, but a whole
60 s–15 min window in a projection, which would otherwise shift every EV
command one window late (covered by `ev.rs`'s
`simulate_forward_applies_each_window_command_from_its_start`).

**One derivation, two producers.** The EV MILP consumes exactly three quantities: a per-slot
availability mask (`a_ev`), the exogenous state-of-charge drops it must project but cannot
decide (`soc_drops`), and the list of charging obligations. Two things know what a vehicle is
expected to do — the stated-session queue and the EV's own usage schedule — and both state only
that: a series of `ExpectedVehicleUse` (`assets/ev_trip_series.rs`), each entry a charging
window, a departure with a target, whether that departure is a *guarantee*, and what the trip
after it is expected to cost, when that is known. `ev_trip_series::plan_inputs` is the single
place that turns such a series into the three quantities.

Three rules live in that one place:

- **Availability is the union of the charging windows, plus a tail after a known final return.**
  Without the tail a vehicle is unchargeable from its last return to the horizon edge even
  though it is home. With it, a final use whose return is *unknown* contributes no tail, which
  is the honest answer rather than an omission: nothing said the car came back. Overlap decides
  a slot, not containment of its start — GB-54 aligns a plan's `now` to the slot grid, so a
  session created at 15:25 belongs to a slot that began at 15:00, and testing the start locked
  the EV out of the one slot dispatch actually acts on.
- **A trip's consumption lands at its own return.** Not at the next session's window start,
  which is what the session path used to borrow as a return time — and why a lone session's
  stated distance did nothing at all. Slot 0 never carries a drop: a return already in the past
  is in the live state of charge the plan starts from.
- **Every firm departure inside the horizon binds its own obligation**, independently of the
  others. A soft departure, and the free/opportunistic request modes, state none — a preference
  priced by the comfort curve is not a promise — but still contribute their window and their
  consumption, because availability and what a trip costs are facts regardless of whether a goal
  is guaranteed.

**EV usage simulation** (`ev-usage-simulation`) simulates the physics: a profile-configured,
opt-in daily leave/return trip (`assets::ev_schedule::daily_trip`), deterministic per calendar
day, with weekday/weekend variants and a gaussian SoC drop applied once at return, floored at a
configured minimum. `EvCharger::is_away_at` is the one place that answers "is this EV here right
now". An opt-in plan-ahead setting keeps a **rolling seven days** of predicted trips queued as
`SimulatedUsage`-origin sessions (`tasks::sim_tick::usage_sim_plan_ahead`), one per trip, topped
up each tick and idempotent by construction. A stated session always wins: the simulated
schedule skips any trip that clashes with one and places the rest of the week around it.

**EV usage forecast** (`ev-usage-forecast`) is the alternative class, chosen per EV profile
(`usage_forecast:` instead of `usage_sim:`; declaring both is a validation error). The schedule
fields and the physics are identical — what differs is what the planner is told. Under
`usage_sim` the MILP learns about a future trip only through the session plan-ahead writes;
under `usage_forecast` the EV hands the planner the schedule itself, as a series of expected
uses walked straight off the generator (`EvMilpContext::apply_usage_forecast`, called from
`EvCharger::build_milp_context`). Every predicted trip in the horizon is one use, so every
departure binds its own target and the gap between two trips is a recharge window.

Two details of that walk matter:

- `next_trip_after` only yields departures *after* the cursor, so the trip the car is already on
  would be skipped — and GB-54 makes a replan landing mid-trip the normal case, not an edge one.
  An active trip therefore contributes consumption only: a zero-width window no slot can
  overlap, not firm, with its drop at its return and the first chargeable window opening there.
- `engage_charge_planning` decides only whether those departures are guarantees. With it off the
  uses are still stated — the car is still away, the trip still costs what it costs — but
  nothing is firm, so no obligation binds. That is one field on the series, not a second code
  path.

The predicted mask is **ANDed** into whatever `from_state`'s plugged/session logic produced,
never substituted for it: a session asking for a slot cannot make the car present for it. And a
real user session outranks the prediction for the *goal* while the availability and consumption
still apply, because those are fact and only the goal is preference.

**A trip the user describes.** A stated session may carry an expected trip distance and an
expected return time. They are a pair — both or neither — enforced once, at the boundary that
parses a submission (`RequestError::IncompleteTripEstimate`), so the domain type below it
carries a whole estimate or none and no reader has to remember the half-stated case. With
neither, the plan projects no drop and holds the state of charge flat until the real return is
measured. Nothing is substituted: the EV converts a *stated* distance into a SoC fraction
(`EvCharger::expected_trip_drop_frac`, the single authority for that conversion —
`asset-competence-assurance`) and has no default distance to fall back on.

Masking can leave a goal that no remaining slot can reach, which would make the entire site solve
infeasible if the target were a hard bound. Each obligation therefore carries its own penalised
`shortfall_soc` slack (`ev_milp.rs::constraints`): the target stays what was asked for, held to
the charge limit (`EvMilpContext::reachable_target_frac`), the plan charges everything the window
allows, and the slack the solver had to buy *is* the gap — reported
per obligation, naming the session it came from, as a `WarningKind::EvCoreEnergyUnmet` plan warning
by the EV itself (`EvMilpContext::firm_shortfall`, `assets/ev_declared.rs`), carried on its
`AssetSolution`. Because the model decides the gap, nothing
outside it re-derives the number (R-93 replaced an earlier pre-solve
`min(required, reachable_energy_kwh)` cap, which had to be compared against afterwards to recover
the shortfall). The energy an obligation needs is one rule, `EvMilpContext::required_kwh` (from
the live SoC to the reachable target, plus what predicted trips use before the deadline): the
solve's guaranteed band, the warning's "guaranteed" kWh and the session-flexibility energy all
read it (R-140). A target above the charge limit is therefore not a shortfall of the window: the
EV reports it before the solve as its own `WarningKind::TargetAboveLimit` warning
(`DeclaredEv::input_warnings`) and the plan charges to the limit. That is the warning's only meaning — a soft request
charging less than its target is the comfort curve working as asked, not an unmet obligation. The
cap guards a real session's target too, which the same mask can strand. Both classes report
themselves on `GET /assets/{asset_id}/ev-usage-sim` via a `mode` field (`simulated` /
`forecast`), which the VEN UI EV card labels from a per-case declaration.

### 3.0d Asset Competence Assurance

Named architectural rule (`asset-competence-assurance`, `.claude/CLAUDE.md`): infrastructure
and data-acquisition (MQTT reception, weather APIs, a heuristics-learning store) may live
outside an asset's own module, and may be shared across assets — e.g. a future heater
needing the same weather-temperature feed PV already needs. But interpretation — "what is
this asset's current state" or "what is this asset's forecast" — must have exactly one
authority: the asset itself. No other module may independently compute or assume its own
answer to that question for a live or future value. Raw external data flows into the asset
as an injected parameter; everything downstream of receiving it is the asset's own business.
The one exception is immutable history: an external recorder collecting the (unchangeable)
past isn't a competing authority, since there's no divergence risk once a value can no
longer change.

This is the recurring shape behind several bugs already fixed in this codebase — the
PV-Import and Heater-Export bugs §3.0c's engine fixed by construction, the
site-headroom/capacity-curve seam divergence found afterward, and R-69 (battery round-trip
efficiency modeled two different ways). A confirmed violation catalogue across every asset kind
(PV, base load, battery, heater, EV) was audited and remediated in five phases, 2026-09-10/11 —
see `docs/history/project_journal.md`'s "Asset Competence Assurance" entries for the full
record of what each phase found and fixed (the phased plan document itself is deleted once
its work lands, per this repo's own no-lingering-plans rule).

Controllers only see the flattened `AssetSnapshot`, so everything they need to know about an
asset must arrive there as the asset's own answer, never as raw values they interpret:
`cap_max_import_kw`/`cap_max_export_kw` (what power it can deliver now — e.g. the battery's
60 s sustain rule, the EV's plugged/target gate), `available_*_kwh`, and `forced_power_kw`
(`Asset::forced_power_kw`: what it will draw regardless of its setpoint, e.g. the heater's
thermostat emergency/cutoff). The dispatcher, arbiter and dispatch override read these; the
2026-09-12 sweep removed their SoC/temperature re-derivations. Nor is an asset's id evidence of
what it is (R-128): the residual accumulator counts the assets whose snapshot carries a state of
charge (`AssetHistoryView::soc_frac`), the ledger's embodied carbon comes from
`AssetSnapshot::embodied_co2_g_kwh` (`Asset::embodied_co2_g_kwh`, the PV inverter's own
`co2_g_kwh`), a user request is routed by `AssetRequestSlice::request_kind`
(`Asset::request_kind`: the EV takes a charge session, a heater a temperature target, under any
id), and `dispatcher::plan_allocates` names the asset it asks about. Looking up *the* battery or
*the* EV by its canonical id (`ids.rs`, the arbiter's named levers) stays: that is the
one-asset-per-kind design, not an inference. Questions that depend on
something the snapshot can't know are still answered by the asset, just asked where that input
exists: a user comfort target via `SimState::thermostat_setpoints_kw` (each `Thermostat`
asset's own `thermostat_setpoint_kw`: full power; the target reaches the asset as its cut-out
ceiling, `TickInputs::heater_target_c_override`), and the arbiter's emergency-mode what-ifs via the
heater's own `emergency_heat_kw` / `absorb_headroom_kw` values (its thermostat rule evaluated
under Normal / Absorb). The MILP planner no longer takes a `SimSnapshot` at all
(`SolveRequest`/`run_planner`): everything it knows about an asset arrives through that asset's
own `AssetMilpContext` (e.g. the EV's `soc_init`). Test snapshots are built from real assets via
`services/test_support/asset_snapshots.rs`.

Four more questions are answered the same way, each by one asset method that its callers use
instead of reading config, state keys or concrete types themselves (`refactor/asset-interpretation`):
`Asset::history_view` (typed soc/temperature/plugged/curtailment, carried on `AssetSnapshot.history`,
so the history sampler never reads `state_values()` keys; `PvCurtailmentSource::outranks` is the one
rule for which source names a window), `RequestResolvable::request_defaults` (current SoC, default
target, capacity and charge rate a user request resolves against; `AssetRequestSlice` does the
arithmetic once), `Asset::is_cancellable` (a started shiftable load is non-interruptible) and
`Asset::usage_schedule_view` (the EV's configured trip schedule for `GET /assets/{asset_id}/ev-usage-sim`). The tick
loop's tasks do the same: they ask and schedule, they do not decide. `Asset::planned_usage_sessions`
(the EV's predicted plan-ahead sessions; `services::ev_usage_plan` installs them; `ev_schedule::trip_windows`
is the one trip walk, shared with the `usage_forecast` expected uses), `Asset::set_observed_window`
(the base load's trailing-window summary, via `SimState::set_base_load_observed_window`) and
`SimState::record_history` (per-asset history points and the grid asset update; the meter's one
W-to-kW conversion is `GridMeter::net_power_kw`). The controller reads asset answers as typed
`AssetSnapshot` fields, never `state_values()` keys: `Asset::emergency_what_ifs` (the heater's thermostat
rule under Normal/Absorb, for the arbiter) and `Asset::ac_ceiling_kw` (the PV inverter's AC ceiling, for
comms-loss curtailment); `audit_ven_architecture.py` rule 8 enforces it. The comfort-curve rules (`validate_curve`,
`effective_comfort_rates`, `comfort_curve_source`) are pure domain logic in `entities/comfort.rs`,
so `simulator::plan_context` resolves a user override without importing `services` (rule 9).
The planning time grid is written once in `entities/time_grid.rs`: `TimeGrid::from_zones` turns the
profile's plan zones into slots, and `slot_at` answers which slot holds an instant; the planner's
input builder, `PlanCycleInputs` and the shiftable-load and heater MILP contexts all call it.
Unit arithmetic is written once in `entities/units.rs` (`dt_h_from_s`, `dt_h_from_duration`,
`energy_kwh`, `energy_kwh_from_min`, `pct_from_frac`). Power is kW and energy is kWh everywhere,
the simulated site meter included (`GridMeter.net_power_kw`, read as `GridSnapshot.net_power_kw`
and published as `grid.net_power_kw`), so there is no watt quantity and no watt helper; rule 10
keeps the inline spellings and any identifier ending `_w` out.
A request that states no target is answered by the asset, not by a literal in `services/`: the EV's
`default_soc_target` and the heater's `default_target_temp_c` (through `Thermostat::default_request_target_c`)
ride on `AssetRequestSlice`, and `AssetRequestSlice::target_soc_frac`/`target_temp_c` are the one
resolution the energy and the session both use. A heater that declares no default gets
`RequestError::MissingTarget`. The energy a request needs is also the asset's answer:
`AssetRequestSlice::energy_to_target_kwh` takes a SoC gap for storage and, for a thermostat, the
heater's `ThermalRequestDefaults` (current temperature, thermal mass, rating, from
`Thermostat::thermal_request_defaults`), so a request that states only a temperature is sized by the
heater. A request that states no power runs at the asset's rating (`rated_power_kw`); an asset with
none gets `RequestError::NoPowerRating`, never a guessed kW. `GET /capability/:id` carries the declared
targets (`default_target_temp_c`, `default_target_soc_frac`), and the VEN UI's request forms open on them. Handlers
only parse and map a status: creating, cancelling and completing a user request (install the session,
record it, one `RequestTransition` event and one replan trigger through `announce_request_transition`)
is `services::request_submission::{submit, cancel_and_announce, complete_shiftable_and_announce}`. The
event carries both statuses as `UserRequestStatus`, spelled as `/user-requests` spells them
(`"ACTIVE"`, …), with `from_status: null` for a created request and the status the request actually
had for a cancel (R-130); the VEN UI renders it through `requestTransitionText` (`NEW → ACTIVE`). And a value set through `/sim/reset` or
`/sim/config/battery/{asset_id}` is checked by the asset itself (`Asset::validate_values`, called by `SimHandle`;
`DomainError::InvalidValue` -> 400, `AssetNotFound` -> 404). Tests: `services/request_submission.rs`,
`simulator/handle.rs` `the_battery_refuses_*`. No `serde_json::Value` crosses a domain port: the
`TelemetryPort` takes `TelemetryBody`/`TraceBody` (the snapshot or the event, flattened, plus `venName`)
and the MQTT adapter serialises them (`telemetry_port::to_wire`); `SensorSnapshot.raw` is a typed
`SensorRaw` whose unknown client keys ride in `extra` (both in `entities/sensor.rs`; a non-2xx VTN
answer reaches services as `DomainError::VtnRejected { status }`, translated in `vtn.rs`, R-131). Lever kinds are the named
`LEVER_*` constants in `arbiter_levers.rs` — a namespace of their own, not asset ids. Which asset
offers a lever is the asset's own declaration (`Asset::arbiter_lever` → `AssetSnapshot::arbiter_lever`:
`ArbiterLeverKind::{Storage, SurplusCharge, PausableLoad}` with its rated range; the emergency lever
is offered by every asset answering `emergency_what_ifs`, PV curtailment is one site lever). The
arbiter builds one lever per declaring asset (`controller/arbiter/ranked.rs::lever_candidates`),
ranks all of them by marginal cost and breaks a tie by lever-kind precedence, then roster order
(`AssetSnapshot::roster_index`, `SimSnapshot::assets_in_roster_order`), and reports a lever as
`<kind>:<asset_id>` (`battery:battery`, `heater_pause:heater`; a site lever as its kind). The carried
levers, the release rule and the lag bridge apply to every storage and surplus-charging asset; each EV
has its own overlay (`ArbiterTick::ev_overlay`: its plan allocation and its own `EvSettings`), and
opportunistic surplus charging serves EVs in roster order. The heater emergency mode and an EV
session's departure reach the simulator per asset (`TickInputs::heater_emergency_by_asset`,
`ev_departure_by_asset`). A VTN dispatch window is met by the ranked storage levers under
`DISPATCH_POLICY` (`controller/arbiter/dispatch.rs`), and the comms-loss fail-safe clamps every asset
declaring a lever to its percentage of the declared rated range. Tests: `arbiter_tests.rs` (W5a
section: a battery with another id, two batteries, two EVs, two heaters), `arbiter/stages.rs`
(`dispatch_steers_a_battery_named_otherwise`, `apply_comms_loss_clamp_caps_every_ev`),
`simulator/tests.rs` (`lever_declaration_tests`, `per_asset_tick_input_tests`). A shiftable
load enters the roster through `SimState::add_shiftable`, built by `AssetEntry::new`; no caller
assembles an `AssetEntry` by hand. Tests: `assets/*` `history_view_*`, `simulator/tests.rs`
`add_shiftable_*`, `assets/ev_schedule.rs` `usage_view_*`.

**"What will you draw next tick if I command X?"** is such a question, and the asset answers it
with `entities::asset::SetpointResponse`, carried on its `AssetCapability` (and from there into
`AssetSnapshot`, flattened, so `power_steps_kw` keeps its place in the `/assets` and `/sim`
JSON). It declares the reachable `power_steps_kw`, which step a setpoint selects (`step_rule`:
`Continuous`, `Nearest` for a heater's stage contactors, `LatchOnFull` for a batch load that
starts at full power and never modulates), a `snap_to_zero_below_kw` floor (the EV charger's
minimum sustained charge rate), and `power_next_tick_kw` when next tick's power does not follow
the command at all — a thermostat override, a load already running, an uncontrollable base load,
or a charger still applying the command it accepted last tick (`response_delay_s`).

Two functions read it — `power_drawn_for_setpoint_kw` and its inverse
`setpoint_for_power_at_or_below_kw` (plus `power_when_command_lands_kw`, the same answer without
the response lag, for what a lever may count on in steady state) — and everyone calls them: each
asset's own `step_inner`, so the declaration cannot drift from the physics, and
`controller::arbiter::projected_net_kw_except`, which consequently contains no per-asset
branching at all. Before this (R-81/R-82) the arbiter applied the heater's rounding rule by
asset id — wrong for any other stepped asset — and believed a shed EV setpoint took effect
immediately, leaving a one-tick excess under a hard import limit. The limit pass now sees that
lag and covers it with another lever for the tick the charger needs. That cover is a *bridge*,
not a correction (`controller/arbiter/lag_bridge.rs`, R-104): each pass reports each storage
asset's bridging share (`bridge_kw_by_asset`), the tick stores the per-asset total in the arbiter
diagnostics, and the next tick's `reconcile` takes it out of that asset's carried command before
projecting.
Carried, it read as a deviation of its own once the charger's command had landed, and the arbiter
cut the zero-cost EV to remove it: the EV and the battery alternated every tick while the site
sat on plan. The VEN UI shows it as "Storage bridging the charger lag", per asset (Devices →
arbiter settings). Pinned by `arbiter_tests.rs::reconcile_settles_on_the_ev_under_the_real_charger_lag`
and `both_passes_settle_under_a_hard_limit_with_the_real_charger_lag`, which step the real
`EvCharger` between ticks.

### 3.0e The Simulator Behind Ports (R-109)

Services and routes never touch `SimState`. They use three small, domain-typed ports in `controller/`,
all implemented by `simulator::SimHandle` (`simulator/handle.rs`), one handle on the shared
`Arc<Mutex<SimState>>` that `boot/serve.rs` builds for `AppCtx`:

- `SimRosterPort` — add a shiftable load, `cancel_if_cancellable` (the asset says whether it can still be
  cancelled and is removed only if so, in ONE call: two calls would let a load start in between), reset
  an asset, change an asset's configuration.
- `SimReadPort` — plain-data reads for the routes: timeline snapshot, an asset's forecast / capability /
  history / trace, default comfort curve, the EV's usage schedule, the per-asset request slices. Return
  types are `entities/` types (`KeyFeature`, `AssetCapability` and `AssetFlexibilityFloor` moved there,
  re-exported from `assets`); never `&dyn Asset`, `HistoryPoint` or an asset's state enum.
- `HeadroomPort` — `site_headroom` and `capacity_curves_at`. They read the whole live roster (each
  asset's own maximum-effort answer), which the flattened `SimSnapshot` cannot carry correctly for PV, so
  they stay on the simulator and are reached through the port.

**Lock discipline:** each handle method takes the simulator lock for the length of that one call and
releases it before returning; nothing hands out a guard, so no adapter can hold it across an `.await`.
The tick loop and the other tasks keep the concrete `Arc<Mutex<SimState>>` (they own the simulator);
the tick and the history sampler read it under the lock with `SimState::to_sim_snapshot`. Tests of the handle build a real
`SimState` (`simulator/handle.rs`), and each answer is compared with the direct computation.
`audit_ven_architecture.py` rule 6 forbids `SimState`, `ctx.sim` and the roster-reading computations in
`services/` and `routes/`, with no exceptions.

### 3.1 Generic Asset Model

The simulator implements the asset interface using a generic model: `SimState.assets: Vec<AssetEntry>`.

```rust
struct SimState {
    assets: Vec<AssetEntry>,
    grid:   GridMeter,
}

struct AssetEntry {
    id:         String,
    state:      AssetState,    // enum dispatch to per-type physics
    setpoint:   f64,           // last commanded value from Dispatcher
    last_power_kw: f64,        // result of last physics tick
    energy:     EnergyCounter, // cumulative kWh for this asset
}
```

`AssetState` is an enum (`PvInverter(PvState)`, `EvCharger(EvState)`, `Battery(BatteryState)`,
`Heater(HeaterState)`, `BaseLoad(BaseLoadState)`). Each variant implements the physics tick.

Adding a new asset type requires only a new enum variant and its actor module — no changes to
the simulator loop, API handlers, or profile parser.

**API compatibility:** `GET /sim` returns both the new `assets: HashMap<String, AssetSnapshot>`
and backward-compatible named fields (`ev`, `heater`, `pv`, `battery`, `base_load_w`) derived
from typed `AssetState`. This allows UI and tests to migrate incrementally.

**Profile format:**
```yaml
assets:
  - type: ev
    id: ev
    max_charge_kw: 7.4
    capacity_kwh: 50.0
    initial_soc: 0.20
  - type: battery
    id: battery
    max_charge_kw: 2.0
    max_discharge_kw: 2.0
    capacity_kwh: 10.0
```

### 3.2 Physics Models Per Asset Type

#### PV Inverter

Irradiation is the primary simulated quantity; P_pv is derived from it:

```
irradiation(t) = irradiation_peak × sin(π × (hour − 6) / 12)   for 06:00 ≤ hour ≤ 18:00
irradiation(t) = 0                                               otherwise (clamped)

P_pv(t) = −P_max × (irradiation(t) / irradiation_stc)
```

`irradiation_stc` = 1000 W/m² (Standard Test Conditions reference).
Irradiation is clamped to zero outside daylight hours regardless of manual UI overrides.
Sign convention: `P_pv` is negative (generation, exported or self-consumed).
Curtailment: if `ExportCapacityLimit` is set and `|P_pv| > limit`, the inverter is cropped to `−limit`.

**Forecast:** `PvAsset.forecast(horizon)` applies the same irradiation model over future
time slots. The planner calls this — it does not contain a PV formula of its own.

**Export curtailment as a planner decision**: the PV declares its own used generation per
slot (`assets/forecast_declared.rs`, a curtailable forecast participant), bounded by its forecast
and standing in for the raw forecast in the power balance in every solve. No cost term is attached to curtailment itself — every real
cost term already favors using PV, so the solver only curtails when doing so relieves an active
export-capacity constraint. A small `PV_USE_TIEBREAK_EUR_PER_KWH` bias (mirroring the
pre-existing `SHIFT_TIEBREAK_EUR_PER_SLOT` pattern) keeps HiGHS's MIP-gap tolerance and Phase 2's
friction-only objective from curtailing PV for no cost benefit — the tie-break must be mirrored
into every cost-cap expression that recomputes Phase 1's true objective (a missed mirror caused
Phase 2 to go infeasible on every solve whenever PV was used at all, fixed in `c27b296`).
`PlanTimeSlot.pv_used_kw` exposes the decision alongside `pv_forecast_kw`; the VEN UI's plan
power-stack chart shows the curtailed amount when present.

The resolved limit reaches the simulator every tick: `SimState::tick()` takes a
`pv_export_limit_override` parameter applied to `PvInverter.export_limit_kw`;
`dispatcher::resolve_pv_generation_limit_kw` computes it as the most restrictive of the live
VTN/sim-inject capacity cap, the plan's own curtailment target, (when the deviation arbiter is
enabled) its backstop tighten value, a manual sim-inject override, and — once VTN comms-loss has
been debounced (R-59, opt-in per profile via `comms_loss:`) — a `max_power_pct` fraction of
`inverter_max_kw`. `PvCurtailmentSource` tags which one won; `CommsLoss` wins exact ties over
every other source, since a safety fail-safe should not be overridable by a stale manual
override left from before the outage.

**Ground-truth precedence** (ven-1 only, when configured): a real measured PV reading
outranks the weather-derived estimate, which in turn outranks the sin model — see
[`docs/architecture/real_measurement_mqtt.md`](real_measurement_mqtt.md). PV is the reference
case for the general rule that every asset combines an *exogenous driver* (weather) with an
*endogenous response* (curtailment) — see
[`docs/architecture/forecasting_model.md`](forecasting_model.md).

#### Battery

```
dSOC/dt = P_charge × efficiency / capacity_kwh   (charging: P > 0)
dSOC/dt = P_discharge / capacity_kwh              (discharging: P < 0)
```

Hard bounds: `SOC ∈ [MinSoC, MaxSoC]`. Power clamped to `[MinPower_kW, MaxPower_kW]`.

#### EV Charger

Stepless, range `[min_charge_kw, max_charge_kw]`. Minimum active charge rate = 1.5 kW
(cannot charge below minimum once active). Discharge not modelled (charge-only in lab).
SOC integration same as battery. Response delay ~10 s (modelled as single-step lag).

#### Heater (Thermal Model)

```
dT/dt = (P_heater × efficiency − ambient_loss_rate × (T_room − T_ambient)) / thermal_mass
```

`ambient_loss_rate` default: 0.1 kW/°C. Thermostat override at `T_min` / `T_max` bounds.
Power levels: discrete `[0, 3, 6]` kW (STEPPED adjustability).

**Thermostat emergency and its latch** (`Heater::thermostat_forced_kw_in`): at or below
`temp_min_c` the thermostat forces full power and keeps it on until `temp_min_c + 3 °C`
(hysteresis against relay chatter). That "still running" state is carried explicitly as
`HeaterState::emergency_latched`, set only when the emergency fires and cleared at the end of the
band or under `Curtail` (GB-44). It used to be inferred from `actual_power_kw >= max_kw`, which
could not tell an emergency from the planner commanding the top stage: a space heater
(`temp_min_c` 18 °C) the planner ran at full power anywhere in 18–21 °C then ignored every
later setpoint, including capacity limits and alerts.
Whenever the thermostat forces a value, `/sim` carries it as `forced_power_kw` and the Controller
page marks that asset's power "· forced" (tooltip shows the forced kW). Tests: `heater.rs`
`step_inner_*latch*`, `forced_power_kw_reports_what_the_thermostat_forces`; BDD
`ven_heater_tank.feature` "The thermostat's emergency override is visible…".

**Comfort band vs. safety envelope** (`VEN/src/assets/heater.rs`, `87d6037`): `temp_min_c`/
`temp_max_c` are a comfort/service band, not the asset's true physical limits — the low side has
no physical harm (the tank just drifts toward ambient), while the high side sits well inside a
separate, wider **safety envelope** (`temp_safety_max_c`, per-profile — e.g. `ven-2.yaml`'s tank
is 40–80 °C comfort / 90 °C true safety ceiling). A `HeaterEmergencyMode` enum
(`Normal`/`Curtail`/`Absorb`) exposes that envelope: `Curtail` suppresses the forced-on emergency
heat at `temp_min_c`, letting the tank drift with no physical floor; `Absorb` suppresses the
forced-off ceiling at `temp_max_c`, allowing heating up to `temp_safety_max_c` instead. Each
direction leaves the *other* bound's normal behavior untouched. Settable via `SimInjectState`
(manual/test/demo) or, when `deviation_arbiter_enabled`, automatically by the arbiter's heater
lever once the deviation's marginal cost crosses `HEATER_COMFORT_OVERRIDE_EUR_PER_KWH` — but no
VTN emergency directive drives it yet, and the MILP itself still plans only within the comfort
band (it doesn't know the safety envelope exists).

#### Base Load

Static consumption profile (`W` constant or time-varying). Not controllable.
Represents appliances, lighting, standby — the uncontrollable fraction of site demand.

**Ground-truth replace** (ven-1 only, when configured): a real measured baseline-load
reading replaces the synthetic profile+noise outright — see
[`docs/architecture/real_measurement_mqtt.md`](real_measurement_mqtt.md).

### 3.3 Control Path

The controller is the **single control authority** — exactly one writer produces the
`Setpoints` struct each cycle. (A separate reactive FSM layer alongside the planner was
rejected: two independent writers to `Setpoints` make arbitration ambiguous, with the
Dispatcher silently overriding one of them. Transition smoothing, where needed, lives in
the Dispatcher execution layer.)

**Control path:**
```
VTN events → openadr_interface → rates + capacity constraints
                                            │
User requests ──────────────────────────────┤
                                            ▼
                                        Planner
                                            │
                                        Dispatcher → Simulator setpoints
```

**Tracing:** `GET /trace/events` serves an in-memory ring buffer of `ControllerEvent`s
(capacity 500) with controller-level decisions — rate/capacity changes, plan cycles,
request transitions.

---

## 4. API Contract

All routes are registered in `VEN/src/routes/mod.rs::build_router`. CORS is open. The router
holds `AppCtx`, but no handler takes the whole of it: each extracts only the parts it uses
(`State(state): State<AppState>`, `State(roster): State<Roster>`, `State<GridRating>`, ...), every part
having its own type and `impl FromRef<AppCtx>` in `app_ctx.rs` (R-110), so a signature says what the
route can reach. `audit_ven_architecture.py` rule 11 refuses `State<AppCtx>` in `routes/`.

The VEN UI's API types are generated from these Rust types, not written by hand (R-133):
`#[derive(TS)]` (ts-rs) sits beside `Serialize`, `VEN/src/ui_types.rs` lists the root types once
(responses and the request bodies the UI sends), and ts-rs writes each with its dependencies to
`VEN/ui/src/api/generated/` (a foreign type such as `serde_json::Value` in a subfolder), which
`api/types.ts` re-exports. The test `generated_ui_types_are_current` fails when a Rust change is not
regenerated (`UPDATE_UI_TYPES=1 cargo test ui_types`), so a field added on the wire cannot be missing in
the UI. Spelling rules: a 64-bit integer is `number`; an `Option` is `T | null`, or `field?: T` where
serde omits it (`#[ts(optional)]` beside `skip_serializing_if`); a request body's `Option` fields are
`field?: T | null` (`#[ts(optional_fields = nullable)]`), as serde accepts both. A route body is a named
`Serialize` struct, never a `json!()` the UI has to copy (`AssetCapabilityView`, `SignalsState`,
`ComfortCurveResponse`, `ReportWindowSize`, `EvConflictBody`); every error body is `ErrorBody` from
`routes/error.rs` (`error_response`, `unknown_asset`). `AssetSnapshot`'s flattened state values cannot be
typed beside its fields, so they are `#[ts(skip)]` and the UI reads them through one helper,
`api/assetValue.ts`.

The UI lists assets per asset, never by a fixed id (W6). `/sim` carries each asset's declared
`asset_type` and its `roster_index`, and one helper answers "which assets of this type, in roster
order" (`api/assets.ts`: `assetsOfType`, `assetsInRosterOrder`, `assetTypeOf`, and `stackOrder`,
the one stacking order of the power charts — generation nearest the axis, then by type, then
roster). The Devices page renders one EV card and one heater card per asset, each titled with its
asset id and running its own asset's hooks (`components/devices/AssetDeviceCards.tsx`); a card
submits requests for its own asset, so the card is the asset picker. The Controller builds one
summary per asset from a per-type table (`dataBuilders.ts::SUMMARY_BY_TYPE`; a second asset of a
kind is labelled `EV · car-b`), its right-hand section reads the section's own asset, chart
declarations are per type (`assetChartSpec(assetType)`), tariff enrichment covers every roster
asset, the comfort-curve editor lists every curve-priced asset, and History queries forecast
accuracy once for every asset. Tests: `assets.test.ts`, `Devices.test.tsx` (two EVs, a request
from the second EV's card), `dataBuilders.test.ts` (two batteries), `ComfortCurveCard.test.tsx`.

What `api/types.ts` still writes by hand, and why: the OpenADR objects (`Program`, `VtnEvent`, `Report`,
`Interval`, ...) are aliases of openleadr-rs types ts-rs cannot derive on; `ZoneDef` comes from the shared
`@lab/ui` package; and the UI-side models stated over a wire type for fields the client converts
on arrival (`PlanHistoryRow`, `HistoryTickSample`, `ForecastAccuracyRow`, ... — epoch ms for an ISO
string). The `/timeline/*` bodies are generated too (`TimelinePointBody`, `TimelineZone`,
`AllTimelinesResponse` in `routes/timeline.rs`, pinned by `all_timelines_body_wire_shape_is_pinned`):
the UI states `AssetTimelinePoint` over `TimelinePointBody`, and passes the generated zones to the chart
kit's own `ZoneDef`, so `tsc` fails if the two shapes part.

### 4.1 Infrastructure

| Method | Path | Description |
|---|---|---|
| GET | `/health` | Returns `"ok"` |
| GET | `/metrics` | Prometheus metrics (text format) |

### 4.2 OpenADR Proxy

Forwards queries to the VTN through `VtnPort` (`app_ctx::Vtn`); no route holds the concrete
`VtnClient` (`ci/audits/audit_ven_architecture.py`, rule 14). Handler tests drive the routes with
`MockVtn` (`routes/reports.rs`).

| Method | Path | Description |
|---|---|---|
| GET | `/events` | Active OpenADR events from VTN; optional `?limit=N` |
| GET | `/programs` | Available programs from VTN |

### 4.3 Sensors

Manual sensor snapshot — UI and test injection.

| Method | Path | Description |
|---|---|---|
| GET | `/sensors` | Current sensor snapshot (temperature, power, voltage) |
| POST | `/sensors` | Create/update sensor snapshot (local only, not sent to VTN) |

### 4.4 Reports

VTN report submission.

| Method | Path | Description |
|---|---|---|
| GET | `/reports` | Reports submitted to VTN by this VEN |
| POST | `/reports` | Submit new report to VTN (proxied) |
| PUT | `/reports/:id` | Update existing report at VTN (proxied) |

### 4.5 Simulator

Physics-based device simulation.

| Method | Path | Description |
|---|---|---|
| GET | `/sim` | Full simulator state: device states, power flows, energy counters |
| GET | `/sim/schema` | JSON schema for the profile YAML |
| POST | `/sim/reset/:asset_id` | Reset a specific asset to its profile defaults |
| PUT | `/sim/config/battery/{asset_id}` | Update that battery's configuration at runtime |
| GET | `/sim/inject` | Current injection overrides (`SimInjectState`) |
| POST | `/sim/inject` | Set one or more injection overrides — **full-replace** semantics (see D-06) |
| POST | `/sim/inject/reset` | Clear all injection overrides |
| POST | `/plan/trigger` | Force a `PlanTrigger::AssetStateChange` replan |

`POST /sim/inject` replaced the earlier `/sim/override` and supports four independent
behaviour classes (`state.rs::SimInjectState`):

| Class | Fields | Semantics |
|---|---|---|
| A — one-shot | `battery_soc`, `ev_soc`, `heater_temp_c` | Applied once to physics state, then cleared automatically |
| B — frozen + EMA return | `pv_irradiance` (+`pv_tau_s`), `base_load_kw` (+`base_load_alpha`) | Held while active; EMA-blended back to the natural model on release |
| C — frozen + snap | `ev_plugged`, `ev_soc_target`, `heater_setpoint_c`, `heater_temp_min_c`, `heater_temp_max_c`, `ambient_temp_c`, `grid_import_limit_kw`, `grid_export_limit_kw` | Held while active; snaps to the profile default on release |
| D — planning-only | `pv_plan_kw` | Pins the PV forecast for all horizon slots; no physics effect, no replan trigger |

### 4.6 Timeline & Asset Forecast

| Method | Path | Description |
|---|---|---|
| GET | `/timeline/all` | Merged past+future timeline for all known assets + grid (registered before `/timeline/:asset_id` — more specific route first) |
| GET | `/timeline/:asset_id` | Merged past+future timeline for one asset |
| GET | `/capability/:asset_id` | Point-in-time feasible power range (`AssetCapability`) plus `key_features`: the asset's own `[{label, value}]` display facts (see below) |

**Asset key features.** `Asset::key_features(&self, state) -> Vec<KeyFeature>` (`assets/mod.rs`) is the one place an asset states what is worth showing about it, label and value with the unit already in it (`-` when there is nothing yet). PV declares `peak power` (`rated_kw`), Battery and EV declare `capacity` (`capacity_kwh`, `battery_kwh`), all straight from the profile. Base load declares `avg` / `max` (of the last 14 days, `LOAD_WINDOW_DAYS`) from `BaseLoad.observed_window` (`assets/load_window.rs`): the `tasks/base_load_window.rs` job reads the last 14 days of 1-minute `TickSample` rows through `HistoryPort` at boot and then hourly (every minute while the history is still empty) and injects the result; the asset owns what it means, so a restart reproduces the same numbers from the same history and a fresh install shows `-` until the first record. Assets with nothing to declare return an empty list. The route serialises the list as is, and the VEN UI's Flexibility & Forecast panel prints it under the asset name with no per-kind branch. Test: `assets/*::key_features_*`, `tasks/base_load_window.rs`, `FlexibilityForecastPanel.test.tsx`, `tests/features/asset_key_features.feature`.

### 4.7 HEMS Controller

| Method | Path | Stage | Description |
|---|---|---|---|
| GET | `/tariffs` | 2 | `TariffSnapshot` array parsed from active events |
| GET | `/capacity` | 2 | `OadrCapacityState` — the capacity in force *now*, read from the schedule when asked (limits, subscription, reservation; a sim-injected limit stands in where the VTN announced none) |
| GET | `/capacity/schedule` | 2 | `CapacitySnapshot[]` — the Dynamic Operating Envelope's per-interval import/export limit schedule (with each limit's source event) — the single source for which limit applies when |
| GET | `/obligations` | 2 | Pending report obligations extracted from events |
| GET | `/plan` | 3 | Active Plan or `null` |
| GET / PUT | `/plan/objective` | 3 | The objective in force, who set it (`profile`, `ven_ui`, `fleet`), when, the profile's objective and the accepted ones; PUT sets it from the VEN UI (`services::objective::set_objective`, the one setter the fleet command uses too) and replans |
| GET | `/plan/events` | 3 | SSE stream of `PlannerEvent`s (`SolvingStarted`/`SolvingProgress`/`PlanReady`) |
| GET | `/ledger` | 4 | Per-asset cumulative energy / cost / CO₂ ledger; with `?asset_id=`, that asset's open period and its closed monthly ones (`closed_periods`, `null` without a history store), listed on the Dashboard's ledger card |
| GET | `/user-requests` | 5 | All active user energy task requests |
| POST | `/user-requests` | 5 | Create user request → `EvSession` / `HeaterTarget` / `ShiftableLoad` |
| DELETE | `/user-requests/:id` | 5 | Cancel request → marks it `Cancelled` |
| GET | `/flexibility` | 5 | `SiteHeadroom` derived from live asset state (refreshed every dispatcher tick, independent of the active plan) |
| GET | `/flexibility/history` | 5 | BL-43: `SiteHeadroomSample[]` — the bounded in-memory ring (`AppState::flexibility_history`, 1h @ ~1s cadence, oldest first) every `/flexibility` write is also appended to, since the live snapshot alone has nothing to plot as a line |
| GET | `/flexibility/capacity` | 5 | Sustained-commitment power/duration/energy capacity curves (import, export) — see below |
| GET | `/ev-session` | 5 | Every EV's queued `EvSession`s, each naming its EV (`asset_id`); sessions are created through `/user-requests` (BL-41) |
| GET / PUT | `/assets/:asset_id/ev-settings` | 5 | That EV's opportunistic surplus-charging overlay toggle; 404 for an asset that takes no charge sessions |
| GET | `/assets/{asset_id}/ev-usage-sim` | — | `ev-usage-simulation` / `ev-usage-forecast`: read-only `{mode, engage_charge_planning, next_trip}` diagnostics, `204` when the EV has no usage schedule configured |
| GET / POST / DELETE | `/baseline-override` | 5 | Read / create / clear additive baseline-load adjustments |

**Sustained-commitment capacity curve** (`GET /flexibility/capacity`,
`controller::capacity_forecast::compute_capacity_curve`) — `SiteHeadroom` and
`SiteHeadroomForecastSlot` both answer "how much power" at an instant; this answers "for how
long, and how much energy." It is a closed-form computation (no MILP re-solve, no forward
trajectory simulation) run independently for two directions — sustained-import commitment and
sustained-export commitment — each producing an ordered list of `(elapsed_s, power_kw)` step
points plus the cumulative energy behind the curve
(`entities::capacity_curve::CapacityCurve::energy_kwh_total`). Deliberately distinct from
`envelope_forecast::compute_headroom_forecast`, whose per-slot values are independent
point-in-time counterfactuals under the active plan's own schedule — integrating those over time
double-counts (the same battery kWh headroom would appear at every slot it remains available).
The capacity curve instead reads each asset's live state directly: battery/EV/heater-import are
SoC- or thermal-reservoir-bounded (a constant rated power until the energy budget is exhausted,
then a step to zero); PV is forecast-bound, not a reservoir (tracks its own
`PvInverter::max_effort_schedule`, never "runs out"); shiftable loads
contribute a single time-bounded step to the import direction only (starting a load can only
increase draw); base load and heater's current draw are constant net-grid-power terms on both
curves (additive on import, subtractive on export) despite contributing no flexibility. All
per-asset contributions are merged via a sweep-line event model and clipped to the `Grid` asset's
`import_limit_kw`/`export_limit_kw` (the active VTN capacity event, not a fixed hardware rating).
Exposed to OpenADR via `STORAGE_MAX_CHARGE_POWER`/`STORAGE_MAX_DISCHARGE_POWER` report payload
types (`controller::reporter`, `controller::report_intervals::build_capacity_forecast_intervals`)
and to the VEN UI via a dedicated Diagnostics "Capacity Forecast" chart, distinct from the
Dashboard's instantaneous Site Headroom chart.

**PV's forward ceiling — `PvInverter`'s own methods are the sole authority**
(`pv-competence-consolidation`, `asset-competence-assurance`). Every
forward-looking PV value — the planner's PV forecast (the PV's own MILP context,
`MilpParticipant for PvInverter` in `assets/pv_schedule.rs`) and the site-headroom/capacity
forecasts above (`asset_max_power_series`/
`simulated_trajectory`) — resolves through `PvInverter::uncurtailed_power_kw_at`,
the one method `max_effort_schedule`/`simulate_forward` both build
on. Precedence: deterministic pin (`pv_forecast_override`, always wins) →
`PvInverter`'s own weather-aware projection (its `weather_forecast` field,
populated each tick from the same weather feed R-50 always used) → sin-model
snapshot with the decaying manual-inject offset, clipped to `inverter_max_kw`.
There is no planner-side fallback: a site without a PV asset plans no PV, and weather geometry
exists only inside a PV asset (its `weather:` block, W5b). Per asset since W5b: each array's
weather series and the measured asset's reading reach only that asset
(`simulator::AssetTickFeeds`, set per asset in `SimState::tick`'s loop), each base load has its own
Behaviour B smoothing state and learned heuristic, the site generation limit is shared over the
arrays by their AC ceilings (`simulator::generation_limit_share`, used by the tick and by
`peek_pv`), and the arbiter projects each previewed asset at its own live value
(`controller/arbiter/live.rs`: `LiveKwByAsset`, `tighten_generation`). A sim PV inject reaches
every array, in the tick and in the plan's snapshot (`apply_pending_pv_inject`); the site counts as
snow-covered when any array concludes so (`SimState::pv_snow_state`; only a measured array can).
Tests:
`simulator/tests/per_asset_tests.rs`, `routes/weather.rs`
(`east_and_west_arrays_derive_their_own_forecasts`), `profile/validate.rs`
(`each_pv_asset_carries_its_own_weather_and_measurement`). Two properties matter and are
regression-tested:

- **Each slot/future point is evaluated at its own timestamp**, using
  cumulative elapsed seconds — never a slot index times a nominal step. The
  planning horizon is multi-zone (`plan_zones`, widening `step_s` per zone),
  so index and wall-clock time diverge past the first zone.
- **The plan and the headroom drawn against it read the same number**,
  because both ultimately call the same `PvInverter` method rather than each
  keeping their own copy of the formula.

The forecast never reads `Plan.pv_forecast_kw` (a solve-time value that may be minutes stale);
it re-resolves against the live weather feed every tick.

> **Verification status**: unit-tested and locally verified (`cargo test`, `clippy`, `fmt`,
> file-size audit, VEN UI test/lint/build) at merge time; the E2E/resilience BDD suite has not yet
> been run against this capability specifically — treat it as implemented-and-unit-verified, not
> yet end-to-end-proven, until that gap is closed.

### 4.8 Trace

| Method | Path | Description |
|---|---|---|
| GET | `/trace/events` | `ControllerEvent` log (ring buffer, capacity 500), newest first; optional `?limit=N` |

### 4.9 Recorded History — Storage Model Summary

| Endpoint | What it records | Storage | Max history |
|---|---|---|---|
| `GET /trace/events` | Controller-level decisions (rate/capacity changes, plan cycles, request transitions) | In-memory ring buffer (500 entries) | Variable — depends on event frequency, not a fixed duration |
| `GET /ledger` | Cumulative totals per asset since startup | In-memory, 1 s updates | Since restart |
| `GET /reports` | Discrete report snapshots sent to VTN | Stored at VTN | Indefinite |
| `GET /timeline/:asset_id` / `/timeline/all` | Per-asset physics history merged with future plan slots | In-memory ring buffer (3600 points ≈ 1 h at 1 s tick) + full plan horizon | ≈ 1 h past + plan horizon future |

`/timeline` is the closest thing to a continuous power time series today (measured watts
in the past window, planned watts in the future window).

### 4.9a Forecast Accuracy Tracking (schema v8)

Tracks how well the planner's own forecasts held up against what actually happened, for PV and
base_load — the two assets whose power is forecast rather than user-commanded (see
[forecasting_model.md](forecasting_model.md)). Persisted in the `forecast_accuracy_samples` table (`asset_id`, `lead_kind`
[`near`/`far`], `target_ts`, `predicted_kw`, `predicted_at`, `actual_kw`, `actual_at`), indexed
on `(asset_id, target_ts)`; pruned alongside the other history tables via `prune_before`, keyed
on `target_ts`.

**Capture** — every plan cycle, `record_forecast_accuracy_samples` (`services/forecast.rs`,
called from `finish_plan_cycle`) builds a *near* sample from `plan.slots[1]` and a *far* sample
from `plan.slots.last()` (no-op below 2 slots) for each tracked asset: PV from
`slot.pv_forecast_kw`, negated to match the actual/tick sign convention (negative = export) —
the solver's own field is a non-negative generation magnitude; base_load via
`AssetHeuristics::sample_kw(slot.start)`, skipped if no heuristic exists yet for that asset.
Written through `HistoryPort::append_forecast_samples` off the async runtime
(`spawn_blocking`), best-effort (log-and-continue on failure), same pattern as
`history_sampler::write_window`.

**Reconciliation** — piggybacks on `history_sampler`'s existing 1-minute tick flush: after a
window's ticks are appended, `HistoryPort::reconcile_forecast_actuals` fills `actual_kw`/
`actual_at` on any open sample whose `asset_id` matches and whose `target_ts` falls in
`[tick.ts, tick.ts + window_s)`; an already-reconciled row is never overwritten by a later call.

**Route**: `GET /history/forecast-accuracy?from=&to=&asset_id=&lead_kind=` (see DOCUMENTATION.md
§History Store for the full persisted-history route list) — `resolve_range` plus optional
`asset_id`/`lead_kind` filters; an invalid `lead_kind` value returns 400.

**UI**: the History page overlays near/far forecast lines on the PV and base_load
`AssetTimelineChart` cells only (the tracked-asset set), via the shared
data-merge/LOCF mechanism every multi-series chart in `VEN/ui` is built on — see
[docs/architecture/chart_diagrams.md](chart_diagrams.md)'s "cursor-correctness invariant"
and "Special features → Forecast-accuracy overlay" sections for the full mechanism and why
it's structured this way.

### 4.9b Plan-Quality History (schema v10, GB-25)

Tracks solve time, solver outcome, and warning trend across plan cycles over time — the gap
`plan_snapshots` (dropped as dead code, R-63; see 4.9a above) would have filled, but with
narrow typed columns rather than a full plan JSON blob, following the `forecast_accuracy_samples`
pattern instead of reviving that table. Persisted in the `plan_history` table (`plan_id`,
`created_at`, `trigger`, `solver_ms`, `solve_status`, `objective_eur`, `friction_eur`,
`mip_gap_target`, `warning_count`, `warning_kinds`, `c_energy_eur`, `c_grid_eur`, `c_wear_eur`,
`c_violations_eur`, `c_peak_penalty_eur`), indexed on `created_at`; pruned alongside the other
history tables via `prune_before`, keyed on `created_at`. `warning_kinds` is a comma-joined TEXT
column (SCREAMING_SNAKE_CASE `WarningKind` values) rather than a join table — the only consumer
is a per-cycle UI summary, not per-warning queries.

**`Plan.solver_ms` / `Plan.mip_gap_target`** — both now persisted fields on `Plan` itself
(`entities/plan.rs`), not just the transient `plan_ready` SSE event. `solver_ms` is stamped in
`PlanningService::adopt_if_warranted` before either the SSE emit or `state.set_active_plan`, so
the live event, `GET /plan`, and the plan-history row all agree. `mip_gap_target` is stamped at
`Plan` construction time in `controller::milp_planner::results` from the per-profile
`planner.mip_gap_target` setting (default `0.02`) — the same value carried on `MilpInputs` and
passed to `good_lp`'s `with_mip_gap` at all three solve call sites (`solver_phase1`,
`solver_phase2`, `solver_duals`). Raising it is the cheapest lever against `TIME_LIMIT` on
combinatorially hard sites (GB-40), since it converts time-limited solves into gap-limited ones.
This remains a proxy only: the *configured* tolerance, not the *achieved* gap as
a number on any given solve — `good_lp`'s public API exposes no achieved-gap query (tracked as
debt in `docs/reference/TECHNICAL_DEBTS.md`).

**`Plan.solve_status`** (GB-31) — reads the solver's real termination reason instead of always
reporting `Optimal`. `SolveOutput` (`controller::milp_planner::types`) carries the winning solve's
`good_lp::solvers::SolutionStatus`, captured in `ModelSkeleton::read_output` and mapped via
`types::map_solve_status` onto `SolveStatus::{Optimal, TimeLimit, GapLimit}` at `Plan`
construction; `Infeasible` is still set directly by `fallback_plan`, since a solve that returns
`Err` (genuinely infeasible, unbounded, or any other solver failure) never produces a
`SolutionStatus` to map from. `TimeLimit`/`GapLimit` both mean a *feasible* plan was found but
optimality wasn't certified — the VEN UI's `PlanHeaderBar`/`PlanStatusRow` surface this as a
distinct "not certified optimal" signal, separate from both a clean `Optimal` solve and the
no-plan-at-all `Infeasible` case.

**`PlanWarning.kind`** — a typed `WarningKind` enum (`SOLVER_INFEASIBLE`, `STALE_RATE_ESTIMATE`,
`BUDGET_SHORTFALL`, `CAPACITY_VIOLATION`, `PEAK_PENALTY_EXCEEDED`, `OTHER`) alongside the existing
free-text `message`, stamped at each of the 5 real `PlanWarning` construction sites in
`controller::milp_planner::results`. `services::notify::new_plan_warnings` dedups newly-surfaced
warnings on `kind` rather than `message` — a warning's message text can carry per-cycle
interpolated numbers (thresholds, window times), so two cycles' worth of "the same" warning would
otherwise look new every time its numbers moved.

**Capture** — every plan cycle (adopted or not — this is a solve-quality trend, not a dispatch
history view), `finish_plan_cycle` (`services/forecast.rs`) builds one `PlanHistorySample` from
the resolved `Plan` and writes it through `HistoryPort::append_plan_history` off the async
runtime (`spawn_blocking`), best-effort (log-and-continue on failure) — the same pattern as
`forecast_accuracy_samples`'s capture step above. `created_at` comes from `plan.created_at`
(already clock-injected), never a fresh `Utc::now()` call.

**Route**: `GET /history/plans?from=&to=` (see DOCUMENTATION.md §History Store for the full
persisted-history route list) — `resolve_range`, same contract as the other `/history/*` routes.

**UI**: a dedicated Diagnostics nav page (`/plan-history`, `VEN/ui/src/pages/PlanHistory.tsx`) —
a solve-time trend chart plus a per-cycle table with a warning-kind chip per warning. The live
Planner page's `PlanHeaderBar` also renders the persisted `solver_ms`/`mip_gap_target` and a kind
chip per warning, alongside the existing severity chip and free-text message.

### 4.10 Operational Diagnostics (WP-T1–T8, `docs/history/project_journal.md` — search "WP-T")

Backend-process/task health and operational status, distinct from HEMS controller state (4.7) —
surfaced on the VEN UI Dashboard and under its Diagnostics nav group, per the ui-transparency
principle (every backend capability needs an inspectable UI surface, not just a route).

| Method | Path | Description |
|---|---|---|
| GET | `/vtn/status` | Componentised VTN connection health (last successful poll, last error) |
| GET | `/tasks/status` | Per-supervised-task status (last panic/restart, without digging through logs) |
| GET | `/events/log` | Snapshot of VEN-operational failures (distinct from OpenADR events) |
| GET | `/events/log/events` | SSE stream of the same |
| GET | `/reports/submissions` | Per-report submission outcome (accepted/rejected/error), keyed to the Reports page |
| GET | `/notifications`, `/notifications/history`, `/notifications/events` | User-facing notifications: current, history, SSE stream |
| GET | `/metrics` | Prometheus metrics; VEN UI's Metrics page groups these under human-readable categories by default, with a raw-view toggle |
| GET | `/measurement` | Real-measurement MQTT feed status (PV, baseline load): raw reading, freshness, source-alive — see [`docs/architecture/real_measurement_mqtt.md`](real_measurement_mqtt.md) |

### 4.11 Fleet Dashboard — Multi-Host VEN Discovery (BL-41)

The VEN UI's fleet dropdown (`VEN/ui/src/api/venRegistry.ts`) discovers VENs beyond the
hardcoded `ven-1`/`ven-2`/`ven-3` trio (`DEFAULT_VENS`) via the VTN's own VEN registry,
proxied at `/api/vens-registry`. Each discovered VEN's dashboard base URL is resolved as
follows:

- **Same Docker host as the UI** (the common case — fleet VENs, `ven-1..3`): resolved via
  the dynamic nginx route `/api/dyn/{venName}` (`VEN/ui/nginx.conf`), which relies on
  Docker's embedded DNS resolving the VEN's container name — this only works when the VEN
  container shares a Docker network with the `ui` container.
- **Different physical host** (e.g. a VEN running on a second machine administered by the
  same VTN): the VEN object carries an optional `DASHBOARD_URL` attribute — a full origin
  string (e.g. `http://192.168.1.104:8211`) set via `scripts/seed_vtn.py`'s
  `provision_vens`/`_ensure_dashboard_url_attribute`, using the VTN's generic
  `attributes: ValuesMap[]` mechanism (the same one used for the WP4.5 `PERSONA` tag).
  When present, `mergeVens`/`fetchDiscoveredVens` use that origin directly as the VEN's
  base URL — the browser fetches the VEN's API straight, with no proxy hop. This works
  because VEN's axum router already sets `CorsLayer::new().allow_origin(Any)`
  (`VEN/src/routes/mod.rs`), and the entire `VEN/ui` data layer already treats a VEN's base
  URL as an opaque prefix (`ApiClient.baseUrl`, consumed uniformly by every hook including
  the `EventSource` stream).

A VEN without `DASHBOARD_URL` is unaffected — same-host resolution via `/api/dyn/{venName}`
is unchanged, so this is purely additive for cross-host fleets.

---

## 5. Time-Series Alignment

The system deals with multiple time series that originate from different sources and carry
different natural periods. They rarely align on a common grid:

| Series | Typical period | Origin | Type |
|---|---|---|---|
| Asset power (sim) | 1 s | Simulator tick | Continuous physical |
| Planning grid slots | 60–300 s (configurable) | Planner | Derived |
| PRICE / GHG events | 1 h (day-ahead) | VTN OpenADR | Piecewise-constant |
| Capacity limit events | 3–6 h | VTN OpenADR | Piecewise-constant |
| SIMPLE / alert events | Variable | VTN OpenADR | Piecewise-constant |
| Report obligations | 15–30 min (typical) | VTN event `reportDescriptors` | Aggregation target |
| UI chart buckets | Variable (display width) | Browser | Downsampled |

### 5.1 Interpolation Semantics by Signal Type

Different signal types require different interpolation rules. Mixing rules is a source of
silent bugs (e.g. linearly interpolating a tariff implies a continuous ramp, which is wrong).

| Signal type | Examples | Correct rule | Wrong |
|---|---|---|---|
| **Piecewise-constant** | Tariff (€/kWh), capacity limit (kW), SIMPLE level | **Step / LOCF** — value holds until the next breakpoint | Linear interpolation |
| **Continuous physical** | Power (kW), temperature (°C), SOC (%) | **Linear** between measured points | Carrying last value flat |
| **Cumulative** | Energy (kWh), cost (€) | **Sum within bucket** — never interpolate | Any interpolation |

**LOCF** = Last Observation Carried Forward — the value at time `t` is the most recent value
at or before `t`. Correct for tariffs and any signal that "takes effect and stays in effect".

### 5.2 Implementation — `lab_core::time_series::TimeSeries`

A single reusable abstraction (`lab-core/src/time_series.rs`) backs all three time-series
consumers — tariffs, obligation reports, and timeline resampling — so there is one
interpolation/aggregation implementation, not one per consumer. It left `VEN/src/common/`
for the shared `lab-core` crate when the VTN's BFF needed the same resampling to put a
fleet's curves on one grid (VTN_ARCHITECTURE.md D-06); the VEN's callers were unchanged
by the move, which is what the module boundary was for.

```rust
struct TimeSeries {
    samples:       Vec<(DateTime<Utc>, f64)>,
    interpolation: Interpolation,  // Step | Linear
}

enum Interpolation {
    Step,    // LOCF — used for tariffs, capacity limits
    Linear,  // used for power, temperature, SOC
}

impl TimeSeries {
    fn interpolate_at(&self, ts: DateTime<Utc>) -> Option<f64>;
    fn time_weighted_mean(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Option<f64>;
    fn resample_to_grid(&self, timestamps: &[DateTime<Utc>]) -> TimeSeries;
    fn resample_uniform(&self, width: Duration, agg: Aggregation) -> TimeSeries; // Mean | Min | Max
}
```

**Consumers today:**
- **Tariffs** (`entities/tariff_snapshot.rs::TariffTimeSeries`): three Step-interpolated
  `TimeSeries` (import, export, CO₂) built from `TariffSnapshot`s at the OpenADR interface
  boundary.
- **Obligation reports** (`controller/reporter.rs`): `resample_uniform` buckets net site
  power onto the obligation's `intervalPeriod` grid; SoC is sampled at each interval end.
- **Timeline** (`controller/timeline.rs`): uniform-grid resampling with LOCF time-weighted
  averaging for the UI chart. An asset's state values travel with its power: past points
  carry the asset's own `state_values` (so the EV's `plugged`, 1.0/0.0 per tick, resamples
  to the fraction of the bucket it was plugged in), and future points carry the plan's
  `planned_state_by_asset` — for the EV `{soc, plugged}`, where `plugged` is the per-slot
  availability mask the solve ran under (`EvMilpContext::a_ev`: live plug state, stated
  sessions, usage forecast). The persisted one-minute history (`tick_samples`) records the
  same `plugged` as a window mean, `NULL` for assets that report none.

**Time windows** (`lab-core/src/time_window.rs`, R-83): every window-shaped thing in the VEN —
alert/SIMPLE/dispatch windows, capacity and tariff segments, an event's timed intervals, a
plan's slots — spans a half-open `[start, end)` and answers "in force?" through one trait.
A type supplies `start()`/`end()` and inherits `covers(t)`, `overlaps(from, to)` and
`is_ended(now)`; `covering` / `any_covering` pick the window applying at an instant. Half-open
is the project-wide convention: a window is in force at its start instant and not at its end,
so back-to-back segments cover every instant exactly once, and a zero-length span *is* an
instant — which is why "right now" and "does this overlap my slot" are the same call.
Named "value at t" lookups build on it: `entities::capacity::tightest_capacity_limit` and
`entities::tariff_snapshot::tariff_at`.

**Event interval timing** (`controller/event_timing.rs::timed_intervals`, GB-48): the one
answer to "when does interval i of this event run", used by every event parser — price and
capacity schedules, alert/SIMPLE/dispatch/charge-state windows (`openadr_interface.rs::
timed_payloads`) and the reporter's activity check. Per OpenADR 3.1 User Guide §7.3: an
interval's own `intervalPeriod` wins; otherwise it starts where the previous interval ended
(the first at `event.intervalPeriod.start`) and lasts the event-level duration — so the
spec's Dynamic Operating Envelope form (one event-level period, contiguous intervals, Example
8.10.1-1) parses. One project rule for the gaps the spec leaves, for every event type: no
duration anywhere → open-ended (the VTN lists only events whose lifespan has not ended); no
start derivable → in force while the VTN lists the event. Tests: `event_timing.rs`,
`openadr_interface.rs` `test_window_parsers_give_contiguous_intervals_their_own_windows`.

**Event interval resolution** (`lab_core::event_priority::resolve`, the one ranking
implementation: called by `controller/rate_schedule.rs` for `parse_rate_snapshots` and
`parse_capacity_schedule`, and by the BFF's `/api/fleet/signals` so the Fleet page draws the
bands a VEN acts on; it also returns the payloads skipped for an unreadable unit): all active events'
intervals (after looping expansion) are split at every interval boundary into atomic
segments; each segment takes, per payload type, the value of the highest-ranked event
covering it that carries that type. Rank: lower `priority` wins, absent priority ranks
lowest, equal priority → newer `createdDateTime`, still tied → later in the input (BL-02,
GB-45). A short high-priority interval therefore applies for exactly its own window and
the lower-priority value resumes after it, whether or not the two share boundaries.
The published schedules are non-overlapping, so every consumer — tick-time cost
(`monitor.rs`), `grid_samples` tariff/limit columns (history sampler), the planner's
`TariffTimeSeries`, planned capacity limits and `/tariffs`/`/capacity/schedule` — reads
the same value for the same instant with no resolution rule of its own. Input with no
overlaps comes out unchanged. Each capacity segment also carries the event its limit came
from.

**Capacity schedule** (GB-48): every capacity quantity — import/export limit, subscription,
reservation (`entities::capacity::CAPACITY_PAYLOAD_TYPES`) — is a segment of one
priority-resolved schedule (`CapacitySnapshot`, parsed by `parse_capacity_schedule`), and nothing
"in force now" is stored. One primitive, `tightest_over`, answers "which value applies over a
span" (the tightest overlapping segment; an instant is a zero-width span), exposed as
`tightest_capacity_limit` for limits and `contracted_allowance_kw` for the allowance
(subscription + reservation per segment, `INFINITY` where none is declared).
`effective_capacity_limit` adds the one stand-in rule: a limit injected through `/sim/inject`
applies only where the schedule yields no VTN limit and never overrides one. Callers, each asking at
its own time:
- the planner caps each slot at the tightest limit overlapping the slot (else the physical bound),
  never above the allowance over that slot — so a limit or reservation announced for later caps only
  its own slots, and once no limit covers a slot the subscription governs it (§8.10.1);
- the tick: the arbiter's limit pass, the PV generation-limit resolver and the grid asset's recorded
  limits (`tasks/sim_tick/`), at the tick's `now`, so a limit takes effect at its interval boundary,
  not at the next event poll;
- `OadrCapacityState::at` builds the API view (`GET /capacity`, `GET /signals`, the Dashboard) when
  asked; the reservation request (`ReservationRequest::from_headroom`) is measured against the
  allowance at the report's time;
- the history sampler at sample time, and event-poll change detection (`CapacityPicture`), which
  reads the same view at the poll's `now` so a limit that starts or ends between polls still raises
  `CapacityChange`.

Not covered: User Guide §8.10.1's grid-power-outage rule (disregard all limits, revert to the
subscription, re-poll) needs an outage signal the VEN does not have.

Tests: `entities/capacity.rs` `capacity_limit_tests`, `milp_planner/tests/capacity_schedule.rs`,
`openadr_interface.rs` `parse_capacity_schedule_*`, `controller/comms_loss.rs`,
`tasks/sim_tick/finalize.rs`, `tasks/poll_events/detect.rs` `plan_trigger_tests`; BDD
`ven_capacity_schedule.feature`, `ven_capacity_reservation.feature`.
Tests: `openadr_interface.rs` `parse_rate_snapshots_*` / `parse_capacity_schedule_*`
(incl. `parse_rate_snapshots_planner_series_agrees_with_tick_lookup`).

The MILP planner prices each slot at its **time-weighted mean** tariff
(`TimeSeries::time_weighted_mean` via `milp_planner/input_stages.rs` and
`stale_rates.rs`), so a slot straddling a tariff boundary blends both rates —
import, export, and CO₂ alike.

### 5.3 OpenADR Spec Position

The spec defines interval structure but leaves VEN-side alignment to the implementer:
- Mixed `intervalPeriod` granularities within a single event (or across events) are legal.
- Reports may use `dataQuality = ESTIMATED` for interpolated/inferred values — acknowledged but unspecified.
- Event `priority` governs events that overlap in time and conflict (OpenADR 3.1 User Guide §7.1: lower number wins, zero highest); equal-priority conflicts are unspecified — the VEN breaks them by newer `createdDateTime`, then input order.

---

## 6. Design Decisions

### D-01: MILP Planner (replaces greedy scheduler)

**Decision:** 3-tier MILP solver via HiGHS.
**Rationale:** The greedy scheduler was replaced when more assets and tighter constraints were
added. HiGHS solves the residential-scale problem (24–48 h, 3–15 assets) in 5–10 s on Node1,
which is acceptable for a 20–300 s replan interval. The adoption gate filters noise replans.
See `docs/architecture/ven_milp_planner.md` for full design rationale.

### D-02: In-Memory Ledger

**Decision:** The per-asset ledger (`state::AssetLedgerEntry`) is in-memory only; resets on restart.
**Rationale:** The ledger is a running total for the current session. Persistent billing-period
data is stored at the VTN as reports. Local persistence adds complexity for little benefit in
a lab context. What survives is the monthly close: at a month boundary `tasks/history_sampler`
archives each asset's totals as a `LedgerPeriod` in the history store. `GET /ledger?asset_id=`
returns them and the Dashboard's ledger card lists them under "Closed periods". A store that
cannot be read answers 500 (`routes/hems/history.rs::run_query`, the one way every route over the
store runs a query), never an empty list.

### D-03: Reactor Removed (spec kit 001)

See §3.3. Controller is the single control authority.

### D-04: Generic Asset Model (spec kit 002)

**Decision:** `SimState.assets: Vec<AssetEntry>` with enum dispatch.
**Rationale:** The hardcoded named-field model required touching every layer when adding an
asset type. The generic model isolates new asset types to their own module.

### D-05: OadrEventSnapshot Unification

**Decision:** `TariffSnapshot` holds all time-varying signals
(price, CO₂, capacity limits) in one struct per poll tick.
**Rationale:** All fields are co-valid at the same timestamp. A unified struct eliminates
temporal alignment bugs that arise when price and capacity signals are stored separately.
See REQUIREMENTS §3.2.2.

### D-06: POST /sim/inject is Full-Replace

**Decision:** `POST /sim/inject` replaces the entire injection-override struct (see §4.5
for the endpoint's four behaviour classes; it superseded the earlier `/sim/override`).
**Rationale:** Partial-patch semantics (PATCH) require null-vs-absent disambiguation.
Full-replace is simpler and explicit. Callers must set all fields they want active.

### D-07: Event Poll Interval — Per-Profile, Not Fixed or Fleet-Wide (GB-09)

**Decision:** Poll cadence (`events_secs`/`programs_secs`/`reports_secs`, default
30/30/60s) and startup jitter live in `Profile::polling` (`profile/polling.rs`), not a
fleet-wide env var — real VENs are deployed one profile per instance, so per-instance
tuning (e.g. a 15-minute interval for a real-world VTN) belongs in the profile, not a
shared config surface every instance would otherwise read identically. `Config`'s
`POLL_EVENTS_SECS`/`POLL_PROGRAMS_SECS`/`POLL_REPORTS_SECS`/
`POLL_STARTUP_JITTER_FIXED_PCT`/`POLL_STARTUP_JITTER_RANDOM_MAX_PCT` env vars remain as
a test-only override on top of the profile value (`tasks::poll_config::resolve`) —
useful for BDD/E2E fixtures, not the deployment mechanism.

Startup jitter (once, before the first poll of every poll loop — same semantics as the
original fixed-seconds version) is now two percentages of `polling.events_secs`,
resolved once per process at startup by `tasks::poll_config::compute_startup_jitter_s`:
a deterministic `startup_jitter_fixed_pct` (same every boot) plus a random draw in
`[0, startup_jitter_random_max_pct]` (fresh every boot, via `StdRng::from_entropy()`) —
`startup_delay_s = events_secs × (fixed_pct + drawn_random_pct) / 100`. This still
solves the original "N VENs don't poll in lockstep" motivation, now expressed relative
to each VEN's own (profile-configurable) interval rather than an externally
precomputed absolute number of seconds.
**Rationale:** Balances VTN load against response latency, tunable per VEN without a
rebuild or touching every instance's shared env config.
