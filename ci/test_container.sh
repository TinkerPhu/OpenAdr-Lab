#!/usr/bin/env bash
# Does the CI container mechanism do what ci/container/ promises, without needing docker?
#
# Pins: the entrypoint loop (next run a pause after the previous ended, a run is stopped at its
# time limit, a stop signal is forwarded and waited for), prepare.sh (ssh folder, forced-command key,
# idempotent) and the compose file (no socket, nothing privileged, one published port).
#
# Usage:  bash ci/test_container.sh
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAILS=0
check() { if [ "$2" = "$3" ]; then echo "  ok    $1"; else echo "  FAIL  $1 (got '$3', want '$2')"; FAILS=$((FAILS + 1)); fi; }

ENTRY="$HERE/container/entrypoint.sh"
PREPARE="$HERE/container/prepare.sh"
COMPOSE="$HERE/container/docker-compose.yml"

echo "entrypoint: the runner loop"
cat > "$TMP/runner.sh" <<'EOF'
#!/usr/bin/env bash
echo "start $(date +%s.%N)" >> "$FAKE_LOG"
case "${FAKE_MODE:-quick}" in
  quick) ;;
  hang) sleep 30 ;;
  term) trap 'echo terminated >> "$FAKE_LOG"; exit 0' TERM; sleep 30 & wait $! ;;
esac
echo "end $(date +%s.%N)" >> "$FAKE_LOG"
EOF
chmod +x "$TMP/runner.sh"
export FAKE_LOG="$TMP/log"

: > "$FAKE_LOG"
CI_RUNNER="$TMP/runner.sh" CI_LOOP_SLEEP_S=1 bash "$ENTRY" runner >/dev/null 2>&1 &
pid=$!; sleep 3.5; kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
runs="$(grep -c '^start' "$FAKE_LOG")"
check "the runner runs again and again (3 or 4 runs in 3.5 s with a 1 s pause)" 1 "$([ "$runs" -ge 3 ] && [ "$runs" -le 4 ] && echo 1 || echo 0)"
gap_ok="$(awk '/^end/{e=$2} /^start/{if(e!=""&&$2-e<0.9)bad=1} END{print bad?0:1}' "$FAKE_LOG")"
check "the next run starts a pause after the previous one ended" 1 "$gap_ok"

: > "$FAKE_LOG"
FAKE_MODE=hang CI_RUNNER="$TMP/runner.sh" CI_RUN_TIMEOUT=1 CI_LOOP_SLEEP_S=1 bash "$ENTRY" runner >/dev/null 2>&1 &
pid=$!; sleep 4.5; kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
check "a run that hangs is stopped at its time limit and the loop goes on" 1 "$([ "$(grep -c '^start' "$FAKE_LOG")" -ge 2 ] && echo 1 || echo 0)"
check "a stopped run never reports an end" 0 "$(grep -c '^end' "$FAKE_LOG")"

: > "$FAKE_LOG"
FAKE_MODE=term CI_RUNNER="$TMP/runner.sh" CI_LOOP_SLEEP_S=1 bash "$ENTRY" runner >/dev/null 2>&1 &
pid=$!; sleep 1; kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; rc=$?
check "a stop signal reaches the running runner, which is waited for" 1 "$([ "$(grep -c terminated "$FAKE_LOG")" -ge 1 ] && echo 1 || echo 0)"
check "the entrypoint exits after the signal (no further run)" 1 "$(grep -c '^start' "$FAKE_LOG")"
check "an unknown role is refused" 2 "$(bash "$ENTRY" nonsense >/dev/null 2>&1; echo $?)"

echo "entrypoint: the heartbeat the board reads (there is no systemd timer to ask)"
: > "$FAKE_LOG"; rm -rf "$TMP/state"
CI_HEARTBEAT="$TMP/state/runner.heartbeat" CI_RUNNER="$TMP/runner.sh" CI_LOOP_SLEEP_S=1 bash "$ENTRY" runner >/dev/null 2>&1 &
pid=$!; sleep 1.5
check "the runner loop writes a heartbeat file (and its folder)" 1 "$([ -f "$TMP/state/runner.heartbeat" ] && echo 1 || echo 0)"
age=$(( $(date +%s) - $(stat -c %Y "$TMP/state/runner.heartbeat" 2>/dev/null || echo 0) ))
check "…a fresh one" 1 "$([ "$age" -le 2 ] && echo 1 || echo 0)"
kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
m1="$(stat -c %Y "$TMP/state/runner.heartbeat" 2>/dev/null)"; sleep 1.2
check "after the container stops the heartbeat is not kept alive" "$m1" "$(stat -c %Y "$TMP/state/runner.heartbeat" 2>/dev/null)"

