# Code map

| File | Does |
| --- | --- |
| `src/main.rs` | Commands |
| `src/remote.rs` | Asks Roblox for versions and packages |
| `src/update.rs` | Builds a new version beside the old one |
| `src/store.rs` | Installed versions, state and locks |
| `src/runtime.rs` | Wine, DXVK, WebView2, opening Studio, `watch` |
| `src/wine.rs` | Runs Windows programs |
| `src/wordmark.rs` | The sign-in logo |
| `src/desktop.rs` | Menu entry, links, background timer |
| `src/config.rs` | Settings |
| `src/colours.rs` | Studio's own colours |
| `src/ui/opening.rs` | The small window before Studio |
| `src/ui/app.rs` | Settings, versions and log |
| `src/ui/theme.rs` | Colours, sizes, fonts |
| `src/ui/button.rs` | The purple brick over Studio's "Sign in" button |
| `src/ui/wheel.rs` | The colour wheel and the small Studio beside it |
| `src/ui/menu.rs` | "ReStudio" in Studio's menu bar |
| `src/ui/overlay.rs` | Windows of ours over Studio's, for the two above |

Tests: `cargo test`. The live one downloads about 1 GB: `cargo test --no-default-features --test live -- --ignored`.
