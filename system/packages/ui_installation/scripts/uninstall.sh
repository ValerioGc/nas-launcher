#!/usr/bin/env bash
# Removes the launcher. The database in /var/lib/nas-os stays unless --purge asks for it, after a
# confirmation that --yes skips.
#
#   sudo scripts/uninstall.sh [--purge [--yes]]

set -euo pipefail

readonly SERVICE_USER=nas-os
readonly SERVICE_NAME=nas-os
readonly STATE_DIR=/var/lib/nas-os
readonly RESTORE=${NAS_CONFIGURATION_HELPER:-/usr/local/lib/nas-wizard/packages/os_configuration/scripts/uninstall.sh}
terminal_user=$(sed -n 's/^User=//p' /etc/systemd/system/nas-os-terminal@.service.d/user.conf 2>/dev/null | tail -n 1) || terminal_user=''
purge=false
confirmed=false
for argument in "$@"; do
  case $argument in
    --purge) purge=true ;;
    --yes) confirmed=true ;;
    *) printf 'error: unknown option %s\n' "$argument" >&2 && exit 2 ;;
  esac
done

say() {
  step=$1
  printf '\n== %s\n' "$1"
}
fail() {
  printf 'error: %s\n' "$1" >&2
  exit 1
}

[[ $EUID -eq 0 ]] || fail "it has to run as root, with sudo $0 $*"
[[ -x $RESTORE ]] || fail 'the system restoration helper is missing'
"$RESTORE" --check

stop_unit() {
  local unit=$1 load
  shift
  load=$(systemctl show "$unit" --property=LoadState --value)
  if [[ $load != not-found ]]; then systemctl "$@" "$unit"; fi
}

# Every step can be repeated, so a removal that stopped halfway is finished by running it again.
step='the start'
trap 'status=$?; ((status == 0)) || printf "error: the removal stopped at \"%s\", run it again to finish\n" "$step" >&2' EXIT

say "Service"
load=$(systemctl show "$SERVICE_NAME.service" --property=LoadState --value)
if [[ $load != not-found ]]; then
  systemctl disable --now "$SERVICE_NAME.service"
  rm -f /etc/systemd/system/nas-os.service
  systemctl daemon-reload
  echo "   stopped, disabled and unit removed"
else
  echo "   it was not installed"
fi

stop_unit nas-os-hostname.service stop
"$RESTORE" --restore-hostname
rm -f /etc/systemd/system/nas-os-hostname.service /usr/local/lib/nas-os/apply-hostname.sh
# The removal asked from the interface may be running, so its unit is never stopped.
rm -f /etc/systemd/system/nas-os-reset.service /etc/systemd/system/nas-os-removal.service /usr/local/lib/nas-os/factory-reset.sh

say "Applications"
stop_unit nas-os-storage.timer disable --now
stop_unit nas-os-storage.service stop
stop_unit nas-os-storage-access.service stop
stop_unit nas-os-storage-crypt.socket disable --now
rm -f /etc/systemd/system/nas-os-storage-crypt.socket '/etc/systemd/system/nas-os-storage-crypt@.service'
for key in /etc/credstore.encrypted/nas-os.luks-*; do
  [[ -f $key ]] && echo "   automatic key kept: $key"
done
rm -f /etc/systemd/system/nas-os-storage.service /etc/systemd/system/nas-os-storage-initialize.service /etc/systemd/system/nas-os-storage-rename.service /etc/systemd/system/nas-os-storage-eject.service /etc/systemd/system/nas-os-storage-smart.service \
  /etc/systemd/system/nas-os-storage-access.service \
  /etc/systemd/system/nas-os-storage.timer \
  /etc/udev/rules.d/90-nas-os-storage.rules
udevadm control --reload >/dev/null 2>&1 || true
listing=$(systemctl list-units --all --plain --no-legend 'nas-app@*.service' \
  'nas-os-terminal@*.service' 'nas-os-app-grants@*.service')
