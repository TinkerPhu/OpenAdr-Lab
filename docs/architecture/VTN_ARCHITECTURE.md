# VTN Architecture

**Authoritative reference for VTN, BFF, OpenADR message sequences, provisioning, and deployment.**
Domain vocabulary is in [docs/REQUIREMENTS.md](../REQUIREMENTS.md).
VEN architecture is in [docs/architecture/VEN_ARCHITECTURE.md](VEN_ARCHITECTURE.md).

---

## 1. Component Overview

```
┌────────────────────────────────────────────────────────────────────┐
│                         Node1 (Docker)                        │
│                                                                    │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │                       VTN Stack                              │  │
│  │                                                              │  │
│  │  ┌─────────────────┐       ┌──────────────────────────────┐  │  │
│  │  │  openleadr-rs   │       │  PostgreSQL 16               │  │  │
│  │  │  (VTN Server)   │◄─────►│  (vtn-db-1, port 8201)      │  │  │
│  │  │  port 8200      │       └──────────────────────────────┘  │  │
│  │  └────────┬────────┘                                         │  │
│  │           │  OpenADR 3 REST                                  │  │
│  │  ┌────────▼────────┐                                         │  │
│  │  │  VTN BFF        │  ← dual-credential Rust/Axum proxy      │  │
│  │  │  port 8220      │                                         │  │
│  │  └────────┬────────┘                                         │  │
│  │           │  HTTP                                            │  │
│  │  ┌────────▼────────┐                                         │  │
│  │  │  VTN UI         │  ← React + nginx                        │  │
│  │  │  port 8221      │                                         │  │
│  │  └─────────────────┘                                         │  │
│  └──────────────────────────────────────────────────────────────┘  │
│                                                                    │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │  VEN Instances (per VEN)                                     │  │
│  │  ven-ven-1-1 : 8211  |  ven-ven-2-1 : 8212  |  ven-ven-3-1 : 8213  │
│  │  ven-ui-1    : 8214                                          │  │
│  └──────────────────────────────────────────────────────────────┘  │
│                                                                    │
│  Docker network: vtn_openadr-net (external, shared by VEN compose) │
└────────────────────────────────────────────────────────────────────┘
```

---

## 2. VTN Server (openleadr-rs)

