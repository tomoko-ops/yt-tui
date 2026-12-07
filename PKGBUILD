# Maintainer: tomoko-ops
pkgname=yt-tui
pkgver=0.1.0
pkgrel=1
pkgdesc="60 FPS terminal YouTube & YouTube Music TUI client for Alacritty with libmpv Sextant video, 3D covers, SponsorBlock, and PipeWire visualizer"
arch=('x86_64')
url="https://github.com/tomoko-ops/yt-tui"
license=('MIT')
depends=('mpv' 'yt-dlp' 'ffmpeg' 'wayland' 'libglvnd')
makedepends=('cargo')
optdepends=(
  'alacritty: terminal emulator used by yt-tui.desktop'
  'pipewire-pulse: real-time 60 FPS audio spectrum visualizer via parec'
  'niri: Wayland PiP/tiling window control for external GPU mpv mode'
)
options=('!lto')

build() {
  cd "$startdir"
  export CARGO_TARGET_DIR="$srcdir/target"
  cargo build --release
}

package() {
  install -Dm755 "$srcdir/target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
  install -Dm644 "$startdir/yt-tui.desktop" "$pkgdir/usr/share/applications/yt-tui.desktop"
}
