# emumble Packaging Notes

## Linux (`x86_64-unknown-linux-gnu`)

Release assets contain the single `emumble` executable. The repository also
ships `emumble.desktop` and `emumble.svg` under `packaging/linux/`; install
them under `~/.local/share/applications/` and
`~/.local/share/icons/hicolor/scalable/apps/` if desired.

Runtime dependencies:

- Vulkan or OpenGL GPU driver (Rune renderer)
- PipeWire or PulseAudio (and `libpipewire-0.3` / `libpulse` runtime libraries)
- FFmpeg shared libraries (`libavcodec`, `libavformat`, `libavutil`,
  `libswscale`, `libswresample`) for screen-share encoding/decoding
- X11 or Wayland desktop session; Wayland uses the XDG desktop portal for
  screen capture selection

## Windows (`x86_64-pc-windows-gnu`)

Release assets contain the single `emumble.exe` executable. When the build
links against the shared FFmpeg SDK, keep the FFmpeg runtime DLLs (`av*.dll`,
`sw*.dll`) beside `emumble.exe` or on `PATH`.

Runtime dependencies:

- Windows 10/11 with DirectX 12 or Vulkan graphics support
- FFmpeg LGPL shared runtime DLLs available beside `emumble.exe` or on `PATH`
- WASAPI audio devices for voice and desktop loopback capture
