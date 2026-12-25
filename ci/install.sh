#!/usr/bin/env bash
# install.sh — install or update the CI runner on this machine (Node3), or check that it is installed.
#
# Run from a checkout of main on the CI host:
#   bash ci/install.sh           install or update (safe to run again)
#   bash ci/install.sh --check   change nothing; list every way this host differs from what the
#                                install would leave, exit 1 if it differs (ci/README.md "CI host")
# The install copies the runner and what it needs into /srv/ci/bin (so a ticket that changes these
# scripts is tested by the previous version), installs the systemd timers that start the runner
# every minute and the backup every night, warms the quick tier's unit-test image, and prepares the
# key the runner pushes to origin/main with.
#
# Layout:  /srv/ci/board/     tickets (board.sh)        /srv/ci/archive/   old tickets
#          /srv/ci/bin/ci/    a copy of the repository's ci/ (runner, board, locks/, audits/, web/)
#          /srv/ci/deploy_key push key (write access to this repository only)
#          ~/.ssh/ci_deploy_ed25519 + Host Node1/Node2 entries: the key deploy tickets ship with
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CI_ROOT="${CI_ROOT:-/srv/ci}"
CI_REPO="${CI_REPO:-/srv/docker/openadr_lab}"
SYSTEMD_DIR="${SYSTEMD_DIR:-/etc/systemd/system}"
GITHUB_REPO="${GITHUB_REPO:-git@github.com:TinkerPhu/OpenAdr-Lab.git}"
ME="$(id -un)"
NODE1_ADDR="${NODE1_ADDR:-192.168.1.103}"; NODE2_ADDR="${NODE2_ADDR:-192.168.1.104}"
DEPLOY_SSH_KEY="$HOME/.ssh/ci_deploy_ed25519"

# What an installed host has; the install writes these and --check compares against them.
UNITS="ci-runner.service ci-runner.timer ci-web.service ci-backup.service ci-backup.timer"
ENABLED_UNITS="ci-runner.timer ci-web.service ci-backup.timer"
# The checkout is sparse: a new top-level directory does not arrive on a pull unless listed.
SPARSE_DIRS="ci lab-forecast forecaster"
DEPLOY_HOSTS="Node1 $NODE1_ADDR
Node2 $NODE2_ADDR"
STATE_FILES="web.env runner.env deploy_key"

render_unit() { sed "s/@USER@/$ME/" "$ROOT/ci/systemd/$1"; }
push_ssh_command() { echo "ssh -i $CI_ROOT/deploy_key -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new"; }
lane_hosts() { sed -n 's/^CI_LANE_HOSTS=//p' "$CI_ROOT/runner.env" 2>/dev/null | tr -d '"'; }
# The requirements the venv lacks, one "Would install ..." line, or nothing.
venv_missing() { "$CI_ROOT/venv/bin/pip" install --dry-run -r "$ROOT/tests/requirements.txt" 2>/dev/null | grep '^Would install' || true; }

