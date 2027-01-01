---
title: Vision and Roadmap
type: overview
created: 2026-07-04
updated: 2027-01-01
synced_commit: ee75a03d
sources: [docs/BACKLOG_OpenADR_Cert.md, docs/BACKLOG.md, docs/plans/fleet-monitor/vision.md, docs/reference/KEY_LEARNINGS.md, docs/history/project_journal.md]
tags: [vision, roadmap, certification]
---

# Vision and Roadmap

Where [[openadr-lab]] is headed, beyond the current branch.

## Long-term directions

- **Swarm behaviour** — a standing fleet of 20 diverse VENs ([[fleet-tooling]], watched live through
  [[fleet-monitoring]]) runs against one VTN, to study how many small HEMS sites behave collectively under
  shared DR signals: herding on a common tariff, staggering the fleet with targeted group tariffs, and planning
  versus the [[opportunistic-objective]]. The open question is which dynamic tariff relaxes the fleet's summed grid
  power (`docs/plans/fleet_planning_experiment.md`); further unbuilt ideas live in `docs/BACKLOG.md`, per wiki policy.
- **Steering a fleet of planners** — the Steering page (built 2026-12) lets the operator shape a tariff or
  a limit and read its effect on every plan; its goals are in `docs/plans/fleet-monitor/vision.md`. An
  automatic steering advisor (a per-hour feedback loop on the price) was built and removed again in 074:
  two live runs made every plan worse, because each VEN plans 48 h at once and a price raised in one
  hour moved load into its neighbours (docs/reference/KEY_LEARNINGS.md "A per-hour feedback loop cannot
  steer a fleet of 48-hour planners"). The open next steps are what-if planning before a publish
  (GB-80, a VEN route that plans with given signals without adopting the plan) and naming what held an
  asset back (GB-81, the binding constraint per asset and slot), both in `docs/BACKLOG.md`.
- **OpenADR certification readiness** — `docs/BACKLOG_OpenADR_Cert.md` audits the VEN
  against the OpenADR 3.1 certification requirements. Known blockers include: plain-HTTP
  transport (no TLS — "certification blocker", §2), no `/auth/server` token-endpoint
  discovery (§3), no mDNS discovery (§1). Registration/identity and OAuth basics are
  largely covered. Full spec security model (scopes, object privacy, webhook hardening,
  the TLS MUST): [[openadr-security]].
- **OpenADR 3.1 conformance** — the stack itself runs 3.1 (migrated 2026-09). Three VEN-side
  MUSTs are open: TLS, subscriptions/webhooks and `/auth/server` discovery; see `docs/plans/strategic_roadmap.md` §3.4a and [[openadr-3]].
- **Upstream contributions** — the VTN runs a fork (`TinkerPhu/openleadr-rs`) of the
  upstream `OpenLEADR/openleadr-rs`; improvements worth generalising get PR'd upstream
  after full local test passes (`.claude/CLAUDE.md` upstream rules).
- **Spec-implied use cases** — [[openadr-spec-use-cases]] derives what the spec expects
  a VEN to handle and gap-checks it against the code base (three gap clusters: transport
  modernisation, report-management depth, event arbitration). Operational catalogue:
  [[system-use-cases]].

## How the wiki tracks this

This wiki itself is part of the infrastructure: it stays current via the git-anchored
sync workflow described in [[wiki-maintenance]].

> **OPEN QUESTION** How far should the lab go toward certification-grade behaviour
> (TLS, MQTT transport, discovery) given its lab scope? (docs/BACKLOG_OpenADR_Cert.md)
