# Inside Studio

From reading version 0.751.0.7511605 and from its logs. Nothing of Studio's code was copied. ReStudio changes two characters of it, see below.

- `RobloxStudioBeta.exe` is 247 MB, not packed, with about 433,000 function entries.
- The interface is Qt 5. The sign-in and start pages are Lua plugins, signed by Roblox.
- Graphics code for Direct3D 11, Vulkan and OpenGL is inside. On a machine with only software graphics it skips Vulkan.
- It notices Wine and says so in its log. It runs anyway.
- It needs `apis.roblox.com` to start. Without it: "Trouble launching Studio".

## Themes

`FoundationLightTheme.json` and `FoundationDarkTheme.json` are Qt resources, packed with zlib inside the program and named `:/Platform/Base/QtUI/themes/...`. With `.` in place of `:` Studio reads them from its own folder. They colour the panels, borders, command bar and the buttons of plugins that ask for Studio's colours. The ribbon, Toolbox, Terrain Editor and some dialogs keep colours of their own.

## Settings file is moving

Studio warns that `ClientSettings/ClientAppSettings.json` in its own folder is the old place. The new one is `AppData\Local\Roblox\ClientSettings`. ReStudio writes both.

## Two sign-in pages

Roblox shows the new page (a Lua plugin, with our logo) to half of all computers, chosen from the computer's ID. The others get a web page in the built-in browser. `FIntStudioLoginPageRolloutPercent4` is that percentage, and ReStudio sets it to 100. The current name is in Roblox's flag list: `https://clientsettingscdn.roblox.com/v2/settings/application/PCStudioApp`.

## Memory on the sign-in page

Measured on the real computer on 25 December 2026, as each process's fair share (PSS).

| | Old web page | New page |
| --- | --- | --- |
| Studio | 820 MB | 890 MB |
| Crash handler | 60 MB | 60 MB |
| Built-in browser, 7 processes | 2,800 MB | not started |

Six of the browser's processes each hold about 400 MB of program code that they do not share. The likely reason is that `msedge.dll` is laid out in 512-byte steps, so Wine has to copy it instead of mapping it.

## Memory with a place open

Measured on the real computer on 25 December 2026 with an almost empty place (PSS).

| | Before | Now |
| --- | --- | --- |
| Studio | 2,811 MB | 2,751 MB |
| Built-in browser | 2,311 MB | 1,490 MB |
| All, with Wine | 5,321 MB | 4,421 MB |

The browser shows the Creator Store. It now runs graphics and network inside its main process. It reads that option only from `HKEY_LOCAL_MACHINE\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments`. The environment variable and the user's own key did nothing. Its storage process and page still hold about 400 MB each. Wine already uses the kernel's `ntsync` here.
