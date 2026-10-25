# Spec Delta

## Purpose
The CI runner and its web board run as containers built from this repository, so a CI host needs only Docker.

## ADDED Requirements

### Requirement: Image with tools only
The `ci-runner` image SHALL contain bash, git, an ssh client, flock, python3 with the packages of `tests/requirements.txt`, and the Docker CLI with the Compose plugin. It SHALL NOT contain the runner scripts, any key or any token.

#### Scenario: Scripts come from the host
- **WHEN** a ticket changes `ci/runner.sh` and `ci/install.sh` has not yet installed it
- **THEN** the container still runs the previously installed version

### Requirement: Runner loop
The `runner` service SHALL run `runner.sh` one minute after the previous run ended, SHALL stop a run after five hours, and SHALL run at most one runner at a time (the existing `flock` on `runner.lock`).

#### Scenario: Long run
- **WHEN** a run takes longer than five hours
- **THEN** it is stopped and the next one starts a minute later

### Requirement: Docker over ssh with a forced command
The runner SHALL reach Docker through `DOCKER_HOST=ssh://...` with a dedicated key that the host authorises only for `docker system dial-stdio`, with no pty and no forwarding. No Docker socket SHALL be mounted and no container SHALL be privileged.

#### Scenario: Key cannot open a shell
- **WHEN** the runner key is used with `ssh host true`
- **THEN** the forced command runs instead of `true` and no shell is given

### Requirement: Same paths and one lock
`/srv/ci`, the `CI_REPO` checkout and the docker-host lock SHALL be mounted at the same paths as on the host, and the runner SHALL take the same lock file as sessions that lock the host over ssh.

#### Scenario: A session holds the host
- **WHEN** a session holds the docker-host lock through ssh
- **THEN** the runner in the container waits for it

#### Scenario: Bind mount
- **WHEN** the runner starts a compose service that bind-mounts a path under `CI_REPO`
- **THEN** the daemon finds the same files

### Requirement: Web board
The `web` service SHALL serve the board on port 8480 from the same board and archive folders, read-only unless `CI_WEB_TOKEN` is set.

#### Scenario: Same board
- **WHEN** the board is opened on port 8480 after the cutover
- **THEN** it shows the tickets that existed before

### Requirement: Reversible cutover
The systemd units of the previous setup SHALL stay installed (disabled) after the cutover, and the cutover SHALL happen only while no ticket is running.

#### Scenario: Rollback
- **WHEN** the containers are stopped and the old units enabled
- **THEN** the runner and the board work as before, with the same board folder
