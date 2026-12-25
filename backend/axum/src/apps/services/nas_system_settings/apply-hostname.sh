#!/usr/bin/env bash
# Applies the NAS name as the static hostname, after checking the request again. The reason of a
# failure goes to hostname.error.
# Runs as root through nas-os-hostname.service.

set -euo pipefail

readonly state=${NAS_STATE_DIR:-/var/lib/nas-os}
readonly hosts=${NAS_HOSTS_FILE:-/etc/hosts}
readonly request=$state/hostname
readonly error=$state/hostname.error
readonly rollback=${NAS_CONFIGURATION_HELPER:-/usr/local/lib/nas-wizard/packages/os_configuration/scripts/uninstall.sh}
rm -f "$error"
temporary=$(mktemp)
diagnostic=$(mktemp)
previous_hosts=$(mktemp)
finish() {
  local status=$?
  if ((status != 0)); then
    chmod 0644 "$diagnostic"
    mv -fT -- "$diagnostic" "$error"
  else
    rm -f -- "$diagnostic"
  fi
  rm -f -- "$temporary" "$previous_hosts"
  exit "$status"
}
trap finish EXIT

name=$(<"$request") || name=''
if [[ ! $name =~ ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$ ]]; then
  printf '%s\n' 'invalid NAS hostname' >"$diagnostic"
  exit 1
fi

[[ -x $rollback ]] || { printf '%s\n' 'system restoration helper is missing' >"$diagnostic"; exit 1; }
"$rollback" --check 2>"$diagnostic" || exit 1

# Keeps the local name resolvable without changing the other host entries.
cp -- "$hosts" "$previous_hosts"
awk -v name="$name" '
  $1 == "127.0.1.1" {
    if (!written) print "127.0.1.1\t" name;
    written = 1;
    next;
  }
  { print }
  END { if (!written) print "127.0.1.1\t" name }
' "$hosts" >"$temporary"
previous=$(hostname)
if ! hostnamectl --static --transient hostname "$name" 2>"$diagnostic"; then
  exit 1
fi
if ! cat "$temporary" >"$hosts" 2>"$diagnostic"; then
  cat "$previous_hosts" >"$hosts" || true
  hostnamectl --static --transient hostname "$previous" || true
  exit 1
fi

# Queued, so the request completes before the gateway renews its certificate.
systemctl try-restart --no-block nas-os-gateway.service || true
# avahi-daemon reads the hostname only when it starts. try-restart leaves it alone when it is off.
systemctl try-restart --no-block avahi-daemon.service || true
