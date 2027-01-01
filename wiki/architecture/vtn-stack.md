---
title: VTN Stack — openleadr-rs, BFF, UI
type: architecture
created: 2026-07-04
updated: 2027-01-01
synced_commit: ee75a03d
sources: [docs/architecture/VTN_ARCHITECTURE.md, VTN/, openleadr-rs/, VTN/bff/src/, lab-core/src/]
tags: [vtn, bff, openleadr-rs, architecture]
---

# VTN Stack — openleadr-rs, BFF, UI

The server side of [[openadr-lab]] (docs/architecture/VTN_ARCHITECTURE.md). The stack speaks
OpenADR 3.1 ([[openadr-3]]).

## Components

| Component | Tech | Port | Role |
|---|---|---|---|
| VTN server | `openleadr-rs` (git submodule, fork `TinkerPhu/openleadr-rs`, built with `internal-oauth`) | 8200 | OAuth2 server + OpenADR REST: programs, events, reports, VENs, users |
| Database | PostgreSQL 16 (`vtn-db-1`) | 8201 | SQLx auto-migration on first boot |
| Lab broker | Mosquitto `lab-mqtt` | 1884 | VTN subscription notifiers + the fleet channel ([[fleet-monitoring]]) |
| BFF | Rust/Axum proxy | 8220 | One business credential (below), signal editor routes, fleet and steering routes, VEN tags |
| VTN UI | React + nginx | 8221 | Operator console: Dashboard, Programs, Events, Vens (with tags), Fleet (48 h back and ahead), Signals (what each VEN was told), Steering (the one place a tariff or limit is edited), Reports, Metrics (`VTN/ui/src/App.tsx`). The frame, tables and tiles are shared with the VEN UI through `lab-ui/` (R-155) |

## One credential: `bl-client`

3.1 carries scopes on the user object, so one client holds everything the BFF needs
(`read_all write_programs write_events write_vens_bl write_reports_bl write_users`). The 3.0
two-credential split no longer exists. Scopes are written in full: the bare `write_vens` /
`write_reports` are aliases for the *VEN* variant, whose code path overwrites `clientID` with the
caller's token subject — a BFF granted the alias would create every VEN owned by itself and collide on
`ven_client_id_unique`. `bl-client` is the only fixture user; every VEN user is created through the API
with its scopes in the creation call, so no password hash is committed. Token handling is
`lab_core::vtn_auth::ClientCredentials`, the same code the VEN uses: caches the token, re-authenticates
once on 401/403, and is the only place a request is authenticated (an architecture-audit rule). The
browser never holds OAuth secrets. Scope semantics: [[openadr-security]]. Field names pass through
unnormalised ([[dto-pass-through]]).

## Protocol behaviour

Event distribution is poll-based (per-profile interval with startup jitter): operator creates/updates/
deletes an event → BFF proxies → each VEN sees the change on its next poll and replans. OpenADR 3 has no
cancel status — deletion *is* cancellation. Reports carry `eventID` as their only object link (3.1
removed `programID`). VEN side: [[openadr-interface]]; what a value means on the wire: [[wire-contract]].

## BFF modules (`VTN/bff/src/`)

- `signal_workbench.rs` — `GET /api/signals/registry` (units per payload type, from
  `lab_core::wire_contract`) and `POST /api/signals/preview` (a draft event expanded as receivers expand
  it, via `lab_core::event_timing`, with `truncated` and `repeatsUntil` for the 2000-interval cap).
  Backs the Steering page's editor; nothing here publishes.
- `steering_publish.rs`, `steering_library.rs`, `routes/steering_publish.rs` — Publish creates the event,
  then removes the active events of the same kind whose reached VENs are all among the chosen ones (the
  new event is created first, so no VEN is left without a signal); saved drafts and the last 10
  publishes per kind live in `lab_recorder.steering_draft` / `steering_published`
  (docs/architecture/VTN_ARCHITECTURE.md §3 "Signal editor routes"). See [[fleet-monitoring]] for the
  page.
- `signal_effect.rs`, `replan_progress.rs`, `steering_flexibility.rs`, `plan_accuracy.rs` — what one
  event did to each targeted VEN's plan (per hour, per asset, extra cost, freedom taken), whether each
  VEN has replanned since it saw the event, the reach a VEN publishes, and the summed plan's error
  against measured power per lead band. They compute nothing about a VEN of their own; they read what
  the VEN published.
- `planned_signals.rs` — the price and capacity limit each VEN *planned with*, read from the slots of
  its adopted plan, beside what the VTN announced (`fleet_signals.rs`).
- `ven_targets.rs`, `routes/vens.rs` — VEN **tags**: extra targets on the VEN object, so an event
  targeted at a tag reaches exactly the VENs carrying it with no group store of the lab's own;
  `ven_targets::reaches` is the BFF's one answer to "does this event reach that VEN".
- `fleet*.rs` — live telemetry, trace, plan feed, reactions, objective command, service-level report and
  per-VEN signal bands; `fleet_store.rs` writes the telemetry to `lab_recorder.fleet_telemetry` and
  rolls it up per minute, `fleet_history.rs` reads it back: [[fleet-monitoring]].
- `recorder.rs` — optional (`DATABASE_URL`) write-once log of programs/events/reports/VEN snapshots in
  the `lab_recorder.*` schema ([[history-store]]).
- `cache.rs`, `error.rs`, `vtn_client.rs` — TTL cache, error mapping, the VTN client (tested against a
  throwaway axum server, real HTTP).

The BFF depends on `lab-core` for every rule the VEN also needs (interval timing, event ranking, time
series, units, token handling).
