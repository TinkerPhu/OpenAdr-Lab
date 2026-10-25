#!/usr/bin/env bash
# prepare.sh — make the ssh folder of the CI container on the CI host (run by install.sh --container).
#
#   CI_ROOT=/srv/ci bash ci/container/prepare.sh --host-addr 192.168.1.106 --user pi [--deploy-key ~/.ssh/ci_deploy_ed25519]
#
# Writes $CI_ROOT/ssh (mounted as ~/.ssh in the container): a dedicated key that talks to the host's
# Docker and nothing else, the ssh config (Host dockerhost, and Node1/Node2 for deploy tickets), and a
# copy of the deploy key. Prints the one line to add to the host user's ~/.ssh/authorized_keys: it
# forces `docker system dial-stdio` (what DOCKER_HOST=ssh:// runs), so the key gives no shell and no
# forwarding. Safe to run again: existing keys are kept, the config is rewritten.
set -euo pipefail

CI_ROOT="${CI_ROOT:-/srv/ci}"
NODE1_ADDR="${NODE1_ADDR:-192.168.1.103}"
NODE2_ADDR="${NODE2_ADDR:-192.168.1.104}"
host_addr="" user="" deploy_key=""
while [ $# -gt 0 ]; do
    case "$1" in
        --host-addr) host_addr="$2"; shift 2 ;;
        --user) user="$2"; shift 2 ;;
        --deploy-key) deploy_key="$2"; shift 2 ;;
        *) echo "prepare.sh: unknown argument $1" >&2; exit 2 ;;
    esac
done
[ -n "$host_addr" ] && [ -n "$user" ] || { echo "usage: prepare.sh --host-addr ADDR --user USER [--deploy-key FILE]" >&2; exit 2; }

ssh_dir="$CI_ROOT/ssh"
mkdir -p "$ssh_dir" "$CI_ROOT/state"   # state/: the runner heartbeat, made here so docker does not create it as root
chmod 700 "$ssh_dir"

[ -f "$ssh_dir/docker_ed25519" ] || ssh-keygen -q -t ed25519 -N "" -C "ci-container-docker" -f "$ssh_dir/docker_ed25519"
if [ -n "$deploy_key" ] && [ ! -f "$ssh_dir/ci_deploy_ed25519" ]; then
    install -m 600 "$deploy_key" "$ssh_dir/ci_deploy_ed25519"
    [ ! -f "$deploy_key.pub" ] || install -m 644 "$deploy_key.pub" "$ssh_dir/ci_deploy_ed25519.pub"
fi

cat > "$ssh_dir/config" <<CONF
# Written by ci/container/prepare.sh; edit that script, not this file.
Host dockerhost
  HostName $host_addr
  User $user
  IdentityFile ~/.ssh/docker_ed25519
  IdentitiesOnly yes
  StrictHostKeyChecking accept-new
  ControlMaster auto
  ControlPath /tmp/ssh-%C
  ControlPersist 10m
  ServerAliveInterval 30

Host Node1
  HostName $NODE1_ADDR
  User $user
  IdentityFile ~/.ssh/ci_deploy_ed25519
  IdentitiesOnly yes
  StrictHostKeyChecking accept-new

Host Node2
  HostName $NODE2_ADDR
  User $user
  IdentityFile ~/.ssh/ci_deploy_ed25519
  IdentitiesOnly yes
  StrictHostKeyChecking accept-new
CONF
touch "$ssh_dir/known_hosts"
chmod 600 "$ssh_dir/config" "$ssh_dir/known_hosts" "$ssh_dir/docker_ed25519"

echo "ssh folder ready: $ssh_dir"
echo "Add this line to ~$user/.ssh/authorized_keys on $host_addr (the key may only talk to Docker):"
echo "command=\"docker system dial-stdio\",no-pty,no-port-forwarding,no-agent-forwarding,no-X11-forwarding $(cat "$ssh_dir/docker_ed25519.pub")"
