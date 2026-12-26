#!/usr/bin/env bash
#
# Run all tests in the OpenADR Lab project.
#
# Usage:
#   bash run_all_tests.sh              # run everything (does NOT include --coverage)
#   bash run_all_tests.sh --local      # local tests only (UI unit tests)
#   bash run_all_tests.sh --e2e        # E2E behave tests only
#   bash run_all_tests.sh --resilience # resilience tests only
#   bash run_all_tests.sh --rust       # openleadr-rs cargo tests only
#   bash run_all_tests.sh --e2e --build-only  # only build the images the named suites run on
#                                       # (CI builds first, so a suite's time limit
#                                       # measures its tests, not a cold build: GB-77)
#   bash run_all_tests.sh --coverage   # VEN cargo-tarpaulin coverage report only (opt-in,
#                                       # GB-30 in docs/BACKLOG.md — never runs as part of
#                                       # the bare/no-flag "everything" invocation: it's a
#                                       # separate instrumented build, ~2-4x slower than a
#                                       # plain cargo test, that doesn't share cargo's
#                                       # incremental-compilation cache with the normal
#                                       # test build)
#
# Prerequisites:
#   - Node.js + npm installed locally (for UI tests)
#   - SSH access to DOCKER_HOST (or the shared OPENADR_LAB_HOST) configured
#     (when running remotely)
#   - Git repo cloned at DOCKER_DIR on the docker host
#
# Running ON the docker host itself (the CI runner on Node3 does this):
#   OPENADR_LAB_HOST=localhost bash run_all_tests.sh --rust --e2e --resilience
#   (or DOCKER_HOST="" -- an empty value means local). Docker commands then run
#   directly, DOCKER_HOST is unset for them (the docker CLI would otherwise read the
#   host name as a daemon address), and the host lock is still taken. A local run
#   tests what is checked out in this directory and never pulls: the caller owns the
#   checkout. LOCK_HELD_BY_CALLER=1 skips taking and releasing the lock, for a caller
#   that already holds it for a longer sequence.
#   TREE_PREPARED_BY_CALLER=1 skips the `git pull` on a remote host, for a caller that
#   put the host on a detached commit itself (the CI runner's lanes, ci/lanes.sh).
#
set -euo pipefail

# ── Configuration ────────────────────────────────────────────────────────────

# SSH hostname of the machine running Docker. Falls back to the shared
# OPENADR_LAB_HOST env var (also used by ci/locks/docker_host_lock.sh) before the
# default (this machine), so the host only needs to be set in one place. A fresh clone needs
# no lab host at all; a lab sets e.g. `export OPENADR_LAB_HOST=Node1`.
# Set to empty string "" to run docker commands directly on this machine (no SSH).
# Example remote value: "Node1"
# `-` not `:-`: an explicitly empty DOCKER_HOST means "local", as documented above.
TEST_HOST="${DOCKER_HOST-${OPENADR_LAB_HOST:-localhost}}"  # default: docker on this machine; remote hosts are opt-in
DOCKER_DIR="/srv/docker/openadr_lab"  # repo path on the docker host
STACK_COMPOSE="tests/docker-compose.test.yml"           # the E2E and resilience suites' stack
OPENLEADR_COMPOSE="tests/docker-compose.openleadr-test.yml"  # the openleadr-rs cargo tests

# Auto-detect: if DOCKER_HOST is empty, "localhost", or matches this machine's
# hostname, docker commands run locally without SSH.
_THIS_HOST="$(hostname -s 2>/dev/null || true)"
if [[ -z "$TEST_HOST" || "$TEST_HOST" == "localhost" || "$_THIS_HOST" == "$TEST_HOST" ]]; then
    _DOCKER_IS_LOCAL=true
    # DOCKER_HOST is also the docker CLI's own daemon address: left at a host name
    # (Node3) every local docker call would dial tcp://Node3:2375 and fail.
    unset DOCKER_HOST
else
    _DOCKER_IS_LOCAL=false
fi

# run_docker_cmd <cmd>  — runs a shell command on the docker host (local or remote)
run_docker_cmd() {
    if $_DOCKER_IS_LOCAL; then
        bash -c "$1"
    else
        ssh "$TEST_HOST" "$1"
    fi
}

