#!/bin/sh
set -eu
repo=https://github.com/Annouimo/Claristruct/releases
version=${1:-latest}
case "$(uname -s)/$(uname -m)" in
    Darwin/arm64) target=aarch64-apple-darwin ;;
    Linux/x86_64) target=x86_64-unknown-linux-musl ;;
    *) printf '%s\n' 'No official installer for this target.' >&2; exit 1 ;;
esac
if [ "$version" = latest ]; then
    source_url="$repo/latest/download"
else
    version=${version#v}
    printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || exit 1
    source_url="$repo/download/v$version"
fi
bin_dir="${CLARISTRUCT_BIN_DIR:-$HOME/.local/bin}"
mkdir -p "$bin_dir"
binary="$bin_dir/claristruct"
marker="$bin_dir/.claristruct-managed"
signature='Claristruct official installer v1'
lock="$bin_dir/.claristruct-install.lock"
mkdir "$lock" || { printf '%s\n' 'Another install operation may be active.' >&2; exit 1; }
tmp=''
cleanup() {
    if [ -n "$tmp" ]; then
        rm -f "$tmp/payload" "$tmp/SHA256SUMS" "$tmp/marker"
        rmdir "$tmp"
    fi
    rmdir "$lock"
}
trap cleanup EXIT
if [ -L "$binary" ] || [ -L "$marker" ] || { [ -e "$binary" ] && { [ ! -f "$binary" ] || [ ! -f "$marker" ] || [ "$(cat "$marker")" != "$signature" ]; }; }; then
    printf '%s\n' 'Refusing to replace an unmanaged program.' >&2; exit 1
fi
if [ -e "$marker" ] && { [ ! -f "$marker" ] || [ "$(cat "$marker")" != "$signature" ]; }; then
    printf '%s\n' 'Unrecognized installer marker.' >&2; exit 1
fi
tmp=$(mktemp -d "$bin_dir/.claristruct-install.XXXXXX")
asset="claristruct-$target"
curl --proto '=https' --tlsv1.2 -fLsS "$source_url/$asset" -o "$tmp/payload"
curl --proto '=https' --tlsv1.2 -fLsS "$source_url/SHA256SUMS" -o "$tmp/SHA256SUMS"
expected=$(awk -v file="$asset" '$2 == file { print $1 }' "$tmp/SHA256SUMS")
printf '%s\n' "$expected" | grep -Eq '^[0-9A-Fa-f]{64}$' || exit 1
[ "$(printf '%s\n' "$expected" | wc -l)" -eq 1 ] || exit 1
if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$tmp/payload" | awk '{ print $1 }')
else
    actual=$(shasum -a 256 "$tmp/payload" | awk '{ print $1 }')
fi
[ "$(printf %s "$expected" | tr 'A-F' 'a-f')" = "$actual" ] || { printf '%s\n' 'Checksum mismatch.' >&2; exit 1; }
chmod 755 "$tmp/payload"
reported=$("$tmp/payload" --version)
case "$reported" in 'claristruct '*) ;; *) exit 1 ;; esac
if [ "$version" != latest ]; then [ "$reported" = "claristruct $version" ]; fi
printf '%s\n' "$signature" > "$tmp/marker"
test ! -L "$binary" && test ! -L "$marker"
mv -f "$tmp/marker" "$marker"
mv -f "$tmp/payload" "$binary"
printf '%s\n' "Installed $reported at $binary. Add $bin_dir to PATH if needed."
