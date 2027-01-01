# ci/ - the CI/CD of OpenADR Lab

Everything that tests, gates, merges and deploys lives here. None of it is needed to build or
run the lab: a fresh clone runs its suites on the local docker (`bash run_all_tests.sh`).
Node1/Node2/Node3 are one lab's deployment, named only through environment variables.

| Path | What it is |
|---|---|
| `runner.sh`, `board.sh` | the runner (skip or stop a ticket a newer one covers, rebase, quick tier, full tier, fast-forward main) and the handoff board it works through |
| `ci-handoff.sh`, `ci-wait.sh`, `ci-next.sh` | a session hands a branch over / waits for the verdict in the background / picks it up later by hand (`CI_HOST` required; `ci-lib.sh` is what they share) |
| `lanes.sh` | the full tier on several hosts: lane planning, the sessions' lock, cancel on red, a time limit per suite: its images are built first (`run_all_tests.sh --build-only`, `suite_build_timeout_s`: 3 h), then its tests run (`suite_timeout_s`: rust-vtn 3 h, resilience 1 h, e2e 4 h), so a cold build cannot use up the tests' time (GB-77); a suite past either fails the ticket, its row says "image build timed out" or "timed out" (sourced by `runner.sh`) |
| `deploy.sh` | build release images of `origin/main` and switch a production host over |
| `install.sh`, `systemd/` | install the runner timer and the web board on the CI host |
| `web/` | read-only JSON API and single-page view of the board (`ci_web.py`, stdlib only) |
| `locks/` | lease locks that serialise a docker host (`docker_host_lock.sh`) or WSL (`wsl_lock.sh`) |
| `audits/` | the merge gates: file sizes, duplication ratchet, debt gate, VEN architecture, step definitions |
| `test_*.sh`, `test_web.py` | tests of the CI mechanism itself |

Full flow, tickets and statuses: `docs/guidelines/TESTING.md` ("CI on Node3").

## On one machine, no lab hosts

```bash
bash run_all_tests.sh                      # suites on this machine's docker
python3 ci/audits/audit_file_sizes.py      # any gate, from the repo root
bash ci/test_board.sh                      # the CI mechanism's own tests
BOARD_DIR=/tmp/board python3 ci/web/ci_web.py   # the web board on http://localhost:8480
```

Nothing here needs a second host. Using one is opt-in:

| Variable | Meaning | Unset |
|---|---|---|
| `OPENADR_LAB_HOST` / `DOCKER_HOST` | ssh name of the docker host the suites and lock use | this machine |
| `CI_HOST` | ssh name of the CI host `ci-handoff.sh` / `ci-next.sh` talk to | the scripts refuse to run |
| `CI_LANE_HOSTS` / `CI_HOME_NAME` | extra docker hosts for the full tier, in priority order (`"Node2 Node1"`) / this host's name in tickets (`Node3`); both in `/srv/ci/runner.env` on the CI host | one lane: the suites run on the CI host alone |
| `BOARD_DIR` | the board directory (`/srv/ci/board` on the CI host) | `/srv/ci/board` |
| `CI_WEB_PORT` | port of the web board | `8480` |
| `CI_WEB_TOKEN` | enables the clear buttons | read-only board |
| `ARCHIVE_DIR` / `CI_WEB_KEEP_MERGED_H` | where cleared tickets go / hours before merged tickets move | `<board>/../archive` / `24` |

## CI host

On a machine with docker, git, python3, rsync and an ssh key that may push to `origin/main`:
`bash ci/install.sh` (idempotent). It copies this directory to `/srv/ci/bin/ci/`, so a ticket that
changes the runner is tested by the previous version, and enables the runner timer, `ci-web.service`
and the nightly backup timer.

`bash ci/install.sh --check` changes nothing: it lists, one `DIFFERS:` line each, every way the host
differs from what the install leaves (installed runner, units, timers enabled and active, state files,
venv requirements, the checkout's push settings and sparse folders, deploy key and ssh aliases, lane
hosts reachable) and exits 1 if anything differs. The install ends with it. Pinned by
`ci/test_install.sh`.

The runner's exit code says whether the runner worked, not what a ticket's verdict was: a red ticket
still ends a successful run, so `systemctl status ci-runner` shows a failure only when the runner broke.

### Backup

`ci-backup.timer` runs `ci/backup.sh` every night at 03:30 (a night the host was off is made up at
boot). It mirrors `/srv/ci` to `CI_BACKUP_TARGET` from `/srv/ci/runner.env` (an rsync destination,
`Node2:ci-backup/Node3` in this lab, relative to that user's home): board, archive, `runner.env`,
`web.env` and the public keys. It leaves out what the install rebuilds (`bin/`, `venv/`), the lock and
the private push key. It is a mirror, not a history: what is cleared on the host is cleared in the
copy. Without `CI_BACKUP_TARGET` it copies nothing.

### Rebuilding the CI host

1. Install the OS with docker, git, python3, rsync; the runner user in group `docker`.
2. Clone the repository to `CI_REPO` (`/srv/docker/openadr_lab`) as a sparse checkout, on `main`.
3. Restore the state: `rsync -a Node2:ci-backup/Node3/ /srv/ci/` (board, archive, settings).
4. `bash ci/install.sh`. It makes a new push key and a new deploy ssh key and prints both: register
   the push key as a write-enabled deploy key on GitHub (remove the old one), add the deploy key to
   `~/.ssh/authorized_keys` on Node1 and Node2.
5. `bash ci/install.sh --check` reports nothing; hand off a `--kind check` ticket to see a run.

## The web board

`ci/web/ci_web.py` serves, on port 8480:

| Route | Returns |
|---|---|
| `/` | the view: summary, timeline (solid = run, dashed = estimate), ticket table, step bars, log tail |
| `/api/summary` | counts, running ticket, queue length, estimated time the queue is empty, awaiting pickup |
| `/api/tickets?limit=N` | tickets newest first with status, timings, steps, `eta`, `expected_s`, `overdue` |
| `/api/tickets/<name>` | one ticket |
| `/api/tickets/<name>/log/<run\|quick\|full>?tail=N` | log tail (text) |

Clearing (opt-in): `CI_WEB_TOKEN` in the service environment (`install.sh` writes one to `/srv/ci/web.env`)
switches on `POST /api/tickets/<name>/clear` and `POST /api/clear-finished`, sent with
`Authorization: Bearer <token>`. They move FINISHED tickets to `ARCHIVE_DIR` (a rename, nothing is
deleted); a queued or running ticket answers 409. Without a token every POST answers 403. The page
asks for the token once and keeps it in the browser's localStorage; the token travels over plain HTTP,
so keep the board on the LAN. Merged and deployed tickets also move by themselves after
`CI_WEB_KEEP_MERGED_H` hours (default 24, 0 = never); red, conflict, green, error, stale and superseded tickets
stay until cleared. The timeline shows the last 24 hours.

Estimates are the median duration of finished tickets of the same class (audits, quick, full),
chained through the queue. The board is read-only and has no authentication: keep it on the LAN.
