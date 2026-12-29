#!/usr/bin/env bash
# Installs, updates, turns on or off and removes the encryption engine nas-cipher.
# Runs as root through nas-os-cipher@<action>.service. The release comes from cipher-update.tar,
# verified by the launcher. The keys in /var/lib/private/nas-cipher are never touched, and the
# reason of a failure goes to /run/nas-os-cipher/status.
#
#   install-cipher.sh install | update | enable | disable | remove

set -uo pipefail

readonly ROOT=${NAS_CIPHER_ROOT:-}
readonly STATE=${NAS_STATE_DIR:-$ROOT/var/lib/nas-os}
readonly ARCHIVE=$STATE/cipher-update.tar
readonly STATUS=${NAS_CIPHER_STATUS:-/run/nas-os-cipher/status}
readonly BINARY=$ROOT/usr/local/bin/nas-cipher
readonly UNIT=$ROOT/etc/systemd/system/nas-cipher.service
readonly UNINSTALL=$ROOT/usr/local/lib/nas-cipher/uninstall.sh
readonly SERVICE=nas-cipher.service
readonly TRIES=${NAS_CIPHER_TRIES:-15}
readonly PAUSE=${NAS_CIPHER_PAUSE:-1}

action=${1:-}
installer=''
work=''

fail() {
  printf '%s\n' "$1" >"$STATUS"
  printf 'error: %s\n' "$1" >&2
  exit 1
}

# The unit of this script keeps the output, so its journal also holds the reason of the engine.
not_started() {
  journalctl --unit "$SERVICE" --lines 40 --no-pager --output=short-iso --quiet >&2
  fail "$1"
}

running() {
  local attempt
  for ((attempt = 0; attempt < TRIES; attempt++)); do
    systemctl is-active --quiet "$SERVICE" && return 0
    sleep "$PAUSE"
  done
  return 1
}

staged() {
  [[ -r $ARCHIVE ]] || fail "no release of the encryption engine is staged"
  install -d -m 0700 "$work/release"
  tar --extract --gzip --no-same-owner --file "$ARCHIVE" --directory "$work/release" ||
    fail "the release of the encryption engine cannot be extracted"
  installer=$work/release/packages/cipher_installation/install.sh
  [[ -f $installer ]] || fail "the release of the encryption engine has no installer"
}

restore() {
  install -m 0755 "$work/backup/nas-cipher" "$BINARY"
  [[ -f $work/backup/nas-cipher.service ]] && install -m 0644 "$work/backup/nas-cipher.service" "$UNIT"
  systemctl daemon-reload
  if $1; then
    systemctl restart "$SERVICE"
  fi
}

case $action in
  install | update)
    work=$(mktemp -d) || exit 1
    trap 'rm -rf -- "$work"; rm -f -- "$ARCHIVE"' EXIT
    ;;
  enable | disable | remove) ;;
  *)
    printf 'usage: %s install|update|enable|disable|remove\n' "$0" >&2
    exit 2
    ;;
esac

install -d -m 0755 "${STATUS%/*}"
rm -f -- "$STATUS"

case $action in
  install)
    staged
    if ! bash "$installer" --enable; then
      systemctl is-enabled --quiet "$SERVICE" && not_started "the encryption engine did not start"
      fail "the installer of the encryption engine stopped"
    fi
    running || not_started "the encryption engine did not start"
    ;;
  update)
    [[ -x $BINARY ]] || fail "the encryption engine is not installed"
    staged
    # An engine turned on that does not run is started too, the new version may be its repair.
    was_on=false
    { systemctl is-active --quiet "$SERVICE" || systemctl is-enabled --quiet "$SERVICE"; } && was_on=true
    install -d -m 0700 "$work/backup"
    cp -p -- "$BINARY" "$work/backup/nas-cipher" || fail "the installed engine cannot be backed up"
    [[ -f $UNIT ]] && cp -p -- "$UNIT" "$work/backup/nas-cipher.service"
    if ! bash "$installer"; then
      restore "$was_on"
      fail "the installer of the encryption engine stopped, the previous version is back"
    fi
    if $was_on && ! systemctl is-active --quiet "$SERVICE"; then
      systemctl restart "$SERVICE"
    fi
    if $was_on && ! running; then
      restore true
      not_started "the new version of the encryption engine did not start, the previous one is back"
    fi
    ;;
  enable)
    [[ -x $BINARY ]] || fail "the encryption engine is not installed"
    systemctl enable --now "$SERVICE" || not_started "the encryption engine did not start"
    running || not_started "the encryption engine did not start"
    ;;
  disable)
    systemctl disable --now "$SERVICE" || fail "the encryption engine cannot be turned off"
    ;;
  remove)
    [[ -x $UNINSTALL ]] || fail "the encryption engine is not installed"
    "$UNINSTALL" || fail "the removal of the encryption engine stopped"
    ;;
esac
printf 'done: %s\n' "$action"