**Implementation:** Rust, [openleadr-rs](https://github.com/OpenLEADR/openleadr-rs) — git submodule
at `openleadr-rs/`, tracking fork `TinkerPhu/openleadr-rs` (upstream: `OpenLEADR/openleadr-rs`).

**Responsibilities:**
- OAuth2 authorization server (`POST /auth/token`)
- OpenADR 3 API provider (programs, events, reports, VENs, resources)
- Program management (targets, enrollment)
- Event lifecycle (create, update, delete)
- Report ingestion and storage

**Database:** PostgreSQL 16 (`vtn-db-1`). Auto-migrates on first boot (15 tables via SQLx).
Persistent Docker volume required.

**Authentication:**
- Token endpoint: `POST /auth/token` (NOT `/oauth/token`)
- Token TTL: 2,592,000 s (30 days)
- Fixture user: **`bl-client`** only (`VTN/fixtures/01_bl_client.sql`). Nothing can call
  `/users` without a token, so exactly one bootstrap credential lives in SQL; every VEN user
  is created through the API, so the VTN hashes each secret and no password hash is committed.
- `POST /auth/token` and the whole `/users` tree exist only when the VTN is built with the
  `internal-oauth` feature, which is **not** an upstream default — see `vtn.Dockerfile`.

**Field names (pass-through, no DTO normalisation):**
`programName`, `programID`, `createdDateTime`, `venName`, `eventName` — upstream spec names used at all layers.

---

## 3. BFF — Single Business Credential

The VTN UI never holds OAuth secrets. The BFF (Backend For Frontend) holds one credential and
proxies all API calls.

```
Browser  →  VTN BFF (port 8220)  →  VTN API (port 8200)
```

### One credential, not two

OpenADR 3.1 replaced the role model with **scopes carried on the user object**, so a single
client can hold everything the BFF needs. The 3.0 split (`any-business` for operator work,
`ven-manager` for VEN administration, because no single role could do both) is gone.

`bl-client` holds:

```
read_all  write_programs  write_events  write_vens_bl  write_reports_bl  write_users
```

**Scopes are written in full; the aliases are never used.** 3.1 splits three of them by actor —
`write_vens_bl` / `write_vens_ven`, and the same for reports and subscriptions — and the bare
`write_vens`, `write_reports` and `write_subscriptions` are aliases for the **VEN** variant.
The distinction is not privilege level but code path: with `write_vens_bl` the VTN takes
`clientID` from the request body, while with `write_vens_ven` it overwrites it with the caller's
own token subject. A BFF granted the alias would therefore create every VEN object owned by
itself and collide on `ven_client_id_unique` at the second one.

`read_all` and `read_targets` are mutually exclusive branches in every read handler: a `read_all`
holder bypasses target filtering entirely, which is correct for the BFF and wrong for a VEN.

### Token management

The BFF holds one `VtnClient` with its own OAuth token. The token itself is
`lab_core::vtn_auth::ClientCredentials`, the same code the VEN authenticates with (see 4.5). The UI
communicates with the BFF using session-scoped API keys (not OAuth credentials).

### Reports

VENs submit their own reports with `write_reports_ven`; the BFF holds `write_reports_bl`, which
is what lets it read and delete reports across the fleet. A report carries `eventID` as its only
object link — 3.1 removed `programID` — and `clientID`, which the VTN fills in from the token, so
a report always identifies the VEN that submitted it.

The recorder (`VTN/bff/src/recorder.rs`) polls `/reports` every 30 s and stores each new version
(`id`, `modificationDateTime`) in `lab_recorder.reports_received`. A VEN re-PUTs a growing report, so
one report can collect a version per poll. One indexed query per poll (`latest_versions`, index
`reports_received_latest_idx`) reads every report's newest stored version; versions already stored
are skipped. Versions older than 30 days are deleted every 30th poll (15 minutes) by the recorder
(`recorder::run_retention`, at most 200,000 rows per pass, so a backlog drains over several passes).

Power history (`GET /api/fleet/power`) reads the 1-minute rollup for any step of a minute or more
(`fleet_history::series_source`), and the raw samples from the rollup's newest bucket on, so the
series reaches now. Steps under a minute read the raw samples.

### VEN tags and the steering scope

A **tag** is a target a VEN object carries besides the VEN's own name. OpenADR 3.1 lets the business
logic grant a VEN targets, and the VTN sends a VEN every event that has no targets or shares one with
it, so an event targeted at a tag reaches exactly the VENs carrying it, with no group store of the
lab's own. `PUT /api/vens/:id/tags` (`routes/vens.rs`) rewrites the VEN object's targets as its name
followed by the tags (`ven_targets::targets_for_tags`: no empty tag, no other VEN's name), keeping its
client and attributes; `scripts/seed_vtn.py` keeps the tags when it reconciles a VEN.
`VTN/bff/src/ven_targets.rs` is the BFF's one answer to "does this event reach that VEN"
(`reaches`, `reached_vens`), read against each VEN's targets as the VTN holds them: the fleet signal
bands and a signal's before and after both ask it, so a tag counts there as it does on the VTN.

In the UI the choice of whom to steer is one value, the **scope** (`utils/steeringScope.ts`): the whole
fleet, a tag, or a list of VENs. `utils/useSteeringScope.ts` keeps it in the URL and gives the parts of
a page what they read: the chosen VEN names (objective, target, advisor) and the audience a published
event gets (`scopeTargets`: none, the tag, or the names). The Steering and Tariff pages share it and
`components/VenPicker.tsx`; tags are edited on the Vens page (`components/VenTagEditor.tsx`). Tests:
`VTN/bff/src/ven_targets.rs`, `routes/vens.rs` (`mod tests`), `VTN/ui/src/__tests__/steeringScope.test.ts`.

### Signal workbench routes

The VTN UI's signal workbench (`components/SignalWorkbench.tsx`, on the Tariff page `/tariff` and twice
on the Steering page) edits a signal as a draft and publishes it as an event. It edits one signal kind,
declared as data in `utils/signalKinds.ts`: the tariff (PRICE, EXPORT_PRICE) or the site limits
(IMPORT_/EXPORT_CAPACITY_LIMIT, kW, drawn on their own axis and ending with their band). The kind gives
the chart (`FleetSignalChart` over `SignalLinesChart`), the VEN grouping (`tariffGroups`) and the rows
(`tariffRows`) their types, labels, axis and hold rule. Two BFF routes serve it, both thin over
`lab-core` so the UI holds no copy of a rule:

| Route | Answers | Source of truth |
|---|---|---|
| `GET /api/signals/registry` | each payload type's `units` and `currency` | `lab_core::wire_contract::EVENT_QUANTITIES`, the table the VEN resolves against |
| `POST /api/signals/preview` | a draft event expanded over `[from, to)` as receivers expand it, plus `truncated` when the 2000-interval expansion cap falls inside the window | `lab_core::event_timing::timed_intervals` |
| `POST /api/signals/preview` with `pattern: true` | a stored event's declared intervals, timed but not repeated | `lab_core::event_timing::base_intervals` |

Logic is in `VTN/bff/src/signal_workbench.rs`. A recurrence is only `event.duration` (`P9999Y` =
forever); the UI maps it to once / span / forever in `VTN/ui/src/utils/recurrence.ts`. Repetition is by
fixed elapsed time, so it does not follow local clock time across a daylight-saving change. Nothing
here publishes: the UI posts the finished event to `/api/events`. Tests:
`VTN/bff/src/signal_workbench.rs` (`mod tests`), `tests/features/tariff_editor.feature`.

### Fleet plan feed

The fleet telemetry shows what sites *did*; the plan feed shows what they *intend*, which is where a
price change appears within minutes. Each VEN publishes the plan it has adopted
(`openadr-lab/fleet/<ven>/plan`, a projection of `GET /plan`; `VEN/src/tasks/fleet_plan.rs`). The BFF
(`VTN/bff/src/fleet_plan.rs`) stores every one in `lab_recorder.fleet_plan` for 7 days and answers
`GET /api/fleet/plan?at=<instant>` (now by default): per VEN the latest plan adopted at or before `at`,
resampled with `lab_core::time_series` and summed with `fleet_history::sum_over_grid`, as planned fleet
import and export per grid point with `contributingVens`, the contributing plan ids, and the known VENs
with no plan. "Now" and "an earlier instant" are one function, so the tariff editor's before/after
comparison (`PlanComparison`) cannot add the two sides up differently; the publish instant is the
published event's own `createdDateTime`, so nothing is stored by the page. The Fleet page asks the
same question one second before the first VEN of the newest objective switch changed
(`objectiveChangedAt`, which the BFF sets per VEN on `GET /api/fleet/power` when a VEN's `objective`
leaf changes; `utils/fleetObjective.ts` `latestObjectiveSwitch` groups changes less than ten minutes
apart into one switch, because a fleet switch moves its VENs one at a time; `utils/fleetPlan.ts`
`instantBefore` is the rule both pages use) and renders it with the same `PlanComparison`. The plan
chart (`FleetPlanChart`) opens on planned power (kW), with accumulated energy per direction one click
away (`cumulativeEnergyKwh`, over the window both plans cover, so both curves start level); kW and a
step become kWh in one place (`planDelta.ts`).

**Assumed tariff.** Every plan slot carries the import and export price the VEN planned it with; where
the VTN announced nothing, that is the price the VEN filled in itself (its `StaleRatePolicy`).
`GET /api/fleet/assumed-tariffs?from&to` (`assumed_tariff::plan_tariff_bands`) turns each VEN's latest
plan into price bands shaped like `/api/fleet/signals` (event name "assumed by the VEN"; runs of equal
back-to-back slots merged, clipped to the window), so the UI groups and draws them with the same
`tariffGroups` and row builder: dotted beside the announced tariff on the Fleet page's Planned tariffs
(`FleetTariffGroupsChart`, `assumed`) and on the cockpit and workbench tariff charts (`FleetSignalChart`,
the largest group, `SignalKind.assumedKeys`, tariff only). The BFF reads the VEN's answer and estimates
no tariff of its own. With `since` (plus `eventID` and `vens`), the same route answers
`replanProgress`, decided by `replan_progress.rs`, which the advisor also waits on: a VEN counts once the
plan it works to was adopted after its reference instant, which is the first `OpenAdrArrived` trace of the
event since the change (a version edited in place is traced again), or the change instant when there is
no event (an objective switch). The
message carries each slot's `planned_kw_by_asset` and the plan's `objective` and `solve_status` as
well, for the per-VEN plan the Fleet page opens: `GET /api/fleet/vens/:ven/plan` answers the newest
stored payload of that VEN (`latest_plans_at`, the rows the sum reads). A VEN is absent past its
plan's horizon, never zero. The telemetry, trace and plan writers share one batch loop
(`fleet_store::batch_write_loop`). Tests: `fleet_plan.rs` (`mod tests`),
`tests/features/fleet_plan_feed.feature`, `tests/features/fleet_objective_control.feature`; the fleet
routes' status codes and bodies through the router in `routes/fleet_tests.rs`, on a context with no VTN,
store or broker behind it (`test_support::AppCtx::for_test`, commands recorded by `RecordedCommands`).

Plans say what was intended; what owners *received* is read from the telemetry. Each VEN's snapshot
carries every asset's declared `unserved_energy_kwh` and `stored_energy_kwh`
(`VEN_ARCHITECTURE.md`, "Service level"), and `GET /api/fleet/service?from=&to=`
(`VTN/bff/src/fleet_service.rs`) reduces the stored raw rows to one sample per VEN, asset and minute
(`fleet_history::asset_samples`) and answers, per asset, per VEN and for the fleet, the unserved
energy accrued (the sum of the increases of the level, so a departure, a comfort breach and a missed
deadline are counted the same way and a dropped sample keeps the step) and the carry-over (last
stored energy minus first). The report names no asset kind: a kind that declares the two figures is
counted. A sample without a figure is skipped, never read as zero; every total carries
`contributingVens`; a window that starts before the raw horizon (`source_for`) answers
`available: false` with the reason. The Fleet page's "Service delivered" card
(`components/ServiceDelivered.tsx`) asks it for the span since the newest objective switch and the
equal span before (`utils/fleetService.ts` `serviceWindows`, cut on a five-minute grid), so an
objective that serves less is visible beside the energy it saves. Tests: `fleet_service.rs`
(`mod tests`), `__tests__/ServiceDelivered.test.tsx`, `__tests__/fleetService.test.ts`.


### Steering

The Steering page (`/steering`, `pages/Steering.tsx`) puts the levers side by side: a VEN picker, the
objective control for the chosen VENs (`PUT /api/fleet/objective` with `vens`; `fleet_command::fleet_targets`
applies the fleet's all-or-nothing rule to the listed VENs), the target curve, the advisor, and a tariff and
a limits workbench. The BFF owns every number on it:

| Route | Answers | Module |
|---|---|---|
| `GET/PUT /api/steering/target` | the one target curve (hourly `targetKw`, net, positive = import), versioned; a stale `expectedVersion` is 409 with the current target; clearing saves an empty curve | `steering_target.rs`, table `steering_target` |
| `POST /api/steering/target/from-plan` | a new target equal to the plan of the steered VENs over the next hours | `steering_target::from_plan` |
| `GET /api/steering/gap?vens=` | per target hour the plan's mean net power over the steered VENs, the gap and whether every steered VEN planned all of it; the mean over the complete hours; while no target is stored, `draftTarget`: the slots "Start from the plan" would save, which the editor opens on unsaved | `steering_gap.rs` (`steered_plan`, `gap`, `planned_mean`), `steering_target::from_plan` |
| `GET /api/fleet/plan-accuracy?vens=` | per lead band (0/1/6/24 h) the summed plan's mean absolute error and bias against the measured power, over the hours every chosen VEN has both; under 24 hours no figure | `plan_accuracy.rs`, table `fleet_plan_accuracy` |
| `GET /api/steering/effect?eventID=&since=` | what one signal did: per targeted VEN the plan stored just before `since` against the plan now, per hour both cover, the kWh each asset planned more and less of, the extra cost at each plan's own tariffs; the fleet sum per hour; the freedom score (envelope cut for limits, VEN-hours touched, extra cost) | `signal_effect.rs`, `routes/steering.rs::get_effect` |
| `GET /api/steering/flexibility?vens=` | per hour of the 48 h grid each steered VEN's plan and its lowest and highest reachable power, from the VENs' `flexibility` leaves | `steering_flexibility.rs`, `steering_run_store::steering_flexibility` |
| `/api/steering/runs` (`POST`, `GET current`, `POST current/accept`, `current/auto`, `current/stop`, `current/undo`) | the advisor run | `steering_run.rs`, `steering_run_store.rs`, table `steering_run` |

`plan_accuracy::refresh` runs in the fleet store's retention loop after the rollup. Per VEN and finished
hour it stores the mean of the plan current `lead` hours before the hour, computed with the fleet plan's
own sum and `planned_mean`, beside the 1-minute measured mean (≥ 50 minutes). It fills from the newest
stored hour (a first run backfills the 7 days of plans), and keeps 30 days. The chart shades ± the band
of each hour's lead (`utils/planAccuracy.ts` only looks the band up).

The advisor is a feedback loop on the real fleet:
- **Start.** The page publishes the run's event with `toEventInput`: the steered VENs' tariff held hour
  by hour over the target (`utils/advisorDraft.ts`, `heldValue`), targeted at them, priority from
  `replacedPriorities`. It passes the PRICE entry's range and step from `EDITOR_FACTS` in the run's
  settings, and the BFF measures the baseline gap and suggests.
- **Suggest.** `steering_advice::suggest` moves both prices of a complete hour by gain × gap, capped per
  round (default 0.005 EUR/kWh per kW, at most 0.10), snapped and kept in range.
- **Publish.** `steering_event::rewrite_values` changes only the payload values of that one event, after
  `hour_prices` confirmed each price is declared on the event in the lab unit, and PUTs back the VTN's
  `EventRequest` fields.
- **Wait.** The round waits on `replan_progress` (every 10 s, at most 5 minutes; then it is partial).
- **Measure.** It measures the gap and re-estimates each hour's gain (`update_gain`, damped inverse of the
  answer, clamped to k0/10..10·k0).
- **Stop.** It stops by `stop_reason`.
- **Limits.** A run's `strategy` is prices, limits, both, or common_limits (one event for every
  steered VEN, its `LimitEvent.ven` empty; `steering_limits::split` with `SplitRule::Common` bisects for
  the one cap per hour; `SplitRule::ByRoom` is the per-VEN split). The UI reads each strategy's levers from
  `advisorLimits.STRATEGIES`, and the fleet envelope from `fleetTariff.fleetImportLimitKw`. With limits the page also publishes one
  `IMPORT_CAPACITY_LIMIT` event per steered VEN (`utils/advisorLimits.ts`, at the VEN's highest
  reachable import), the BFF confirms each declares its unit (`hour_limits`), and every round
  `steering_limits::split` shares each hour's excess over the target by room, which
  `steering_flexibility::hours` reads from the stored plans and the VENs' `flexibility` leaves.
  `rewrite_limits` writes them (both rewrites go through `rewrite_payloads`); the round waits until
  each VEN saw every event changed for it (`replan_progress::seen_all`) and records
  `steering_limits::unserved_kwh`.

