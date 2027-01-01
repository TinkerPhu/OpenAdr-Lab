#!/usr/bin/env bash
# Does the runner (ci/runner.sh) turn a change into the right suites, flags and result.md block?
#
# Sources the runner as a library (RUNNER_NO_MAIN=1) and drives select_suites, suite_flags and
# write_result against a throwaway git repository standing in for the CI checkout.
#
# Usage:  bash ci/test_runner.sh
set -uo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
export CI_ROOT="$TMP/ci" CI_REPO="$TMP/repo" BOARD_DIR="$TMP/board" RUNNER_NO_MAIN=1
mkdir -p "$BOARD_DIR"
# shellcheck source=runner.sh
source "$SCRIPT_DIR/runner.sh"
set +e

FAILS=0
check() { # $1=name  $2=expected  $3=actual
    if [ "$2" = "$3" ]; then echo "  ok    $1"
    else echo "  FAIL  $1 (got '$3', want '$2')"; FAILS=$((FAILS + 1)); fi
}

git init -q "$CI_REPO" && cd "$CI_REPO" || exit 1
git config user.email t@t.invalid && git config user.name t
mkdir -p VEN/src VEN/ui docs
echo a > VEN/src/a.rs && echo a > VEN/ui/a.tsx && echo a > docs/a.md
git add -A && git commit -qm base && git update-ref refs/remotes/origin/main HEAD

# change_on <path> - a commit on top of origin/main touching one path; sets TESTED_SHA
change_on() {
    git checkout -q --detach origin/main
    mkdir -p "$(dirname "$1")" && echo "$RANDOM" >> "$1"
    git add -A && git commit -qm change
    TESTED_SHA="$(git rev-parse HEAD)"
}

echo "select_suites"
TIERS=quick,full
change_on VEN/ui/a.tsx; select_suites
check "UI only runs its unit tier and e2e" "e2e ui" "$SUITES_RUN"
check "UI only skips the rest"            "cargo resilience rust-vtn" "$SUITES_SKIPPED"
check "UI only leaves nothing unrun"      "" "$SUITES_UNRUN"
change_on package-lock.json; select_suites
check "the npm workspace runs the UI tiers" "e2e ui" "$SUITES_RUN"
change_on docs/a.md; select_suites
check "docs run no suite"                 "" "$SUITES_RUN"
check "docs skip every suite"             "cargo ui e2e resilience rust-vtn" "$SUITES_SKIPPED"
change_on VEN/src/a.rs; select_suites
check "VEN source skips the UI tier and the openleadr-rs tests" "ui rust-vtn" "$SUITES_SKIPPED"
TIERS=quick
change_on VEN/src/a.rs; select_suites
check "tiers quick: e2e and resilience stay unrun" "e2e resilience" "$SUITES_UNRUN"
check "the deciding path is listed"       "VEN/src/a.rs -> cargo e2e resilience" "$CHANGED_WHY"
change_on VEN/ui/a.tsx; select_suites
check "tiers quick: the UI unit tier runs, e2e stays unrun" "e2e" "$SUITES_UNRUN"
TIERS=quick,full; ALL_SUITES=yes
git checkout -q --detach origin/main; TESTED_SHA="$(git rev-parse HEAD)"; select_suites
check "all suites: a ticket equal to main runs every suite" "cargo ui e2e resilience rust-vtn" "$SUITES_RUN"
check "all suites: nothing is skipped"     "" "$SUITES_SKIPPED"
check "all suites: the reason is named"    "(all suites requested)" "$CHANGED_WHY"
ALL_SUITES=""

echo "suite_flags"
check "rust-vtn is --rust"                "--rust" "$(suite_flags 'rust-vtn')"
check "e2e and resilience keep their name" "--e2e --resilience" "$(suite_flags 'cargo e2e resilience' | tr '\n' ' ' | sed 's/ $//')"
check "cargo alone has no full-tier flag" "" "$(suite_flags 'cargo')"
check "ui has no full-tier flag"          "" "$(suite_flags 'ui')"

echo "result.md"
TICKET_DIR="$BOARD_DIR/t"; mkdir -p "$TICKET_DIR"
BRANCH=fix/x SHA=aaaa KIND=merge TIERS=quick,full VERDICT=merged NOTE="" TESTED_SHA=bbbb STEPS=("cargo test|0|5")
TIERS=quick,full; change_on VEN/ui/a.tsx; select_suites
write_result t
check "result.md lists the suites run"    "1" "$(grep -c '^- run: e2e ui$' "$TICKET_DIR/result.md")"
check "result.md lists the suites skipped" "1" "$(grep -c '^- skipped: cargo resilience rust-vtn$' "$TICKET_DIR/result.md")"
check "result.md names the deciding path" "1" "$(grep -c 'VEN/ui/a.tsx -> ui e2e' "$TICKET_DIR/result.md")"

