<div align="center">

# 雨 jp-matrix-wallpaper

**Japanese digital rain, falling quietly behind your windows.**

A live wallpaper for Wayland, written from scratch in Rust.<br>
No GPU, no browser, no video loop.

![Rust](https://img.shields.io/badge/Rust-2024-white?style=flat-square&logo=rust&labelColor=black)
![Wayland](https://img.shields.io/badge/Wayland-layer--shell-white?style=flat-square&logo=wayland&labelColor=black)
![COSMIC](https://img.shields.io/badge/Desktop-COSMIC-white?style=flat-square&labelColor=black)

<a href="media/WallpaperVideo.mp4"><img src="media/demo.gif" alt="White katakana and digits raining down a black COSMIC desktop" width="800"></a>

<sub>Click the animation for the full video.</sub>

</div>

## Highlights

- **Never the same twice.** Every column gets its own random speed, length and characters, and glyphs keep changing as they fall.
- **Pure monochrome.** White katakana and digits fade into black. Prefer another color? It's one flag away.
- **Light on the CPU.** About **1.7% of one core** for a 1920×1200 surface at 24 fps, measured on a Ryzen 5 PRO 4650U.
- **Multi-monitor.** Each output gets its own rain, with hotplug and fractional scaling support.
- **On the lock screen too.** On recent COSMIC versions, the rain keeps falling behind the password prompt.
- **Out of the way.** It sits on the background layer and ignores mouse and keyboard input.

## Screenshot

<div align="center">
<img src="media/WallpaperImage.png" alt="Wallpaper running on the COSMIC desktop, below the top panel" width="800">
</div>

## Getting started

You need:

- a Wayland compositor with `wlr-layer-shell` (tested on COSMIC, Pop!_OS 24.04)
- Rust 1.88 or newer
- a font with katakana; Noto Sans CJK is found automatically through `fc-match`

```sh
git clone https://github.com/Gabrick75/jp-matrix-wallpaper.git
cd jp-matrix-wallpaper
cargo build --release
install -Dm755 target/release/matrix-wallpaper ~/.local/bin/matrix-wallpaper
matrix-wallpaper
```

Press `Ctrl+C` to stop it, or run `pkill -x matrix-wallpape` if it is in the background
(Linux truncates process names to 15 characters).

## Make it yours

| Option | What it does | Default |
| --- | --- | --- |
| `--fps <N>` | Frames per second, 1 to 240 | `24` |
| `--font-size <PX>` | Character size in logical pixels, 6 to 200 | `18` |
| `--color <HEX>` | Color of the rain, as `RRGGBB` | `ffffff` |
| `--density <D>` | Fraction of active columns, 0.01 to 1 | `0.9` |
| `--font <FILE>` | Custom TTF, OTF or TTC font | Noto Sans CJK |
| `--outputs <LIST>` | Comma-separated monitor names | all |

```sh
# A light drizzle of large characters
matrix-wallpaper --density 0.3 --font-size 32

# The classic green, on a single monitor
matrix-wallpaper --color 00ff66 --outputs HDMI-A-1
```

## Start on login

Save this as `~/.config/autostart/matrix-wallpaper.desktop`, with your own path in `Exec`:

```ini
[Desktop Entry]
Type=Application
Name=Matrix Wallpaper
Exec=/home/you/.local/bin/matrix-wallpaper
```

## How it stays light

1. **Glyphs are rasterized once** per output scale and kept in a small atlas.
2. **Only changed characters are redrawn**, and only the area their ink covers.
3. **The compositor sets the pace.** A new frame is drawn only after Wayland asks for one, so nothing is rendered while the compositor stops requesting frames.

<details>
<summary><b>Source layout</b></summary>

| File | Role |
| --- | --- |
| [`config.rs`](src/config.rs) | Command-line options |
| [`font.rs`](src/font.rs) | Font lookup and glyph atlas |
| [`rain.rs`](src/rain.rs) | Rain simulation, independent of Wayland |
| [`render.rs`](src/render.rs) | Software drawing and damage tracking |
| [`wayland.rs`](src/wayland.rs) | Surfaces, scaling, buffers and frame timing |

Run the tests with `cargo test`.

</details>

## License

Released under the [MIT License](LICENSE).
