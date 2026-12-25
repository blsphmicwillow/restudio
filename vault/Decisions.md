# Decisions

## Run the real Studio

**Why:** the goal is every feature, current with Roblox. A native editor of our own would always lack Play with Roblox's engine, Team Create and new features.
**Cost:** Wine stays underneath.

## No decompiled port

**Why:** decompiling does not give code that can be rebuilt, and a port made from it would copy Roblox's program.

## Always dark

**Why:** asked for. It also ends a fault: the desktop answers "dark" only after the window opens, so Studio was told "light" and drew a white border and white window buttons.

## A window over the sign-in button

**Why:** the button's colour is in a signed file. A window inside Studio's own did not work: Wine paints through it, and it flickered. A see-through window that belongs to Studio's stays right above it. The pointer goes through it, and it leaves when the real button's letters do.
**Cost:** it can trail a little while Studio is dragged. It needs X11, which Studio uses through Wine.

## No launcher page

**Why:** asked for. Starting ReStudio is starting Studio.

## Updates in a separate small process

**Why:** a window kept open only for updates used about 160 MB. The process uses about 27 MB.

## Change only the pictures of the sign-in page

**Why:** the logo and the background are plain files. The pages around it are signed plugins, and ReStudio does not touch those.

## Change two characters of Studio's program

**Why:** asked for: no blue in Studio, and colours to choose. Studio's themes are packed in its program. Two changed characters make it read them from its folder. "Roblox blue" with grey panels, chosen before the first change, leaves the program as Roblox made it.
**Cost:** the program no longer matches Roblox's signature. Studio opened and stayed signed in on 25 December 2026, but Roblox could refuse a changed program later, and its terms may not allow changing it. "Download Studio again" brings the original back.

## New colours wait for the next start

**Why:** asked for live colours. Studio reads its theme file once. It ignores the Windows message for changed colours, and a plugin that switched the theme made it crash. Work could be lost. So only the small Studio in the settings changes live.

## Signed plugins stay blue

**Why:** they carry a signature from Roblox. Getting around that is not something ReStudio does.
