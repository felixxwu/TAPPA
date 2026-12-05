# Sourced (after `cd` to the repo root) by rust_start.sh and web_start.sh. Rust's build scripts need a C compiler and
# linker (`cc`). Where the host has none but has distrobox (SteamOS, other immutable distros), this re-runs the calling
# script inside the `tappa-build` distrobox (Arch; it shares $HOME, so rustup, gh and the repo are the same), creating
# that box the first time and installing any of PKGS it lacks (what the build and the native game need).
# Windows builds link with MSVC, not cc, so the check is skipped there.
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) _windows=1 ;; *) _windows= ;; esac
if [ -z "$_windows" ] && ! command -v cc >/dev/null 2>&1 && [ -z "${CONTAINER_ID:-}" ]; then
  if command -v distrobox >/dev/null 2>&1; then
    BOX=tappa-build
    # Build: C toolchain, python, ALSA/udev headers (what CI's Linux build apt-installs). Run: the window (xkbcommon, Wayland,
    # X11), Vulkan drivers, and sound routed to the host's PipeWire.
    PKGS="base-devel python alsa-lib systemd-libs libxkbcommon libxkbcommon-x11 wayland libx11 libxcursor libxi libxrandr
      vulkan-icd-loader mesa vulkan-radeon vulkan-intel pipewire-alsa"
    if ! distrobox list --no-color 2>/dev/null | awk -F'|' 'NR > 1 { gsub(/ /, "", $2); print $2 }' | grep -qx "$BOX"; then
      echo "no C compiler on this machine: creating the $BOX distrobox (one time, takes a few minutes)" >&2
      distrobox create --yes --name "$BOX" --image docker.io/library/archlinux:latest --additional-packages "$PKGS"
    fi
    exec distrobox enter "$BOX" -- sh -c 'pacman -Q $1 >/dev/null 2>&1 || sudo pacman -S --needed --noconfirm $1; shift; exec "$@"' \
      _ "$PKGS" "$PWD/$(basename "$0")" "$@"
  fi
  echo "needs a C compiler and linker (cc): install Xcode command line tools (macOS) or gcc/clang (Linux), or distrobox" >&2
  exit 1
fi
