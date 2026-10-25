# Design

## What the runner needs from its host (read from `ci/runner.sh`, `ci/lanes.sh`, `ci/install.sh`)

| Need | Today | In the container |
|---|---|---|
| Runner scripts | `/srv/ci/bin/ci` copied by `install.sh`, read by the timer unit | same folder, mounted read-only; image holds tools only |
| Python venv for the step audit | `/srv/ci/venv` (host pip) | built into the image from `tests/requirements.txt` |
| Docker | the host daemon, user `pi` in group docker | `DOCKER_HOST=ssh://pi@<host>` with a forced-command key |
| Repo checkout `CI_REPO` | `/srv/docker/openadr_lab`, git config with the deploy-key `sshCommand` | mounted read-write at the same path, same git config |
| Push key | `/srv/ci/deploy_key` | in the mounted `/srv/ci` (mode 600, owner uid of `pi`) |
| Docker-host lock | `/tmp/openadr_docker_host.lock` on the host, taken without ssh when `LOCK_HOST` is `localhost`, over ssh by sessions | the same file, see decision 3 |
| Runner single instance | `flock` on `/srv/ci/runner.lock` | same file |
| Lane hosts, deploy targets | `~/.ssh/config` entries Node1/Node2, key `~/.ssh/ci_deploy_ed25519` | a mounted ssh directory with the same entries |
| Trigger | `ci-runner.timer`, one minute after the previous run ended | a loop in the entrypoint |
| Board | `ci-web.service`, `ci_web.py`, port 8480, `web.env` | second service, port 8480, `env_file` |

## Decisions

1. **Image holds tools, not code.** `install.sh` keeps copying `ci/` to `/srv/ci/bin/ci`. A ticket that changes `runner.sh` is therefore tested by the previous version, exactly as today, and the image only needs a rebuild when a tool changes. The Docker CLI and the Compose plugin are copied from the official `docker` image in a multi-stage build; Python packages come from `tests/requirements.txt`.
2. **Same paths inside and outside.** The daemon resolves bind mounts on the host: `docker compose ... -v "$CI_REPO/VTN/bff:/bff:ro"` only works when `$CI_REPO` means the same directory for the client (the container) and the daemon (the host). So `/srv/ci`, the checkout and the lock file are mounted at identical paths, and the container user has the host user's uid and gid (1000).
3. **The docker-host lock is one file.** Sessions take the lock by ssh into the host (`LOCK_HOST=Node3`), which creates `/tmp/openadr_docker_host.lock` on the host. The runner in `localhost` mode must lock the same file or two parties would hold Docker at once. Options: (a) mount the host's `/tmp/openadr_docker_host.lock` (file mounts need the file to exist; the entrypoint creates it with `touch` through the host path first, which a container cannot do), (b) mount the host's `/tmp` as `/hosttmp` and set `DOCKER_HOST_LOCK_PATH=/hosttmp/openadr_docker_host.lock` for the runner only, (c) move the lock to a dedicated folder for every client. Recommended: (b), the narrowest change that keeps the lock shared; (c) later, as it changes every host and session. The mount is a decision for the user.
4. **Docker over ssh with a forced command.** The container gets a dedicated key; the host's `authorized_keys` carries `command="docker system dial-stdio",no-pty,no-port-forwarding,no-agent-forwarding,no-X11-forwarding` for it. Docker's ssh transport runs exactly that command, so the key can talk to the Docker API and cannot open a shell. Docker access is still root-equivalent on the host, but not more than the runner has today, and nothing else on the host is reachable with this key. `ControlMaster` in the container's ssh config keeps the per-call cost low.
5. **The loop.** `while :; do timeout 5h runner.sh; sleep 60; done`, so the next run starts one minute after the previous ended (today's timer semantics) and a hang cannot outlive five hours. A run's exit code and time go to the container log (json-file, size-limited).
6. **Cutover and rollback.** Build and prove it on Node2 with a scratch tree and a smoke ticket (kind check, quick tier), never on the live board. Then on Node3, with the board idle (no running ticket, `runner.lock` free, docker lock free): `systemctl disable --now ci-runner.timer ci-web.service`, `docker compose up -d`. The units stay installed and disabled for a month. Rollback: `docker compose down`, `systemctl enable --now ci-runner.timer ci-web.service`.
7. **Where it lives.** `ci/container/` in this repository, documented in `ci/README.md` and the "CI on Node3" section of `docs/guidelines/TESTING.md`. Like all CI changes it reaches `main` only through the CI (a ticket), and only the previous installed version tests it.

## Risks

- A bind mount resolved on the wrong side (decision 2) fails late and confusingly; the smoke ticket runs the real `ven-unit-test` compose service to prove it.
- The runner container holds the push key to `origin/main`: it is read from the mounted `/srv/ci` (mode 600), never baked into the image.
- A crash of Docker restarts the containers (`restart: unless-stopped`) and the runner marks a ticket left running by a dead runner (existing behaviour).
- SD card or SSD wear: the loop writes only the logs it wrote before.
