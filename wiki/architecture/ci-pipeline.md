---
title: CI Pipeline — the Node3 Runner
type: architecture
created: 2026-10-21
updated: 2027-01-01
synced_commit: ee75a03d
sources: [ci/README.md, ci/suites.map, ci/runner.sh, ci/lanes.sh, ci/deploy.sh, ci/audits/, docs/guidelines/TESTING.md]
tags: [ci, testing, node3, merge-gate]
---

# CI Pipeline — the Node3 Runner

One host, **Node3**, tests what sessions hand over and is the only thing that merges to `main`
(`docs/guidelines/TESTING.md` "CI on Node3"). There is no GitHub Actions runner: the repository is
public, and a home-network runner executing fork pull requests would be an open door. Everything
that tests, gates, merges or deploys lives in `ci/`; none of it is needed to build or run the lab —
a fresh clone runs `bash run_all_tests.sh` on its own docker (`ci/README.md`).

## Flow

A session pushes its branch and runs `ci/ci-handoff.sh`, which writes a **ticket** onto the board
(`/srv/ci/board/<ticket>/`). A systemd timer starts `ci/runner.sh` every minute: it rebases the
ticket's commit onto `origin/main`, runs the **quick tier** (audits, fmt, clippy, cargo test, and since
R-126 the UI unit tier: eslint, `tsc` and vitest for both UIs, built in `tests/ui-unit-test.Dockerfile`), then
the **full tier** (E2E, resilience, openleadr-rs tests); all green and `kind=merge` fast-forwards
`main`. The session starts `ci/ci-wait.sh <ticket> --ack` as a background command and ends its turn;
the verdict wakes it, or `ci/ci-next.sh` brings it by hand later. `CI_HOST` is mandatory for the
hand-off scripts so a fresh clone never dials a host that does not exist.

Ticket kinds: `merge` (default), `check` (test only, never merge — A/B runs, milestones),
`--tiers quick` (never merges code; a quick ticket that selected a full-tier suite ends `green`, not
merged, because a suite the change needs did not run).

## Suite selection

`ci/suites.map` names, per path pattern, which suites a change there can affect (`cargo`, `rust-vtn`,
`ui`, `e2e`, `resilience`, `all`, `-`); the first matching rule wins and a ticket runs the union over its
changed paths. A path no rule names runs everything, so a new directory is tested in full until
someone writes a rule for it. Rules say what a path *cannot* affect. Because a wrong skip would pass
unnoticed, a weekly `full-suite-main` job runs everything on `main`. This is the mechanism behind the
project's `no-needless-runs` rule: docs-only changes cost no suite. Repo tooling files (`experiments/`,
`.gitignore`, `jobs.json`, `scripts/jobs.py`) are mapped to `-` as well; `ci/test_board.sh` pins both the
catch-all and these exemptions.

The runner reads the **installed** copy of `ci/` (`/srv/ci/bin/ci/`, written by `ci/install.sh`), not the
checkout it is testing, so a changed `suites.map` or runner script applies to tickets only after it has
merged and `install.sh` has been run on Node3. Until then a ticket that depends on the new rule is
selected by the old one.

## Lanes

The selected full-tier suites run on **lanes**: Node3 (always lane 1) plus `CI_LANE_HOSTS` in priority
order (the lab: Node2, then Node1). Extra hosts are taken with the same lease lock sessions use
([[docker-host-lease-lock]]), once and without waiting; a host a session holds is skipped, never taken
over. Node1 serves the live stack, so it is last and skipped under load or low memory. Longest suite
first, onto the lane expected to finish earliest by the median of that suite on that host
(`board_suite_seconds`). A red lane cancels the others.

Each lane first builds the suite's images (`run_all_tests.sh --build-only`, limit
`suite_build_timeout_s`, 3 h), then runs the suite under its own limit (`suite_timeout_s` in
`ci/lanes.sh`, about three times its slowest measured time: rust-vtn 3 h, resilience 1 h, e2e 4 h;
R-127 and GB-77). A suite past its limit fails the ticket ("timed out after N min"), with no retry, so a
hung test no longer holds the lane for hours. The lane cleanup keeps the cargo-test volumes (R-160), so
an unchanged lockfile does not mean a cold compile. A scenario that fails and passes on its own retry is
listed in the result as **flaky**, for the session to look at.

## Deploy tickets

`ci/deploy.sh` builds release images of `origin/main` on Node3 and switches a production host over, so
production images come from the tested commit rather than from a hand-built checkout
(see [[deployment-topology]]).

## Keeping the host

`ci/install.sh --check` lists every way the CI host differs from what the install leaves (units,
timers, sparse checkout folders, deploy hosts) and changes nothing; the install ends with it. A nightly
`ci-backup.timer` mirrors `/srv/ci` (board, archive, `runner.env`) to `CI_BACKUP_TARGET`, and
`ci/README.md` holds the rebuild steps. The runner exits 0 after a worked-through board whatever the
verdicts, so systemd no longer marks it failed after a merge.

## The board

`ci/web/ci_web.py` (stdlib only, port 8480) serves a read-only view: queue, running ticket and step,
24-hour timeline, per-step bars, log tails and an estimated finish per ticket (median of finished
tickets of the same class, chained through the queue). Clearing finished tickets is opt-in behind a
bearer token; merged tickets archive themselves after 24 h. It has no authentication — LAN only.

## Merge gates the runner enforces

`cargo fmt`, `clippy --all-targets --all-features -D warnings`, `cargo audit`, and the Python audits
in `ci/audits/`: file sizes (500 production lines in every Rust crate since R-157), the duplication ratchet, the debt gate, the step-definition check and
`audit_ven_architecture.py` (the invariants of [[ven-hexagonal-architecture]], including that an event is
ranked by `priority` only in `lab-core/src/event_priority.rs`). The CI mechanism has
its own tests (`ci/test_*.sh`, `ci/test_web.py`). How these suites are shaped:
[[testing-strategy]].
