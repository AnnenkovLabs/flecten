#!/usr/bin/env bash
# Installs the Flecten server on a Debian or Ubuntu machine with systemd (x64 or arm64).
#   curl -fsSL https://github.com/AnnenkovLabs/flecten/releases/download/v<version>/server.sh | sudo bash
# Options: --domain <name>  --version <x.y.z>  --update  --uninstall [--purge]
set -euo pipefail

REPOSITORY="AnnenkovLabs/flecten"
PREFIX="/opt/flecten"
PROFILE="/var/lib/flecten"
CONFIG="/etc/flecten"
SERVICE_USER="flecten"
PROXY_USER="flecten-proxy"
PROXY_DATA="/var/lib/flecten-proxy"
PORT=4318
# Caddy is pinned: its release is checked against the SHA-512 of the official checksum file.
CADDY_VERSION="2.11.9"
CADDY_SHA512_AMD64="0e85544340290a16ce4bfb76fe7d65e9de1bf3a6e67f5ccfff30b30d27ea4c73e078077b7bf3e58ae60b6b12e44327705287059c775bca5782e8ee85ea7edd75"
CADDY_SHA512_ARM64="9e5e76d7888542924de2c25353ae87c5f77e2a22c5b1198633cae13688922282e05383d142599205c88d8d80eee5e967d291214d7abce4835329a191b20dd6e0"

DOMAIN=""
VERSION=""
MODE="install"
PURGE=0

fail() { echo "flecten: $*" >&2; exit 1; }
say() { echo "flecten: $*"; }
# Every download: https only, TLS 1.2 or newer, bounded in time.
fetch() { curl -fsSL --proto '=https' --tlsv1.2 --retry 3 --max-time 600 "$@"; }

while [ $# -gt 0 ]; do
  case "$1" in
    --domain) [ $# -ge 2 ] || fail "--domain needs a name"; DOMAIN="$2"; shift 2 ;;
    --version) [ $# -ge 2 ] || fail "--version needs a number"; VERSION="$2"; shift 2 ;;
    --update) MODE="update"; shift ;;
    --uninstall) MODE="uninstall"; shift ;;
    --purge) PURGE=1; shift ;;
    *) fail "unknown option: $1" ;;
  esac
done
[ "$PURGE" -eq 0 ] || [ "$MODE" = "uninstall" ] || fail "--purge only goes with --uninstall"
# What is written into the Caddyfile, the unit files and URLs must be a plain name and number.
[ -z "$DOMAIN" ] || [[ "$DOMAIN" =~ ^[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?$ ]] || fail "--domain must be a host name"
[ -z "$VERSION" ] || [[ "$VERSION" =~ ^[0-9][0-9A-Za-z.+-]*$ ]] || fail "--version must look like 1.2.3"

[ "$(id -u)" -eq 0 ] || fail "run as root, for example: curl -fsSL <url> | sudo bash"
[ "$(uname -s)" = "Linux" ] || fail "Linux only"
command -v systemctl >/dev/null || fail "systemd is required"

uninstall() {
  systemctl disable --now flecten-caddy.service flectend.service 2>/dev/null || true
  rm -f /etc/systemd/system/flectend.service /etc/systemd/system/flecten-caddy.service
  systemctl daemon-reload
  if [ -e /etc/apparmor.d/flecten-bwrap ]; then
    apparmor_parser -R /etc/apparmor.d/flecten-bwrap || true
    rm -f /etc/apparmor.d/flecten-bwrap
  fi
  rm -rf "$PREFIX" "$CONFIG"
  if [ "$PURGE" -eq 1 ]; then
    rm -rf "$PROFILE" "$PROXY_DATA"
    userdel "$SERVICE_USER" 2>/dev/null || true
    userdel "$PROXY_USER" 2>/dev/null || true
    say "removed, including $PROFILE"
  else
    say "removed. $PROFILE is kept with your lines and projects; add --purge to delete it."
  fi
}

if [ "$MODE" = "uninstall" ]; then uninstall; exit 0; fi

case "$(uname -m)" in
  x86_64 | amd64) ARCH="x64"; CADDY_ARCH="amd64"; CADDY_SHA512="$CADDY_SHA512_AMD64" ;;
  aarch64 | arm64) ARCH="arm64"; CADDY_ARCH="arm64"; CADDY_SHA512="$CADDY_SHA512_ARM64" ;;
  *) fail "unsupported architecture: $(uname -m)" ;;
esac

if [ "$MODE" = "update" ] && [ ! -f /etc/systemd/system/flectend.service ]; then
  fail "Flecten is not installed here; run without --update"
