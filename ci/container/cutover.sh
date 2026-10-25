#!/usr/bin/env bash
# cutover.sh — switch the CI between the systemd units and the containers, and back.
#
#   bash ci/container/cutover.sh start [--wait-min N]   units -> containers (default wait: 360 minutes)
#   bash ci/container/cutover.sh rollback               containers -> units
#
# start: stops the runner timer so no new run begins, waits for a running ticket to finish (it holds
# runner.lock; the lock is held here during the switch), stops the board unit, brings the containers up
# and checks that the board answers. If the wait runs out or the containers do not come up healthy, the
# units are enabled again and the exit code is 1. The units stay installed and disabled, so
# `rollback` is one command. Needs install.sh --container to have run (image, keys, container.env).
#
# Environment (tests): CI_ROOT (/srv/ci), CI_SYSTEMCTL ("sudo systemctl"), CI_DOCKER ("docker"),
# CI_CURL ("curl"), CI_WEB_URL (http://127.0.0.1:8480/api/summary), CI_HEALTH_TRIES (20).
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CI_ROOT="${CI_ROOT:-/srv/ci}"
SYSTEMCTL="${CI_SYSTEMCTL:-sudo systemctl}"
DOCKER="${CI_DOCKER:-docker}"
CURL="${CI_CURL:-curl}"
WEB_URL="${CI_WEB_URL:-http://127.0.0.1:8480/api/summary}"
COMPOSE=("$DOCKER" compose -f "$HERE/docker-compose.yml" --env-file "$CI_ROOT/container.env")

units_on()  { $SYSTEMCTL enable --now ci-runner.timer ci-web.service; }
units_off() { $SYSTEMCTL disable --now "$@"; }
say() { echo "cutover: $*"; }

start() {
    local wait_min=360
    [ "${1:-}" != --wait-min ] || wait_min="${2:?--wait-min needs a number}"
    [ -f "$CI_ROOT/container.env" ] || { say "$CI_ROOT/container.env missing: run ci/install.sh --container first" >&2; return 2; }
    units_off ci-runner.timer || { say "cannot stop the runner timer" >&2; return 1; }
    say "runner timer stopped; waiting up to $wait_min min for a running ticket to finish"
    exec 8>"$CI_ROOT/runner.lock"
    if ! flock -w $((wait_min * 60)) 8; then
        say "a ticket is still running after $wait_min min: units left as they were" >&2
        $SYSTEMCTL enable --now ci-runner.timer
        return 1
    fi
    units_off ci-web.service
    exec 8>&-                                   # the container's runner takes the lock itself
    "${COMPOSE[@]}" up -d || { say "docker compose up failed: back to the units" >&2; "${COMPOSE[@]}" down; units_on; return 1; }
    local i
    for i in $(seq 1 "${CI_HEALTH_TRIES:-20}"); do
        if "$CURL" -fsS -o /dev/null "$WEB_URL"; then say "the board answers: the containers run the CI now"; return 0; fi
        sleep 3
    done
    say "the board does not answer from the container: back to the units" >&2
    "${COMPOSE[@]}" down
    units_on
    return 1
}

rollback() {
    "${COMPOSE[@]}" down
    units_on
    say "the units run the CI again (containers stopped)"
}

case "${1:-}" in
    start) shift; start "$@" ;;
    rollback) rollback ;;
    *) echo "usage: cutover.sh start [--wait-min N] | rollback" >&2; exit 2 ;;
esac
