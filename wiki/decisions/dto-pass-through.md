---
title: "Decision: DTO Pass-Through, No Normalisation"
type: decision
created: 2026-07-04
updated: 2027-01-01
synced_commit: ee75a03d
sources: [.claude/CLAUDE.md, docs/architecture/VTN_ARCHITECTURE.md, docs/openadr_3_1_specs/]
tags: [decision, dto, api]
---

# Decision: DTO Pass-Through, No Normalisation

Upstream field names — i.e. OpenADR spec names like `programName`, `programID`,
`createdDateTime`, `venName`, `eventName` — are passed through **unchanged** across every
layer: VTN, BFF, VEN backend, and both UIs (`.claude/CLAUDE.md` §dto;
docs/architecture/VTN_ARCHITECTURE.md §2 confirms the VTN side).

## Why

One vocabulary everywhere:

- **Less boilerplate** — no mapping layers to write, test, and keep in sync.
- **Less debugging friction** — a field seen in a network trace, a DB row, a BFF log,
  and a React prop has the same name; grep works end-to-end.
- **Spec traceability** — payloads remain directly comparable to [[openadr-3]] spec
  examples (`docs/openadr_3_1_specs/`).

## Consequences

- UI/TS types mirror spec casing (camelCase JSON keys) rather than local naming taste — the VEN UI's API
  types are generated from the Rust types (`#[derive(TS)]`, `VEN/ui/src/api/generated/`, [[ven-ui]]), so the
  spec names are written once.
- Internally-defined quantities still follow the unit-suffix rule
  ([[sign-convention]]); pass-through applies to *spec-owned* names, not to local
  physical variables.
- The BFF stays a thin proxy for VTN objects ([[vtn-stack]]) — it adds credentials, never reshapes
  payloads. The views it computes for the Fleet page (signal bands, service level) keep the spec's field names
  (`eventID`, `payloadType`, `intervalPeriod`) and add only what the protocol cannot express.
- `targets` is a pass-through field like any other: 3.1's flat strings, in the VTN, the BFF and the UIs alike
  ([[openadr-security]]).
