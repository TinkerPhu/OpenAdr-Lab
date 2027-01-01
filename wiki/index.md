# Wiki Index — OpenADR Lab

Catalog of all wiki pages. Updated on every ingest/sync. Rules: `CLAUDE.md` · scope: `purpose.md`.

## Overview
- [[openadr-lab]] — system-level summary: VTN stack, the 20-VEN fleet, VEN HEMS, what flows between them
- [[vision-and-roadmap]] — swarm behaviour (the standing fleet and group-tariff experiments), steering a fleet of planners (the removed advisor, what-if planning next), certification readiness, 3.1 conformance, upstream PRs

## Architecture
- [[ven-hexagonal-architecture]] — ring map, ports, enforced invariants
- [[vtn-stack]] — openleadr-rs 3.1, PostgreSQL, single-credential BFF, signal editor and steering routes, VEN tags, operator UI
- [[deployment-topology]] — Node1 docker stacks, port map, WSL dev environment, Node2 build/test-offload host (no local UI)
- [[testing-strategy]] — four suites, VEN test pyramid, test-first and determinism rules
- [[ci-pipeline]] — Node3 runner: handoff tickets, suite selection by path, UI unit tier, multi-host lanes with build and suite time limits, deploy tickets, host check and backup, web board, merge gates
- [[fleet-monitoring]] — lab-mqtt fleet channel (telemetry/trace/plan/objective), per-VEN ACL, BFF fleet modules (plan, planned signals, replan progress, signal effect, service level, signal bands), Fleet page, the Steering page (fleet cockpit), lab-core crate

## Components
- [[milp-planner]] — two-phase HiGHS MILP on one shared model skeleton, assets declare their own part (no kind in the core), adoption gate, absolute replan grid with per-VEN phase, comfort curve, peak-demand penalty, file map
- [[dispatcher]] — build_setpoints on the 1 s sim tick, then the arbiter and dispatch stages (DISPATCH_SETPOINT, comms-loss, import limit), ledger accounting
- [[openadr-interface]] — wire-crate event types, PayloadReader units, wire rejection and granted-scope notice, one capacity schedule and interval-timing rule, change detection and replan triggers, obligation-only accumulated reports declaring their units
- [[simulator]] — roster + tick (`SimState`, `TickInputs`, per-asset feeds), site meter derivation, ports behind `SimHandle`, persistence, `/sim/inject` behaviour classes (double-option null-clear, loud logging), asset_simulation.md drift
- [[asset-layer]] — one `Asset` trait with declared kind/lever/rank (no config enum), capability traits, site meter is not an asset, PV generation-limit sources and per-array weather/snow, heater thermostat deadband + planner pins, EV schedule, determinism
- [[ven-ui]] — React SPA, multi-VEN context, timeline with now-point, History page (last-24h default, forecast-accuracy overlay), shared chart-kit (TimeSeriesChart/StackedTimeSeriesChart/CurveChart), nullable-slider convention
- [[reliability-and-config]] — supervised background tasks + `/tasks/status`, `DomainError` variants and the `routes/error.rs` mapping, poll backoff, boot-time profile validation, config knobs (profile vs env)
- [[history-store]] — HistoryPort + SqliteHistoryStore (schema v12), 1-minute sampler, forecast-accuracy and plan-quality history, EV plugged/curtailment-source rows, BFF recorder (single credential, health status, fleet telemetry link), SettingsPort
- [[fleet-tooling]] — standing ven-1..20 fleet, fleet.sh (up/down/status), bulk 3.1 VEN provisioning, per-VEN broker credentials, db_reset
- [[experiment-harness]] — scenario YAMLs (S-1..S-10), real-time runner and resumable batch, stakeholder KPIs with measured limit compliance, comparison reports, the offline PV model fit
- [[notifications]] — user notification feed: ring + SSE + persistence, edge-triggered producers, dedup_key rolling-window collapse + history viewer
- [[heuristics-pipeline]] — base-load learner: seven weekday buckets shrunk toward the overall mean, EWMA window, profile knobs, daily job, asset-owned forecast, forecast accuracy, BASELINE reports
- [[opportunistic-objective]] — non-planning dispatch on the same site: one `opportunistic_step` live and as forecast, for planner-vs-baseline comparison
- [[deviation-arbiter]] — two passes on one lever machinery (deviation correction, limit enforcement), per-asset levers, tick order and dispatch stages, held-correction release, lag bridge, residual escalation to replan, `/arbiter-settings` and diagnostics
- [[weather-forecast]] — MQTT weather feed → the fitted PV model (pv-weather-2) and the learned base load, published by the lab-forecaster container and read by the VEN with its own fallback; PV transform; location guard
- [[real-measurement-mqtt]] — PV / base-load MQTT feeds: env-var gate plus the measured asset's own `measurement.enabled`, per-asset reading feed, precedence over weather and the learned heuristic, `GET /measurement`, forecast convergence (28d half-life / 56d window)

