# Fluxer Native

A Rust and GPUI desktop client for Fluxer on Linux and Apple silicon macOS.

## Build from source

Install Rust 1.97 or later, then clone with the pinned Fluxer submodule.

```sh
git clone --recurse-submodules https://github.com/alyx/fluxer-native.git
cd fluxer-native
```

For an existing checkout, run `git submodule update --init --recursive`.

### Linux

Use a Vulkan-capable X11 or Wayland session. Install Clang 21 or later, CMake,
pkg-config, and the development packages for fontconfig, FreeType, xkbcommon
(with X11 support), ALSA, PipeWire, GLib, and OpenSSL. Wayland screen sharing
uses the desktop portal. FFmpeg development libraries enable attachment
playback, and the FFmpeg executable with V4L2 support enables camera capture.

```sh
cargo run --locked -p fluxer-desktop
```

### macOS

Select full Xcode with `xcode-select` and install its Metal Toolchain with
`xcodebuild -downloadComponent metalToolchain` if needed. Install `ffmpeg` and
`pkgconf` before building if you want muted GIFV playback. The development app
uses the installed FFmpeg libraries.

```sh
app="$(scripts/build_macos_app.sh)" && open "$app"
```

## More

Run `scripts/verify.sh` for the source inventory check, formatting, Clippy,
and tests. See the [wiki](https://github.com/alyx/fluxer-native/wiki) for desktop
integration, custom themes, and local smoke tests.

[AGPL-3.0-or-later](LICENSE) · [Third-party notices](THIRD_PARTY.md)
