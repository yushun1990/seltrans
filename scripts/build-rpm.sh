#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(awk -F'"' '/^version *= *"/ { print $2; exit }' "$ROOT_DIR/crates/seltrans/Cargo.toml")"
RELEASE="${SELTRANS_RPM_RELEASE:-1}"
SKIP_BUILD=0

for arg in "$@"; do
    case "$arg" in
        --skip-build) SKIP_BUILD=1 ;;
        -h|--help)
            cat <<EOF
Usage: $(basename "$0") [--skip-build]

Builds a Fedora RPM package for seltrans and seltrans-trigger under target/rpm/RPMS/.
  --skip-build  Package existing target/release binaries without invoking cargo build.
EOF
            exit 0
            ;;
        *)
            echo "Unknown argument: $arg" >&2
            exit 1
            ;;
    esac
done

for tool in rpmbuild tar desktop-file-validate; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "Missing required tool: $tool (install rpm-build / desktop-file-utils)" >&2
        exit 1
    fi
done

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release --locked \
        --bin seltrans --bin seltrans-trigger
fi

for bin in seltrans seltrans-trigger; do
    if [[ ! -x "$ROOT_DIR/target/release/$bin" ]]; then
        echo "Missing release binary: $ROOT_DIR/target/release/$bin" >&2
        exit 1
    fi
done

# Verify seltrans-trigger remains GUI-free before packaging.
if ldd "$ROOT_DIR/target/release/seltrans-trigger" | grep -Eiq 'gtk|adwaita|gdk'; then
    echo "Refusing to package: seltrans-trigger links GUI libraries" >&2
    exit 1
fi

desktop-file-validate "$ROOT_DIR/packaging/desktop/io.github.yushun1990.seltrans.desktop"

TOPDIR="$ROOT_DIR/target/rpm"
STAGE_NAME="seltrans-${VERSION}"
STAGE_DIR="$TOPDIR/stage/$STAGE_NAME"

rm -rf "$TOPDIR/stage" "$TOPDIR/BUILD" "$TOPDIR/BUILDROOT" "$TOPDIR/RPMS" "$TOPDIR/SOURCES" "$TOPDIR/tmp"
mkdir -p "$TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS,tmp} \
         "$STAGE_DIR/bin" \
         "$STAGE_DIR/share/applications" \
         "$STAGE_DIR/share/icons" \
         "$STAGE_DIR/share/seltrans" \
         "$STAGE_DIR/doc" \
         "$STAGE_DIR/licenses"

cp "$ROOT_DIR/target/release/seltrans" "$STAGE_DIR/bin/seltrans"
cp "$ROOT_DIR/target/release/seltrans-trigger" "$STAGE_DIR/bin/seltrans-trigger"
cp "$ROOT_DIR/packaging/desktop/io.github.yushun1990.seltrans.desktop" \
   "$STAGE_DIR/share/applications/io.github.yushun1990.seltrans.desktop"
cp -r "$ROOT_DIR/packaging/icons/hicolor" "$STAGE_DIR/share/icons/hicolor"
cp "$ROOT_DIR/scripts/install-autostart.py" "$STAGE_DIR/share/seltrans/install-autostart.py"
install -Dpm 0644 "$ROOT_DIR/docs/KOKORO.md" "$STAGE_DIR/doc/docs/KOKORO.md"
cp "$ROOT_DIR/README.md" "$STAGE_DIR/doc/README.md"
cp "$ROOT_DIR/README.en.md" "$STAGE_DIR/doc/README.en.md"
cp "$ROOT_DIR/docs/config.example.toml" "$STAGE_DIR/doc/config.example.toml"
cp "$ROOT_DIR/docs/M1.md" "$STAGE_DIR/doc/M1.md"
cp "$ROOT_DIR/docs/M3.md" "$STAGE_DIR/doc/M3.md"
cp "$ROOT_DIR/LICENSE" "$STAGE_DIR/licenses/LICENSE"
cp "$ROOT_DIR/THIRD_PARTY_NOTICES.md" "$STAGE_DIR/licenses/THIRD_PARTY_NOTICES.md"
cp "$ROOT_DIR/crates/seltrans-core/data/ipa-dict/LICENSE" "$STAGE_DIR/licenses/ipa-dict-LICENSE"
cp "$ROOT_DIR/crates/seltrans-core/data/ipa-dict/LICENSE-CMUdict" "$STAGE_DIR/licenses/ipa-dict-LICENSE-CMUdict"

tar -C "$TOPDIR/stage" -czf "$TOPDIR/SOURCES/${STAGE_NAME}.tar.gz" "$STAGE_NAME"

rpmbuild \
    --define "_topdir $TOPDIR" \
    --define "_tmppath $TOPDIR/tmp" \
    --define "seltrans_version $VERSION" \
    --define "seltrans_release $RELEASE" \
    -bb "$ROOT_DIR/packaging/rpm/seltrans.spec"

RPM_PATH="$(find "$TOPDIR/RPMS" -name '*.rpm' -type f | head -n 1)"
echo "Built RPM: $RPM_PATH"
