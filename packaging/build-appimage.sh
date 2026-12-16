#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)"
BUILD_DIR="${TMPDIR:-/tmp}/multitool-appimage-build"
APPDIR="$BUILD_DIR/AndroidMultiTool.AppDir"
OUT="${OUT:-$ROOT/MultiTool-x86_64.AppImage}"
APPIMAGETOOL="${APPIMAGETOOL:-/tmp/appimagetool-x86_64.AppImage}"

if [ ! -x "$APPIMAGETOOL" ]; then
    curl -L --fail --retry 3 -o "$APPIMAGETOOL" \
        https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$APPIMAGETOOL"
fi

if [ ! -f "$ROOT/target/release/multitool" ]; then
    (cd "$ROOT" && cargo build --release)
fi

TOOLS=(/usr/bin/adb /usr/bin/fastboot /usr/bin/heimdall /usr/bin/scrcpy)
for tool in "${TOOLS[@]}"; do
    [ -x "$tool" ] || { echo "Outil manquant : $tool" >&2; exit 1; }
done
[ -f /usr/share/scrcpy/scrcpy-server ] || { echo "scrcpy-server manquant" >&2; exit 1; }

rm -rf "$BUILD_DIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib/tools" "$APPDIR/usr/libexec/multitool" \
    "$APPDIR/usr/share/scrcpy" "$APPDIR/usr/share/icons/hicolor/512x512/apps" \
    "$APPDIR/usr/share/doc/multitool/licenses/android-tools" \
    "$APPDIR/usr/share/doc/multitool/licenses/heimdall" \
    "$APPDIR/usr/share/doc/multitool/licenses/scrcpy"

# Application and desktop integration
install -m 755 "$ROOT/target/release/multitool" "$APPDIR/usr/bin/multitool"
install -m 755 "$ROOT/packaging/AppRun" "$APPDIR/AppRun"
install -m 644 "$ROOT/packaging/android-multitool.desktop" "$APPDIR/android-multitool.desktop"
install -m 644 "$ROOT/packaging/android-multitool.png" "$APPDIR/android-multitool.png"
install -m 644 "$ROOT/packaging/android-multitool.png" \
    "$APPDIR/usr/share/icons/hicolor/512x512/apps/android-multitool.png"

# Bundled tools and scrcpy server
for tool in "${TOOLS[@]}"; do
    install -m 755 "$tool" "$APPDIR/usr/libexec/multitool/$(basename "$tool")"
done
install -m 644 /usr/share/scrcpy/scrcpy-server "$APPDIR/usr/share/scrcpy/scrcpy-server"

# Thin launchers: each tool gets its own library path; the app keeps host libs.
for name in adb fastboot heimdall scrcpy; do
    cat > "$APPDIR/usr/bin/$name" <<'WRAP'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/../lib/tools${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export ADB="$HERE/adb"
export SCRCPY_SERVER_PATH="$HERE/../share/scrcpy/scrcpy-server"
exec "$HERE/../libexec/multitool/NAME" "$@"
WRAP
    sed -i "s/NAME/$name/" "$APPDIR/usr/bin/$name"
    chmod 755 "$APPDIR/usr/bin/$name"
done

# Required shared libraries (all non-glibc dependencies of the bundled tools).
python3 - "$APPDIR" "${TOOLS[@]}" <<'PY'
import os, re, shutil, subprocess, sys
appdir, binaries = sys.argv[1], sys.argv[2:]
dest = os.path.join(appdir, 'usr', 'lib', 'tools')
core = re.compile(
    r'^(ld-linux.*\.so|libc\.so\.6|libm\.so\.6|libmvec\.so\.1|libpthread\.so\.0|'
    r'libdl\.so\.2|librt\.so\.1|libresolv\.so\.2|libutil\.so\.1|libnsl\.so\.1|'
    r'libanl\.so\.1|libBrokenLocale\.so\.1|libthread_db\.so\.1)$'
)
libs = {}
for binary in binaries:
    out = subprocess.check_output(['ldd', binary], text=True, errors='replace')
    for line in out.splitlines():
        path = None
        if '=>' in line:
            path = line.strip().split('=>', 1)[1].strip().split(' (')[0]
        else:
            path = line.strip().split(' (')[0]
        if path.startswith('/'):
            libs[os.path.basename(path)] = path
copied = 0
for name, path in sorted(libs.items()):
    if core.match(name) or not os.path.exists(path):
        continue
    shutil.copy2(path, os.path.join(dest, name))
    copied += 1
print(f'{copied} bibliothèques embarquées dans usr/lib/tools')
PY

# Licenses and project notices
install -m 644 "$ROOT/LICENSE" "$APPDIR/usr/share/doc/multitool/LICENSE"
install -m 644 "$ROOT/THIRD_PARTY_NOTICES.md" "$APPDIR/usr/share/doc/multitool/THIRD_PARTY_NOTICES.md"
install -m 644 "$ROOT/LICENSES/Apache-2.0.txt" "$APPDIR/usr/share/doc/multitool/licenses/Apache-2.0.txt"
cp -a /usr/share/licenses/android-tools/. "$APPDIR/usr/share/doc/multitool/licenses/android-tools/"
install -m 644 /usr/share/licenses/heimdall/LICENSE \
    "$APPDIR/usr/share/doc/multitool/licenses/heimdall/LICENSE"
install -m 644 /usr/share/licenses/scrcpy/LICENSE \
    "$APPDIR/usr/share/doc/multitool/licenses/scrcpy/LICENSE"
if [ -f "$ROOT/packaging/heimdall-2.2.2.tar.gz" ]; then
    install -m 644 "$ROOT/packaging/heimdall-2.2.2.tar.gz" \
        "$APPDIR/usr/share/doc/multitool/licenses/heimdall/heimdall-2.2.2-source.tar.gz"
fi

chmod -R a+rX "$APPDIR"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
ARCH=x86_64 VERSION="$VERSION" "$APPIMAGETOOL" --appimage-extract-and-run -n --comp zstd \
    "$APPDIR" "$OUT"
chmod 755 "$OUT"
echo "AppImage créée : $OUT"