The run is a state machine over ports (`SteeringPorts`), so `steering_run_tests.rs` runs whole runs in
virtual time against a fake fleet. `steering_run_store::BffPorts` is the production side. A run is one
JSON row, saved after every step, and one task runs at a time (`SteeringRuntime`). At start-up a run left
waiting is marked `interrupted` and is not resumed. Undo deletes the price event and every limit event.

Tests:
- unit tests in each module;
- `steering_sql_tests.rs` (every steering query against a throwaway Postgres, ignored unless
  `STEERING_TEST_DATABASE_URL` names a `steering_test` database);
- `tests/features/fleet_steering.feature`;
- the UI tests named in `SYSTEM-USE-CASES.md` UC 16.
---

## 4. OpenADR Message Sequences

### 4.1 VEN Startup

```
VEN boots
  → load config (PROFILE_PATH, VTN_URL, client_id, client_secret)
  → POST /auth/token  →  access_token (30 days)
  → GET /programs     →  discover enrolled programs
  → GET /vens         →  confirm venName / venID
  → start polling loop (30 s interval)
```

### 4.2 Event Distribution

```
Operator creates event (VTN UI)
  → BFF proxies: POST /events  →  VTN stores, assigns eventID
  → (30 s later) VEN polls: GET /events
  → VEN evaluates intervals against local targets
  → VEN translates event type → internal signal (OadrEventSnapshot / CapacityState / alert)
  → PlanTrigger.RATE_CHANGE or CAPACITY_CHANGE emitted
  → Planner replans
  → (next report cycle) VEN: POST /reports
```