# sync_host_tree  — a remote host's checkout pulls the latest code, unless the caller prepared it
# (the CI lanes put the host on the ticket's commit) or docker runs here (this tree is what is tested)
sync_host_tree() {
    if ! $_DOCKER_IS_LOCAL && [[ "${TREE_PREPARED_BY_CALLER:-}" != 1 ]]; then
        echo "  Syncing latest code to $_DOCKER_LABEL..."
        run_docker_cmd "cd $DOCKER_DIR && git pull --recurse-submodules" 2>&1
    fi
}

# can_reach_docker  — returns 0 if the docker host is reachable
can_reach_docker() {
    if $_DOCKER_IS_LOCAL; then
        return 0
    else
        ssh -o ConnectTimeout=5 "$TEST_HOST" true 2>/dev/null
    fi
}

_DOCKER_LABEL="$( $_DOCKER_IS_LOCAL && echo "local" || echo "$TEST_HOST" )"

# Resolve real path for Windows subst drive workaround.
# Only applied on Windows (MINGW/CYGWIN/MSYS); Linux/macOS use SCRIPT_DIR as-is.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
case "$(uname -s 2>/dev/null || true)" in
    MINGW*|CYGWIN*|MSYS*)
        # On Windows subst D: -> C:\DriveD, vitest needs the real path
        if [[ "$SCRIPT_DIR" == /d/* || "$SCRIPT_DIR" == D:* ]]; then
            REAL_ROOT="${SCRIPT_DIR//\/d\//\/c\/DriveD\/}"
            REAL_ROOT="${REAL_ROOT//D:\//C:\\DriveD\\}"
        else
            REAL_ROOT="$SCRIPT_DIR"
        fi
        ;;
    *)
        REAL_ROOT="$SCRIPT_DIR"
        ;;
esac

# ── Colors ───────────────────────────────────────────────────────────────────

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

PASS_COUNT=0
FAIL_COUNT=0
SKIP_COUNT=0
RESULTS=()

pass()  { PASS_COUNT=$((PASS_COUNT + 1)); RESULTS+=("${GREEN}PASS${NC}  $1 ($((SECONDS - _HEADER_AT))s)"); echo -e "  ${GREEN}PASS${NC}  $1 ($((SECONDS - _HEADER_AT))s)"; }
fail()  { FAIL_COUNT=$((FAIL_COUNT + 1)); RESULTS+=("${RED}FAIL${NC}  $1 ($((SECONDS - _HEADER_AT))s)"); echo -e "  ${RED}FAIL${NC}  $1 ($((SECONDS - _HEADER_AT))s)"; }
skip()  { SKIP_COUNT=$((SKIP_COUNT + 1)); RESULTS+=("${YELLOW}SKIP${NC}  $1 ($((SECONDS - _HEADER_AT))s)"); echo -e "  ${YELLOW}SKIP${NC}  $1 ($((SECONDS - _HEADER_AT))s)"; }
_HEADER_AT=$SECONDS   # a verdict line carries the seconds since its header: CI suite timing
header(){ _HEADER_AT=$SECONDS; echo -e "\n${CYAN}${BOLD}═══ $1 ═══${NC}\n"; }

# ── Parse arguments ──────────────────────────────────────────────────────────

RUN_LOCAL=true
RUN_E2E=true
RUN_RESILIENCE=true
RUN_RUST=true
RUN_COVERAGE=false   # opt-in only — never enabled by the bare/no-flag "everything" run
BUILD_ONLY=false     # --build-only: build the named suites' images, run nothing

if [[ $# -gt 0 ]]; then
    RUN_LOCAL=false; RUN_E2E=false; RUN_RESILIENCE=false; RUN_RUST=false
    for arg in "$@"; do
        case "$arg" in
            --local)      RUN_LOCAL=true ;;
            --e2e)        RUN_E2E=true ;;
            --resilience) RUN_RESILIENCE=true ;;
            --rust)       RUN_RUST=true ;;
            --coverage)   RUN_COVERAGE=true ;;
            --build-only) BUILD_ONLY=true ;;
            --help|-h)
                echo "Usage: bash run_all_tests.sh [--local] [--e2e] [--resilience] [--rust] [--coverage] [--build-only]"
                echo "  --build-only builds the images of the named docker suites and runs no test."
                echo "  --local runs on this machine: both UI suites and the VEN's Rust"
                echo "          tests (the latter in WSL; skipped loudly without it)."
                echo "  No flags = run all except --coverage (opt-in only). Flags can be combined."
                exit 0 ;;
            *) echo "Unknown flag: $arg"; exit 1 ;;
        esac
    done
fi

echo ""
echo -e "${BOLD}╔═══════════════════════════════════════════════════════════╗${NC}"
echo -e "${BOLD}║           OpenADR Lab — Full Test Suite                  ║${NC}"
echo -e "${BOLD}╚═══════════════════════════════════════════════════════════╝${NC}"

# ── Node1 lease lock ───────────────────────────────────────────────────────────
# The docker host is shared between worktrees/sessions; serialize access.
# Aborts (exit 2) if the lock stays held past the wait limit — rerun to retry.

if { $RUN_E2E || $RUN_RESILIENCE || $RUN_RUST || $RUN_COVERAGE; }; then
    # A local run takes the host's lock too: on the CI host nothing else would stop a
    # session testing by hand from colliding with the runner.
    if [[ "${LOCK_HELD_BY_CALLER:-}" != 1 ]]; then
        _LOCK_TARGET="$TEST_HOST"; $_DOCKER_IS_LOCAL && _LOCK_TARGET=localhost
        header "Acquiring $_DOCKER_LABEL lock"
        LOCK_HOST="$_LOCK_TARGET" bash "$SCRIPT_DIR/ci/locks/docker_host_lock.sh" acquire -l 180 -m "run_all_tests.sh ${*:-all}"
        trap 'LOCK_HOST="$_LOCK_TARGET" bash "$SCRIPT_DIR/ci/locks/docker_host_lock.sh" release' EXIT
    fi

    # GB-24: fails fast if Node2's resident fleet experiment (VEN/scale_out/node2/,
    # node2-ven-*) is running alongside genuinely tight memory — this combination
    # degraded two full E2E runs (195/269, 40/270 spurious scenario failures, both
    # environmental) instead of failing fast. A host that's merely busy for another
    # reason (single active session, no fleet containers) is NOT blocked — that case
    # is already serialized by the lock above.
    MIN_AVAILABLE_MEM_MB=800  # heuristic floor, see docs/reference/TECHNICAL_DEBTS.md
    header "Pre-flight: $_DOCKER_LABEL capacity check"
    FLEET_COUNT=$(run_docker_cmd 'docker ps --filter "label=com.docker.compose.project=node2" -q | wc -l' 2>/dev/null || echo 0)
    AVAIL_MB=$(run_docker_cmd 'free -m | awk "/^Mem:/{print \$7}"' 2>/dev/null || echo 99999)
    if [[ "$FLEET_COUNT" -gt 0 && "$AVAIL_MB" -lt "$MIN_AVAILABLE_MEM_MB" ]]; then
        echo -e "${RED}${BOLD}ABORT${NC}: $_DOCKER_LABEL has $FLEET_COUNT resident fleet VEN"
        echo "  container(s) (VEN/scale_out/node2/) running alongside only ${AVAIL_MB} MB"
        echo "  available (floor: ${MIN_AVAILABLE_MEM_MB} MB) — GB-24: this combination"
        echo "  degrades the E2E/resilience/rust suite unpredictably instead of failing"
        echo "  fast (documented: 195/269 and 40/270 spurious scenario failures, both"
        echo "  environmental)."
        echo ""
        echo "  Options: stop the fleet experiment first, run against DOCKER_HOST=Node1"
        echo "  instead, or re-run once more memory frees up."
        exit 3
    fi
    echo "  OK — ${FLEET_COUNT} fleet VEN(s) resident, ${AVAIL_MB} MB available (floor ${MIN_AVAILABLE_MEM_MB} MB)"
fi

# ── Pre-flight: does the host's checkout hold what the builds copy? ──────────
#
# The docker hosts use sparse-checkout, so a *new top-level directory* does not
# arrive on a `git pull` — it simply is not there, and the build fails deep in
# buildkit with `"/<dir>": not found` after minutes of unrelated layers. This
# has now cost a full suite run twice: once when `lab-core` was added, once when
# `lab-ui` was. Both times the code was correct and the checkout was not.
#
# The list is derived from the Dockerfiles rather than written down, so the next
# shared directory is covered without anyone remembering this comment exists.
if ! $_DOCKER_IS_LOCAL; then
    header "Pre-flight: $_DOCKER_LABEL checkout completeness"
    NEEDED=$(grep -rhoE '^COPY +[^ ]+' "$SCRIPT_DIR"/VEN/Dockerfile "$SCRIPT_DIR"/VTN/bff/Dockerfile                  "$SCRIPT_DIR"/VEN/ui/Dockerfile "$SCRIPT_DIR"/VTN/ui/Dockerfile 2>/dev/null              | awk '{print $2}' | grep -v '^--' | cut -d/ -f1 | sort -u | tr '
' ' ')
    MISSING=$(run_docker_cmd "cd $DOCKER_DIR && for p in $NEEDED; do [ -e \"\$p\" ] || echo \"\$p\"; done" 2>/dev/null)
    if [[ -n "$MISSING" ]]; then
        echo -e "${RED}${BOLD}ABORT${NC}: $_DOCKER_LABEL's checkout is missing paths the builds copy:"
        for p in $MISSING; do echo "    $p"; done
        echo ""
        echo "  Almost certainly sparse-checkout: a new top-level directory does not"
        echo "  arrive on a pull. Fix it on the host and re-run:"
        echo "    ssh $_DOCKER_LABEL \"cd $DOCKER_DIR && git sparse-checkout add <dir> \""
        exit 4
    fi
    echo "  OK — every path the builds copy is present: $NEEDED"
fi

# ── Pre-flight: no compose variable that silently becomes empty ──────────
#
# Cheap, local, and it runs before anything is built because the failure it
# catches is invisible at build time and at run time both: a ${VAR} compose
# cannot resolve becomes "", the container starts, and the wrongness only shows
# up as a peer refusing it. See scripts/audit_compose_env.py for the deployment
# this cost.
header "Pre-flight: compose interpolation"
if command -v python3 &> /dev/null; then _PY=python3; else _PY=python; fi
if ! "$_PY" "$SCRIPT_DIR/scripts/audit_compose_env.py"; then
    echo -e "${RED}${BOLD}ABORT${NC}: fix the compose files above before running the suite."
    exit 5
fi

# ── Image builds only (--build-only) ─────────────────────────────────────────
#
# The same `docker compose build` each suite starts with, and nothing after it. The CI lanes run
# this first under a build limit of its own, so the suite's limit then measures its tests: a
# lockfile update that recompiles every crate took the whole hour once (GB-77).

if $BUILD_ONLY; then
    header "Image builds only (docker: $_DOCKER_LABEL)"
    BUILD_FILES=()
    { $RUN_E2E || $RUN_RESILIENCE; } && BUILD_FILES+=("$STACK_COMPOSE")
    $RUN_RUST && BUILD_FILES+=("$OPENLEADR_COMPOSE")
    can_reach_docker || { echo "  cannot reach $_DOCKER_LABEL"; exit 1; }
    sync_host_tree
    for f in "${BUILD_FILES[@]}"; do
        if ! run_docker_cmd "cd $DOCKER_DIR && docker compose -f $f build 2>&1"; then
            echo -e "  ${RED}BUILD FAILED${NC}  $f"; exit 1
        fi
        echo "  built  $f"   # deliberately no PASS line: a lane counts PASS lines as suite results
    done
    exit 0
fi

# ── 1. Local UI Unit Tests ───────────────────────────────────────────────────

if $RUN_LOCAL; then
    header "1. VEN UI Unit Tests (vitest)"
    if command -v npm &> /dev/null; then
        VEN_UI_DIR="$SCRIPT_DIR/VEN/ui"
        if [[ -d "$SCRIPT_DIR/node_modules" ]]; then
            if (cd "$VEN_UI_DIR" && npm test 2>&1); then
                pass "VEN UI unit tests"
            else
                fail "VEN UI unit tests"
            fi
        else
            echo "  node_modules not found — running npm install first..."
            (cd "$SCRIPT_DIR" && npm install && cd "$VEN_UI_DIR" && npm test 2>&1) && pass "VEN UI unit tests" || fail "VEN UI unit tests"
        fi
    else
        skip "VEN UI unit tests (npm not found)"
    fi

    header "2. VTN UI Unit Tests (vitest)"
    if command -v npm &> /dev/null; then
        VTN_UI_DIR="$SCRIPT_DIR/VTN/ui"
        if [[ -d "$SCRIPT_DIR/node_modules" ]]; then
            if (cd "$VTN_UI_DIR" && npm test 2>&1); then
                pass "VTN UI unit tests"
            else
                fail "VTN UI unit tests"
            fi
        else
            echo "  node_modules not found — running npm install first..."
            (cd "$SCRIPT_DIR" && npm install && cd "$VTN_UI_DIR" && npm test 2>&1) && pass "VTN UI unit tests" || fail "VTN UI unit tests"
        fi
    else
        skip "VTN UI unit tests (npm not found)"
    fi
fi

# ── 3. VEN Rust unit+integration ────────────────────────────────────────────
#
# These were never part of this script, so "all suites green" meant all suites
# except the VEN's own 1400 — a branch that touched Rust late could sail
# through. They run in WSL because native Windows cargo lacks cmake/HiGHS
# (CLAUDE.md `local-rust`), under the same lock every other WSL build takes.

if $RUN_LOCAL; then
    header "3. VEN Rust unit+integration (wsl)"
    if command -v wsl &> /dev/null; then
        # /c/DriveD/... (Git Bash) -> /mnt/c/DriveD/... (WSL)
        WSL_VEN_DIR=$(echo "$SCRIPT_DIR/VEN" | sed "s|^/\([a-z]\)/|/mnt/\1/|")
        bash "$SCRIPT_DIR/ci/locks/wsl_lock.sh" acquire -m "run_all_tests.sh: ven-app tests" -l 30 > /dev/null
        if wsl bash -lc "cd $WSL_VEN_DIR && cargo test -j 2 -p ven-app" 2>&1 | tail -20; then
            pass "VEN Rust unit+integration"
        else
            fail "VEN Rust unit+integration"
        fi
        bash "$SCRIPT_DIR/ci/locks/wsl_lock.sh" release > /dev/null
    else
        # Loudly, not silently: on a host without WSL this suite is simply not
        # covered, and the summary should say so rather than imply otherwise.
        skip "VEN Rust unit+integration (no wsl — run: cargo test -p ven-app)"
    fi
fi

# ── 4. openleadr-rs Cargo Tests ─────────────────────────────────────────────

if $RUN_RUST; then
    # `run --build` is deliberately split into `build` then `run`: on Docker
    # Compose v5.3.1 the combined form fails to resolve a service's *transitive*
    # dependencies, aborting with "<svc> is missing dependency <dep>" before
    # anything starts -- even though the dependency is defined and healthy. It
    # cost two full suite runs to recognise, because the message names a real
    # service and reads like a compose-file error rather than a compose bug.
    #
    # `build` with no service argument, deliberately: `run` starts the whole
    # depends_on graph, so building only the runner leaves every other service
    # on whatever image it happened to have. That produced a green-looking E2E
    # run against VEN images eleven hours stale.
    header "4. openleadr-rs Cargo Tests (docker: $_DOCKER_LABEL)"
    if can_reach_docker; then
        RUST_CMD="cd $DOCKER_DIR && docker compose -f $OPENLEADR_COMPOSE build 2>&1 && docker compose -f $OPENLEADR_COMPOSE run --rm cargo-test 2>&1; RESULT=\$?; docker compose -f $OPENLEADR_COMPOSE down 2>&1; exit \$RESULT"
        if run_docker_cmd "$RUST_CMD"; then
            pass "openleadr-rs cargo tests"
        else
            fail "openleadr-rs cargo tests"
        fi
    else
        skip "openleadr-rs cargo tests (cannot reach $_DOCKER_LABEL)"
    fi
fi

# ── VEN Coverage (opt-in, GB-30) ────────────────────────────────────────────
# Never runs as part of the bare/no-flag "everything" invocation — see the
# --coverage usage note at the top of this file and docs/BACKLOG.md GB-30.

if $RUN_COVERAGE; then
    header "VEN Coverage (cargo-tarpaulin, docker: $_DOCKER_LABEL)"
    if can_reach_docker; then
        sync_host_tree
        echo "  Building and running instrumented coverage build (first run ~20 min; separate cache from the normal unit-test build)..."
        COV_CMD="cd $DOCKER_DIR && docker compose -f tests/docker-compose.ven-unit-test.yml build 2>&1 && docker compose -f tests/docker-compose.ven-unit-test.yml run --rm ven-coverage 2>&1; RESULT=\$?; docker compose -f tests/docker-compose.ven-unit-test.yml down 2>&1; exit \$RESULT"
        if run_docker_cmd "$COV_CMD"; then
            pass "VEN coverage report generated"
            echo "  Report: $DOCKER_DIR/coverage/ven/tarpaulin-report.html (+ .json) on $_DOCKER_LABEL"
        else
            fail "VEN coverage report generation"
        fi
    else
        skip "VEN coverage (cannot reach $_DOCKER_LABEL)"
    fi
fi

# ── 3. E2E Behave Tests ─────────────────────────────────────────────────────

if $RUN_E2E; then
    header "5. E2E Integration Tests (behave, docker: $_DOCKER_LABEL)"
    if can_reach_docker; then
        sync_host_tree

        echo "  Building and running test stack (this may take a few minutes)..."
        # Tear down before *and* after: an interrupted prior run (e.g. a dropped SSH
        # session mid-build) can leave test-ven-1/mosquitto still running, and `docker
        # compose run` reuses already-running dependencies rather than recreating them —
        # so a stale retained MQTT reading or cached measurement state can silently carry
        # into this run otherwise (see real_measurement_mqtt.feature flakiness).
        E2E_CMD="cd $DOCKER_DIR && docker compose -f $STACK_COMPOSE down -v 2>&1; docker compose -f $STACK_COMPOSE build 2>&1 && docker compose -f $STACK_COMPOSE run --rm test-runner 2>&1; RESULT=\$?; docker compose -f $STACK_COMPOSE down -v 2>&1; exit \$RESULT"
        if run_docker_cmd "$E2E_CMD"; then
            pass "E2E behave tests"
        else
            fail "E2E behave tests"
        fi
    else
        skip "E2E behave tests (cannot reach $_DOCKER_LABEL)"
    fi
fi

# ── 4. Resilience Tests ─────────────────────────────────────────────────────

if $RUN_RESILIENCE; then
    header "6. Resilience / Failure Recovery Tests (docker: $_DOCKER_LABEL)"
    if can_reach_docker; then
        echo "  Building and running resilience tests..."
        # Pre-run teardown: same interrupted-prior-run rationale as the E2E suite above.
        RES_CMD="cd $DOCKER_DIR && docker compose -f $STACK_COMPOSE down -v 2>&1; docker compose -f $STACK_COMPOSE build 2>&1 && docker compose -f $STACK_COMPOSE run --rm test-runner --tags=@resilience 2>&1; RESULT=\$?; docker compose -f $STACK_COMPOSE down -v 2>&1; exit \$RESULT"
        if run_docker_cmd "$RES_CMD"; then
            pass "Resilience tests"
        else
            fail "Resilience tests"
        fi
    else
        skip "Resilience tests (cannot reach $_DOCKER_LABEL)"
    fi
fi

# ── Summary ──────────────────────────────────────────────────────────────────

echo ""
echo -e "${BOLD}╔═══════════════════════════════════════════════════════════╗${NC}"
echo -e "${BOLD}║                    Test Summary                          ║${NC}"
echo -e "${BOLD}╠═══════════════════════════════════════════════════════════╣${NC}"
for r in "${RESULTS[@]}"; do
    echo -e "${BOLD}║${NC}  $r"
done
echo -e "${BOLD}╠═══════════════════════════════════════════════════════════╣${NC}"
echo -e "${BOLD}║${NC}  ${GREEN}$PASS_COUNT passed${NC}  ${RED}$FAIL_COUNT failed${NC}  ${YELLOW}$SKIP_COUNT skipped${NC}"
echo -e "${BOLD}╚═══════════════════════════════════════════════════════════╝${NC}"
echo ""

if [[ $FAIL_COUNT -gt 0 ]]; then
    exit 1
fi