## Concepts
- [[openadr-3]] — protocol entities, event types, certification profiles, 3.0 vs 3.1 skew
- [[openadr-programs]] — commercial DR offering: 5 worked examples, 4 purposes (interpretation/auth/business/discovery), customer visibility, enrollment
- [[demand-response]] — actors (utility/DSO/TSO/aggregator/prosumer), DER, baseline vs forecast, M&V
- [[hems-planning]] — two-speed loop, FIRM/FLEXIBLE slots, user requests, sessions as constraints, comfort curve now carried onto sessions (BL-34), unified /user-requests supersedes per-device CRUD routes (BL-41)
- [[three-tier-plan-grid]] — zones A/B/C, alignment rule, the three "nows"
- [[sign-convention]] — grid-boundary signs, units, unit-suffix naming
- [[tariffs-and-capacity]] — TariffSnapshot, capacity limits vs capacity state, stale-rate fallback
- [[openadr-security]] — OAuth2 scopes, object privacy/targeting, TLS/webhook requirements
- [[wire-contract]] — declared units/descriptors on every payload, `PayloadReader`, profile stricter than the spec
- [[wiki-maintenance]] — how this wiki stays current (sync/ingest/query/lint workflow)

## Use Cases
- [[system-use-cases]] — DR scenario catalogue (14 use cases) mapped to lab signals and BDD coverage
- [[openadr-spec-use-cases]] — spec-implied VEN use cases, gap-checked (✅/🟡/❌) against the code and the certification backlog

## Decisions
- [[milp-over-greedy]] — why the planner uses a two-phase MILP instead of greedy scheduling
- [[hexagonal-refactoring]] — spec series 015–029, ports for testability and swappability
- [[dto-pass-through]] — OpenADR spec field names pass through all layers unnormalised
- [[superpowers-not-adopted]] — agentic framework evaluated 2026-06-25; only the worktree-per-feature pattern borrowed
- [[docker-host-lease-lock]] — lease lock on a docker host (one fixed path per machine; and, via wsl_lock.sh, the shared WSL instance) serializes parallel sessions' builds/tests; why not a queue file

## Sources
- [[power-envelope-forecast-basis]] — **open/unfinished**: summary of `docs/external_research/power-envelope-forecast-basis.md`, a two-round sourced web-research thread on why Dynamic Operating Envelope forecasts vary hour-by-hour, how DNSPs (SA Power Networks, Energex) actually compute them, and a critique of a proposed static equal-share alternative

## Queries
- [[device-session-common-interface]] — why EvSession/HeaterTarget/ShiftableLoad stay separate structs, not one trait; BL-41 update
- [[ven-code-vs-docs-audit]] — what keeps the VEN's code and docs aligned (audits, gates), and the one finding still open
- [[openadr-programs-explained]] — what a Program is, 5 worked examples (VTN vs VEN view), multi-program enrollment, contractual out-of-band joining
- [[distributor-business-case-tiers]] — arguments for a distributor to adopt VTN/VEN: 4 rollout tiers from open tariff publication to VPP dispatch
- [[history-store-persistence-format]] — SQLite schema (v12: plan_snapshots dropped R-63, forecast_accuracy_samples, plan_history, capacity/headroom and plugged columns), epoch-second time encoding, per-asset-per-minute rows, flat retention pruning, docker bind-mount path
- [[planner-tab-purpose]] — what the Planner tab is for (user vs. debug view), keep-don't-dismantle verdict, improvements filed as BL-36..38
- [[dso-retailer-unbundled-tariff-coordination]] — legally-unbundled DSO/retailer tariff coordination: multi-program protocol support, why an unbounded virtual DSO price is dishonest (shadows the real tariff), DLMP shadow-price duality with the envelope, regulator revenue-cap as the actual answer to "who sets the relation"

---
Pages: 49 · Last sync: 2026-10-31 (full: every page whose sources changed was re-verified against 102f7fa; the review queue holds the open items).
