# Status

Last updated: 2026-12-25

## Works (seen in tests)

- [x] First start installs Studio from Roblox's servers and opens it
- [x] Studio 0.751.0.7511605 reaches its sign-in screen on Wine 11.23
- [x] Graphics: DXVK 3.1.1 and OpenGL
- [x] Upgrading a real older Studio: 8 of 34 packages reused, 26 downloaded
- [x] The updater runs while Studio is open and stops with it
- [x] The sign-in page says "ROBLOX ReStudio"

All of the above ran on a cloud machine without a graphics card.

On the real computer (Arch, KDE on Wayland, GTX 1070):

- [x] ReStudio's window opens, and it installs and starts Studio
- [x] Signing in, and opening a place
- [x] Purple accent and tinted panels in Studio, "ReStudio" in its menu bar, our icon in the taskbar
- [x] ReStudio's own downloads of Wine (Kombucha), DXVK 3.2.1 and WebView2 install

## Problems

- The real computer's first DNS server does not answer, so lookups take about 3 seconds. Studio gives up on signing in after 3. ReStudio now makes Linux ask the next server after 1 second. Signing in worked after that.
- With Roblox's old web sign-in page, Studio on the real computer sometimes stays on "Loading Studio..." or fails with "Embedded Web Browser fail to load". ReStudio now asks for the new page, which does not use that browser. Why the old one fails is not known.
- Roblox renames the flag for the new page with each trial (it is at 4). When the old page comes back, look the name up again. See [[Inside Studio]].
- **Open:** while loading a place, Studio sometimes loses the graphics card and closes ("Device removed", `VK_ERROR_DEVICE_LOST`). Seen on the GTX 1070 with driver 580.196.11 and DXVK 3.2.1. It comes in clusters: 3 of 5 loads failed at one time, 0 of 18 shortly after with nothing changed. See [[Changes/2026-12-25]] for what was ruled out.

## Not tested yet

- [ ] Editing a place, pressing Play, plugins, Team Create
- [ ] Studio's own Vulkan graphics on a real card
- [ ] GNOME and other desktops
- [ ] Clicking "Sign in" through the purple brick, and its hover and pressed looks
- [ ] Windows dialogs in the dark colours
- [ ] The other accents, black panels and the light theme in Studio
- [ ] The "ReStudio" menu item with display scaling

## Next

1. Edit a place and press Play.
2. Lower the built-in browser's memory further.
