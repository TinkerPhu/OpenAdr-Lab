## Why

The CI of this lab runs on the CI host (Node3) as a hand-installed state: `ci/install.sh` copies `ci/` to `/srv/ci/bin/ci`, builds a Python venv in `/srv/ci/venv`, writes two systemd units and a timer, and edits `~/.ssh/config` and the repo's git config. Rebuilding the CI host, or moving the CI, means redoing those steps by hand and trusting that nothing was changed outside the script. Decided with the user on 2026-10-25: move the runner and the web board into containers built from this repository, so the CI host needs only Docker, and a rebuild is `docker compose up`.

## What Changes

- An image `ci-runner` (arm64 and amd64) with the tools the runner uses: bash, git, ssh client, flock, python3 with the venv for the step-definition audit, and the Docker CLI with the Compose plugin. It contains no runner code: the scripts keep being installed by `ci/install.sh` into `/srv/ci/bin/ci`, so a ticket that changes the runner is still tested by the previous version.
- A compose project `ci/container/docker-compose.yml` with two services from that image: `runner` (a loop that runs `runner.sh` one minute after the previous run ended, replacing `ci-runner.timer`; one run at most five hours, as `TimeoutStartSec` today) and `web` (the board on port 8480, as `ci-web.service` today).
- The runner reaches Docker over ssh (`DOCKER_HOST=ssh://...`, which the runner and the suites already support) with a dedicated key that the host authorises only for `docker system dial-stdio`. No Docker socket is mounted and nothing is privileged.
- The state stays on the host and is mounted at the same paths inside: `/srv/ci` (board, archive, `bin`, deploy key, `runner.env`, `web.env`, `runner.lock`), the `CI_REPO` checkout and the docker-host lock file. Same paths matter because compose bind mounts are resolved by the Docker daemon on the host.
- `ci/install.sh` gets a `--container` mode; the existing systemd mode stays for a month as the rollback.

## Capabilities

### New Capabilities
- `ci-runner-container`: the image, the compose project, the Docker access and the cutover.

### Modified Capabilities
- None (the runner scripts do not change).

## Impact

New: `ci/container/` (Dockerfile, compose file, entrypoint, README section), `ci/test_container.sh`. Changed: `ci/install.sh` (mode), `docs/guidelines/TESTING.md` ("CI on Node3"). Touches the CI host only at cutover.
