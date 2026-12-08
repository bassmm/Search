# Search for Linux

A Rust and GTK4 port of Search, built on WebKitGTK 6.0. It lives beside
the Mac app and does not change it. The full Mac feature set does not
carry over; see the milestone notes at the bottom.

## Layout

- `core/` is `search-core`, the platform-independent logic. Each module
  ports one Swift source file and translates its Swift regression tests.
- `app/` is `search-linux`, the GTK4 shell: window, header bar, tab
  column, address field, and one `WebKitWebView` per tab.
- `scripts/` holds the build, test, screenshot, and run helpers. They
  work from any checkout path and keep build output under
  `~/.cache/search-linux-target` when run in WSL.

## Build on Ubuntu or Debian

```sh
sudo apt install libgtk-4-dev libwebkitgtk-6.0-dev libadwaita-1-dev pkg-config
# or: bash scripts/install-deps.sh
bash scripts/build.sh
bash scripts/test-core.sh
```

Requires WebKitGTK 6.0, which means Ubuntu 24.04 or newer, current
Fedora, or Debian 13 or newer.

## Run it from Windows through WSL

```powershell
wsl -d Ubuntu-26.04 -- bash /mnt/c/Users/Bassam/Code/Search/Linux/scripts/run.sh
```

Adjust the path to wherever this repository lives. The window appears
on the Windows desktop through WSLg. Building inside the WSL home
folder is much faster than building on the Windows filesystem, which
is why the scripts point Cargo at `~/.cache/search-linux-target`.

## Screenshot proof

```sh
bash scripts/shot.sh https://example.com shot.png
```

This runs the app on a virtual X display and writes a PNG of the
window. It forces the X11 backend because WSLg otherwise claims the
window on its own Wayland socket.

## Milestones

1. **Now:** window, tabs, address field, back, forward, reload,
   `Ctrl+L`, `Ctrl+T`, and `Ctrl+W`. Core logic ports land with their
   translated tests first.
2. **Next:** session restore on disk, history, bookmarks, downloads,
   find, private tabs, and the content blocker. WebKitGTK compiles the
   same content-rule JSON as WebKit through its filter store.
3. **Later:** passwords through the freedesktop Secret Service, settings,
   and import from other browsers.
4. **Deferred on purpose:** Chrome extensions (WebKitGTK has no public
   extension host API), the custom DevTools panels, passkeys, iCloud
   sync, and the floating video window on Wayland.

## Known gaps against the Mac app

- Distribution WebKitGTK builds disable WebRTC today, so web video
  calls may fail where they work on macOS.
- No Chrome extension host, no custom inspector panels, no iCloud,
  no Handoff, and no Apple Passwords. The built-in WebKitGTK inspector
  window is the interim answer for development tools.
