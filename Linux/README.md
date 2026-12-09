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

To install like other apps (binary, desktop entry, and icon under
`~/.local`, so Search can be the default browser):

```sh
Linux/scripts/install.sh
```

## Screenshot proof

```sh
bash scripts/shot.sh https://example.com shot.png
bash scripts/shot.sh https://example.com shot-light.png light
bash scripts/shot.sh https://example.com shot-dark.png dark
bash scripts/shot-restore.sh https://example.com shot-restore.png
bash scripts/check-runtime.sh
```

`shot-restore.sh` proves session restore across two runs.
`check-runtime.sh` shows the app log and the files a run writes:
session, history, and the compiled content filter.

This runs the app on a virtual X display and writes a PNG of the
window. It forces the X11 backend because WSLg otherwise claims the
window on its own Wayland socket.

## Milestones

1. **Done:** window, tabs, address field with completion, back,
   forward, reload, `Ctrl+L`, `Ctrl+T`, `Ctrl+W`, `Ctrl+D`, `Ctrl+F`,
   and `Ctrl+Shift+N` for a private tab. The chrome follows
   `Design.swift`: the palette pairs and metrics live in
   `core/src/design.rs` as tokens, the GTK stylesheet is generated
   from them, and the window follows the system light or dark scheme.
   No widget may hardcode a colour or a chrome size. As on the Mac,
   there is no header bar: the traffic lights and navigation doors
   sit in the column's first row, with only a hairline titlebar
   left for dragging the window; the page is a card
   inset by the card gap, and the address field is a pill that
   floats over the page only while `Ctrl+L` is in force.
2. **Done:** session restore on disk (restored tabs stay dormant until
   first shown), history with address completion, bookmarks with the
   Netscape file parser, downloads through the save dialog, find with
   a match count, private tabs on ephemeral network sessions, and the
   starter content blocker. WebKitGTK compiles the same content-rule
   JSON as WebKit through its filter store.
3. **Done:** settings window on `Ctrl+,`: appearance (light, dark,
   system), search engine with a custom template, and the blocker
   toggle. Preferences live in `prefs.json` beside the session. The
   default engine is Google, as on the Mac.
4. **Done:** bookmarks bar above the page (off unless asked for,
   overflow behind the menu button), and history, bookmarks, and
   downloads panels from the sidebar foot, each filterable and
   through the same design tokens. Downloads are recorded as they
   land, and closed tabs reopen with `Ctrl+Shift+T`, even across a
   restart.
5. **Done:** reader mode (`Ctrl+Shift+R` or the Reader button in
   the address pill) running the Mac app's own page scripts,
   extracted by `scripts/extract-js.py`, and hide-element
   (`Ctrl+Shift+H` to point, `Ctrl+Shift+Z` to bring back), with
   hidden things kept per site in `hidden.json` and reapplied
   before the page draws.
6. **Done:** page context menus (link, image, and media actions,
   Hide Element, Inspect Element, Site Information), a tab
   right-click menu, and the site card from the pill's lock: the
   connection and its certificate, copy address, print, per-site
   zoom (`Ctrl` `+`, `-`, `0`), the blocker and sound switches, and
   per-site camera, microphone, location, and notification
   permissions, asked about once and remembered.
7. **Done:** passwords in the desktop's Secret Service,
   as `app.search.Linux` items: the Mac app's own forms script
   watches sign-ins, a taken sign-in is offered once (Never is
   remembered per site), kept passwords fill empty sign-in boxes
   site-wide, HTTP challenges are answered from the cache, and
   Settings › Privacy carries the switches and the Passwords
   window (list, copy, forget, add).
8. **Done:** the import window (Settings › General, and the
   Passwords window's Bring in): Chromium-family profiles
   (Bookmarks, History, Login Data through the Local State key),
   Firefox profiles (places tree and history, logins through
   key4.db's wrapping when no primary password stands), a
   Netscape bookmarks file, and a passwords CSV. Copies are read,
   so both browsers can keep running.
9. **Done:** real site icons (each page loads its own, drawn small
   by the page and posted back, then cached per host), pinned tabs
   at the head of the sidebar (Pin Tab in the tab menu; closing a
   pin unpins it), Dusk (pages that stay light are darkened while
   Search is dark, measured per site and switched per site with
   `Ctrl+Shift+D`, paused everywhere with `Ctrl+Alt+Shift+D`;
   the darkening is the Mac's filter mode, since the colour
   twins ratchet too dark under WebKitGTK), Clear cookies and
   site data in Settings › Privacy, and tab sleeping: tabs left
   alone past the chosen
   wait (Settings › General) give their page back and wake where
   they were when next shown — the on-screen tab, pins, readers,
   loading or sounding pages, active downloads, typed input, and
   sites kept awake from their card stay up. The sleep is lighter
   than the Mac's: no snapshot picture; its sessionStorage is
   carried over, as on the Mac. And
   split tabs: two pages side by side in one tab (Split Tab in
   the tab menu; `Ctrl+Shift+Tab` hands the address field to the
   other pane), kept across restarts. Both panes are full
   pages: forms, veil, context menus, and the rest of the
   wiring are shared.
   And spaces (Settings › General, off unless asked for, as on
   the Mac): separate sets of tabs with sign-ins of their own,
   switched by the space buttons at the foot of the sidebar or
   `Ctrl+1` to `Ctrl+9`. The first space keeps the store from before spaces,
   so turning them on signs nobody out. A space's colour (its
   menu's Colour row) and wash strength (Subtle, Rich, Vivid)
   wash the chrome. A space can instead wear one of the Mac's
   ready-made gradients (its menu's Gradient row), running
   across the whole window at its strength; picking a colour
   takes the gradient away again. A gradient's grain tile
   is drawn, and a gradient of one's own can be shaped in
   the same menu (Custom gradient): two or three colours
   from the swatches, one of eight directions, and grain.
   Each space can also keep downloads in a folder
   of its own.
10. **Deferred on purpose:** Chrome extensions (WebKitGTK has no public
   extension host API), the custom DevTools panels, passkeys, iCloud
   sync, and the floating video window on Wayland.

## Known gaps against the Mac app

- Distribution WebKitGTK builds disable WebRTC today, so web video
  calls may fail where they work on macOS.
- No Chrome extension host, no custom inspector panels, no iCloud,
  and no Handoff. The built-in WebKitGTK inspector window is the
  interim answer for development tools. Passwords live in the
  desktop's Secret Service rather than iCloud Keychain, so there
  is no sync between machines.
- Dusk darkens the top frame only: telling a framed page runs
  through an in-frame evaluate WebKitGTK does not offer, so a
  framed page stays as its site made it while the page around
  it darkens.
