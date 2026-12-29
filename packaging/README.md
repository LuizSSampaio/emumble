# emumble Packaging Notes

## Linux (`x86_64-unknown-linux-gnu`)

Release assets are built natively on Ubuntu 24.04 and include:

- `emumble-linux-x64`: the raw `emumble` executable
- `emumble-<version>-linux-x64.AppImage`: self-contained portable image with
  the desktop entry, icon, and linked runtime libraries
- `emumble_<version>_amd64.deb`: Debian/Ubuntu package installing the binary,
  desktop entry, and icon
- `emumble-<version>-1.x86_64.rpm`: RPM package for Fedora/RHEL-based systems

Install the `.deb` or `.rpm` with your system package manager, or mark the
AppImage executable and run it directly.

Runtime dependencies:

- Vulkan or OpenGL GPU driver (Rune renderer)
- PipeWire or PulseAudio (and `libpipewire-0.3` / `libpulse` runtime libraries)
- FFmpeg shared libraries (`libavcodec`, `libavformat`, `libavutil`,
  `libswscale`, `libswresample`, `libavdevice`, `libavfilter`) for
  screen-share encoding/decoding
- X11 or Wayland desktop session; Wayland uses the XDG desktop portal for
  screen capture selection

## Windows (`x86_64-pc-windows-msvc`)

Release assets are built natively on Windows with the MSVC toolchain (no
cross-compilation) and a statically linked C runtime:

- `emumble-<version>-windows-x64-portable.zip`: portable archive containing
  `emumble.exe`, the FFmpeg runtime DLLs (`av*.dll`, `sw*.dll`), and
  license/readme files
- `emumble-<version>-windows-x64-setup.exe`: per-user NSIS installer that
  installs the same files under `%LOCALAPPDATA%\Programs\emumble` (no
  elevation required, so in-app updates can replace the executable), creates
  Start Menu and desktop shortcuts, and registers an uninstaller
- `emumble-windows-x64.exe`: raw executable for users who already provide the
  required DLLs beside it or on `PATH`

Runtime dependencies:

- Windows 10/11 (64-bit) with DirectX 12 or Vulkan graphics support
- FFmpeg LGPL shared runtime DLLs (bundled in the portable archive and
  installer)
- WASAPI audio devices for voice and desktop loopback capture

## 32-bit (x86) builds

Release builds target x64 only. The Windows FFmpeg SDK ships official `win64`
and `winarm64` LGPL builds but no `win32` package.
