#!/usr/bin/env bash
# Builds the Rust game for desktop Linux (x86_64) into build/linux/tappa-linux-x86_64.tar.gz: the viewer binary, its data, a launcher and an installer.
# Run it on Linux (CI: export-linux). Needs libasound2-dev and libudev-dev, and the game data in build/neutral and tools/levels as for the other builds.
# Players unpack the tarball and run ./install.sh, which puts the game in ~/.local/share/tappa with a menu entry and a `tappa` command.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=build/linux
APP="$OUT/tappa"
rm -rf "$OUT" && mkdir -p "$APP/data/levels"

cargo build -p app --bin viewer --release
cp target/release/viewer "$APP/"

rsync -a build/neutral/ "$APP/data/neutral/"
tools/prune_neutral.sh "$APP/data/neutral"
tools/ship_levels.sh "$APP/data/levels"
cp benchmark/runs/hafren.rec "$APP/data/"
D=web/game/data; [ -f build/parity/car_setup.json ] && D=build/parity
cp "$D/car_setup.json" "$APP/data/"
mkdir -p "$APP/data/car_setups" && cp -R "$D/car_setups/." "$APP/data/car_setups/"
cp icons/icon_192.png "$APP/icon.png"

cat > "$APP/tappa" <<'SH'
#!/usr/bin/env bash
cd "$(dirname "$(readlink -f "$0")")/data"
exec ../viewer --play --assets=neutral --levels=levels --rec=hafren.rec --car-setup=car_setup.json "$@"
SH

cat > "$APP/install.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/tappa"
rm -rf "$DEST" && mkdir -p "$DEST" "$HOME/.local/bin" "${XDG_DATA_HOME:-$HOME/.local/share}/applications"
cp -R "$(dirname "$(readlink -f "$0")")/." "$DEST/"
ln -sf "$DEST/tappa" "$HOME/.local/bin/tappa"
cat > "${XDG_DATA_HOME:-$HOME/.local/share}/applications/tappa.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Tappa
Exec=$DEST/tappa
Icon=$DEST/icon.png
Categories=Game;
EOF
echo "Installed to $DEST. Start it from your app menu or run: tappa"
SH
chmod +x "$APP/tappa" "$APP/install.sh" "$APP/viewer"

tar -czf "$OUT/tappa-linux-x86_64.tar.gz" -C "$OUT" tappa
echo "done: $OUT/tappa-linux-x86_64.tar.gz ($(du -h "$OUT/tappa-linux-x86_64.tar.gz" | cut -f1))"
