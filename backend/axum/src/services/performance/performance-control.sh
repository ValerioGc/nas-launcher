#!/usr/bin/env bash
# Turns the performance tracing and the watchdog of launcher and gateway on or off, on a request of
# the System Monitor through the launcher. Runs as root in nas-os-performance@<action>.service.
#
#   trace-on | trace-off        starts and enables, or stops and disables, nas-os-trace.service
#   watchdog-on | watchdog-off  adds or removes WatchdogSec= on launcher and gateway, from their
#                               next start
#
# From a console or over SSH the same script turns everything off:
#   sudo /usr/local/lib/nas-os/performance-control.sh trace-off
#   sudo /usr/local/lib/nas-os/performance-control.sh watchdog-off
set -euo pipefail

readonly SYSTEMD_DIR=${NAS_SYSTEMD_DIR:-/etc/systemd/system}
readonly TRACE_UNIT=nas-os-trace.service
readonly WATCHED=(nas-os.service nas-os-gateway.service)
readonly DROPIN=nas-os-watchdog.conf
# Two minutes without an answer, then systemd restarts the service.
readonly WATCHDOG_SEC=120

fail() {
  echo "$*" >&2
  exit 1
}

watchdog_on() {
  local unit
  for unit in "${WATCHED[@]}"; do
    install -d -m 0755 "$SYSTEMD_DIR/$unit.d"
    printf '%s\n' \
      '# Written by performance-control.sh, removed with its watchdog-off action.' \
      '[Service]' \
      "WatchdogSec=$WATCHDOG_SEC" >"$SYSTEMD_DIR/$unit.d/$DROPIN"
    chmod 0644 "$SYSTEMD_DIR/$unit.d/$DROPIN"
  done
  systemctl daemon-reload
  echo "watchdog configured, active from the next start of launcher and gateway"
}

watchdog_off() {
  local unit
  for unit in "${WATCHED[@]}"; do
    rm -f -- "$SYSTEMD_DIR/$unit.d/$DROPIN"
    rmdir --ignore-fail-on-non-empty -- "$SYSTEMD_DIR/$unit.d" 2>/dev/null || true
  done
  systemctl daemon-reload
  echo "watchdog removed, launcher and gateway are no longer watched from their next start"
}

[[ $# -eq 1 ]] || fail "usage: $0 trace-on|trace-off|watchdog-on|watchdog-off"
case $1 in
  trace-on)
    systemctl enable --now "$TRACE_UNIT"
    echo "performance tracing on"
    ;;
  trace-off)
    systemctl disable --now "$TRACE_UNIT"
    echo "performance tracing off"
    ;;
  watchdog-on) watchdog_on ;;
  watchdog-off) watchdog_off ;;
  *) fail "unknown action: $1" ;;
esac
