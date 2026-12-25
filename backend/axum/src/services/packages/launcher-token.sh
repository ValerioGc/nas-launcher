#!/usr/bin/env bash
# Stores the tokens of the private releases as encrypted systemd credentials. The shared one is
# typed or read from standard input, during the configuration or through nas-os-token.service.
#
#   --clear       removes the shared token
#   --apps        reads one change a line, "<app> <token>" to store, "<app>" to remove and
#                 "* <token>" for the shared token, through nas-os-app-tokens.service
#   --clear-apps  removes the tokens of every application, from a console or over SSH with
#                 sudo /usr/local/lib/nas-os/launcher-token.sh --clear-apps

set -euo pipefail
# Whatever this writes, the credential included, is for root alone from the start.
umask 077

readonly NAME=nas-os.launcher-token
readonly APP_PREFIX=nas-os.app-token.

readonly CREDSTORE=${NAS_CREDSTORE:-/etc/credstore.encrypted}
readonly SERVICE=nas-os

fail() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

a_token() {
  [[ -n $1 && $1 != *[[:space:]]* && ${#1} -le 512 ]]
}

encrypt() {
  install -d -m 0700 "$CREDSTORE"
  printf '%s' "$2" | systemd-creds encrypt --name="$1" - "$CREDSTORE/$1"
  chmod 0600 "$CREDSTORE/$1"
}

# Every change is checked first, so a wrong line leaves all the tokens as they were.
apply_apps() {
  local line name token
  local -a names=() tokens=()
  while IFS= read -r line || [[ -n $line ]]; do
    [[ -n $line ]] || continue
    name=${line%% *}
    token=''
    [[ $line == *' '* ]] && token=${line#* }
    if [[ $name == '*' ]]; then
      a_token "$token" || fail 'that does not look like a token'
    elif [[ $name =~ ^[A-Za-z0-9_-]{1,64}$ ]]; then
      [[ -z $token ]] || a_token "$token" || fail "the token of $name does not look like a token"
    else
      fail "not an application: $name"
    fi
    names+=("$name")
    tokens+=("$token")
  done
  ((${#names[@]} > 0)) || fail 'no token to change'
  local index
  for index in "${!names[@]}"; do
    name=${names[$index]}
    token=${tokens[$index]}
    if [[ $name == '*' ]]; then
      encrypt "$NAME" "$token"
      echo "shared token stored"
    elif [[ -n $token ]]; then
      encrypt "$APP_PREFIX$name" "$token"
      echo "token of $name stored"
    else
      rm -f "$CREDSTORE/$APP_PREFIX$name"
      echo "token of $name removed"
    fi
  done
}

[[ $EUID -eq 0 || -n ${NAS_CREDSTORE:-} ]] || fail "it has to run as root, with sudo $0"
command -v systemd-creds >/dev/null || fail 'systemd-creds is not available on this machine'

case ${1:-} in
  --clear)
    rm -f "$CREDSTORE/$NAME"
    echo "token removed"
    ;;
  --apps)
    apply_apps
    ;;
  --clear-apps)
    rm -f "$CREDSTORE/$APP_PREFIX"*
    echo "tokens of the applications removed"
    ;;
  '')
    token=''
    if [[ -t 0 ]]; then
      read -r -s -p 'Token for private releases: ' token
      echo
    else
      read -r token || true
    fi
    a_token "$token" || fail 'that does not look like a token'
    encrypt "$NAME" "$token"
    echo "token stored, encrypted, in $CREDSTORE/$NAME"
    ;;
  *)
    fail "unknown option: $1"
    ;;
esac

systemctl restart "$SERVICE" && echo "$SERVICE restarted"
