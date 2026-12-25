# How it works

1. `restudio` shows a small window and checks that Studio is installed. If not, it installs it (see [[Updates]]).
2. It gets Wine ready in a folder of its own, and applies the graphics choice and fast flags.
3. It puts "ReStudio" on the sign-in page (see [[Look]]).
4. It starts Studio. After 1.5 seconds the small window closes, unless Studio failed.
5. `restudio watch` stays while Studio is open. It looks for updates and keeps the log small.

There is no launcher page. Settings, versions and the log open from the right-click menu, or with `restudio settings` and `restudio log`.

## Why Wine is still there

Roblox publishes Studio only for Windows and macOS. Its code is closed, so running the real one on Linux needs Wine. See [[Decisions]].

## Where things are

| Folder | Contents |
| --- | --- |
| `~/.local/share/restudio/builds` | Studio versions |
| `~/.local/share/restudio/prefix` | Studio's Windows settings and sign-in |
| `~/.config/restudio/config.toml` | Settings |
| `~/.cache/restudio/studio.log` | Studio's log |

Places can be in any Linux folder. Studio sees the whole system as drive `Z:`.
