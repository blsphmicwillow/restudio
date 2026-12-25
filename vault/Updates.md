# Updates

- Checked when Studio opens and every 5 minutes while it is open. With "Update in the background" on, also every 10 minutes while it is closed.
- Roblox's current version comes from `clientsettingscdn.roblox.com`, the packages from `setup.rbxcdn.com`.
- A new version is built in its own folder. Unchanged packages are shared with the installed one.
- It takes over at the next start, so an open Studio is never touched.
- The version before it stays. "Use this version" goes back to it, and ReStudio then waits for the next release.

## Numbers

Studio 0.751 has 34 packages, 599 MB to download. Moving from an older version downloaded 470 MB.

## Where Vinegar differs

Vinegar checks only when it starts, cannot start if that check fails, and updates in place.
