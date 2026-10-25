# ci/ - the CI/CD of OpenADR Lab

Everything that tests, gates, merges and deploys lives here. None of it is needed to build or
run the lab: a fresh clone runs its suites on the local docker (`bash run_all_tests.sh`).
Node1/Node2/Node3 are one lab's deployment, named only through environment variables.

| Path | What it is |
|---|---|
| `runner.sh`, `board.sh` | the runner (rebase, quick tier, full tier, fast-forward main) and the handoff board it works through |
| `ci-handoff.sh`, `ci-wait.sh`, `ci-next.sh` | a session hands a branch over / waits for the verdict in the background / picks it up later by hand (`CI_HOST` required; `ci-lib.sh` is what they share) |
| `lanes.sh` | the full tier on several hosts: lane planning, the sessions' lock, cancel on red (sourced by `runner.sh`) |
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

On a machine with docker, git, python3 and an ssh key that may push to `origin/main`:
`bash ci/install.sh` (idempotent). It copies this directory to `/srv/ci/bin/ci/`, so a ticket that
changes the runner is tested by the previous version, enables the runner timer and `ci-web.service`.

### As containers (`ci/container/`)

The runner and the board can run as two containers instead of the systemd units, so a CI host needs only
Docker: `bash ci/install.sh --container` prepares everything (the same install as above except the units and the host
venv) and builds the image `ci-runner`; nothing is switched. `bash ci/container/cutover.sh start` then stops the
timer, waits for a running ticket, stops `ci-web.service` and starts the containers; `cutover.sh rollback` goes back.

| File | What it is |
|---|---|
| `Dockerfile` | the tools only: bash, git, ssh, flock, python3 with `tests/requirements.txt`, the Docker CLI and Compose plugin. No runner code (it is the host's `/srv/ci/bin/ci`, so a ticket that changes it is still tested by the previous version), no key |
| `docker-compose.yml` | `runner` (the loop of `entrypoint.sh`: `runner.sh` one minute after the previous run ended, at most 5 h) and `web` (the board on 8480). `/srv/ci`, the checkout and the lock file are mounted at the same paths as on the host, because the daemon resolves bind mounts on the host. Read-only root, no capabilities, no Docker socket |
| `prepare.sh` | the ssh folder `/srv/ci/ssh` (mounted as `~/.ssh`): a dedicated key that the host authorises only for `docker system dial-stdio` (`DOCKER_HOST=ssh://dockerhost`, no shell, no forwarding), the ssh config, a copy of the deploy key |
| `cutover.sh` | `start [--wait-min N]` and `rollback` |

The runner takes the docker-host lock in the host's `/tmp` (mounted as `/hosttmp`, `DOCKER_HOST_LOCK_PATH`), the same
file that sessions lock over ssh. Tests: `bash ci/test_container.sh` (the cutover part needs `flock`, i.e. Linux).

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
`CI_WEB_KEEP_MERGED_H` hours (default 24, 0 = never); red, conflict, green, error and stale tickets
stay until cleared. The timeline shows the last 24 hours.

Estimates are the median duration of finished tickets of the same class (audits, quick, full),
chained through the queue. The board is read-only and has no authentication: keep it on the LAN.