fi

for tool in curl tar sha256sum sha512sum git runuser; do
  command -v "$tool" >/dev/null || fail "$tool is required (apt-get install -y $tool)"
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

if [ -z "$VERSION" ]; then
  # Newest release, pre-releases included: Flecten is in Beta.
  fetch -o "$WORK/releases.json" "https://api.github.com/repos/$REPOSITORY/releases?per_page=1"
  VERSION="$(grep -m1 '"tag_name"' "$WORK/releases.json" | sed 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/')"
  [[ "$VERSION" =~ ^[0-9][0-9A-Za-z.+-]*$ ]] || fail "could not find the latest release"
fi
BASE="https://github.com/$REPOSITORY/releases/download/v$VERSION"
TARBALL="flecten-server-$VERSION-linux-$ARCH.tar.gz"

say "downloading $TARBALL"
fetch -o "$WORK/$TARBALL" "$BASE/$TARBALL"
fetch -o "$WORK/SHA256SUMS.txt" "$BASE/SHA256SUMS.txt"
EXPECTED="$(awk -v name="$TARBALL" '$2 == name || $2 == "*" name { print $1 }' "$WORK/SHA256SUMS.txt")"
[ -n "$EXPECTED" ] || fail "$TARBALL is not listed in SHA256SUMS.txt"
ACTUAL="$(sha256sum "$WORK/$TARBALL" | awk '{ print $1 }')"
[ "$EXPECTED" = "$ACTUAL" ] || fail "checksum mismatch for $TARBALL"

mkdir -p "$WORK/unpacked"
tar -xzf "$WORK/$TARBALL" --no-same-owner -C "$WORK/unpacked"
[ -x "$WORK/unpacked/flecten-agent" ] || fail "the archive has no flecten-agent"

if ! id "$SERVICE_USER" >/dev/null 2>&1; then
  useradd --system --user-group --no-create-home --home-dir "$PROFILE" --shell /usr/sbin/nologin "$SERVICE_USER"
fi
mkdir -p "$PROFILE" "$PREFIX" "$CONFIG"
chown "$SERVICE_USER":"$SERVICE_USER" "$PROFILE"
chmod 700 "$PROFILE"
chmod 755 "$PREFIX" "$CONFIG"

# A running binary cannot be written to, so each file is replaced, not overwritten.
rm -rf "$PREFIX/ui" "$PREFIX/install"
cp -a --remove-destination "$WORK/unpacked/." "$PREFIX/"
chown -R root:root "$PREFIX"
chmod -R go-w "$PREFIX"

# Every agent command runs inside bubblewrap; without it the server would run them unprotected.
if ! command -v bwrap >/dev/null || ! command -v git >/dev/null; then
  command -v apt-get >/dev/null || fail "bubblewrap and git are required"
  say "installing bubblewrap and git"
  apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq bubblewrap git
fi
# Ubuntu 23.10 and newer refuse user namespaces to programs without an AppArmor profile.
if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)" = "1" ] && [ ! -e /etc/apparmor.d/bwrap-userns-restrict ]; then
  cat >/etc/apparmor.d/flecten-bwrap <<APPARMOR
abi <abi/4.0>,
include <tunables/global>
profile flecten-bwrap $(command -v bwrap) flags=(unconfined) {
  userns,
}
APPARMOR
  apparmor_parser -r /etc/apparmor.d/flecten-bwrap
fi
runuser -u "$SERVICE_USER" -- bwrap --ro-bind / / --dev /dev --proc /proc --unshare-user --unshare-pid --unshare-net /bin/true ||
  fail "bubblewrap cannot create a sandbox on this machine, so agent commands would run unprotected"

run_agent() { runuser -u "$SERVICE_USER" -- env HOME="$PROFILE" "$PREFIX/flecten-agent" "$@"; }

if [ "$MODE" = "update" ]; then
  say "restarting the daemon"
  run_agent host restart --profile "$PROFILE" || systemctl restart flectend.service
  say "updated to $VERSION"
  exit 0
fi

# Caddy answers on 443 with a certificate it gets by itself.
if [ "$("$PREFIX/caddy" version 2>/dev/null | awk '{ print $1 }')" != "v$CADDY_VERSION" ]; then
  say "downloading Caddy $CADDY_VERSION"
  CADDY_FILE="caddy_${CADDY_VERSION}_linux_${CADDY_ARCH}.tar.gz"
  fetch -o "$WORK/$CADDY_FILE" "https://github.com/caddyserver/caddy/releases/download/v$CADDY_VERSION/$CADDY_FILE"
  [ "$(sha512sum "$WORK/$CADDY_FILE" | awk '{ print $1 }')" = "$CADDY_SHA512" ] || fail "checksum mismatch for $CADDY_FILE"
  mkdir -p "$WORK/caddy"
  tar -xzf "$WORK/$CADDY_FILE" --no-same-owner -C "$WORK/caddy" caddy
  install -m 0755 "$WORK/caddy/caddy" "$PREFIX/caddy"
