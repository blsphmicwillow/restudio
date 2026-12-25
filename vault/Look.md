# Look

![[Pictures/ReStudio.png]]

- Name: **ROBLOX ReStudio**. "Roblox" is their trademark, so choose another name before publishing.
- Sign-in logo: Roblox's own logo and "Studio" are kept from the user's download. Only "Re" is added, in Nunito Sans Light (OFL). See `src/wordmark.rs`.
- Studio's own splash screen still says "Roblox Studio". That picture is inside the program file, which is signed.
- Colours: purple-tinted greys and one violet, `#a374ff`. Always dark, also for Studio, whose own settings can still choose light.
- Studio itself: blue becomes the colour chosen on the wheel in the settings (purple at first). A small Studio beside the wheel shows it while dragging. The new colour is as bright as the blue was, so text stays readable. Dark panels are grey, tinted (at first) or black. See `src/colours.rs` and [[Inside Studio]].
- "ReStudio" in Studio's menu bar opens the settings. It is a window of ours in the bar's own colours, in Rubik (`assets/menu.png`, 12.5 pixels, drawn with ImageMagick). It goes after "Help", or after the title when there is too little room.
- Studio's window has our icon in the taskbar.
- Sign-in background: Roblox's own picture with red and green swapped, which turns blue into purple. The "Sign in" button is blue inside a plugin signed by Roblox, so ReStudio lays a purple brick over it (`src/ui/button.rs`): eight studs, a violet gradient, a darker lower edge and a soft glow. Hovering brightens it and sends one sweep of light across. Pressing pushes it down.
- Icon: two interlocking pieces with brick studs, in two purples. It starts from the idea of Studio's own icon, but is mirrored, tilted the other way, rounded and has studs. See `assets/icon.svg`.
- Font: Rubik (OFL).
- The brick strip shows Studio's real packages. Width is download size, violet is new.

All colours, sizes and fonts are in `src/ui/theme.rs`.
