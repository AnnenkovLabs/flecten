#!/bin/sh
# Runs a command inside a throwaway Hyprland that cannot see the real desktop, input devices, microphone or home settings.
#   tests/sandbox/run.sh [--plugin FILE.so] COMMAND...
# Inside: WAYLAND_DISPLAY and HYPRLAND_INSTANCE_SIGNATURE point to it, $SANDBOX is a scratch folder,
# $SANDBOX_USER is a program that acts as the user: what it reads on stdin is typed on their keyboard,
# special bytes are described in user.c.
set -e
here=$(dirname "$(realpath "$0")"); SANDBOX=$(mktemp -d /tmp/flamewake-sandbox.XXXXXX); export SANDBOX
trap 'rm -rf "$SANDBOX"' EXIT
mkdir -p "$SANDBOX/home/.cache" "$SANDBOX/home/.config" "$SANDBOX/home/.local/share" "$SANDBOX/home/.local/state"
for p in virtual-keyboard-unstable-v1 wlr-virtual-pointer-unstable-v1; do
  wayland-scanner client-header "$here/$p.xml" "$SANDBOX/$p.h"; wayland-scanner private-code "$here/$p.xml" "$SANDBOX/$p.c"
done
gcc -w -I"$SANDBOX" "$here/user.c" "$SANDBOX"/*.c -o "$SANDBOX/user" $(pkg-config --cflags --libs wayland-client xkbcommon)
export SANDBOX_USER="$SANDBOX/user"; mkdir -p "$SANDBOX/home/.config/hypr"
# The real home folder is hidden. What a test needs from it is named in SANDBOX_SHOW, read-only, or SANDBOX_WRITE.
shown="--ro-bind $(realpath "$here/../..") $(realpath "$here/../..")"; for p in $SANDBOX_SHOW; do shown="$shown --ro-bind $p $p"; done; for p in $SANDBOX_WRITE; do shown="$shown --bind $p $p"; done
cameras=; for v in /dev/video*; do [ -e "$v" ] && cameras="$cameras --dev-bind /dev/null $v"; done
env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u DBUS_SESSION_BUS_ADDRESS -u FIREWORKS_API_KEY \
  timeout "${SANDBOX_SECONDS:-100}" bwrap --dev-bind / / --tmpfs /dev/input --tmpfs /dev/snd --tmpfs /run/dbus --tmpfs /dev/dri --dev-bind /dev/dri/renderD128 /dev/dri/renderD128 \
  --tmpfs "/run/user/$(id -u)" --tmpfs /tmp --tmpfs "$HOME" $shown --bind "$SANDBOX" "$SANDBOX" --perms 1777 --dir /tmp/.X11-unix $cameras --unshare-pid --proc /proc --die-with-parent \
  --setenv XDG_RUNTIME_DIR "/run/user/$(id -u)" --setenv LIBSEAT_BACKEND noop --setenv HOME "$SANDBOX/home" --setenv XDG_CACHE_HOME "$SANDBOX/home/.cache" --setenv XDG_CONFIG_HOME "$SANDBOX/home/.config" \
  --setenv XDG_DATA_HOME "$SANDBOX/home/.local/share" --setenv XDG_STATE_HOME "$SANDBOX/home/.local/state" \
  python3 "$here/inside.py" "$@"
