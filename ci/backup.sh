#!/usr/bin/env bash
# backup.sh — mirror the CI host's state to another machine (run nightly by ci-backup.timer).
#
# What: CI_ROOT (/srv/ci: board, archive, runner.env, web.env, public keys) without what install.sh
# rebuilds from the repository (bin/, venv/), the runner's lock and the private push key: a rebuilt
# host makes a new key and registers it (ci/README.md "Rebuilding the CI host").
# Where: CI_BACKUP_TARGET in /srv/ci/runner.env, an rsync destination: "Node2:ci-backup/Node3"
# (a path relative to that user's home) or a local directory. Unset: nothing is copied, and the run
# says so, because a fresh clone needs no second host.
# A mirror, not a history: a ticket moved from board/ to archive/ moves in the copy too, so a
# restored board does not bring finished tickets back.
set -euo pipefail
CI_ROOT="${CI_ROOT:-/srv/ci}"
TARGET="${CI_BACKUP_TARGET:-}"
[ -n "$TARGET" ] || { echo "backup: CI_BACKUP_TARGET is not set in $CI_ROOT/runner.env; nothing copied"; exit 0; }

# The paths under CI_ROOT that are not copied, as rsync patterns anchored at CI_ROOT.
backup_excludes() { printf '%s\n' /bin/ /venv/ /runner.lock /deploy_key; }

if [[ "$TARGET" == *:* ]]; then
    ssh -o BatchMode=yes -o ConnectTimeout=15 "${TARGET%%:*}" mkdir -p "${TARGET#*:}"
else
    mkdir -p "$TARGET"
fi
rsync -a --delete --delete-excluded --exclude-from=<(backup_excludes) "$CI_ROOT/" "$TARGET/"
echo "backup: $CI_ROOT mirrored to $TARGET"