### 4.3 Event Update

```
Operator modifies event (VTN UI)
  → BFF proxies: PUT /events/{id}  →  VTN increments version
  → (30 s later) VEN polls: GET /events
  → VEN detects version change on known eventID
  → Re-processes event → PlanTrigger emitted
```

### 4.4 Event Cancellation

```
Operator cancels event (VTN UI)
  → BFF proxies: DELETE /events/{id}  →  VTN removes event
  → (30 s later) VEN polls: GET /events
  → VEN detects eventID absent from response
  → VEN rolls back DR response for that event
  → PlanTrigger.RATE_CHANGE or CAPACITY_CHANGE emitted
```

OpenADR 3 has **no cancel status field**. Cancellation is always a DELETE.

### 4.5 Token Lifecycle

```
POST /auth/token  →  access_token (TTL 30 days)
  → client caches the token until 60 s before it expires
  → On 401 or 403  →  re-POST /auth/token, send the request once more
  → On VTN down  →  exponential backoff: 1 min → 2 min → 4 min → 8 min → max 15 min
```

The first three lines are one implementation for both clients of the VTN, the VEN (`VEN/src/vtn.rs`)
and the BFF (`VTN/bff/src/vtn_client.rs`): `lab_core::vtn_auth::ClientCredentials`. It fetches the
token (client-credentials form), caches it, and its `send` re-authenticates once when the VTN
refuses the token (revoked, or the VTN restarted with a new signing key) for every method, GET to
DELETE. Whatever the second attempt answers goes back to the caller, which maps a non-2xx status
into its own error type. The VEN hooks `on_new_token` to read its granted scopes (GB-49). Tests:
`lab-core/src/vtn_auth.rs`. No other code attaches a token to a request:
`ci/audits/audit_ven_architecture.py` rule 15 refuses `bearer_auth(`, `basic_auth(`, an
`AUTHORIZATION` header and a `"Bearer ` string in the VEN, the BFF and the rest of `lab-core`.