check_install() {
    local drift=0 u h addr d f
    differs() { echo "DIFFERS: $*"; drift=1; }
    diff -rq -x __pycache__ "$ROOT/ci" "$CI_ROOT/bin/ci" >/dev/null 2>&1 \
        || differs "$CI_ROOT/bin/ci is not this checkout's ci/ (diff -r -x __pycache__ $ROOT/ci $CI_ROOT/bin/ci)"
    for u in $UNITS; do
        cmp -s <(render_unit "$u") "$SYSTEMD_DIR/$u" || differs "$SYSTEMD_DIR/$u is not ci/systemd/$u"
    done
    for u in $ENABLED_UNITS; do
        systemctl is-enabled -q "$u" 2>/dev/null || differs "$u is not enabled"
        systemctl is-active -q "$u" 2>/dev/null || differs "$u is not active"
    done
    for f in $STATE_FILES; do [ -f "$CI_ROOT/$f" ] || differs "$CI_ROOT/$f is missing"; done
    if [ -x "$CI_ROOT/venv/bin/python3" ]; then
        f="$(venv_missing)"; [ -z "$f" ] || differs "the venv lacks tests/requirements.txt: $f"
    else
        differs "$CI_ROOT/venv has no python3"
    fi
    [ "$(git -C "$CI_REPO" config remote.origin.pushurl 2>/dev/null)" = "$GITHUB_REPO" ] \
        || differs "$CI_REPO pushes to '$(git -C "$CI_REPO" config remote.origin.pushurl 2>/dev/null)', not $GITHUB_REPO"
    [ "$(git -C "$CI_REPO" config core.sshCommand 2>/dev/null)" = "$(push_ssh_command)" ] \
        || differs "$CI_REPO does not push with $CI_ROOT/deploy_key (core.sshCommand)"
    for d in $SPARSE_DIRS; do
        git -C "$CI_REPO" sparse-checkout list 2>/dev/null | grep -qx "$d" || differs "$CI_REPO does not check out $d/ (sparse checkout)"
    done
    [ -f "$DEPLOY_SSH_KEY" ] || differs "$DEPLOY_SSH_KEY is missing"
    while read -r h addr; do
        grep -q "^Host $h\$" "$HOME/.ssh/config" 2>/dev/null || differs "~/.ssh/config has no 'Host $h' ($addr)"
    done <<<"$DEPLOY_HOSTS"
    for h in $(lane_hosts); do
        ssh -o BatchMode=yes -o ConnectTimeout=8 "$h" true 2>/dev/null || differs "lane host $h does not answer over ssh as $ME"
    done
    if [ "$drift" -eq 0 ]; then echo "check: this host is installed as ci/install.sh leaves it"; else return 1; fi
}