echo "prepare.sh: the ssh folder and the forced-command key"
CI="$TMP/ci"
mkdir -p "$CI" "$TMP/deploy"
ssh-keygen -q -t ed25519 -N "" -f "$TMP/deploy/key" >/dev/null
OUT="$(CI_ROOT="$CI" bash "$PREPARE" --host-addr 192.168.1.106 --user pi --deploy-key "$TMP/deploy/key" 2>&1)"; rc=$?
check "it succeeds" 0 "$rc"
# file modes mean nothing on the Windows file system (Git Bash): checked where they are real
modes() { case "$OSTYPE" in msys*|cygwin*) echo "$1" ;; *) stat -c %a "$2" 2>/dev/null || stat -f %Lp "$2" ;; esac; }
check "the ssh folder is private" 700 "$(modes 700 "$CI/ssh")"
check "the state folder for the heartbeat is made by the user, not by docker" 1 "$([ -d "$CI/state" ] && echo 1 || echo 0)"
check "a dedicated docker key exists" 1 "$([ -f "$CI/ssh/docker_ed25519" ] && [ -f "$CI/ssh/docker_ed25519.pub" ] && echo 1 || echo 0)"
check "the private keys are not readable by others" 600 "$(modes 600 "$CI/ssh/docker_ed25519")"
check "the ssh config names the docker host with its address and user" 2 "$(awk '/^Host dockerhost/{f=1;next} /^Host /{f=0} f' "$CI/ssh/config" | grep -c -E 'HostName 192.168.1.106|User pi')"
check "the docker connection is shared (ControlMaster)" 1 "$(grep -c 'ControlMaster auto' "$CI/ssh/config")"
check "the deploy key was copied for the deploy tickets" 1 "$([ -f "$CI/ssh/ci_deploy_ed25519" ] && echo 1 || echo 0)"
LINE="$(grep 'dial-stdio' <<<"$OUT" | head -1)"
check "the authorized_keys line forces docker system dial-stdio" 1 "$(grep -c 'command="docker system dial-stdio"' <<<"$LINE")"
check "…without a pty, forwarding or agent" 1 "$(grep -c 'no-pty,no-port-forwarding,no-agent-forwarding,no-X11-forwarding' <<<"$LINE")"
check "…and carries the public key of the container" 1 "$(grep -c "$(cut -d' ' -f2 "$CI/ssh/docker_ed25519.pub")" <<<"$LINE")"
check "the private key never appears in the output" 0 "$(grep -c 'PRIVATE' <<<"$OUT")"
KEY_BEFORE="$(cat "$CI/ssh/docker_ed25519.pub")"
CI_ROOT="$CI" bash "$PREPARE" --host-addr 192.168.1.106 --user pi --deploy-key "$TMP/deploy/key" >/dev/null 2>&1
check "running it again keeps the key" "$KEY_BEFORE" "$(cat "$CI/ssh/docker_ed25519.pub")"
check "missing arguments are refused" 2 "$(CI_ROOT="$CI" bash "$PREPARE" >/dev/null 2>&1; echo $?)"

echo "docker-compose.yml: the container is a good neighbour"
check "no docker socket is mounted" 0 "$(grep -c 'docker.sock' "$COMPOSE")"
check "nothing is privileged" 0 "$(grep -c -E 'privileged|network_mode|pid:|cap_add' "$COMPOSE")"
check "both services drop all capabilities" 2 "$(grep -c 'cap_drop' "$COMPOSE")"
check "both services have a read-only root file system" 2 "$(grep -c 'read_only: true' "$COMPOSE")"
check "only the board port is published" 1 "$(grep -c 'ports:' "$COMPOSE")"
check "the runner's /tmp may run scripts (the mechanism tests write stubs there; docker's default is noexec)" 1 "$(grep -c -- '- /tmp:exec' "$COMPOSE")"
check "the board's /tmp may not (no scripts to run)" 1 "$(grep -c -- '- /tmp$' "$COMPOSE")"
check "the runner reaches docker over ssh" 1 "$(grep -c 'DOCKER_HOST=ssh://dockerhost' "$COMPOSE")"
check "the runner takes the lock file the host sessions use" 1 "$(grep -c 'DOCKER_HOST_LOCK_PATH=/hosttmp/openadr_docker_host.lock' "$COMPOSE")"
check "the image copies no runner code (only the entrypoint)" 1 "$(grep -c '^COPY ci/' "$HERE/container/Dockerfile")"
check "the web board sees the scripts read-only" 1 "$(grep -c '/bin:.*:ro' "$COMPOSE")"
check "the web board reads the heartbeat read-only" 1 "$(grep -c '/state:.*:ro' "$COMPOSE")"