### 4.6 Report Submission

```
OpenADR Interface reads OadrReportObligation (DueAt)
  → builds report payload from sim snapshot (asset power, SoC) via reporter.rs
  → VEN: POST /reports  →  VTN stores
  → OadrReportObligation marked Fulfilled
```

---

## 5. VEN Provisioning Sequence

Three steps, one credential (`bl-client`). OpenADR 3.1 carries a user's scopes on the user
object and sets them in the creation call, so the 3.0 fourth step — attaching a VEN role after
the credential already existed — is gone.

```
Step 1 — Create the user WITH its scopes
  POST /users
  body: { "reference": "ven-1-user", "description": "VEN ven-1",
          "scope": ["read_targets", "read_ven_objects", "write_reports_ven"] }
  → returns { "id": "<user-uuid>" }

Step 2 — Add the OAuth credential to that already-scoped user
  POST /users/{user-uuid}
  body: { "client_id": "ven-1", "client_secret": "ven-1" }

Step 3 — Create the VEN object
  POST /vens
  body: { "objectType": "BL_VEN_REQUEST",     ← mandatory discriminator
          "venName": "ven-1",
          "clientID": "ven-1",
          "targets": ["ven-1"] }              ← without this it sees nothing targeted
  → returns { "id": "<ven-uuid>" }
```

