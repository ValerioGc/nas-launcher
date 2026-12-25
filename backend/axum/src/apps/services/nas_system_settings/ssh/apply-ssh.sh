#!/usr/bin/env bash
# Opens SSH to the local network for the user who installed the NAS, or closes it, as
# /var/lib/nas-os/ssh says. A missing or damaged request closes it. The server of Debian is never
# stopped, and open sessions stay open.
#
#   apply-ssh.sh boot      # the firewall only, before the network
#   apply-ssh.sh apply     # the server, its configuration and the firewall, after a change
#   apply-ssh.sh status    # writes how it stands for the launcher
#   apply-ssh.sh remove    # leaves SSH as Debian has it

set -euo pipefail

readonly REQUEST=${NAS_SSH_REQUEST:-/var/lib/nas-os/ssh}
readonly STATUS=${NAS_SSH_STATUS:-/run/nas-os-ssh/status}
readonly CONFIG=${NAS_SSH_CONFIG:-/etc/ssh/sshd_config.d/10-nas-os.conf}
readonly ADMIN=${NAS_ADMIN_FILE:-/var/lib/nas-os-configuration/admin}
readonly TOOLS=${NAS_TOOLS_RECORD:-/var/lib/nas-os-configuration/nas-tools}
readonly PRIVILEGE_DIR=${NAS_SSHD_RUN:-/run/sshd}
readonly TABLE=nas_ssh
export DEBIAN_FRONTEND=noninteractive
readonly LOCK_WAIT=(-o DPkg::Lock::Timeout=300)

failure=''

# The first argument is the code the launcher reads in the status.
fail() {
  failure=$1
  printf 'ssh not applied: %s\n' "$2" >&2
  exit 1
}

read_request() {
  local text=''
  wanted=off
  method=password
  text=$(head -c 64 -- "$REQUEST" 2>/dev/null) || text=''
  if [[ $text =~ ^(on|off)\ (password|keys)$ ]]; then
    wanted=${BASH_REMATCH[1]}
    method=${BASH_REMATCH[2]}
  else
    echo 'no valid request, SSH stays closed'
  fi
}

# The declaration before the delete makes the replacement work whether the table is there or not.
filter() {
  local source=''
  if [[ $1 == on ]]; then
    source='    ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 } accept
    ip6 saddr { fc00::/7, fe80::/10 } accept'
  fi
  nft -f - <<NFT || fail filter 'nft refused the rules'
table inet $TABLE
delete table inet $TABLE
table inet $TABLE {
  chain input {
    type filter hook input priority filter - 20; policy accept;
    iifname "lo" accept
    ct state established,related accept
$source
    tcp dport 22 drop
  }
}
NFT
}

port_state() {
  local tables rules
  tables=$(nft list tables 2>/dev/null) || {
    echo unknown
    return
  }
  if ! grep -qxF "table inet $TABLE" <<<"$tables"; then
    echo open
    return
  fi
  rules=$(nft list table inet "$TABLE" 2>/dev/null) || {
    echo unknown
    return
  }
  if grep -q saddr <<<"$rules"; then echo open; else echo closed; fi
}

is_admin() {
  local entry uid comment shell
  [[ $1 =~ ^[a-z_][a-z0-9_-]{0,31}$ && $1 != nas-os ]] || return 1
  entry=$(getent passwd "$1") || return 1
  IFS=: read -r _ _ uid _ comment _ shell <<<"$entry"
  ((uid >= 1000 && uid < 60000)) || return 1
  [[ $comment != 'nas-os terminal' && $shell != */nologin && $shell != */false ]]
}

# The user the wizard recorded, then the owner of the console tools on a NAS installed before it
# did, then the first user of Debian.
admin_user() {
  local name target
  if [[ -f $ADMIN ]] && IFS= read -r name <"$ADMIN" && is_admin "$name"; then
    echo "$name"
    return
  fi
  if [[ -f $TOOLS ]]; then
    while IFS= read -r target; do
      name=$(stat -c %U -- "$target" 2>/dev/null) || continue
      if is_admin "$name"; then
        echo "$name"
        return
      fi
    done <"$TOOLS"
  fi
  name=$(getent passwd 1000 | cut -d: -f1) || name=''
  if is_admin "$name"; then echo "$name"; fi
}

# The keys sshd would accept. It ignores a file that another user could change.
key_count() {
  local home file unsafe
  home=$(getent passwd "$1" | cut -d: -f6) || home=''
  file=$home/.ssh/authorized_keys
  if [[ -z $home || ! -f $file ]]; then
    echo 0
    return
  fi
  unsafe=$(find -L "$home" "$home/.ssh" "$file" -maxdepth 0 \
    \( -perm /022 -o ! -user "$1" ! -user root \) 2>/dev/null) || unsafe=unknown
  if [[ -n $unsafe ]]; then
    echo 0
    return
  fi
  { ssh-keygen -l -f "$file" 2>/dev/null || true; } | wc -l
}

is_installed() {
  [[ $(dpkg-query -W -f='${Status}' openssh-server 2>/dev/null) == 'install ok installed' ]]
}