fi
if ! id "$PROXY_USER" >/dev/null 2>&1; then
  useradd --system --user-group --no-create-home --home-dir "$PROXY_DATA" --shell /usr/sbin/nologin "$PROXY_USER"
fi
mkdir -p "$PROXY_DATA"
chown "$PROXY_USER":"$PROXY_USER" "$PROXY_DATA"
chmod 700 "$PROXY_DATA"

if [ -z "$DOMAIN" ]; then
  ADDRESS="$(fetch -4 --max-time 20 https://api.ipify.org || true)"
  [[ "$ADDRESS" =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]] || fail "could not find this machine's public address; pass --domain"
  DOMAIN="$(echo "$ADDRESS" | tr . -).sslip.io"
fi

# The admin interface of Caddy would let any local user reconfigure the proxy.
cat >"$CONFIG/Caddyfile" <<CADDYFILE
{
	admin off
}

$DOMAIN {
	reverse_proxy 127.0.0.1:$PORT
}
CADDYFILE
chmod 644 "$CONFIG/Caddyfile"

cat >/etc/systemd/system/flectend.service <<UNIT
[Unit]
Description=Flecten server
After=network-online.target
Wants=network-online.target

[Service]
User=$SERVICE_USER
Environment=HOME=$PROFILE
Environment=FLECTEN_UI_DIR=$PREFIX/ui/dist
Environment=FLECTEN_SERVER_URL=https://$DOMAIN
ExecStart=$PREFIX/flecten-agent host start --server --profile $PROFILE
Restart=always
RestartSec=2
# ProtectKernelTunables and RestrictSUIDSGID would stop bubblewrap, the sandbox of every agent command.
NoNewPrivileges=true
PrivateTmp=true
PrivateDevices=true
ProtectSystem=strict
ReadWritePaths=$PROFILE
ProtectHome=true
ProtectKernelModules=true
ProtectControlGroups=true
LockPersonality=true
CapabilityBoundingSet=
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
UMask=0077

[Install]
WantedBy=multi-user.target
UNIT

cat >/etc/systemd/system/flecten-caddy.service <<UNIT
[Unit]
Description=Flecten server HTTPS front
After=network-online.target flectend.service
Wants=network-online.target

[Service]
User=$PROXY_USER
Environment=XDG_DATA_HOME=$PROXY_DATA
Environment=XDG_CONFIG_HOME=$PROXY_DATA
ExecStart=$PREFIX/caddy run --config $CONFIG/Caddyfile --adapter caddyfile
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
Restart=always
RestartSec=2
NoNewPrivileges=true
PrivateTmp=true
PrivateDevices=true
ProtectSystem=strict
ReadWritePaths=$PROXY_DATA
ProtectHome=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictSUIDSGID=true
LockPersonality=true
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6
UMask=0077

[Install]
WantedBy=multi-user.target
UNIT

chmod 644 /etc/systemd/system/flectend.service /etc/systemd/system/flecten-caddy.service
systemctl daemon-reload
systemctl enable flectend.service flecten-caddy.service
# Run again on an installed server, this picks up the new files without cutting off running work.
if systemctl is-active --quiet flectend.service; then
  run_agent host restart --profile "$PROFILE" || systemctl restart flectend.service
else
  systemctl start flectend.service
fi
systemctl restart flecten-caddy.service

say "waiting for the daemon"
CODE=""
for _ in $(seq 1 30); do
  if CODE="$(run_agent host remote pair --profile "$PROFILE" 2>/dev/null)" && [ -n "$CODE" ]; then break; fi
  CODE=""
  sleep 1
done
[ -n "$CODE" ] || fail "the daemon did not start; see: journalctl -u flectend"

echo
echo "Flecten server $VERSION is running."
echo "Address:      https://$DOMAIN"
echo "Pairing code: $(echo "$CODE" | head -n 1)"
echo
echo "In Flecten on your computer, choose Server, then paste the address and the code."
echo "The code works once and expires soon. To get a new one:"
echo "  sudo -u $SERVICE_USER $PREFIX/flecten-agent host remote pair --profile $PROFILE"
echo "To update later, run the same command again with --update."
