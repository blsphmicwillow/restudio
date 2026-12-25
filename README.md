<div align="center">

<img src="assets/icon.svg" width="140" alt="">

# ReStudio

**Roblox Studio on Linux, in your own colours.**

[Website](https://blsphmicwillow.github.io/restudio/) · [How to build](#how-to-build) · [Commands](#use) · [Report a problem](https://github.com/blsphmicwillow/restudio/issues)

<img src="docs/pictures/studio.png" alt="Roblox Studio on Linux with purple-tinted panels and ReStudio in the menu bar">

</div>

ReStudio installs Roblox Studio, keeps it current and opens it. It is a native
Linux program written in Rust. Roblox only makes Studio for Windows and macOS, so
ReStudio runs the Windows version through Wine, which it sets up by itself.

- **Your colours.** A colour wheel with a live preview, and grey, tinted or black panels.
- **A place in Studio.** A "ReStudio" item in Studio's menu bar opens all settings.
- **Quiet updates.** New versions are prepared while you work and used at the next start.
- **A way back.** The previous version stays installed.

| Colours and graphics | Versions |
| --- | --- |
| ![Settings with the colour wheel](docs/pictures/settings.png) | ![Installed versions](docs/pictures/versions.png) |

| Signing in | Log |
| --- | --- |
| ![The purple sign-in page](docs/pictures/signin.png) | ![Studio's log](docs/pictures/log.png) |

## How to build

1. Install [Rust](https://rustup.rs). It picks the right version for this project by itself.
2. Install the other tools. On Arch Linux:

   ```bash
   sudo pacman -S --needed base-devel git cmake wayland libx11 libxcb libxkbcommon libxkbcommon-x11 fontconfig
   ```

   Other systems need the same things: a C compiler, CMake, and the development
   files for Wayland, X11, xkbcommon and fontconfig.
3. Build ReStudio and put it in your `PATH`:

   ```bash
   git clone https://github.com/blsphmicwillow/restudio
   cd restudio
   cargo build --release
   install -Dm755 target/release/restudio ~/.local/bin/restudio
   ```
4. Start it with `restudio`. The first start downloads Studio, Wine and the rest,
   and adds ReStudio to your menu.

Install it before the first start, because the menu entry points at wherever the
program is.

## Use

`restudio` opens Studio. The first start installs it and adds ReStudio to your
menu, where a right-click also offers its settings and Studio's log.

| Command | What it does |
| --- | --- |
| `restudio [place or link]` | Opens Studio |
| `restudio settings` | Graphics, updates and versions |
| `restudio log` | Shows Studio's log |
| `restudio update` | Installs the newest Studio beside the current one |
| `restudio status` | Shows the installed versions |
| `restudio rollback` | Goes back to the version used before |
| `restudio repair` | Downloads the current version again |
| `restudio setup` | Makes ReStudio open Studio links and files again |
| `restudio background on` | Checks every ten minutes, even while Studio is closed |

## How updates work

While Studio is open, ReStudio asks Roblox for the current version every five
minutes. A new version is put together in its own folder: packages that
did not change are shared with the version you have, and only the rest is
downloaded. It takes over the next time Studio opens, so an open Studio is
never touched. The version before it stays, in case the new one is broken.
Roblox can refuse to let old versions sign in.

## Memory

![System monitor: ROBLOX ReStudio, 0.6% CPU, 2.8 GiB memory](docs/pictures/memory.png)

This is Studio's start page, with Studio, its browser and Wine all counted. A
place adds to that: one took 4.4 GB in total.

## Files

| Folder | Contents |
| --- | --- |
| `~/.local/share/restudio/builds` | Studio versions |
| `~/.local/share/restudio/prefix` | Studio's Windows settings and sign-in |
| `~/.config/restudio/config.toml` | Settings |
| `~/.cache/restudio/studio.log` | Studio's log |

Your places can stay in any Linux folder. Studio sees the whole file system as
drive `Z:`.

## Graphics

Settings offers DXVK (the default), DXVK Sarek for older cards, Vulkan, which
uses Studio's own Vulkan support and is experimental, and OpenGL.

## Colours

Studio reads its colours when it starts, so a new colour shows the next time it
opens. To make that possible, ReStudio changes two characters in Studio's program
file. This breaks Roblox's signature on the file, and Roblox may not allow it.
"Download Studio again" in the settings puts Roblox's file back. With Roblox's
blue and grey panels chosen, a fresh download is left as it is. Buttons in Roblox's own signed
plugins stay blue.

## Known problems

Studio sometimes closes with "Device removed" while a place loads. This was seen
on an NVIDIA GTX 1070 with driver 580, and the cause is not known yet. Opening the
place again usually works. Reports with your graphics card and driver help.

## Tests

```bash
cargo test
```

One more test installs an older Studio and upgrades it, using Roblox's servers:

```bash
cargo test --no-default-features --test live -- --ignored
```

## Credits

[Vinegar](https://github.com/vinegarhq/vinegar) showed what Studio needs under
Wine. ReStudio downloads Wine builds from its sister project
[Kombucha](https://github.com/vinegarhq/kombucha). The font is Rubik (OFL).
On the sign-in page, "Re" is drawn from Nunito Sans (OFL). Roblox's own logo
comes from your Studio download and is not part of ReStudio.

ReStudio is GPL-3.0-only and is not affiliated with Roblox.