**`objectType` is mandatory.** 3.1 models `VenRequest` as a tagged enum
(`BL_VEN_REQUEST` / `VEN_VEN_REQUEST`); a body without the tag is rejected with
*"missing field `objectType`"*. It also selects behaviour: with `write_vens_bl` the VTN takes
`clientID` from the body, whereas the `_ven` variant derives it from the caller's token.

**The ordering hazard is gone.** Under 3.0 the role was attached only after the credential
existed, so a VEN polling for its token could mint one carrying no role and cache it for the
token's whole lifetime — authorized to nothing, polling successfully, seeing an empty world
(GB-49). A 3.1 user has its scopes from the moment it exists, so that window cannot occur and
credentials no longer have to be created last.

**VEN identity and visibility:**
- `clientID` — identifies *which VEN object* a caller is. Unique (`ven_client_id_unique`).
- `targets` — decides *what that VEN can see*. **This is the address, not the clientID.**
  The VTN intersects an object's `targets` with the union of the VEN's own `targets` and its
  resources'; a VEN provisioned with an empty list sees only untargeted objects, however
  precisely a program names its clientID (spec 3.1.1 Definition.md, "VEN created object
  privacy"). The lab gives each VEN its own `venName` as a target, which is a convention, not a
  protocol rule.
- `venName` — human-readable name; also the target string by the convention above.
- `ven_id` — stable UUID assigned at `POST /vens`.

**Target hiding** is native in 3.1: a VEN sees only its own id in an object's `targets`, never a
sibling's, while a `read_all` holder sees the full list. An empty `targets` means visible to
every VEN.

---

## 6. Deployment Topology

### Host Port Mapping

| Container | Host Port | Role | Credentials |
|---|---|---|---|
| `vtn-vtn-1` | 8200 | openleadr-rs VTN | — |
| `vtn-db-1` | 8201 | PostgreSQL 16 | — |
| `ven-ven-1-1` | 8211 | VEN (ven-1) | ven-1 / ven-1 |
| `ven-ven-2-1` | 8212 | VEN (ven-2) | ven-2 / ven-2 |
| `ven-ven-3-1` | 8213 | VEN (ven-3) | ven-3 / ven-3 |
| `ven-ui-1` | 8214 | React VEN Web UI | — |
| `vtn-bff-1` | 8220 | Rust Axum BFF | dual-credential |
| `vtn-ui-1` | 8221 | React VTN UI (nginx) | — |

### The lab broker's authorisation model

`lab-mqtt` (`eclipse-mosquitto:2`, host port 1884) carries what the lab
*generates*: the VTN's OpenADR 3.1 subscription notifiers under
`openadr-lab/vtn/`, and per-VEN fleet telemetry under `openadr-lab/fleet/`. It
is deliberately separate from the house broker on :1883, which carries what the
site *measures*; the port number alone says which is meant, on every network.

`allow_anonymous false`, and every client has its own account:

| Client | May |
|---|---|
| `openadr-vtn` | read/write `openadr-lab/vtn/#` |
| `openadr-bff` | **read** `openadr-lab/fleet/#`, write nothing |
| `ven-<n>` | read/write `openadr-lab/fleet/ven-<n>/#` only |

The VEN rule is one ACL line — `pattern readwrite openadr-lab/fleet/%u/#` —
where `%u` is the connecting username, so a twenty-first VEN needs no edit. The
point of it is that authentication alone only proves a client is *some* known
client: before this existed, one shared credential meant any VEN could publish
under any other VEN's name, and a spoofed reading would have been
indistinguishable from a real one in the fleet view.

The BFF is read-only by the same reasoning: it is a consumer of what the VENs
say, and a bug in it must not be able to invent a reading.

**Passwords are derived, not kept.** `scripts/gen_fleet_mqtt_secrets.py`
computes `HMAC-SHA256(root secret, ven name)`, so one secret covers any number
of VENs and both hosts produce the same password without exchanging anything.
The root never reaches a container — a VEN holding it could derive every
sibling's password, which is the attack the ACL exists to stop. Two shapes come
out of the generator, because the broker and the VENs need different things:
an aggregate `MQTT_FLEET_PW_VEN_<n>` file the broker's start-up loop turns into
accounts, and one file per VEN holding the generic `FLEET_MQTT_PASSWORD` the
VEN itself reads. Both are git-ignored and regenerated rather than copied.

**Who needs the root.** Only whoever generates or rotates passwords: adding a VEN, rotating one, or
re-deriving the files after a loss. The running fleet never reads it, the hosts do not hold it, and
`scripts/test_fleet_acl.sh` does not need it either (it reads each VEN's own password file). Losing it
stops nothing; it means a new root, every file regenerated, and the broker and all VENs redeployed
together. Keep it outside the repo and the hosts, for example in a password manager.

The password file is written at container start from that environment, so no
credential — hashed or otherwise — is committed to this public repository. The
ACL file *is* committed: it contains usernames only.

`scripts/test_fleet_acl.sh` verifies the model against a running broker. It
asks by delivery rather than by exit code, because neither MQTT client can
report authorisation: a denied publish is still acknowledged, and a wildcard
subscription is accepted and then filtered per message.

### Docker Network

- VTN uses Docker network `vtn_openadr-net` (named from compose project `vtn`)
- VEN compose references it as `external: true` — containers join the same network
- Container-to-container: use Docker DNS names (`vtn`, `ven-1`, etc.)
- Host access: use `Node1:<host-port>`

### Compose Projects

```
/srv/docker/openadr_lab/
  VTN/              → compose project name: vtn
    docker-compose.yml
  VEN/              → compose project name: ven
    docker-compose.yml
  tests/
    docker-compose.test.yml
    docker-compose.openleadr-test.yml
  openleadr-rs/     → git submodule
```

### Deploy Flow

```
local: git push
Node1: cd /srv/docker/openadr_lab && git pull
  → if VEN source changed: docker compose build ven-1 (or all)
  → docker compose up -d
```

First clone requires `git clone --recursive` (submodule).
Existing clones after pull: `git submodule update --init`.

### Docker Build Times (Node1 ARM64)

| Image | First build | Cached rebuild |
|---|---|---|
| VTN (openleadr-rs + SQLx) | ~25 min | ~1–2 min |
| VEN (Rust) | ~11 min | ~1–2 min |
| VEN UI (npm + vite) | ~33 s | ~10 s |

---

## 7. Seeded Data

Seed script: `scripts/seed_vtn.py`

| Program | Enrolled VENs | Purpose |
|---|---|---|
| Summer Peak DR | ven-1, ven-2 | Residential peak demand reduction |
| EV Managed Charging | ven-2, ven-3 | Controlled EV charging during peak |
| HVAC Optimization | (open — all VENs) | Climate control DR |

**Note:** The VTN does not enforce unique event names. Re-running the seed script creates
duplicate events. The seed script is idempotent for programs but additive for events.

---

## 8. Design Decisions

### D-01: BFF Single Business Credential

**Decision:** the BFF holds one OAuth credential, `bl-client`, with its scopes named in full.
**Rationale:** 3.1 carries scopes on the user object, so one client can hold both operator and
VEN-administration rights; the 3.0 dual-credential pattern existed only because RBAC roles could
not be combined. The scopes are spelled out rather than abbreviated because `write_vens`,
`write_reports` and `write_subscriptions` are aliases for the *VEN* variants, which select a
different code path (`clientID` taken from the token instead of the body) rather than a lower
privilege level.

### D-02: VTN as Git Submodule

**Decision:** `openleadr-rs` is a git submodule pointing to the fork `TinkerPhu/openleadr-rs`.
**Rationale:** Allows local patches (e.g. PRs #372, #373, #374) to be applied and tested
before upstream merge without forking the main repo.

### D-03: Polling, Not Webhooks

**Decision:** VENs poll `GET /events` every 30 s; no webhooks.
**Rationale:** Lab deployment. Webhooks require VEN to be publicly addressable or on the same
network with known hostname. Polling is simpler and sufficient for 30 s event latency.

### D-04: PostgreSQL Persistence

**Decision:** VTN stores all entities in PostgreSQL 16.
**Rationale:** openleadr-rs requires PostgreSQL (SQLx migrations). Persistent Docker volume
ensures state survives container restarts. DB is not exposed to VENs — only VTN reads it.

### D-05: No DTO Normalisation

**Decision:** Field names pass through all layers unchanged: `programName`, `venName`, `eventName`, etc.
**Rationale:** One vocabulary across backend, BFF, and UI reduces boilerplate and debugging
friction. Any translation layer is a future source of bugs and cognitive overhead.

### D-06: VTN Controller Symmetry — shared abstractions, now the `lab-core` crate

**Observation:** A future VTN operator/aggregator controller (fleet flexibility aggregation,
M&V, event creation optimisation) would need the same foundational abstractions as the VEN
HEMS controller:
- `TimeSeries<T>` with typed interpolation (Step for tariffs, Linear for power)
- Interval arithmetic: overlap, union-of-breakpoints, time-weighted average
- `SessionFlexibility` (VEN produces it; VTN aggregates it across fleet)
- Baseline model (VEN reports it; VTN uses it for M&V)

The planning algorithms themselves are **not** shared — VEN does single-site greedy
scheduling; a VTN controller would do fleet-level dispatch optimisation across N VENs.

**Decision:** Shared abstractions started as `VEN/src/common/` — a plain Rust module, not a
separate crate — to be extracted when a second consumer appeared.

**Extracted 2026-09-22**, and the trigger was not a VTN controller but the fleet monitor:
the BFF had to resample twenty VENs onto one grid, and resolve events into per-VEN bands
using the same interval-timing rule the VEN plans against. `lab-core/` now holds
`time_series`, `time_window`, `event_timing`, `wire_contract` and `vtn_auth`, and both the VEN and
the BFF depend on it by path. The prediction held: no API changed at extraction time. What it cost instead was
deployment — both Docker build contexts moved to the repo root for the path dependency, and
the new top-level directory did not arrive on the docker hosts' sparse checkouts, which
`run_all_tests.sh` now pre-flights for.

`SessionFlexibility` and the baseline model are still VEN-only; they move if and when a
second consumer needs them, by the same rule.

See `VEN_ARCHITECTURE.md §1` (target source layout) and `docs/BACKLOG.md RF-05`.