echo "supersede_queued"
# A queued ticket whose commit a newer queued ticket contains, and which that ticket would land too,
# is not run. The CI checkout's origin is a bare repository the branches are pushed to.
git init -q --bare "$TMP/origin.git" && git -C "$CI_REPO" remote add origin "$TMP/origin.git"
git checkout -q --detach origin/main
echo 1 >> VEN/src/a.rs && git commit -qam tiles && TILES="$(git rev-parse HEAD)"
echo 2 >> VEN/src/a.rs && git commit -qam stacked && STACKED="$(git rev-parse HEAD)"
git checkout -q --detach origin/main
echo 3 >> docs/a.md && git commit -qam other && OTHER="$(git rev-parse HEAD)"
git push -q origin "$TILES:refs/heads/tiles" "$STACKED:refs/heads/stacked" "$OTHER:refs/heads/other"
fresh_board() { rm -rf "$BOARD_DIR" && mkdir -p "$BOARD_DIR"; }
ticket() { # <name> <branch> <sha> [KEY=value...]
    local n="$1" b="$2" s="$3"; shift 3
    board_create "$n" SESSION_ID=s BRANCH="$b" SHA="$s" "$@" >/dev/null
}
fresh_board
ticket 20270101T1000Z_a_tiles tiles "$TILES"
ticket 20270101T1100Z_a_other other "$OTHER"
ticket 20270101T1200Z_a_stacked stacked "$STACKED"
supersede_queued >/dev/null 2>&1
check "a ticket the newer one contains is superseded" "superseded" "$(board_status 20270101T1000Z_a_tiles)"
check "its result names the ticket that lands it" "1" "$(grep -c "superseded by: 20270101T1200Z_a_stacked" "$BOARD_DIR/20270101T1000Z_a_tiles/result.md")"
check "an unrelated branch stays queued"          "queued" "$(board_status 20270101T1100Z_a_other)"
check "the newest stays queued"                   "queued" "$(board_status 20270101T1200Z_a_stacked)"
check "the runner then picks the unrelated one"   "20270101T1100Z_a_other" "$(board_next_queued)"
fresh_board
ticket 20270101T1000Z_a_stacked stacked "$STACKED"
ticket 20270101T1100Z_a_tiles tiles "$TILES"
supersede_queued >/dev/null 2>&1
check "an older ticket containing the newer one stays" "queued" "$(board_status 20270101T1000Z_a_stacked)"
fresh_board
ticket 20270101T1000Z_a_other other "$OTHER"
ticket 20270101T1100Z_a_other other "$TILES"
supersede_queued >/dev/null 2>&1
check "a re-push of the same branch replaces it"  "superseded" "$(board_status 20270101T1000Z_a_other)"
fresh_board
ticket 20270101T1000Z_a_tiles tiles "$TILES"
ticket 20270101T1100Z_a_stacked stacked "$STACKED" KIND=check TIERS=quick
supersede_queued >/dev/null 2>&1
check "a check ticket does not replace a merge"   "queued" "$(board_status 20270101T1000Z_a_tiles)"
fresh_board
ticket 20270101T1000Z_a_tiles tiles "$TILES" KIND=check TIERS=quick
ticket 20270101T1100Z_a_stacked stacked "$STACKED"
supersede_queued >/dev/null 2>&1
check "a merge ticket with more tiers replaces a check" "superseded" "$(board_status 20270101T1000Z_a_tiles)"
fresh_board
ticket 20270101T1000Z_a_tiles tiles "$TILES" ALL_SUITES=yes
ticket 20270101T1100Z_a_stacked stacked "$STACKED"
supersede_queued >/dev/null 2>&1
check "all suites asked for is not replaced by fewer" "queued" "$(board_status 20270101T1000Z_a_tiles)"
fresh_board
ticket 20270101T1000Z_a_main main "$TILES" KIND=deploy
ticket 20270101T1100Z_a_main main "$STACKED" KIND=deploy
supersede_queued >/dev/null 2>&1
check "a deploy ticket is never superseded"       "queued" "$(board_status 20270101T1000Z_a_main)"
fresh_board
ticket 20270101T1000Z_a_tiles tiles "$TILES"
board_set_status 20270101T1000Z_a_tiles running
ticket 20270101T1100Z_a_stacked stacked "$STACKED"
supersede_queued >/dev/null 2>&1
check "a running ticket is left alone"            "running" "$(board_status 20270101T1000Z_a_tiles)"
check "superseded is a finished status"           "yes" "$(case " $BOARD_FINISHED " in *" superseded "*) echo yes ;; *) echo no ;; esac)"
fresh_board

echo "main"
# One queued ticket that finishes (merged): the run ended normally, so the timer's service must not
# be marked failed. Before the fix the loop's last test (`queued && break`) made main exit 1.
main_exit_after() { # $1 = the status the processed ticket ends with
    (
        QUEUE="$TMP/queue"; echo t1 > "$QUEUE"
        board_running() { :; }
        board_next_queued() { head -n1 "$QUEUE"; sed -i 1d "$QUEUE"; }
        process_ticket() { :; }
        board_status() { echo "$END_STATUS"; }
        END_STATUS="$1" main
    ) >/dev/null 2>&1
    echo $?
}
mkdir -p "$CI_ROOT"
check "a run whose ticket merged exits 0"        "0" "$(main_exit_after merged)"
check "a run whose ticket went red exits 0"      "0" "$(main_exit_after red)"
check "a run that requeues a ticket exits 0"     "0" "$(main_exit_after queued)"

[ "$FAILS" -eq 0 ] && echo "all passed" || { echo "$FAILS failed"; exit 1; }