if [ "${1:-}" = --check ]; then check_install; exit $?; fi
[ $# -eq 0 ] || { echo "usage: bash ci/install.sh [--check]" >&2; exit 2; }

sudo install -d -o "$ME" -g "$(id -gn)" "$CI_ROOT" "$CI_ROOT/board" "$CI_ROOT/archive" "$CI_ROOT/bin"
# The installed tree mirrors the repository's ci/ directory (runner.sh finds locks/ beside itself).
# Written to a sibling and swapped in, so a runner or board started meanwhile sees a whole tree.
rm -rf "$CI_ROOT/bin/ci.new" && mkdir -p "$CI_ROOT/bin/ci.new"
cp -r "$ROOT/ci/." "$CI_ROOT/bin/ci.new/"
find "$CI_ROOT/bin/ci.new" -name __pycache__ -prune -exec rm -rf {} +
# A leftover ci.old that cannot be removed (root-owned from an install run under sudo) would make the
# next mv put the new tree INSIDE the old one: stop instead.
rm -rf "$CI_ROOT/bin/ci.old"
[ ! -e "$CI_ROOT/bin/ci.old" ] || { echo "install: cannot remove $CI_ROOT/bin/ci.old (owned by root? run install.sh as $ME, not with sudo)" >&2; exit 1; }
[ ! -d "$CI_ROOT/bin/ci" ] || mv "$CI_ROOT/bin/ci" "$CI_ROOT/bin/ci.old"
mv "$CI_ROOT/bin/ci.new" "$CI_ROOT/bin/ci"

for unit in $UNITS; do
    render_unit "$unit" | sudo tee "$SYSTEMD_DIR/$unit" >/dev/null
    sudo chmod 0644 "$SYSTEMD_DIR/$unit"
done
# The board's clear buttons need a token; generated once, kept in a root-readable-by-us file.
if [ ! -f "$CI_ROOT/web.env" ]; then
    ( umask 077; printf 'CI_WEB_TOKEN=%s\n' "$(head -c 24 /dev/urandom | base64 | tr -d '/+=')" > "$CI_ROOT/web.env" )
    echo "board token written to $CI_ROOT/web.env (ssh in and read it once to use the clear buttons)"
fi
# Lanes (ci/lanes.sh): the full tier also runs on these hosts when no session holds them; the backup
# target (ci/backup.sh). Written once, never overwritten; with both empty the runner uses this host
# alone and the backup copies nothing.
if [ ! -f "$CI_ROOT/runner.env" ]; then
    printf '%s\n' '# How this host is named in tickets and lanes (its ssh alias elsewhere).' '#CI_HOME_NAME=Node3' \
        '# Extra hosts for the full tier, in priority order; each needs passwordless ssh as this user.' \
        '#CI_LANE_HOSTS="Node2 Node1"' \
        '# Where ci-backup.timer mirrors this folder every night (rsync destination; see ci/backup.sh).' \
        '#CI_BACKUP_TARGET=Node2:ci-backup/Node3' > "$CI_ROOT/runner.env"
fi
for h in $(lane_hosts); do
    ssh -o BatchMode=yes -o ConnectTimeout=8 "$h" true 2>/dev/null || echo "WARNING: lane host $h does not answer over ssh as $ME: the runner will skip it"
done
sudo systemctl daemon-reload
# shellcheck disable=SC2086
sudo systemctl enable --now $ENABLED_UNITS
sudo systemctl restart ci-web.service

# The step-definition audit dry-runs behave, which the host's python does not have.
[ -x "$CI_ROOT/venv/bin/python3" ] || python3 -m venv "$CI_ROOT/venv"
"$CI_ROOT/venv/bin/pip" install -q -r "$ROOT/tests/requirements.txt"

# The runner pushes only to origin/main, with a key that has write access to this repository
# alone. Fetching stays on the public https URL.
if [ ! -f "$CI_ROOT/deploy_key" ]; then
    ssh-keygen -q -t ed25519 -N "" -C "node3-ci-runner" -f "$CI_ROOT/deploy_key"
fi
# shellcheck disable=SC2086
git -C "$CI_REPO" sparse-checkout add $SPARSE_DIRS 2>/dev/null || true
git -C "$CI_REPO" config remote.origin.pushurl "$GITHUB_REPO"
git -C "$CI_REPO" config core.sshCommand "$(push_ssh_command)"
# Deploy tickets (ci/deploy.sh) ship images to the production hosts over ssh. The runner
# user gets its own key and an ssh alias per target; the key is never in the repository.
mkdir -p "$HOME/.ssh" && chmod 700 "$HOME/.ssh"
[ -f "$DEPLOY_SSH_KEY" ] || ssh-keygen -q -t ed25519 -N "" -C "node3-ci-deploy" -f "$DEPLOY_SSH_KEY"
while read -r h addr; do
    grep -q "^Host $h\$" "$HOME/.ssh/config" 2>/dev/null || cat >> "$HOME/.ssh/config" <<EOCONF
Host $h
  HostName $addr
  User $ME
  IdentityFile $DEPLOY_SSH_KEY
  IdentitiesOnly yes
  StrictHostKeyChecking accept-new
EOCONF
done <<<"$DEPLOY_HOSTS"
chmod 600 "$HOME/.ssh/config"

# The unit-test image carries cargo-audit, which compiles for a while on a Pi: pay for it here
# instead of inside the first ticket.
(cd "$CI_REPO" && docker compose -f tests/docker-compose.ven-unit-test.yml build ven-unit-test)

echo
echo "installed. Register this public key as a write-enabled deploy key of the repository"
echo "(GitHub: Settings > Deploy keys > Allow write access) if it is not registered yet:"
cat "$CI_ROOT/deploy_key.pub"
echo
echo "For deploy tickets, add this key to ~/.ssh/authorized_keys of $ME on Node1 and Node2"
echo "(ssh-copy-id -i $DEPLOY_SSH_KEY.pub Node1) if it is not there yet:"
cat "$DEPLOY_SSH_KEY.pub"
echo
bash "$ROOT/ci/install.sh" --check || echo "WARNING: the host still differs from the install (see above)"
