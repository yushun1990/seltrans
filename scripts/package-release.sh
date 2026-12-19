#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(awk -F'"' '/^version *= *"/ { print $2; exit }' "$ROOT_DIR/crates/seltrans/Cargo.toml")"
ARCH="$(uname -m)"

"$ROOT_DIR/scripts/build-rpm.sh" "$@"

RPM_PATH="$(find "$ROOT_DIR/target/rpm/RPMS" -name '*.rpm' -type f | head -n 1)"
if [[ -z "$RPM_PATH" || ! -f "$RPM_PATH" ]]; then
    echo "Failed to locate built RPM under target/rpm/RPMS" >&2
    exit 1
fi

DIST_DIR="$ROOT_DIR/target/release-dist"
ARCHIVE_STEM="seltrans-${VERSION}-${ARCH}-unknown-linux-gnu"
ARCHIVE_STAGE="$DIST_DIR/stage/$ARCHIVE_STEM"
TARBALL_NAME="${ARCHIVE_STEM}.tar.gz"

rm -rf "$DIST_DIR"
mkdir -p "$ARCHIVE_STAGE/bin" \
         "$ARCHIVE_STAGE/share/applications" \
         "$ARCHIVE_STAGE/share/icons" \
         "$ARCHIVE_STAGE/scripts" \
         "$ARCHIVE_STAGE/licenses"

cp "$ROOT_DIR/target/release/seltrans" "$ARCHIVE_STAGE/bin/seltrans"
cp "$ROOT_DIR/target/release/seltrans-trigger" "$ARCHIVE_STAGE/bin/seltrans-trigger"
cp "$ROOT_DIR/packaging/desktop/io.github.yushun1990.seltrans.desktop" \
   "$ARCHIVE_STAGE/share/applications/io.github.yushun1990.seltrans.desktop"
cp -r "$ROOT_DIR/packaging/icons/hicolor" "$ARCHIVE_STAGE/share/icons/hicolor"
cp "$ROOT_DIR/scripts/install-autostart.py" "$ARCHIVE_STAGE/scripts/install-autostart.py"
cp "$ROOT_DIR/docs/config.example.toml" "$ARCHIVE_STAGE/config.example.toml"
install -Dpm 0644 "$ROOT_DIR/docs/KOKORO.md" "$ARCHIVE_STAGE/docs/KOKORO.md"
cp "$ROOT_DIR/README.md" "$ARCHIVE_STAGE/README.md"
cp "$ROOT_DIR/README.en.md" "$ARCHIVE_STAGE/README.en.md"
cp "$ROOT_DIR/LICENSE" "$ARCHIVE_STAGE/LICENSE"
cp "$ROOT_DIR/THIRD_PARTY_NOTICES.md" "$ARCHIVE_STAGE/THIRD_PARTY_NOTICES.md"
cp "$ROOT_DIR/crates/seltrans-core/data/ipa-dict/LICENSE" "$ARCHIVE_STAGE/licenses/ipa-dict-LICENSE"
cp "$ROOT_DIR/crates/seltrans-core/data/ipa-dict/LICENSE-CMUdict" "$ARCHIVE_STAGE/licenses/ipa-dict-LICENSE-CMUdict"

tar -C "$DIST_DIR/stage" --owner=0 --group=0 --numeric-owner -czf "$DIST_DIR/$TARBALL_NAME" "$ARCHIVE_STEM"
rm -rf "$DIST_DIR/stage"

cp "$RPM_PATH" "$DIST_DIR/"
RPM_NAME="$(basename "$RPM_PATH")"

(
    cd "$DIST_DIR"
    sha256sum "$RPM_NAME" "$TARBALL_NAME" > SHA256SUMS
    sha256sum -c SHA256SUMS
)

echo "Release artifacts ready in $DIST_DIR:"
ls -lh "$DIST_DIR"
