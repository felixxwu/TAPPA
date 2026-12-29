#!/bin/bash
# The release build CI publishes so a fresh cloud session need not compile the game. `pack <out>` (CI, after building) writes it; `fetch` downloads and unpacks it here; `age` marks sources unchanged since the built commit as older than the build, so cargo keeps it.
set -euo pipefail
cd "$(dirname "$0")/.."
url=https://github.com/felixxwu/TAPPA/releases/download/build-cache
jolt=third_party/JoltPhysics

age() {
	local built=$1
	git cat-file -e "$built^{commit}" 2>/dev/null || git fetch -q --depth=1 origin "$built"
	{ git ls-files -z; git -C "$jolt" ls-files -z | sed -z "s|^|$jolt/|"; } | xargs -0 touch -h -c -d 2000-01-01
	find crates "$jolt" -type d -exec touch -d 2000-01-01 {} +
	{ git diff -z --name-only "$built"; git ls-files -z --others --exclude-standard; } | while IFS= read -r -d '' f; do
		if [[ $f == "$jolt" ]]; then
			find "$jolt" -exec touch -h {} +
		else
			[[ -e $f ]] && touch "$f"
			d=$(dirname "$f")
			while [[ ! -d $d ]]; do d=$(dirname "$d"); done
			touch "$d"
		fi
	done
}

case ${1:-} in
pack)
	mkdir -p "$2"
	git rev-parse HEAD >"$2/commit.txt"
	tar --zstd --exclude=target/release/incremental -cf "$2/target.tar.zst" target/.rustc_info.json target/release
	;;
fetch)
	if [[ $PWD != /home/user/TAPPA ]]; then
		echo "the published build only fits a checkout at /home/user/TAPPA (cargo records absolute paths)"
		exit 1
	fi
	if command -v apt-get >/dev/null && ! dpkg -s libasound2-dev libudev-dev mesa-vulkan-drivers zstd >/dev/null 2>&1; then
		{ apt-get update || true; apt-get install -y libasound2-dev libudev-dev mesa-vulkan-drivers zstd; } >/dev/null
	fi
	built=$(curl -fsSL "$url/commit.txt")
	git submodule update --init --depth 1 "$jolt"
	if [[ $(cat target/.build-cache-commit 2>/dev/null) != "$built" ]]; then
		curl -fsSL "$url/target.tar.zst" | tar --zstd -xf -
		echo "$built" >target/.build-cache-commit
	fi
	age "$built"
	echo "unpacked the build of $built"
	;;
age) age "$2" ;;
*)
	echo "usage: tools/build_cache.sh fetch | pack <dir> | age <commit>"
	exit 1
	;;
esac
