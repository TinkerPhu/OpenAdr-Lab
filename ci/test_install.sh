#!/usr/bin/env bash
# Does `ci/install.sh --check` see every way a CI host differs from an install, and does
# ci/backup.sh mirror what a rebuild needs and nothing it must not copy?
#
# Builds a fake installed host in a temp folder (CI_ROOT, CI_REPO, SYSTEMD_DIR and HOME pointed
# there, systemctl and the venv's pip stubbed), checks it, then breaks one part at a time.
#
# Usage:  bash ci/test_install.sh
set -uo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

FAILS=0
check() { # $1=name  $2=expected  $3=actual
    if [ "$2" = "$3" ]; then echo "  ok    $1"
    else echo "  FAIL  $1 (got '$3', want '$2')"; FAILS=$((FAILS + 1)); fi
}

export CI_ROOT="$TMP/srv/ci" CI_REPO="$TMP/repo" SYSTEMD_DIR="$TMP/systemd" HOME="$TMP/home"
export GITHUB_REPO="git@example.invalid:lab.git"
ME="$(id -un)"
# systemctl: every unit is enabled and active unless it is listed in $TMP/stopped.
mkdir -p "$TMP/bin"
cat > "$TMP/bin/systemctl" <<'EOF'
#!/usr/bin/env bash
unit="${*: -1}"; ! grep -qx "$unit" "$STUB_STOPPED" 2>/dev/null
EOF
chmod +x "$TMP/bin/systemctl"; export PATH="$TMP/bin:$PATH" STUB_STOPPED="$TMP/stopped"

install_fake_host() {
    rm -rf "$CI_ROOT" "$CI_REPO" "$SYSTEMD_DIR" "$HOME" "$TMP/stopped"
    mkdir -p "$CI_ROOT/bin" "$CI_ROOT/board/t1" "$CI_ROOT/archive/t0" "$CI_ROOT/venv/bin" "$SYSTEMD_DIR" "$HOME/.ssh"
    cp -r "$SCRIPT_DIR" "$CI_ROOT/bin/ci"
    find "$CI_ROOT/bin/ci" -name __pycache__ -prune -exec rm -rf {} +
    for u in ci-runner.service ci-runner.timer ci-web.service ci-backup.service ci-backup.timer; do
        sed "s/@USER@/$ME/" "$SCRIPT_DIR/systemd/$u" > "$SYSTEMD_DIR/$u"
    done
    for f in web.env runner.env deploy_key deploy_key.pub runner.lock board/t1/status archive/t0/status; do echo x > "$CI_ROOT/$f"; done
    printf '#!/bin/sh\nexit 0\n' > "$CI_ROOT/venv/bin/python3"
    printf '#!/bin/sh\n[ -f "$STUB_MISSING" ] && cat "$STUB_MISSING"\nexit 0\n' > "$CI_ROOT/venv/bin/pip"
    chmod +x "$CI_ROOT/venv/bin/"*
    git init -q "$CI_REPO" && git -C "$CI_REPO" -c user.email=t@t.invalid -c user.name=t commit -q --allow-empty -m base
    git -C "$CI_REPO" sparse-checkout set ci lab-forecast forecaster
    git -C "$CI_REPO" config remote.origin.pushurl "$GITHUB_REPO"
    git -C "$CI_REPO" config core.sshCommand "ssh -i $CI_ROOT/deploy_key -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new"
    echo key > "$HOME/.ssh/ci_deploy_ed25519"
    printf 'Host Node1\n  HostName a\nHost Node2\n  HostName b\n' > "$HOME/.ssh/config"
}
run_check() { bash "$SCRIPT_DIR/install.sh" --check > "$TMP/out" 2>&1; echo $?; }
says() { grep -c -- "$1" "$TMP/out"; }

echo "install.sh --check"
install_fake_host
check "an installed host passes"                 "0" "$(run_check)"
check "and says so"                              "1" "$(says 'installed as ci/install.sh leaves it')"

install_fake_host; rm "$SYSTEMD_DIR/ci-backup.timer"
check "a missing unit fails the check"           "1" "$(run_check)"
check "and is named"                             "1" "$(says 'ci-backup.timer is not ci/systemd/ci-backup.timer')"

install_fake_host; echo "# edited" >> "$SYSTEMD_DIR/ci-runner.service"
check "a hand-edited unit is found"              "1" "$(run_check)"

install_fake_host; echo ci-backup.timer > "$TMP/stopped"
run_check >/dev/null
check "a timer not enabled is named"             "1" "$(says 'ci-backup.timer is not enabled')"

install_fake_host; echo changed >> "$CI_ROOT/bin/ci/runner.sh"
check "an installed runner unlike the checkout fails" "1" "$(run_check)"

install_fake_host; git -C "$CI_REPO" sparse-checkout set ci
run_check >/dev/null
check "a folder left out of the sparse checkout is named" "1" "$(says 'does not check out forecaster/')"

install_fake_host; echo "Would install behave-1.3.3" > "$TMP/missing"; export STUB_MISSING="$TMP/missing"
run_check >/dev/null
check "a venv lacking a requirement is named"    "1" "$(says 'venv lacks tests/requirements.txt: Would install behave')"
unset STUB_MISSING

install_fake_host; printf 'Host Node1\n' > "$HOME/.ssh/config"; rm "$CI_ROOT/web.env"
check "every difference is listed, not only the first" "2" "$(run_check >/dev/null; grep -c '^DIFFERS' "$TMP/out")"

echo "backup.sh"
install_fake_host
check "without a target nothing is copied and the run succeeds" "0" "$(CI_BACKUP_TARGET='' bash "$SCRIPT_DIR/backup.sh" >/dev/null 2>&1; echo $?)"
CI_BACKUP_TARGET="$TMP/backup" bash "$SCRIPT_DIR/backup.sh" >/dev/null
check "the board is copied"                      "x" "$(cat "$TMP/backup/board/t1/status" 2>/dev/null)"
check "the archive is copied"                    "x" "$(cat "$TMP/backup/archive/t0/status" 2>/dev/null)"
check "the settings are copied"                  "x" "$(cat "$TMP/backup/runner.env" 2>/dev/null)"
check "the public push key is copied"            "x" "$(cat "$TMP/backup/deploy_key.pub" 2>/dev/null)"
check "the private push key is not"              "no" "$([ -e "$TMP/backup/deploy_key" ] && echo yes || echo no)"
check "the installed runner is not"              "no" "$([ -e "$TMP/backup/bin" ] && echo yes || echo no)"
check "the venv is not"                          "no" "$([ -e "$TMP/backup/venv" ] && echo yes || echo no)"
check "the runner's lock is not"                 "no" "$([ -e "$TMP/backup/runner.lock" ] && echo yes || echo no)"
mv "$CI_ROOT/board/t1" "$CI_ROOT/archive/t1"
CI_BACKUP_TARGET="$TMP/backup" bash "$SCRIPT_DIR/backup.sh" >/dev/null
check "a ticket moved to the archive moves in the copy" "no archive" \
    "$([ -e "$TMP/backup/board/t1" ] && echo board || echo no) $([ -e "$TMP/backup/archive/t1" ] && echo archive || echo none)"

[ "$FAILS" -eq 0 ] && echo "all passed" || { echo "$FAILS failed"; exit 1; }
