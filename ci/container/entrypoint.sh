#!/usr/bin/env bash
# entrypoint.sh — what the CI container runs: the runner loop or the web board.
#
#   entrypoint.sh runner   run runner.sh, wait a pause after it ended, run it again (what ci-runner.timer
#                          does on the host: "one minute after the previous run ended")
#   entrypoint.sh web      serve the board (ci/web/ci_web.py)
#
# The scripts themselves are not in the image: they are the host's /srv/ci/bin/ci, installed by
# ci/install.sh, so a ticket that changes the runner is still tested by the previous version.
# A run is stopped at CI_RUN_TIMEOUT (default 5h, as TimeoutStartSec of the old unit). A stop signal
# (docker stop) is passed to the running runner, which is waited for: the container's stop grace period
# in docker-compose.yml is long for that reason.
#
# While the runner loop lives it touches CI_HEARTBEAT every 30 s; the board reads that instead of asking
# systemd for the timer (there is none in a container).
#
# Environment: CI_ROOT (/srv/ci), CI_RUNNER (the script to run), CI_RUN_TIMEOUT, CI_LOOP_SLEEP_S (60),
# CI_HEARTBEAT ($CI_ROOT/state/runner.heartbeat).
set -uo pipefail

CI_ROOT="${CI_ROOT:-/srv/ci}"
child=""
ticker=""

stop() {
    [ -z "$ticker" ] || kill "$ticker" 2>/dev/null
    if [ -n "$child" ]; then
        kill -TERM "$child" 2>/dev/null
        wait "$child" 2>/dev/null
    fi
    exit 0
}

case "${1:-}" in
    runner)
        runner="${CI_RUNNER:-$CI_ROOT/bin/ci/runner.sh}"
        beat="${CI_HEARTBEAT:-$CI_ROOT/state/runner.heartbeat}"
        mkdir -p "$(dirname "$beat")"
        trap stop TERM INT
        ( while :; do : > "$beat"; sleep 30; done ) &
        ticker=$!
        while :; do
            timeout "${CI_RUN_TIMEOUT:-5h}" "$runner" &
            child=$!
            wait "$child"
            echo "[$(date -u +%Y-%m-%dT%H:%M:%SZ)] runner.sh exited with $?"
            sleep "${CI_LOOP_SLEEP_S:-60}" &
            child=$!
            wait "$child"
        done
        ;;
    web)
        exec python3 "$CI_ROOT/bin/ci/web/ci_web.py"
        ;;
    *)
        echo "usage: entrypoint.sh runner|web" >&2
        exit 2
        ;;
esac