server_state() {
  if ! is_installed; then
    echo missing
  elif systemctl is-active --quiet ssh.service || systemctl is-active --quiet ssh.socket; then
    echo active
  else
    echo stopped
  fi
}

write_status() {
  local name keys=0
  name=$(admin_user) || name=''
  if [[ -n $name ]]; then keys=$(key_count "$name") || keys=0; fi
  mkdir -p -- "${STATUS%/*}"
  printf 'port=%s\nserver=%s\nadmin=%s\nkeys=%s\nfailure=%s\n' \
    "$(port_state)" "$(server_state)" "$name" "$keys" "$failure" >"$STATUS.new"
  chmod 0644 -- "$STATUS.new"
  mv -f -- "$STATUS.new" "$STATUS"
}

# Kept apart from the packages of the NAS, so its removal leaves the server on the machine.
install_server() {
  if is_installed; then return; fi
  echo 'installing openssh-server'
  apt-get install -q -y --no-install-recommends "${LOCK_WAIT[@]}" -- openssh-server ||
    { apt-get update -q "${LOCK_WAIT[@]}" &&
      apt-get install -q -y --no-install-recommends "${LOCK_WAIT[@]}" -- openssh-server; } ||
    fail install 'openssh-server could not be installed'
}

# What sshd really uses, because an earlier file of the machine wins over the one written here.
is_effective() {
  local rules
  rules=$(sshd -T -C "user=$1,host=localhost,addr=127.0.0.1" 2>/dev/null) || return 1
  grep -qxF "passwordauthentication $2" <<<"$rules" &&
    grep -qxF 'kbdinteractiveauthentication no' <<<"$rules" &&
    grep -qxF 'permitrootlogin no' <<<"$rules" &&
    grep -qxF "allowusers $1" <<<"$rules"
}

put_back() {
  if [[ -f $1 ]]; then mv -f -- "$1" "$CONFIG"; else rm -f -- "$CONFIG"; fi
}

configure() {
  local name=$1 password=yes previous=${CONFIG%/*}/.nas-os.previous
  if [[ $method == keys ]]; then password=no; fi
  mkdir -p -- "${CONFIG%/*}"
  # sshd refuses even to check its configuration without this folder.
  [[ -d $PRIVILEGE_DIR ]] || mkdir -m 0755 -- "$PRIVILEGE_DIR"
  rm -f -- "$previous"
  if [[ -f $CONFIG ]]; then cp -p -- "$CONFIG" "$previous"; fi
  cat >"$CONFIG.new" <<CONF
# Written by nas-os at each change of the SSH access. Local settings belong in another file.
AllowUsers $name
PermitRootLogin no
MaxAuthTries 4
PubkeyAuthentication yes
PasswordAuthentication $password
KbdInteractiveAuthentication no
CONF
  chmod 0644 -- "$CONFIG.new"
  mv -f -- "$CONFIG.new" "$CONFIG"
  if ! sshd -t; then
    put_back "$previous"
    fail config 'sshd refuses the configuration, the previous one is back'
  fi
  if ! is_effective "$name" "$password"; then
    put_back "$previous"
    fail override 'another file of /etc/ssh overrides the configuration, the previous one is back'
  fi
  rm -f -- "$previous"
}

start_server() {
  if systemctl is-active --quiet ssh.socket; then
    systemctl try-reload-or-restart ssh.service || fail server 'the ssh service did not reload'
    return
  fi
  systemctl enable --quiet ssh.service || fail server 'the ssh service cannot be enabled'
  systemctl reload-or-restart ssh.service || fail server 'the ssh service did not start'
}

apply() {
  local name
  read_request
  if [[ $wanted == off ]]; then
    filter off
    echo 'SSH closed'
    return
  fi
  name=$(admin_user)
  [[ -n $name ]] || fail admin 'the user who installed the NAS is not known'
  if [[ $method == keys ]] && (($(key_count "$name") == 0)); then
    fail keys "$name has no valid key in authorized_keys"
  fi
  install_server
  configure "$name"
  start_server
  filter on
  echo "SSH open to the local network for $name"
}

remove() {
  local tables
  if command -v nft >/dev/null; then
    tables=$(nft list tables) || fail filter 'nftables cannot be read'
    if grep -qxF "table inet $TABLE" <<<"$tables"; then nft delete table inet "$TABLE"; fi
  fi
  if [[ -f $CONFIG ]]; then
    rm -f -- "$CONFIG"
    if command -v sshd >/dev/null && sshd -t; then
      systemctl try-reload-or-restart ssh.service || echo 'warning: the ssh service did not reload' >&2
    fi
  fi
  rm -rf -- "${STATUS%/*}"
}

case ${1:-} in
  boot)
    read_request
    filter "$wanted"
    echo "SSH $wanted"
    ;;
  apply)
    trap write_status EXIT
    apply
    ;;
  status) write_status ;;
  remove) remove ;;
  *)
    printf 'usage: apply-ssh.sh boot | apply | status | remove\n' >&2
    exit 2
    ;;
esac
