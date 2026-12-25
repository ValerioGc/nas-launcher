#!/usr/bin/env bash
# Configures the installed launcher through the same helpers the launcher starts.
#
#   sudo ./install.sh              # asks for the shared token, without showing it
#   sudo ./install.sh --clear      # removes it
#   printf '%s' "$TOKEN" | sudo ./install.sh --user <name>
#
# It stays on the NAS as /usr/local/lib/nas-os/configure.sh.

set -euo pipefail

readonly HELPER=${NAS_TOKEN_HELPER:-/usr/local/lib/nas-os/launcher-token.sh}
readonly TERMINAL_HELPER=${NAS_TERMINAL_HELPER:-/usr/local/lib/nas-os/terminal-user.sh}
readonly STORAGE_UNIT=nas-os-storage.service

fail() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

if [[ ! -x $HELPER ]]; then
  fail "$HELPER is missing, install the launcher first (ui_installation)"
fi

[[ ${1:-} == --user ]] || exec "$HELPER" "$@"

name=${2:-}
(($# == 2)) || fail 'usage: install.sh --user <name>, with the token on the input'
[[ -x $TERMINAL_HELPER ]] || fail "$TERMINAL_HELPER is missing, install the launcher first"

token=$(cat)
if [[ -n $token ]]; then
  printf '%s' "$token" | "$HELPER"
else
  echo 'no token, the private repositories stay unreachable until one is given'
fi
token=''

printf '%s' "$name" | "$TERMINAL_HELPER"

systemctl start "$STORAGE_UNIT" || fail "$STORAGE_UNIT did not complete (journalctl -u $STORAGE_UNIT)"
echo 'data volumes reconciled'
