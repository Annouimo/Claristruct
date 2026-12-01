#!/bin/sh
# Exercise the Unix installer with this build and a local release fixture. No network.
set -eu
binary=$(realpath "${1:?pass the Claristruct build path}")
case "$(uname -s)/$(uname -m)" in Linux/x86_64) ;; *) exit 77 ;; esac
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/mock" "$root/bin" "$root/config" "$root/project"
cp "$binary" "$root/payload"
export XDG_CONFIG_HOME="$root/config" CLARISTRUCT_FIXTURE="$root"
export CLARISTRUCT_BIN_DIR="$root/bin"
export PATH="$root/mock:$PATH"
cat > "$root/mock/curl" <<'MOCK'
#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case "$1" in
        -o) output="$2"; shift ;;
        https://github.com/Annouimo/Claristruct/releases/*) url="$1" ;;
    esac
    shift
done
case "${url:?}" in
    */claristruct-x86_64-unknown-linux-musl) cp "$CLARISTRUCT_FIXTURE/payload" "$output" ;;
    */SHA256SUMS)
        if [ "${CLARISTRUCT_FIXTURE_BAD_HASH:-}" = yes ]; then
            printf '%064d  %s\n' 0 claristruct-x86_64-unknown-linux-musl > "$output"
        else
            sha256sum "$CLARISTRUCT_FIXTURE/payload" | awk '{print $1 "  claristruct-x86_64-unknown-linux-musl"}' > "$output"
        fi ;;
    *) exit 1 ;;
esac
MOCK
chmod +x "$root/mock/curl"
version=$("$binary" --version | awk '{print $2}')
printf 'unrelated\n' > "$root/bin/claristruct"
if sh scripts/install.sh "$version"; then exit 1; fi
grep -qx unrelated "$root/bin/claristruct"
rm "$root/bin/claristruct"
sh scripts/install.sh "$version"
cmp "$binary" "$root/bin/claristruct"
"$root/bin/claristruct" doctor --json > "$root/doctor.json"
if CLARISTRUCT_FIXTURE_BAD_HASH=yes sh scripts/install.sh "$version"; then exit 1; fi
cmp "$binary" "$root/bin/claristruct"
mkdir -p "$XDG_CONFIG_HOME/claristruct"
printf 'settings sentinel\n' > "$XDG_CONFIG_HOME/claristruct/settings.json"
mkdir -p "$root/project/.claristruct" "$root/project/.git/refs/tags"
printf 'keep\n' > "$root/project/claristruct.toml"
printf 'keep\n' > "$root/project/.claristruct/review.json"
printf 'keep\n' > "$root/project/.git/claristruct-progress.json"
printf 'keep\n' > "$root/project/.git/refs/tags/reviewed"
if "$root/bin/claristruct" uninstall; then exit 1; fi
"$root/bin/claristruct" uninstall --yes
test ! -e "$root/bin/claristruct"
test ! -e "$root/bin/.claristruct-managed"
grep -qx 'settings sentinel' "$XDG_CONFIG_HOME/claristruct/settings.json"
for file in claristruct.toml .claristruct/review.json .git/claristruct-progress.json .git/refs/tags/reviewed; do
    grep -qx keep "$root/project/$file"
done
printf '%s\n' 'Verified install, wrong checksum, unmanaged refusal, and uninstall preservation with a local artifact.'