mapfile -t instances < <(printf '%s\n' "$listing" | awk 'NF { print $1 }')
if [[ ${#instances[@]} -gt 0 ]]; then
  systemctl stop "${instances[@]}"
  echo "   ${#instances[@]} applications stopped"
else
  echo "   no application was running"
fi
rm -f '/etc/systemd/system/nas-app@.service' /usr/local/lib/nas-os/run-app.sh
rm -rf /etc/systemd/system/nas-app@?*.service.d
rm -f '/etc/systemd/system/nas-os-app-grants@.service' /usr/local/lib/nas-os/apply-app-grants.sh
rm -f '/etc/systemd/system/nas-os-app-packages@.service' /usr/local/lib/nas-os/app-packages.sh
echo "   template and runner removed (the packages stay in /var/lib/nas-os/apps)"
rm -f '/etc/systemd/system/nas-os-process@.service' /usr/local/lib/nas-os/act-on-process.sh

stop_unit nas-os-antivirus-lifecycle.service disable --now
stop_unit nas-os-antivirus.service stop
if grep -qsxF clamav-freshclam /var/lib/nas-os/app-packages/*; then
  stop_unit clamav-freshclam.service disable --now
fi
rm -f /etc/systemd/system/nas-os-antivirus-lifecycle.service /etc/systemd/system/nas-os-antivirus.service /etc/polkit-1/rules.d/57-nas-os-antivirus.rules
rm -f /etc/systemd/system/clamav-freshclam.service.d/nas-os-firewall.conf
rmdir /etc/systemd/system/clamav-freshclam.service.d 2>/dev/null || true

say "Shared folders"
stop_unit nas-os-smb-shares.service stop
nft flush set inet nas_base nas_shares >/dev/null 2>&1 || true
if head -n 1 /etc/samba/smb.conf 2>/dev/null | grep -qF '# Written by apply-smb-shares.sh'; then
  stop_unit smbd.service disable --now
  stop_unit nmbd.service disable --now
  if [[ -f /etc/samba/smb.conf.nas-os-original ]]; then
    mv -f /etc/samba/smb.conf.nas-os-original /etc/samba/smb.conf
  fi
fi
rm -f /etc/systemd/system/nas-os-smb-shares.service /usr/local/lib/nas-os/apply-smb-shares.sh
echo "   no folder shared any more"

say "Sync ports"
stop_unit nas-os-sync-ports.service stop
stop_unit nas-os-discovery.service stop
nft flush set inet nas_base nas_sync >/dev/null 2>&1 || true
rm -f /etc/systemd/system/nas-os-sync-ports.service /usr/local/lib/nas-os/apply-sync-ports.sh
rm -f /etc/polkit-1/rules.d/62-nas-os-sync-ports.rules
rm -f /etc/systemd/system/nas-os-discovery.service /usr/local/lib/nas-os/apply-discovery.sh
rm -f /etc/polkit-1/rules.d/63-nas-os-discovery.rules
echo "   closed and removed"

say "SSH access"
stop_unit nas-os-ssh.service disable
if [[ -x /usr/local/lib/nas-os/apply-ssh.sh ]]; then
  /usr/local/lib/nas-os/apply-ssh.sh remove || fail 'the filter of port 22 could not be removed'
fi
rm -f /etc/systemd/system/nas-os-ssh.service '/etc/systemd/system/nas-os-ssh@.service'
rm -f /usr/local/lib/nas-os/apply-ssh.sh /etc/polkit-1/rules.d/66-nas-os-ssh.rules
echo "   SSH works again as Debian has it"

say "Cleanup"
stop_unit nas-os-cleanup.service stop
rm -f /etc/systemd/system/nas-os-cleanup.service /etc/polkit-1/rules.d/59-nas-os-cleanup.rules
echo "   removed"

say "Encryption engine"
rm -f '/etc/systemd/system/nas-os-cipher@.service' /etc/polkit-1/rules.d/61-nas-os-cipher.rules
rm -rf /run/nas-os-cipher
rm -f /run/nas-os-cipher.lock
echo "   actions of the launcher removed, the engine has its own removal in /usr/local/lib/nas-cipher"

say "Performance tracing"
stop_unit nas-os-trace.service disable --now
rm -f /etc/systemd/system/nas-os-trace.service '/etc/systemd/system/nas-os-performance@.service'
rm -f /usr/local/lib/nas-os/performance-control.sh /etc/polkit-1/rules.d/64-nas-os-performance.rules
for unit in nas-os.service nas-os-gateway.service; do
  rm -f "/etc/systemd/system/$unit.d/nas-os-watchdog.conf"
  rmdir "/etc/systemd/system/$unit.d" 2>/dev/null || true
done
rm -f /run/nas-os-performance.lock
echo "   tracing off, watchdog of launcher and gateway removed"

say "System packages"
rm -f '/etc/systemd/system/nas-os-apt@.service' /usr/local/lib/nas-os/apt-updates.sh
echo "   removed"

say "Terminal"
stop_unit nas-os-terminal.socket disable --now
rm -f /run/nas-os-terminal.sock
rm -rf '/etc/systemd/system/nas-os-terminal@.service.d'
rm -f /etc/systemd/system/nas-os-terminal.socket '/etc/systemd/system/nas-os-terminal@.service' \
  /etc/systemd/system/nas-os-terminal-user.service /usr/local/lib/nas-os/terminal-user.sh
echo "   units removed (the user of the terminal and its home stay)"

say "Allowed addresses"
if command -v nft >/dev/null; then
  tables=$(nft list tables) || fail 'cannot inspect nftables rules'
  if grep -qxF 'table inet nas_launcher' <<<"$tables"; then
    nft delete table inet nas_launcher
    echo "   nftables filter removed"
  fi
elif [[ -f /etc/systemd/system/nas-os-firewall.service ]]; then
  fail 'nft is missing, so the removal of the access filter cannot be verified'
fi
stop_unit nas-os-firewall.service stop
rm -f /etc/systemd/system/nas-os-firewall.service \
  /usr/local/lib/nas-os/apply-access-rules.sh

say "Update helper"
stop_unit nas-os-update.service stop
stop_unit nas-os-update-verify.service disable --now
rm -f /etc/systemd/system/nas-os-update.service \
  /etc/systemd/system/nas-os-update-verify.service \
  /usr/local/lib/nas-os/install-launcher-update.sh
rm -rf /var/lib/nas-os/update-verify /var/lib/nas-os/update-staging
echo "   removed"

say "Token helper"
rm -f /etc/systemd/system/nas-os-token.service /etc/systemd/system/nas-os-app-tokens.service
rm -f /usr/local/lib/nas-os/launcher-token.sh
echo "   removed"

say "Wake alarm"
rm -f /etc/systemd/system/nas-os-wake.service /usr/local/lib/nas-os/wake-alarm.sh
rmdir /usr/local/lib/nas-os 2>/dev/null || true
systemctl daemon-reload
if [[ -r /sys/class/rtc/rtc0/wakealarm && -s /sys/class/rtc/rtc0/wakealarm ]]; then
  echo "   unit removed. Careful, there is still an alarm set in the clock"
  echo "   clear it with   echo 0 | sudo tee /sys/class/rtc/rtc0/wakealarm"
else
  echo "   unit removed"
fi

say "Permissions"
rm -f /etc/polkit-1/rules.d/10-nas-os-power.rules
rm -f /etc/polkit-1/rules.d/20-nas-os-network.rules
rm -f /etc/polkit-1/rules.d/30-nas-os-firewall.rules
rm -f /etc/polkit-1/rules.d/40-nas-os-update.rules
rm -f /etc/polkit-1/rules.d/50-nas-os-apps.rules /etc/polkit-1/rules.d/55-nas-os-app-grants.rules
rm -f /etc/polkit-1/rules.d/56-nas-os-app-packages.rules
rm -f /etc/polkit-1/rules.d/58-nas-os-smb-shares.rules
rm -f /etc/polkit-1/rules.d/60-nas-os-apt.rules
rm -f /etc/polkit-1/rules.d/65-nas-os-processes.rules
rm -f /etc/polkit-1/rules.d/70-nas-os-token.rules
rm -f /etc/polkit-1/rules.d/80-nas-os-terminal.rules
rm -f /etc/polkit-1/rules.d/90-nas-os-storage.rules
rm -f /etc/polkit-1/rules.d/95-nas-os-hostname.rules
rm -f /etc/polkit-1/rules.d/75-nas-os-reset.rules
load=$(systemctl show polkit.service --property=LoadState --value)
if [[ $load != not-found ]]; then systemctl try-restart polkit.service; fi
echo "   polkit rules removed"

say "Binary"
rm -f /usr/local/bin/nas-os-axum /usr/local/bin/nas-os-axum.previous
rm -rf /usr/local/share/nas-os
rm -rf /usr/local/lib/nas-os
echo "   binary, interface and tools removed"

if $purge; then
  say "Data and user"
  printf '   About to delete %s, %s, the data of the applications and the user %s.\n' \
    "$STATE_DIR" /etc/nas-os "$SERVICE_USER"
  if $confirmed; then
    answer=delete
  else
    read -r -p "   Type 'delete' to confirm: " answer
  fi
  if [[ $answer == delete ]]; then
    rm -rf "$STATE_DIR" /etc/nas-os /var/lib/nas-app /var/lib/private/nas-app
    rm -rf /var/lib/nas-os-antivirus /var/log/nas-os /run/nas-os
    rm -f /run/nas-os-antivirus.lock /run/nas-os-cleanup.lock
    "$RESTORE" --remove-app-packages
    if [[ $terminal_user =~ ^[a-z_][a-z0-9_-]{0,31}$ ]]; then
      "$RESTORE" --remove-terminal-user "$terminal_user"
    fi
    existed=$("$RESTORE" --user-existed "$SERVICE_USER")
    if [[ $existed == no ]] && id -u "$SERVICE_USER" >/dev/null 2>&1; then userdel "$SERVICE_USER"; fi
    if getent group nas-os-crypt >/dev/null; then groupdel nas-os-crypt; fi
    rm -f /etc/credstore.encrypted/nas-os.smb-* /etc/credstore.encrypted/nas-os.cloud-* /etc/credstore.encrypted/nas-os.app-token.*
    echo "   data and user removed"
  else
    echo "   cancelled, data and user stay"
  fi
else
  say "Data"
  echo "   $STATE_DIR stays where it is, sudo $0 --purge removes it"
fi

printf '\nDone.\n'
