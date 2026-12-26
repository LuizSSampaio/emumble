# emumble Packaging Notes

## Linux (`x86_64-unknown-linux-gnu`)

Release archives contain the `emumble` binary, `emumble.desktop`, the
`emumble.svg` icon, and license/readme files. Install the desktop entry under
`~/.local/share/applications/` and the icon under
`~/.local/share/icons/hicolor/scalable/apps/`.

Runtime dependencies:

- Vulkan or OpenGL GPU driver (Rune renderer)
- PipeWire or PulseAudio (and `libpipewire-0.3` / `libpulse` runtime libraries)
- FFmpeg shared libraries (`libavcodec`, `libavformat`, `libavutil`,
  `libswscale`, `libswresample`) for screen-share encoding/decoding
- X11 or Wayland desktop session; Wayland uses the XDG desktop portal for
  screen capture selection

## Windows (`x86_64-pc-windows-gnu`)

Release archives contain `emumble.exe`, license/readme files, and the FFmpeg
runtime DLLs (`av*.dll`, `sw*.dll`) when the build links against the shared
FFmpeg SDK. Keep the DLLs beside `emumble.exe` or on `PATH`.

Runtime dependencies:

- Windows 10/11 with DirectX 12 or Vulkan graphics support
- FFmpeg LGPL shared runtime DLLs bundled in the archive
- WASAPI audio devices for voice and desktop loopback capture