if command -v flock >/dev/null 2>&1; then
echo "cutover.sh: the switch is ordered, waits for a running ticket and falls back"
CUT="$HERE/container/cutover.sh"
FAKES="$TMP/fakes"; mkdir -p "$FAKES" "$TMP/cut"
CLOG="$TMP/cut.log"
cat > "$FAKES/systemctl" <<'EOF2'
#!/usr/bin/env bash
echo "systemctl $*" >> "$CLOG"
EOF2
cat > "$FAKES/docker" <<'EOF2'
#!/usr/bin/env bash
echo "docker ${*: -2}" >> "$CLOG"
[ "$*" != "${FAKE_DOCKER_FAIL:-none}" ] || exit 1
case " $* " in *" up "*) [ -z "${FAKE_UP_FAIL:-}" ] || exit 1 ;; esac
EOF2
cat > "$FAKES/curl" <<'EOF2'
#!/usr/bin/env bash
echo "curl" >> "$CLOG"
[ -z "${FAKE_WEB_DOWN:-}" ]
EOF2
chmod +x "$FAKES"/*
cutover() { # extra env on the command line; the sleep in the health loop is skipped by CI_HEALTH_TRIES=2
    CLOG="$CLOG" CI_ROOT="$TMP/cut" CI_SYSTEMCTL="$FAKES/systemctl" CI_DOCKER="$FAKES/docker" CI_CURL="$FAKES/curl" \
        CI_HEALTH_TRIES=2 PATH="$FAKES:$PATH" bash "$CUT" "$@" >/dev/null 2>&1
}
: > "$CLOG"; touch "$TMP/cut/runner.lock"
check "start needs container.env first" 2 "$(cutover start; echo $?)"
: > "$TMP/cut/container.env"
: > "$CLOG"
cutover start; rc=$?
check "start succeeds when the board answers" 0 "$rc"
order() { grep -n -F "$1" "$CLOG" | head -1 | cut -d: -f1; }
check "the timer is stopped first" 1 "$(order 'systemctl disable --now ci-runner.timer')"
[ "$(order 'ci-runner.timer')" -lt "$(order 'ci-web.service')" ]; check "the board unit stops after the timer" 0 $?
[ "$(order 'ci-web.service')" -lt "$(order ' up -d')" ]; check "the containers start after the units stopped" 0 $?
check "the board is probed after the start" 1 "$([ "$(order 'curl')" -gt "$(order ' up -d')" ] && echo 1 || echo 0)"

: > "$CLOG"
( exec 7>"$TMP/cut/runner.lock"; flock 7; sleep 2 ) &
sleep 0.3
t0=$(date +%s.%N); cutover start --wait-min 1; rc=$?; t1=$(date +%s.%N)
check "it waits for a running ticket (holding runner.lock) and then goes on" 0 "$rc"
check "…the wait was real (more than a second)" 1 "$(awk -v a="$t0" -v b="$t1" 'BEGIN{print (b-a>1.2)?1:0}')"
wait

: > "$CLOG"
( exec 7>"$TMP/cut/runner.lock"; flock 7; sleep 4 ) &
sleep 0.3
cutover start --wait-min 0; rc=$?
check "a ticket that runs too long makes it give up with 1" 1 "$rc"
check "…and the timer is enabled again" 1 "$(grep -c 'systemctl enable --now ci-runner.timer' "$CLOG")"
check "…without starting any container" 0 "$(grep -c ' up -d' "$CLOG")"
wait

: > "$CLOG"; FAKE_UP_FAIL=1 cutover start; rc=$?
check "containers that do not come up: back to the units, exit 1" 1 "$rc"
check "…the units are enabled again" 1 "$(grep -c 'systemctl enable --now ci-runner.timer ci-web.service' "$CLOG")"

: > "$CLOG"; FAKE_WEB_DOWN=1 cutover start; rc=$?
check "a board that never answers: containers down, units back, exit 1" 1 "$rc"
check "…compose down ran" 1 "$(grep -c 'down' "$CLOG")"
check "…the units are enabled again" 1 "$(grep -c 'systemctl enable --now ci-runner.timer ci-web.service' "$CLOG")"

: > "$CLOG"; cutover rollback; rc=$?
check "rollback succeeds" 0 "$rc"
[ "$(order 'down')" -lt "$(order 'systemctl enable')" ]; check "rollback stops the containers before the units start" 0 $?
check "an unknown command is refused" 2 "$(cutover nonsense; echo $?)"
else
    echo "cutover.sh: skipped, flock (util-linux) is not available on this machine"
fi

echo
[ "$FAILS" -eq 0 ] && echo "all passed" || { echo "$FAILS failed"; exit 1; }
