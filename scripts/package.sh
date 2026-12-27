#!/usr/bin/env bash
# [INPUT]: 当前系统、Rust 工具链、应用图标与版本号
# [OUTPUT]: dist/ 下可直接发布的安装包，并通过应用内更新使用的同一组校验
# [POS]: 三个平台的打包入口
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
#
# 包内路径由 src/update/install.rs 决定，已安装的旧版按这些路径更新，不能改名：
#   macOS    OpenBRF Studio/OpenBRF Studio.app，程序是 Contents/MacOS/openbrf-studio
#   Windows  OpenBRF Studio/openbrf-studio.exe，更新时只替换这一个文件
#   Linux    /usr/bin/openbrf-studio
set -euo pipefail
cd "$(dirname "$0")/.."

name="OpenBRF Studio"
display_name="oh-my-openbrf"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
release="${CARGO_TARGET_DIR:-target}/release"
cargo build --release --locked

mkdir -p dist
# 临时目录留给系统清理
stage=$(mktemp -d)

expect_version() {
  local found
  found=$("$1" --version | tr -d '\r')
  [[ "$found" == "openbrf-studio $version" ]] || { echo "版本不符：$found" >&2; exit 1; }
}

case "$(uname -s)" in
Darwin)
  app="$stage/$name/$name.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$release/openbrf-studio" "$app/Contents/MacOS/"
  cp icons/icon.icns LICENSE "$app/Contents/Resources/"
  cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
  <key>CFBundleDisplayName</key><string>$display_name</string>
  <key>CFBundleExecutable</key><string>openbrf-studio</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundleIdentifier</key><string>studio.openbrf.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$display_name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
  codesign --force --sign "${SIGN_IDENTITY:--}" "$app"
  package="dist/OpenBRF-Studio-macos-$(uname -m).zip"
  ditto -c -k --keepParent "$stage/$name" "$package"
  mkdir "$stage/check"
  ditto -x -k "$package" "$stage/check"
  codesign --verify --deep --strict "$stage/check/$name/$name.app"
  expect_version "$stage/check/$name/$name.app/Contents/MacOS/openbrf-studio"
  ;;
Linux)
  arch=$(dpkg --print-architecture)
  root="$stage/root"
  install -Dm755 "$release/openbrf-studio" "$root/usr/bin/openbrf-studio"
  install -Dm644 LICENSE "$root/usr/share/doc/openbrf-studio/copyright"
  install -Dm644 icons/icon.png "$root/usr/share/icons/hicolor/512x512/apps/studio.openbrf.desktop.png"
  install -Dm644 /dev/stdin "$root/usr/share/applications/studio.openbrf.desktop.desktop" <<ENTRY
[Desktop Entry]
Type=Application
Name=$display_name
Comment=查看、试穿和迁移《骑马与砍杀：战团》的 MOD 资源
Exec=openbrf-studio
Icon=studio.openbrf.desktop
Terminal=false
Categories=Development;Graphics;
ENTRY
  mkdir -p "$stage/debian" "$root/DEBIAN"
  echo 'Source: openbrf-studio' >"$stage/debian/control"
  depends=$(cd "$stage" && dpkg-shlibdeps -O root/usr/bin/openbrf-studio | sed 's/^shlibs:Depends=//')
  cat >"$root/DEBIAN/control" <<CONTROL
Package: openbrf-studio
Version: $version
Architecture: $arch
Maintainer: $display_name <73875461+zhangzhao-gg@users.noreply.github.com>
Depends: $depends, curl, libvulkan1
Recommends: pkexec, mesa-vulkan-drivers
Section: graphics
Priority: optional
Homepage: https://github.com/zhangzhao-gg/openbrf_studio
Description: Warband resource studio for people and agents
CONTROL
  package="dist/openbrf-studio_${version}_$arch.deb"
  dpkg-deb --root-owner-group --build "$root" "$package"
  dpkg-deb --extract "$package" "$stage/check"
  expect_version "$stage/check/usr/bin/openbrf-studio"
  ;;
*)
  mkdir -p "$stage/$name"
  cp "$release/openbrf-studio.exe" LICENSE "$stage/$name/"
  package="dist/OpenBRF-Studio-windows-x64.zip"
  powershell.exe -NoProfile -NonInteractive -Command \
    "Compress-Archive -Force -LiteralPath '$(cygpath -w "$stage/$name")' -DestinationPath '$(cygpath -w "$PWD/$package")'"
  powershell.exe -NoProfile -NonInteractive -Command \
    "Expand-Archive -LiteralPath '$(cygpath -w "$PWD/$package")' -DestinationPath '$(cygpath -w "$stage")\\check'"
  expect_version "$stage/check/$name/openbrf-studio.exe"
  ;;
esac

if command -v sha256sum >/dev/null; then sha256sum "$package"; else shasum -a 256 "$package"; fi
wc -c "$package"
