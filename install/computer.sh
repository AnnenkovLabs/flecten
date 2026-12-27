#!/bin/sh
# Read whole before it runs: a cut connection starts nothing, and no command below can eat the rest of it.
{
exec 3>&1 1>&2 </dev/null
umask 077

step() { printf 'flecten step %s\n' "$1" >&3; }
fail() { printf 'flecten fail %s\n' "$1" >&3; exit 1; }

wanted=$1
install=$2
pair=$3
root=$HOME/.local/share/flecten
own=$root/agent
system=$(uname -s)

step checking
case "$system" in
  Linux) appdata=${XDG_CONFIG_HOME:-"$HOME/.config"} ;;
  Darwin) appdata=$HOME/Library/Application\ Support ;;
  *) appdata= ;;
esac
profile=$HOME/.flecten
if [ -n "$appdata" ]; then
  for name in Flecten liquid-harness "Liquid Harness"; do
    [ -d "$appdata/$name" ] || continue
    if [ -f "$appdata/$name/projects.json" ]; then profile=$appdata/$name; fi
    break
  done
fi

agent=
for candidate in "$own/flecten-agent" "$profile/runtime/flecten-agent" \
  /opt/Flecten/resources/flecten-agent /opt/flecten/resources/flecten-agent \
  /Applications/Flecten.app/Contents/Resources/flecten-agent \
  "$HOME/Applications/Flecten.app/Contents/Resources/flecten-agent"; do
  [ -f "$candidate" ] && [ -x "$candidate" ] || continue
  agent=$candidate
  break
done

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -q -fsSL --proto '=https' --proto-redir '=https' --tlsv1.2 --max-time 500 -o "$2" "$1"
    return
  fi
  # Wget's HTTPS-only option applies to recursive links, so validate each redirect before following it.
  url=$1
  for hop in 1 2 3 4 5; do
    case "$url" in https://*) ;; *) return 1 ;; esac
    if wget --no-config --no-hsts --max-redirect=0 --timeout=20 --tries=1 \
      --server-response -O "$2" "$url" 2>"$stage/wget.log"; then
      return 0
    fi
    url=$(awk '
      $1 == "HTTP/1.1" || $1 == "HTTP/1.0" {
        redirect = ($2 == 301 || $2 == 302 || $2 == 303 || $2 == 307 || $2 == 308)
      }
      redirect && tolower($1) == "location:" && NF == 2 { print $2; exit }
    ' "$stage/wget.log")
  done
  return 1
}

cleanup() {
  if [ -d "$backup" ] && [ ! -e "$own" ]; then mv "$backup" "$own" || return; fi
  rm -rf "$stage" "$backup"
}

if [ -z "$agent" ] || {
  [ "$install" = 1 ] && [ "$agent" = "$own/flecten-agent" ] &&
    [ "$(cat "$own/version" 2>/dev/null)" != "$wanted" ]
}; then
  [ "$install" = 1 ] || fail ssh_missing
  step installing
  [ "$system" = Linux ] || fail ssh_unsupported
  case "$(uname -m)" in
    x86_64) arch=x64 ;;
    aarch64) arch=arm64 ;;
    *) fail ssh_unsupported ;;
  esac
  command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 || fail ssh_install
  command -v tar >/dev/null 2>&1 && command -v sha256sum >/dev/null 2>&1 || fail ssh_install
  case "$wanted" in
    [!0-9]*|*[!0-9A-Za-z.+-]*|'') fail ssh_install ;;
  esac

  stage=$root/agent.new.$$
  backup=$root/agent.old.$$
  trap cleanup 0
  trap 'exit 1' HUP INT TERM
  mkdir -p "$root" && mkdir "$stage" || fail ssh_install

  base=https://github.com/AnnenkovLabs/flecten/releases/download/v$wanted
  archive=flecten-server-$wanted-linux-$arch.tar.gz
  download "$base/$archive" "$stage/$archive" &&
    download "$base/SHA256SUMS.txt" "$stage/SHA256SUMS.txt" || fail ssh_install
  expected=$(awk -v name="$archive" '$2 == name || $2 == "*" name { print $1 }' "$stage/SHA256SUMS.txt")
  actual=$(cd "$stage" && sha256sum "$archive") || fail ssh_install
  [ "$expected" = "${actual%% *}" ] || fail ssh_install
  tar -xzf "$stage/$archive" --no-same-owner -C "$stage" || fail ssh_install
  rm -f "$stage/$archive" "$stage/SHA256SUMS.txt" "$stage/wget.log" || fail ssh_install
  [ -x "$stage/flecten-agent" ] && printf '%s\n' "$wanted" >"$stage/version" || fail ssh_install
  if [ -e "$own" ]; then mv "$own" "$backup" || fail ssh_install; fi
  mv "$stage" "$own" || fail ssh_install
  agent=$own/flecten-agent
fi

step starting
if status=$("$agent" host status --profile "$profile"); then
  # The version that runs, not the one of the files: a busy daemon refuses and is asked again on the
  # next connect. It goes on serving until then, and the pairing below fails if nothing does.
  if [ "$install" = 1 ] && [ "$agent" = "$own/flecten-agent" ] &&
    [ "$(printf '%s\n' "$status" | awk 'NR == 1 { print $2 }')" != "$wanted" ]; then
    "$agent" host restart --profile "$profile" || :
  fi
else
  set --
  if command -v setsid >/dev/null 2>&1; then set -- setsid; fi
  FLECTEN_UI_DIR="${agent%/*}/ui/dist" nohup "$@" "$agent" host start --profile "$profile" \
    --retain always </dev/null >/dev/null 2>&1 3>&- &
  deadline=$(( $(date +%s) + 20 ))
  until
    "$agent" host status --profile "$profile" >/dev/null 2>&1 3>&- &
    probe=$!
    while kill -0 "$probe" 2>/dev/null; do
      if [ "$(date +%s)" -ge "$deadline" ]; then
        kill "$probe" 2>/dev/null || :
        fail ssh_start
      fi
      sleep 1
    done
    wait "$probe"
  do
    [ "$(date +%s)" -lt "$deadline" ] || fail ssh_start
    sleep 1
  done
fi

step pairing
set --
if [ "$pair" = 0 ]; then set -- --no-code; fi
ready=$("$agent" host remote computer --profile "$profile" "$@")
case $? in
  0) printf 'flecten ready %s\n' "$ready" >&3 ;;
  2) fail version ;;
  *) fail ssh_start ;;
esac
exit
}
