//! Search on Linux, milestone 2: the core browser.
//!
//! One window, tabs down the left, an address field with completion
//! from history and bookmarks, session restore, downloads, find,
//! private tabs, and the starter content blocker. Each piece ports
//! the matching Swift module's behaviour; `search-core` holds the
//! testable parts.

// GtkEntryCompletion and GtkListStore are deprecated since GTK 4.10
// in favour of popover-based completion. They still work today, so
// the address completion uses them until the popover rewrite.
#![allow(deprecated)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gtk4::gdk::{Key, ModifierType};
use gtk4::glib::value::ToValue;
use gtk4::glib::Propagation;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, EntryCompletion, EventControllerKey,
    GestureDrag, Label, ListBox, ListBoxRow, MenuButton, Orientation, Popover, ScrolledWindow, Stack,
};
use search_core::bookmarks::{Bookmark, Bookmarks};
use search_core::curtain::Curtain;
use search_core::design::Look;
use search_core::downloads::{DownloadState, Store as DownloadStore};
use search_core::history::History;
use search_core::prefs::Prefs;
use webkit6::prelude::*;
use webkit6::{
    FindOptions, NetworkSession, UserContentFilter, UserContentInjectedFrames, UserScript,
    UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebView,
};

mod passwords;

const APP_ID: &str = "app.search.Linux";
const FILTER_ID: &str = "search-starter-v1";

fn home_url() -> String {
    // Lets the screenshot script and headless runs pick the first page.
    std::env::var("SEARCH_LINUX_HOME_URL").unwrap_or_else(|_| "about:blank".to_string())
}

/// A name and password the page has just sent, held until it is
/// known whether the sign-in took.
struct SentSignIn {
    host: String,
    user: String,
    password: String,
    at_ms: u64,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_millis() as u64)
        .unwrap_or(0)
}

/// A string as a JavaScript literal, for values handed to a page.
fn js_literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

struct TabState {
    id: String,
    web: WebView,
    // The stack child: a paned holding the primary page, and the
    // partner page beside it while the tab is split.
    pane: gtk4::Paned,
    split_web: Option<WebView>,
    // Which pane the address field drives.
    split_focus: bool,
    split_url: String,
    split_title: String,
    split_loaded: bool,
    // Which space this tab belongs to; the sidebar shows only
    // the current space's rows.
    space: String,
    row: ListBoxRow,
    // Keeps the title label reachable for later tab work (unread dot);
    // the row hierarchy owns the widget itself.
    #[allow(dead_code)]
    label: Label,
    mark: Label,
    mark_icon: gtk4::Image,
    mark_stack: gtk4::Stack,
    // The row's close button, hidden while pinned: a pin is put
    // down by closing, never closed outright (see close_tab).
    close: Button,
    // A name given to the tab, shown instead of the page title.
    name: String,
    // The inline rename field, shown while renaming.
    rename_entry: Entry,
    pinned: bool,
    private: bool,
    loaded: bool,
    reading: bool,
    // Dusk has this tab's document darkened right now.
    dusk_darkened: bool,
    // What this tab's page measured, true dark by itself:
    // Ctrl+Shift+D chooses against it, as on the Mac.
    dusk_native: Option<bool>,
    // The document-start Dusk script installed for this
    // tab's next page, kept to take it off again.
    dusk_script: Option<UserScript>,
    // When the tab was last looked at, for putting it to sleep
    // and for closing it left alone.
    touched_ms: u64,
    // When the tab was last let go of (unpinned, or its name
    // taken away), epoch milliseconds; 0 when never. The later
    // of the two starts the closing clock, as on the Mac.
    let_go_ms: u64,
    // Put to sleep: the page is let go (about:blank), the title
    // and address kept, and selecting the tab wakes it.
    asleep: bool,
    // Where the page was scrolled when it fell asleep, to be
    // put back when it wakes.
    sleep_scroll: Option<f64>,
    // The page's sessionStorage held through sleep, and the
    // document-start script that writes it back on waking
    // (see kept). Memory only, never a private tab's.
    kept_storage: Option<String>,
    kept_script: Option<UserScript>,
    picking: bool,
    // The last load failed on its certificate, so the lock shows
    // the site as not secure.
    tls_bad: bool,
    // The selection the page told us on the last right-click,
    // with when: the Go to item reads it while it is fresh.
    selection_text: String,
    selection_at_ms: u64,
    // What the failed page says (Trouble, as on the Mac), the
    // address it failed at, and whether the Trouble page is up in
    // the partner pane: retries (see dns_retry) read them.
    failure: Option<String>,
    failed_at: Option<String>,
    trouble_showing: bool,
    failure_split: bool,
    // This tab's tries at a page that failed on its lookup, the
    // timer guard for them (bumped to cancel), as on the Mac.
    retry: search_core::dns_retry::Retry,
    retry_gen: u64,
    // Shield: each pane's main-frame host as last navigated to,
    // and whether the filters are on it right now.
    shield_host: Option<String>,
    shield_host_split: Option<String>,
    shield_on: bool,
    shield_on_split: bool,
    // The YouTube skipper now on each pane, and the state it
    // was put on for (so it is swapped only when that changes).
    yt_scripts: Vec<webkit6::UserScript>,
    yt_scripts_split: Vec<webkit6::UserScript>,
    yt_key: String,
    yt_key_split: String,
    // A sign-in the page just sent, held until the next page
    // judges it (see settle_sign_in).
    sent: Option<SentSignIn>,
    // The name a first step sent with, site and when: the name a
    // password-only second step is saved under.
    named: Option<(String, String, u64)>,
    veil_sheet: Option<UserStyleSheet>,
    // The partner pane's veil sheet, when split.
    veil_sheet_split: Option<UserStyleSheet>,
    url: String,
    title: String,
    // Keeps a private tab's ephemeral session alive for the tab's life.
    #[allow(dead_code)]
    session: Option<NetworkSession>,
}

/// One live download's controls (Fetching on the Mac, in
/// miniature): the engine's stop flags, its session (to resume
/// against), and WebKit's download object while it runs one.
struct EngineCtl {
    pause: std::sync::Arc<std::sync::atomic::AtomicBool>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    session: NetworkSession,
    download: Option<webkit6::Download>,
}

/// The custom filters' run-time state (CustomFilters on the
/// Mac): what the lists came to, and the guards that keep one
/// compile or refresh from answering over a newer one. The
/// lists, attempts and My filters text themselves live in the
/// preferences.
#[derive(Default)]
struct CustomState {
    rule_count: usize,
    skipped_count: usize,
    trouble: Option<String>,
    list_trouble: std::collections::HashMap<String, String>,
    last_updated: std::collections::HashMap<String, u64>,
    refreshing: bool,
    compiling: bool,
    revision: u64,
    refresh_gen: u64,
    updating: bool,
}

struct State {
    window: ApplicationWindow,
    stack: Stack,
    list: ListBox,
    entry: Entry,
    find_bar: GtkBox,
    // The Wi-Fi sign-in bar at the foot of the window, while a
    // sign-in network wants one (see captive).
    portal_bar: GtkBox,
    // The tab whose certificate failure is waiting on a look:
    // if the look finds a sign-in network, its page says so.
    portal_tls_pending: Mutex<Option<(String, bool)>>,
    portal: Mutex<search_core::captive::Portal>,
    pill: GtkBox,
    // A line told and taken away (the Mac's announce): exports
    // and saves say what they did here.
    announce_box: GtkBox,
    find_entry: Entry,
    find_label: Label,
    bookmark_button: Button,
    // The pill's leading button: the site card's door, its icon
    // saying what the connection is worth.
    lock_button: Button,
    // The site card popover and the tab it is about.
    site_card: Mutex<Option<(gtk4::Popover, String)>>,
    // A tab right-click menu, kept until the next one replaces it.
    tab_menu: Mutex<Option<gtk4::Widget>>,
    completion_model: gtk4::ListStore,
    // Keeps the design stylesheet provider alive and reloadable when
    // the system scheme changes.
    #[allow(dead_code)]
    css: gtk4::CssProvider,
    tabs: Mutex<Vec<TabState>>,
    history: Mutex<History>,
    bookmarks: Mutex<Bookmarks>,
    // Folders the bookmarks panel shows shut, by index path.
    bookmark_collapsed: Mutex<std::collections::HashSet<Vec<usize>>>,
    // Shield's compiled lists: the built-in one, and the user's
    // own (with the store identifiers they were saved under).
    shield_builtin: Mutex<Option<UserContentFilter>>,
    shield_builtin_id: Mutex<Option<String>>,
    shield_custom: Mutex<Vec<UserContentFilter>>,
    shield_custom_ids: Mutex<Vec<String>>,
    // The built-in list is being prepared; the first loads wait
    // for it (at most a second, once per launch), as on the Mac.
    shield_preparing: Mutex<bool>,
    shield_settled: Mutex<bool>,
    held_loads: Mutex<Vec<(String, bool, String)>>,
    shield_trouble: Mutex<Option<String>>,
    custom: Mutex<CustomState>,
    // The settings Privacy page's live bits, while it is up:
    // the paused-sites list and the custom filters' status line.
    paused_box: Mutex<Option<GtkBox>>,
    custom_status: Mutex<Option<Label>>,
    filter_list_box: Mutex<Option<GtkBox>>,
    download_sessions: Mutex<Vec<NetworkSession>>,
    // Live downloads by record id: the streaming engine's stop
    // flags (and its session, for resuming), or WebKit's own
    // download object for blob and data downloads.
    engines: Mutex<std::collections::HashMap<u64, EngineCtl>>,
    // A retry's destination, claimed by the next download its
    // session starts (so no save dialog again).
    retry_destination: Mutex<Option<(NetworkSession, String, u64)>>,
    // Helper web views replaying a retry, kept until claimed.
    download_helpers: Mutex<Vec<WebView>>,
    prefs: Mutex<Prefs>,
    prefs_path: PathBuf,
    settings_window: Mutex<Option<gtk4::Window>>,
    downloads: Mutex<DownloadStore>,
    // Kept passwords read this run, so an HTTP challenge can be
    // answered at once and a sign-in filled without asking the
    // keyring again. Secrets only, held in memory.
    passwords_cache: Mutex<Vec<(search_core::passwords::Kept, String)>>,
    passwords_warmed: Mutex<bool>,
    // Hosts whose icon download is already under way.
    favicon_fetching: Mutex<std::collections::HashSet<String>>,
    downloads_path: PathBuf,
    // The spaces and the one on screen. Until spaces are turned
    // on there is one Personal space with the default store.
    spaces: Mutex<Vec<SpaceState>>,
    current_space: Mutex<String>,
    // Each space's front tab, remembered while switching.
    space_front: Mutex<std::collections::HashMap<String, String>>,
    space_box: GtkBox,
    space_menu: Mutex<Option<gtk4::Popover>>,
    recent_closed: Mutex<Vec<search_core::session::Entry>>,
    bookmarks_bar: GtkBox,
    panels: Mutex<Panels>,
    curtain: Mutex<Curtain>,
    // Whether the frame is dark right now, for Dusk's sake: pages
    // darken only while it is.
    dark_frame: Mutex<bool>,
    // What each site measured this run (true, measured light).
    // Never written down, so the list cannot outlive History's
    // Clear, as on the Mac.
    dusk_seen: Mutex<std::collections::HashMap<String, bool>>,
    // Dusk paused everywhere for now (Ctrl+Alt+Shift+D):
    // forgotten when Search quits, as on the Mac.
    dusk_paused: Mutex<bool>,
    session_path: PathBuf,
    history_path: PathBuf,
    bookmarks_path: PathBuf,
    // The tabs Search closed by itself, kept a month (see
    // archive in core).
    archive: Mutex<search_core::archive::Archive>,
    archive_path: PathBuf,
}

type Shared = Arc<State>;

/// One space as the app holds it: its name and, unless it is the
/// first space, the network session whose store is its own.
struct SpaceState {
    id: String,
    name: String,
    colour: i32,
    strength: String,
    gradient: Option<search_core::design::SpaceGradient>,
    downloads: String,
    session: Option<NetworkSession>,
}

#[derive(Default)]
struct Panels {
    bookmarks: Option<gtk4::Popover>,
    history: Option<gtk4::Popover>,
    downloads: Option<gtk4::Popover>,
    archive: Option<gtk4::Popover>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelKind {
    Bookmarks,
    History,
    Downloads,
    Archive,
}

fn current_tab_id(state: &Shared) -> Option<String> {
    state.stack.visible_child_name().map(|name| name.to_string())
}

/// The page the address field drives: the focused pane's.
fn focused_web(tab: &TabState) -> WebView {
    if tab.split_focus {
        if let Some(partner) = &tab.split_web {
            return partner.clone();
        }
    }
    tab.web.clone()
}

/// The focused pane's address.
fn front_url(tab: &TabState) -> &str {
    if tab.split_focus && tab.split_web.is_some() {
        &tab.split_url
    } else {
        &tab.url
    }
}

fn current_web(state: &Shared) -> Option<WebView> {
    let visible = current_tab_id(state)?;
    state
        .tabs
        .lock()
        .unwrap()
        .iter()
        .find(|tab| tab.id == visible)
        .map(focused_web)
}

/// The colour index, strength and gradient the space on
/// screen wears.
fn current_space_look(
    state: &Shared,
) -> (i32, String, Option<search_core::design::SpaceGradient>) {
    let id = current_space_id(state);
    let spaces = state.spaces.lock().unwrap();
    spaces
        .iter()
        .find(|space| space.id == id)
        .map(|space| (space.colour, space.strength.clone(), space.gradient.clone()))
        .unwrap_or_default()
}

/// The grain tile as a PNG file, made once per darkness
/// and strength and kept beside the session: one small
/// tile of noise the same every launch (see design).
fn grain_png_path(dark: bool, strength: &str) -> Option<std::path::PathBuf> {
    let name = format!(
        "grain-{}-{}.png",
        if dark { "dark" } else { "light" },
        if strength.is_empty() { "subtle" } else { strength }
    );
    let path = search_core::paths::data_dir().join(name);
    if path.exists() {
        return Some(path);
    }
    let side = search_core::design::GRAIN_SIDE as i32;
    let rgba = search_core::design::grain_tile_rgba(dark, strength);
    let pixbuf = gtk4::gdk_pixbuf::Pixbuf::from_bytes(
        &gtk4::glib::Bytes::from(&rgba[..]),
        gtk4::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        side,
        side,
        side * 4,
    );
    let png = pixbuf.save_to_bufferv("png", &[]).ok()?;
    std::fs::write(&path, png).ok()?;
    Some(path)
}

/// The stylesheet for what the space on screen wears at
/// this darkness: its gradient across the window, with
/// its grain tile over it when it has one, else its
/// colour's wash.
fn current_stylesheet(state: &Shared, dark: bool) -> String {
    let (colour, strength, gradient) = current_space_look(state);
    let mut css = search_core::design::stylesheet_with_look(
        dark,
        colour,
        &strength,
        gradient.as_ref(),
    );
    if let Some(gradient) = &gradient {
        if gradient.grain && gradient.usable() {
            if let Some(css_gradient) =
                search_core::design::gradient_css(gradient, &strength, dark)
            {
                if let Some(path) = grain_png_path(dark, &strength) {
                    let url = path.to_string_lossy().replace('\\', "/");
                    css.push_str(&format!(
                        "window.search-app {{ background-image: url(\"file://{url}\"), {css_gradient}; }}\n"
                    ));
                }
            }
        }
    }
    css
}

/// Wash the chrome with the current space's colour, reloading
/// the stylesheet at the frame's current darkness.
fn apply_space_wash(state: &Shared) {
    let dark = *state.dark_frame.lock().unwrap();
    state.css.load_from_string(&current_stylesheet(state, dark));
}

/// Set a space's gradient, or take it away and give the
/// space back its colour; the wash follows at once when it
/// is the space on screen.
fn set_space_gradient(
    state: &Shared,
    space_id: &str,
    gradient: Option<search_core::design::SpaceGradient>,
) {
    {
        let mut spaces = state.spaces.lock().unwrap();
        if let Some(space) = spaces.iter_mut().find(|space| space.id == space_id) {
            space.gradient = gradient;
        }
    }
    if current_space_id(state) == space_id {
        apply_space_wash(state);
    }
    save_session(state);
}

/// The gradient a custom edit starts from: the space's own
/// usable one, or a first one made from its colour, as on
/// the Mac.
fn shown_space_gradient(state: &Shared, space_id: &str) -> Option<search_core::design::SpaceGradient> {
    let spaces = state.spaces.lock().unwrap();
    let space = spaces.iter().find(|space| space.id == space_id)?;
    Some(
        space
            .gradient
            .clone()
            .filter(|gradient| gradient.usable())
            .unwrap_or_else(|| search_core::design::gradient_starting(space.colour)),
    )
}

/// Change a space's own gradient by `change`, making a first
/// one from its colour when it has none, as on the Mac.
fn edit_space_gradient(
    state: &Shared,
    space_id: &str,
    change: impl FnOnce(&mut search_core::design::SpaceGradient),
) {
    let Some(mut gradient) = shown_space_gradient(state, space_id) else {
        return;
    };
    change(&mut gradient);
    set_space_gradient(state, space_id, Some(gradient));
}

/// Set a space's wash strength; the wash follows at once when
/// it is the space on screen.
fn set_space_strength(state: &Shared, space_id: &str, strength: &str) {
    {
        let mut spaces = state.spaces.lock().unwrap();
        if let Some(space) = spaces.iter_mut().find(|space| space.id == space_id) {
            space.strength = strength.to_string();
        }
    }
    if current_space_id(state) == space_id {
        apply_space_wash(state);
    }
    save_session(state);
}

/// Set a space's colour; the wash follows at once when it is
/// the space on screen.
fn set_space_colour(state: &Shared, space_id: &str, colour: i32) {
    {
        let mut spaces = state.spaces.lock().unwrap();
        if let Some(space) = spaces.iter_mut().find(|space| space.id == space_id) {
            space.colour = colour;
            // A colour picked replaces the gradient, as on the Mac.
            space.gradient = None;
        }
    }
    if current_space_id(state) == space_id {
        apply_space_wash(state);
    }
    save_session(state);
}

/// The space on screen's id.
fn current_space_id(state: &Shared) -> String {
    state.current_space.lock().unwrap().clone()
}

/// A space's own network session, made on its directories under
/// the data folder. The first space never gets one: it keeps
/// the default store, so turning spaces on signs nobody out.
fn space_session(state: &Shared, space_id: &str) -> Option<NetworkSession> {
    if space_id == search_core::session::FIRST_SPACE_ID {
        return None;
    }
    let spaces = state.spaces.lock().unwrap();
    spaces
        .iter()
        .find(|space| space.id == space_id)
        .and_then(|space| space.session.clone())
}

fn make_space_session(space_id: &str) -> NetworkSession {
    let base = search_core::paths::data_dir()
        .join("spaces")
        .join(space_id);
    let storage = base.join("storage");
    let cache = base.join("cache");
    let _ = std::fs::create_dir_all(&storage);
    let _ = std::fs::create_dir_all(&cache);
    NetworkSession::builder()
        .data_directory(storage.to_string_lossy().into_owned())
        .cache_directory(cache.to_string_lossy().into_owned())
        .build()
}

/// An id no space wears yet.
fn fresh_space_id(state: &Shared) -> String {
    let spaces = state.spaces.lock().unwrap();
    let mut n = spaces.len() + 1;
    loop {
        let id = format!("space-{n}");
        if !spaces.iter().any(|space| space.id == id) {
            return id;
        }
        n += 1;
    }
}

/// Switch the row of tabs to another space: remember where the
/// space left was, show the new one's front tab (making a blank
/// tab when it has none), as the Mac's goToSpace does.
fn switch_space(state: &Shared, space_id: &str) {
    let exists = {
        let spaces = state.spaces.lock().unwrap();
        spaces.iter().any(|space| space.id == space_id)
    };
    if !exists {
        return;
    }
    if let Some(front) = current_tab_id(state) {
        let old = current_space_id(state);
        state.space_front.lock().unwrap().insert(old, front);
    }
    *state.current_space.lock().unwrap() = space_id.to_string();
    refresh_space_buttons(state);
    sync_sidebar_order(state);
    let target = {
        let front = state
            .space_front
            .lock()
            .unwrap()
            .get(space_id)
            .cloned();
        let tabs = state.tabs.lock().unwrap();
        let in_space = |tab: &TabState| tab.space == space_id;
        front
            .and_then(|id| tabs.iter().find(|tab| tab.id == id && in_space(tab)).map(|tab| tab.id.clone()))
            .or_else(|| tabs.iter().find(|tab| in_space(tab)).map(|tab| tab.id.clone()))
    };
    match target {
        Some(id) => select_tab(state, &id),
        None => {
            add_tab(state, "about:blank", "", false, true);
        }
    }
    apply_space_wash(state);
    save_session(state);
}

/// A new space, empty and on screen, signed in nowhere else.
fn new_space(state: &Shared) {
    let id = fresh_space_id(state);
    let name = {
        let spaces = state.spaces.lock().unwrap();
        let mut n = spaces.len() + 1;
        loop {
            let candidate = format!("Space {n}");
            if !spaces.iter().any(|space| space.name == candidate) {
                break candidate;
            }
            n += 1;
        }
    };
    let session = make_space_session(&id);
    state.spaces.lock().unwrap().push(SpaceState {
        id: id.clone(),
        name,
        colour: 0,
        strength: String::new(),
        gradient: None,
        downloads: String::new(),
        session: Some(session),
    });
    switch_space(state, &id);
}

/// Close a space and its tabs, and erase its site data
/// with it, as on the Mac: a space signed in with the
/// others (the first, on the shared store) has no store of
/// its own to erase. Its downloads folder, if it chose one,
/// is the user's own and stays.
fn close_space(state: &Shared, space_id: &str) {
    let (remaining_first, tab_ids, owned_session) = {
        let mut spaces = state.spaces.lock().unwrap();
        if spaces.len() <= 1 || !spaces.iter().any(|space| space.id == space_id) {
            return;
        }
        let owned_session = spaces
            .iter()
            .find(|space| space.id == space_id)
            .and_then(|space| space.session.clone());
        spaces.retain(|space| space.id != space_id);
        let first = spaces[0].id.clone();
        let tabs = state.tabs.lock().unwrap();
        let ids: Vec<String> = tabs
            .iter()
            .filter(|tab| tab.space == space_id)
            .map(|tab| tab.id.clone())
            .collect();
        (first, ids, owned_session)
    };
    state.space_front.lock().unwrap().remove(space_id);
    switch_space(state, &remaining_first);
    for id in tab_ids {
        close_tab(state, &id);
    }
    if let Some(session) = owned_session {
        erase_space_store(&session, space_id);
    }
    refresh_space_buttons(state);
    save_session(state);
}

/// Erase a closed space's site data through its manager,
/// then its folder: the folder alone is not enough, as
/// WebKit still holds the cache in memory and writes it
/// back on the way out.
fn erase_space_store(session: &NetworkSession, space_id: &str) {
    let dir = search_core::paths::data_dir()
        .join("spaces")
        .join(space_id);
    let Some(manager) = session.website_data_manager() else {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let _ = std::fs::remove_dir_all(&dir);
    let manager_remove = manager.clone();
    let dir_guard = gtk4::glib::thread_guard::ThreadGuard::new(dir);
    manager.fetch(
        webkit6::WebsiteDataTypes::ALL,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let Ok(records) = result else {
                let _ = std::fs::remove_dir_all(dir_guard.get_ref());
                return;
            };
            let refs: Vec<&webkit6::WebsiteData> = records.iter().collect();
            manager_remove.remove(
                webkit6::WebsiteDataTypes::ALL,
                &refs,
                None::<&gtk4::gio::Cancellable>,
                move |_result| {
                    let _ = std::fs::remove_dir_all(dir_guard.get_ref());
                },
            );
        },
    );
}

/// Set (or clear, with empty) a space's downloads folder.
fn set_space_downloads(state: &Shared, space_id: &str, folder: &str) {
    {
        let mut spaces = state.spaces.lock().unwrap();
        if let Some(space) = spaces.iter_mut().find(|space| space.id == space_id) {
            space.downloads = folder.to_string();
        }
    }
    save_session(state);
}

/// Rename a space and redraw its button.
fn rename_space(state: &Shared, space_id: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    {
        let mut spaces = state.spaces.lock().unwrap();
        if let Some(space) = spaces.iter_mut().find(|space| space.id == space_id) {
            space.name = name.to_string();
        }
    }
    refresh_space_buttons(state);
    save_session(state);
}

/// Redraw the space buttons: one letter button per space while
/// spaces are on, the current one washed, nothing while off.
fn refresh_space_buttons(state: &Shared) {
    let on = state.prefs.lock().unwrap().spaces_on;
    state.space_box.set_visible(on);
    clear_box(&state.space_box);
    if !on {
        return;
    }
    let current = current_space_id(state);
    let spaces: Vec<(String, String)> = {
        let spaces = state.spaces.lock().unwrap();
        spaces.iter().map(|space| (space.id.clone(), space.name.clone())).collect()
    };
    for (id, name) in spaces {
        let initial: String = name
            .chars()
            .find(|ch| ch.is_alphanumeric())
            .map(|ch| ch.to_uppercase().collect())
            .unwrap_or_else(|| "?".to_string());
        let button = Button::with_label(&initial);
        button.add_css_class("search-space");
        if id == current {
            button.add_css_class("search-space-current");
        }
        button.set_tooltip_text(Some(&name));
        let state_click = state.clone();
        let id_click = id.clone();
        button.connect_clicked(move |button| {
            if current_space_id(&state_click) == id_click {
                show_space_menu(&state_click, button, &id_click);
            } else {
                switch_space(&state_click, &id_click);
            }
        });
        state.space_box.append(&button);
    }
}

/// The current space's menu, from its button: name it, make a
/// new space, or close this one.
fn show_space_menu(state: &Shared, anchor: &Button, space_id: &str) {
    let name_now = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .find(|space| space.id == space_id)
            .map(|space| space.name.clone())
            .unwrap_or_default()
    };
    let popover = gtk4::Popover::new();
    popover.set_parent(anchor);
    popover.set_position(gtk4::PositionType::Top);
    let content = GtkBox::new(Orientation::Vertical, 6);
    content.set_margin_start(10);
    content.set_margin_end(10);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_size_request(272, -1);
    let heading = Label::new(Some(&name_now));
    heading.add_css_class("search-settings-title");
    heading.set_xalign(0.0);
    content.append(&heading);
    let rename_row = GtkBox::new(Orientation::Horizontal, 6);
    let rename_entry = Entry::new();
    rename_entry.add_css_class("search-entry");
    rename_entry.set_text(&name_now);
    rename_entry.set_hexpand(true);
    let rename_button = Button::with_label("Rename");
    rename_button.add_css_class("search-door");
    rename_row.append(&rename_entry);
    rename_row.append(&rename_button);
    content.append(&rename_row);
    let colour_caption = Label::new(Some("Colour"));
    colour_caption.add_css_class("search-settings-caption");
    colour_caption.set_xalign(0.0);
    content.append(&colour_caption);
    let colour_row = GtkBox::new(Orientation::Horizontal, 4);
    let colour_now = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .find(|space| space.id == space_id)
            .map(|space| space.colour)
            .unwrap_or(0)
    };
    for (index, colour_name) in search_core::design::SPACE_COLOUR_NAMES.iter().enumerate() {
        let colour_button = Button::new();
        colour_button.set_size_request(22, 22);
        colour_button.set_tooltip_text(Some(colour_name));
        let css = gtk4::CssProvider::new();
        let background = if index == 0 {
            "background-color: transparent; \
             background-image: linear-gradient(45deg, transparent 44%, rgba(128,128,128,0.9) 44%, rgba(128,128,128,0.9) 56%, transparent 56%); \
             box-shadow: inset 0 0 0 1px rgba(128,128,128,0.9);"
                .to_string()
        } else {
            format!(
                "background-color: {}; background-image: none;",
                search_core::design::SPACE_COLOURS[index].hex()
            )
        };
        css.load_from_data(&format!(
            "button {{ {background} border-radius: 11px; }} \
             button.sel {{ box-shadow: inset 0 0 0 2px rgba(128,128,128,0.95); }}"
        ));
        colour_button
            .style_context()
            .add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        if index as i32 == colour_now {
            colour_button.add_css_class("sel");
        }
        let state_colour = state.clone();
        let id_colour = space_id.to_string();
        let popover_colour = popover.clone();
        colour_button.connect_clicked(move |_| {
            set_space_colour(&state_colour, &id_colour, index as i32);
            popover_colour.popdown();
        });
        colour_row.append(&colour_button);
    }
    content.append(&colour_row);
    let folder_now = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .find(|space| space.id == space_id)
            .map(|space| space.downloads.clone())
            .unwrap_or_default()
    };
    let folder_caption = Label::new(Some(&format!(
        "Downloads: {}",
        if folder_now.is_empty() {
            "the Settings folder".to_string()
        } else {
            folder_now.clone()
        }
    )));
    folder_caption.add_css_class("search-settings-caption");
    folder_caption.set_xalign(0.0);
    content.append(&folder_caption);
    let folder_button = Button::with_label("Choose Downloads Folder…");
    folder_button.add_css_class("search-door");
    folder_button.set_halign(gtk4::Align::Start);
    content.append(&folder_button);
    if !folder_now.is_empty() {
        let reset_button = Button::with_label("Use the Settings Folder");
        reset_button.add_css_class("search-door");
        reset_button.set_halign(gtk4::Align::Start);
        let state_reset = state.clone();
        let id_reset = space_id.to_string();
        let popover_reset = popover.clone();
        reset_button.connect_clicked(move |_| {
            set_space_downloads(&state_reset, &id_reset, "");
            popover_reset.popdown();
        });
        content.append(&reset_button);
    }
    {
        let state_folder = state.clone();
        let id_folder = space_id.to_string();
        let popover_folder = popover.clone();
        folder_button.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Downloads folder")
                .build();
            let state_done = state_folder.clone();
            let id_done = id_folder.clone();
            let popover_done = popover_folder.clone();
            let parent = state_folder.window.clone();
            dialog.select_folder(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            set_space_downloads(
                                &state_done,
                                &id_done,
                                &path.to_string_lossy(),
                            );
                        }
                    }
                    popover_done.popdown();
                },
            );
        });
    }
    // The wash strength, as on the Mac's space menu.
    let strength_row = GtkBox::new(Orientation::Horizontal, 6);
    strength_row.set_margin_top(8);
    let strength_label = gtk4::Label::new(Some("Wash"));
    strength_row.append(&strength_label);
    let strength_now = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .find(|space| space.id == space_id)
            .map(|space| space.strength.clone())
            .unwrap_or_default()
    };
    for (value, name) in [("", "Subtle"), ("rich", "Rich"), ("vivid", "Vivid")] {
        let state_button = (*state).clone();
        let space_id = space_id.to_string();
        let button = Button::with_label(name);
        button.add_css_class("search-door");
        if value == strength_now {
            button.add_css_class("search-space-current");
        }
        button.connect_clicked(move |_| {
            set_space_strength(&state_button, &space_id, value);
        });
        strength_row.append(&button);
    }
    content.append(&strength_row);

    // The ready-made gradients, as on the Mac's Colour…
    // picker. Picking one keeps the direction and grain the
    // space's gradient had; Off gives the space its colour
    // back.
    let gradient_row = GtkBox::new(Orientation::Horizontal, 6);
    gradient_row.set_margin_top(8);
    let gradient_label = gtk4::Label::new(Some("Gradient"));
    gradient_row.append(&gradient_label);
    let gradient_now = shown_space_gradient(state, space_id);
    {
        let state_off = (*state).clone();
        let id_off = space_id.to_string();
        let off = Button::with_label("Off");
        off.add_css_class("search-door");
        if gradient_now.is_none() {
            off.add_css_class("search-space-current");
        }
        off.connect_clicked(move |_| {
            set_space_gradient(&state_off, &id_off, None);
        });
        gradient_row.append(&off);
    }
    for (name, preset) in search_core::design::gradient_presets() {
        let state_button = (*state).clone();
        let button_id = space_id.to_string();
        let button = Button::new();
        button.set_size_request(22, 22);
        button.set_tooltip_text(Some(name));
        let css = gtk4::CssProvider::new();
        css.load_from_data(&format!(
            "button {{ background-image: linear-gradient({}deg, {}); \
             background-color: transparent; border-radius: 11px; }} \
             button.sel {{ box-shadow: inset 0 0 0 2px rgba(128,128,128,0.95); }}",
            preset.angle as i32,
            preset.colours.join(", ")
        ));
        button
            .style_context()
            .add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        if let Some(current) = &gradient_now {
            if current.colours == preset.colours {
                button.add_css_class("sel");
            }
        }
        button.connect_clicked(move |_| {
            let current = {
                let spaces = state_button.spaces.lock().unwrap();
                spaces
                    .iter()
                    .find(|space| space.id == button_id)
                    .and_then(|space| space.gradient.clone())
                    .filter(|gradient| gradient.usable())
            };
            let mut gradient = preset.clone();
            if let Some(current) = current {
                gradient.angle = current.angle;
                gradient.grain = current.grain;
            }
            set_space_gradient(&state_button, &button_id, Some(gradient));
        });
        gradient_row.append(&button);
    }
    content.append(&gradient_row);

    // A gradient of one's own, as on the Mac's Colour…
    // picker: colour wells fed by a swatch grid, a direction,
    // and its grain. Every pick lands at once.
    {
        use std::cell::{Cell, RefCell};
        use std::rc::Rc;
        type Gradient = search_core::design::SpaceGradient;
        let dot = |hex: &str, label: &str| {
            let button = Button::new();
            button.set_size_request(22, 22);
            button.set_tooltip_text(Some(label));
            let css = gtk4::CssProvider::new();
            css.load_from_data(&format!(
                "button {{ background-color: {hex}; background-image: none; border-radius: 11px; }} \
                 button.sel {{ box-shadow: inset 0 0 0 2px rgba(128,128,128,0.95); }}"
            ));
            button
                .style_context()
                .add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
            button
        };
        let well = Rc::new(Cell::new(0usize));
        let refreshing = Rc::new(Cell::new(false));
        let wells_row = GtkBox::new(Orientation::Horizontal, 6);
        let swatch_buttons: Rc<RefCell<Vec<(String, Button)>>> = Rc::new(RefCell::new(Vec::new()));
        let direction_buttons: Rc<RefCell<Vec<(f64, Button)>>> =
            Rc::new(RefCell::new(Vec::new()));
        let grain_switch = gtk4::Switch::new();
        let custom_box = GtkBox::new(Orientation::Vertical, 6);
        custom_box.set_margin_top(6);
        let custom_toggle = Button::with_label("Custom gradient");
        custom_toggle.add_css_class("search-door");
        custom_toggle.set_halign(gtk4::Align::Start);
        custom_toggle.set_margin_top(8);

        // Re-ring the wells, swatches and directions, and put
        // the grain switch where the gradient has it. The step
        // button is built inside it, so it reaches this through
        // a cell filled in just after.
        let after_edit_cell: Rc<RefCell<Option<Rc<dyn Fn()>>>> =
            Rc::new(RefCell::new(None));
        let after_edit: Rc<dyn Fn()> = {
            let state = (*state).clone();
            let id = space_id.to_string();
            let well = well.clone();
            let refreshing = refreshing.clone();
            let wells_row = wells_row.clone();
            let swatch_buttons = swatch_buttons.clone();
            let direction_buttons = direction_buttons.clone();
            let grain_switch = grain_switch.clone();
            let custom_toggle = custom_toggle.clone();
            let after_edit_cell = after_edit_cell.clone();
            Rc::new(move || {
                refreshing.set(true);
                let Some(gradient) = shown_space_gradient(&state, &id) else {
                    refreshing.set(false);
                    return;
                };
                if well.get() >= gradient.colours.len() {
                    well.set(gradient.colours.len().saturating_sub(1));
                }
                // Wells, rebuilt.
                while let Some(child) = wells_row.first_child() {
                    wells_row.remove(&child);
                }
                for (index, hex) in gradient.colours.iter().enumerate() {
                    let name =
                        search_core::design::gradient_swatches()
                            .iter()
                            .find(|(_, swatch)| swatch == hex)
                            .map(|(name, _)| *name)
                            .unwrap_or("Colour");
                    let button = dot(hex, name);
                    if index == well.get() {
                        button.add_css_class("sel");
                    }
                    let well_click = well.clone();
                    let state_click = state.clone();
                    let id_click = id.clone();
                    let swatches_click = swatch_buttons.clone();
                    let wells_click = wells_row.clone();
                    button.connect_clicked(move |_| {
                        well_click.set(index);
                        // Re-ring without rebuilding: same walk
                        // as the outer one, over stored buttons.
                        let current = shown_space_gradient(&state_click, &id_click);
                        let colours = current
                            .as_ref()
                            .map(|gradient| gradient.colours.clone())
                            .unwrap_or_default();
                        let mut child = wells_click.first_child();
                        let mut at = 0;
                        while let Some(widget) = child {
                            let next = widget.next_sibling();
                            if let Ok(button) = widget.downcast::<Button>() {
                                if at == index {
                                    button.add_css_class("sel");
                                } else {
                                    button.remove_css_class("sel");
                                }
                            }
                            child = next;
                            at += 1;
                        }
                        for (swatch_hex, swatch_button) in swatches_click.borrow().iter() {
                            let on = colours.get(index) == Some(swatch_hex);
                            if on {
                                swatch_button.add_css_class("sel");
                            } else {
                                swatch_button.remove_css_class("sel");
                            }
                        }
                    });
                    wells_row.append(&button);
                }
                // Plus below the most colours, minus at it.
                let at_most = gradient.colours.len() >= Gradient::MOST;
                let step = Button::with_label(if at_most { "−" } else { "+" });
                step.set_size_request(22, 22);
                step.set_tooltip_text(Some(if at_most {
                    "Remove the Last Colour"
                } else {
                    "Add a Colour"
                }));
                let state_step = state.clone();
                let id_step = id.clone();
                let well_step = well.clone();
                let after_step = after_edit_cell.clone();
                step.connect_clicked(move |_| {
                    if at_most {
                        edit_space_gradient(&state_step, &id_step, |gradient| {
                            gradient.colours.pop();
                        });
                        if well_step.get() > 0 {
                            well_step.set(well_step.get() - 1);
                        }
                    } else {
                        edit_space_gradient(&state_step, &id_step, |gradient| {
                            if let Some(last) = gradient.colours.last().cloned() {
                                gradient.colours.push(last);
                            }
                        });
                        if let Some(now) = shown_space_gradient(&state_step, &id_step) {
                            well_step.set(now.colours.len().saturating_sub(1));
                        }
                    }
                    if let Some(refresh_now) = after_step.borrow().clone() {
                        refresh_now();
                    }
                });
                wells_row.append(&step);
                // Swatches ring on the well's colour.
                let well_hex = gradient.colours.get(well.get()).cloned();
                for (hex, button) in swatch_buttons.borrow().iter() {
                    if well_hex.as_deref() == Some(hex.as_str()) {
                        button.add_css_class("sel");
                    } else {
                        button.remove_css_class("sel");
                    }
                }
                for (direction, button) in direction_buttons.borrow().iter() {
                    if gradient.angle.round() as i64 == *direction as i64 {
                        button.add_css_class("search-space-current");
                    } else {
                        button.remove_css_class("search-space-current");
                    }
                }
                grain_switch.set_active(gradient.grain);
                let custom = search_core::design::gradient_presets()
                    .iter()
                    .all(|(_, preset)| preset.colours != gradient.colours);
                if custom {
                    custom_toggle.add_css_class("search-space-current");
                } else {
                    custom_toggle.remove_css_class("search-space-current");
                }
                refreshing.set(false);
            })
        };
        *after_edit_cell.borrow_mut() = Some(after_edit.clone());

        // The swatch grid the wells feed from.
        let grid = gtk4::Grid::new();
        grid.set_column_spacing(6);
        grid.set_row_spacing(6);
        for (index, (name, hex)) in search_core::design::gradient_swatches().into_iter().enumerate()
        {
            let button = dot(&hex, name);
            let state_pick = (*state).clone();
            let id_pick = space_id.to_string();
            let well_pick = well.clone();
            let after_pick = after_edit.clone();
            let hex_pick = hex.clone();
            button.connect_clicked(move |_| {
                let at = well_pick.get();
                edit_space_gradient(&state_pick, &id_pick, |gradient| {
                    if at < gradient.colours.len() {
                        gradient.colours[at] = hex_pick.clone();
                    }
                });
                after_pick();
            });
            grid.attach(&button, (index % 7) as i32, (index / 7) as i32, 1, 1);
            swatch_buttons.borrow_mut().push((hex, button));
        }
        // The eight directions.
        let direction_row = GtkBox::new(Orientation::Horizontal, 2);
        for (angle, glyph, name) in [
            (0.0, "↑", "Up"),
            (45.0, "↗", "Up and right"),
            (90.0, "→", "Right"),
            (135.0, "↘", "Down and right"),
            (180.0, "↓", "Down"),
            (225.0, "↙", "Down and left"),
            (270.0, "←", "Left"),
            (315.0, "↖", "Up and left"),
        ] {
            let button = Button::with_label(glyph);
            button.set_tooltip_text(Some(name));
            let state_dir = (*state).clone();
            let id_dir = space_id.to_string();
            let after_dir = after_edit.clone();
            button.connect_clicked(move |_| {
                edit_space_gradient(&state_dir, &id_dir, |gradient| {
                    gradient.angle = angle;
                });
                after_dir();
            });
            direction_buttons.borrow_mut().push((angle, button.clone()));
            direction_row.append(&button);
        }

        let grain_row = GtkBox::new(Orientation::Horizontal, 6);
        let grain_label = Label::new(Some("Grain"));
        grain_row.append(&grain_label);
        grain_row.append(&grain_switch);
        {
            let state_grain = (*state).clone();
            let id_grain = space_id.to_string();
            let refreshing_grain = refreshing.clone();
            let after_grain = after_edit.clone();
            grain_switch.connect_state_set(move |_, on| {
                if refreshing_grain.get() {
                    return Propagation::Proceed;
                }
                edit_space_gradient(&state_grain, &id_grain, |gradient| {
                    gradient.grain = on;
                });
                after_grain();
                Propagation::Proceed
            });
        }

        custom_box.append(&wells_row);
        custom_box.append(&grid);
        custom_box.append(&direction_row);
        custom_box.append(&grain_row);
        {
            let custom_box_toggle = custom_box.clone();
            custom_toggle.connect_clicked(move |_| {
                let shown = custom_box_toggle.is_visible();
                custom_box_toggle.set_visible(!shown);
            });
        }
        let own_gradient = {
            let spaces = state.spaces.lock().unwrap();
            spaces
                .iter()
                .find(|space| space.id == space_id)
                .and_then(|space| space.gradient.clone())
        };
        let starts_custom = own_gradient
            .as_ref()
            .filter(|gradient| gradient.usable())
            .is_some_and(|gradient| {
                search_core::design::gradient_presets()
                    .iter()
                    .all(|(_, preset)| preset.colours != gradient.colours)
            });
        custom_box.set_visible(starts_custom);
        content.append(&custom_toggle);
        content.append(&custom_box);
        after_edit();
    }

    let new_button = Button::with_label("New Space");
    new_button.add_css_class("search-door");
    new_button.set_halign(gtk4::Align::Start);
    content.append(&new_button);
    let can_close = state.spaces.lock().unwrap().len() > 1;
    let close_button = Button::with_label("Close Space…");
    close_button.add_css_class("search-door");
    close_button.set_halign(gtk4::Align::Start);
    close_button.set_visible(can_close);
    content.append(&close_button);
    popover.set_child(Some(&content));
    *state.space_menu.lock().unwrap() = Some(popover.clone());
    {
        let state_r = state.clone();
        let id_r = space_id.to_string();
        let entry_r = rename_entry.clone();
        let popover_r = popover.clone();
        rename_button.connect_clicked(move |_| {
            rename_space(&state_r, &id_r, &entry_r.text());
            popover_r.popdown();
        });
        let state_e = state.clone();
        let id_e = space_id.to_string();
        let popover_e = popover.clone();
        rename_entry.connect_activate(move |entry| {
            rename_space(&state_e, &id_e, &entry.text());
            popover_e.popdown();
        });
    }
    {
        let state_n = state.clone();
        let popover_n = popover.clone();
        new_button.connect_clicked(move |_| {
            popover_n.popdown();
            new_space(&state_n);
        });
    }
    {
        let state_c = state.clone();
        let id_c = space_id.to_string();
        let popover_c = popover.clone();
        close_button.connect_clicked(move |_| {
            popover_c.popdown();
            let dialog = gtk4::AlertDialog::builder().build();
            dialog.set_message("Close this space?");
            dialog.set_detail("Its tabs are closed. This can't be undone.");
            dialog.set_buttons(&["Cancel", "Close Space"]);
            dialog.set_cancel_button(0);
            dialog.set_default_button(0);
            let state_done = state_c.clone();
            let id_done = id_c.clone();
            let parent = state_c.window.clone();
            dialog.choose(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if result == Ok(1) {
                        close_space(&state_done, &id_done);
                    }
                },
            );
        });
    }
    popover.popup();
    rename_entry.grab_focus();
    rename_entry.select_region(0, -1);
}

fn save_session(state: &Shared) {
    let visible = current_tab_id(state);
    let space_defs: Vec<search_core::session::SpaceDef> = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .map(|space| search_core::session::SpaceDef {
                id: space.id.clone(),
                name: space.name.clone(),
                colour: space.colour,
                downloads: space.downloads.clone(),
                strength: space.strength.clone(),
                gradient: space.gradient.clone(),
            })
            .collect()
    };
    let tabs = state.tabs.lock().unwrap();
    let mut entries = Vec::new();
    let mut active = 0usize;
    // Grouped by space, in space order, each space's tabs in
    // their row order (pins first, as the row draws them).
    for def in &space_defs {
        for tab in tabs.iter().filter(|tab| tab.space == def.id) {
            if tab.private || tab.url.is_empty() || tab.url == "about:blank" {
                continue;
            }
            if visible.as_deref() == Some(tab.id.as_str()) {
                active = entries.len();
            }
            entries.push(search_core::session::Entry {
                url: tab.url.clone(),
                title: tab.title.clone(),
                pinned: tab.pinned,
                name: tab.name.clone(),
                split_url: if tab.split_web.is_some() {
                    tab.split_url.clone()
                } else {
                    String::new()
                },
                space: tab.space.clone(),
                // The front tab is being looked at now; the
                // rest keep when they were last looked at, so
                // the closing clock counts across quits.
                touched: if visible.as_deref() == Some(tab.id.as_str()) {
                    now_ms() / 1000
                } else {
                    tab.touched_ms / 1000
                },
                let_go: tab.let_go_ms / 1000,
            });
        }
    }
    let shape = search_core::session::Shape {
        tabs: entries,
        active,
        recently_closed: state.recent_closed.lock().unwrap().clone(),
        spaces: space_defs,
        active_space: current_space_id(state),
    };
    search_core::session::write(&state.session_path, &shape);
}

fn record_history(state: &Shared, tab_id: &str) {
    let (url, title, private) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.url.clone(), tab.title.clone(), tab.private)
    };
    if private {
        return;
    }
    let mut history = state.history.lock().unwrap();
    history.record(&url, &title);
    history.save(&state.history_path);
    drop(history);
    refresh_completion(state);
}

fn display_host_path(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest.to_string())
        .unwrap_or_else(|| url.to_string())
}

fn refresh_completion(state: &Shared) {
    let model = &state.completion_model;
    model.clear();
    let mut rows: Vec<(String, String)> = Vec::new();
    {
        let bookmarks = state.bookmarks.lock().unwrap();
        for (title, url) in bookmarks.sites() {
            rows.push((display_host_path(&url), url));
            let _ = title;
        }
    }
    {
        let history = state.history.lock().unwrap();
        for visit in history.recent() {
            if !rows.iter().any(|(_, url)| *url == visit.url) {
                rows.push((display_host_path(&visit.url), visit.url));
            }
        }
    }
    for (display, url) in rows {
        let iter = model.append();
        model.set_value(&iter, 0, &display.to_value());
        model.set_value(&iter, 1, &url.to_value());
    }
}

fn update_bookmark_icon(state: &Shared) {
    let bookmarked = {
        let tabs = state.tabs.lock().unwrap();
        let visible = current_tab_id(state);
        let current = visible
            .as_ref()
            .and_then(|id| tabs.iter().find(|tab| &tab.id == id));
        match current {
            Some(tab) => state.bookmarks.lock().unwrap().contains(front_url(tab)),
            None => false,
        }
    };
    let icon = if bookmarked {
        "starred-symbolic"
    } else {
        "non-starred-symbolic"
    };
    state
        .bookmark_button
        .set_icon_name(icon);
}

/// Say a line and take it away (the Mac's announce).
fn announce(state: &Shared, text: &str) {
    if let Some(label) = state
        .announce_box
        .first_child()
        .and_then(|child| child.downcast::<Label>().ok())
    {
        label.set_text(text);
    }
    state.announce_box.set_visible(true);
    let ann = state.announce_box.clone();
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(3500), move || {
        ann.set_visible(false);
    });
}

/// File › Export Bookmarks… (BookmarksExport.swift): the
/// bookmarks as a bookmarks page any browser can import, under
/// "Search Bookmarks.html" in the downloads folder.
fn export_bookmarks(state: &Shared) {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let folder = {
        let space_folder = current_tab_id(state)
            .and_then(|id| {
                state
                    .tabs
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| tab.space.clone())
            })
            .and_then(|space_id| {
                state
                    .spaces
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|space| space.id == space_id)
                    .map(|space| space.downloads.clone())
            });
        state
            .prefs
            .lock()
            .unwrap()
            .folder_for_download(space_folder.as_deref().unwrap_or(""), &home)
    };
    let _ = std::fs::create_dir_all(&folder);
    // The in-process chooser, not the portal's: a save that
    // waits on a portal that never answers is a save that
    // never happens.
    let chooser = gtk4::FileChooserDialog::new(
        Some("Export Bookmarks"),
        Some(&state.window),
        gtk4::FileChooserAction::Save,
        &[
            ("_Cancel", gtk4::ResponseType::Cancel),
            ("_Export", gtk4::ResponseType::Accept),
        ],
    );
    chooser.set_modal(true);
    let _ = chooser.set_current_folder(Some(&gtk4::gio::File::for_path(&folder)));
    chooser.set_current_name("Search Bookmarks.html");
    let state_done = state.clone();
    chooser.connect_response(move |dialog, response| {
        if response == gtk4::ResponseType::Accept {
            if let Some(path) = dialog.file().and_then(|file| file.path()) {
                let roots = state_done.bookmarks.lock().unwrap().roots.clone();
                let text = search_core::bookmarks::html(&roots);
                match std::fs::write(&path, text) {
                    Ok(()) => {
                        let count = search_core::bookmarks::count(&roots);
                        announce(
                            &state_done,
                            &if count == 1 {
                                "1 bookmark exported".to_string()
                            } else {
                                format!("{count} bookmarks exported")
                            },
                        );
                    }
                    Err(error) => announce(
                        &state_done,
                        &format!("Couldn't save the bookmarks: {error}"),
                    ),
                }
            }
        }
        dialog.hide();
    });
    chooser.show();
}

fn toggle_bookmark(state: &Shared) {
    let (url, title) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(id) = current_tab_id(state) else {
            return;
        };
        let Some(tab) = tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        (tab.url.clone(), tab.title.clone())
    };
    if url.is_empty() || url == "about:blank" {
        return;
    }
    let mut bookmarks = state.bookmarks.lock().unwrap();
    bookmarks.toggle(&title, &url);
    bookmarks.save(&state.bookmarks_path);
    drop(bookmarks);
    update_bookmark_icon(state);
    refresh_completion(state);
    refresh_bookmarks_bar(state);
}

fn shield_store() -> webkit6::UserContentFilterStore {
    let dir = search_core::paths::filters_dir();
    let _ = std::fs::create_dir_all(&dir);
    webkit6::UserContentFilterStore::new(&dir.to_string_lossy())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The lists a pane runs while Shield is on for it: the
/// built-in one, then the user's own while they are enabled.
fn shield_filters(state: &Shared) -> Vec<UserContentFilter> {
    let mut filters = Vec::new();
    if let Some(builtin) = state.shield_builtin.lock().unwrap().clone() {
        filters.push(builtin);
    }
    if state.prefs.lock().unwrap().custom_filters_enabled {
        filters.extend(state.shield_custom.lock().unwrap().iter().cloned());
    }
    filters
}

/// Whether Shield runs on a pane: on, and not paused on its
/// host (Shield.tune).
fn shield_pane_on(state: &Shared, host: Option<&str>) -> bool {
    let prefs = state.prefs.lock().unwrap();
    if !prefs.blocker_enabled {
        return false;
    }
    match host {
        Some(host) => !search_core::shield::is_paused(&prefs.blocker_paused, host),
        None => true,
    }
}

/// Put the filters on one pane, or take them off: only when
/// what should run changed, or when forced (a new set of lists
/// was installed, and the old ones come off first).
fn apply_shield_pane(state: &Shared, tab_id: &str, split: bool, force: bool) {
    let (web, on, current) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let (host, current, web) = if split {
            (
                tab.shield_host_split.clone(),
                tab.shield_on_split,
                tab.split_web.clone(),
            )
        } else {
            (tab.shield_host.clone(), tab.shield_on, Some(tab.web.clone()))
        };
        let on = shield_pane_on(state, host.as_deref());
        (web, on, current)
    };
    if on == current && !force {
        return;
    }
    {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if split {
                tab.shield_on_split = on;
            } else {
                tab.shield_on = on;
            }
        }
    }
    let Some(web) = web else { return };
    if let Some(manager) = web.user_content_manager() {
        manager.remove_all_filters();
        if on {
            for filter in shield_filters(state) {
                manager.add_filter(&filter);
            }
        }
    }
}

/// Retune every pane (Shield.apply): the lists changed, were
/// paused, or Shield itself was turned on or off.
fn apply_shield_all(state: &Shared) {
    let panes: Vec<(String, bool)> = {
        let tabs = state.tabs.lock().unwrap();
        let mut out = Vec::new();
        for tab in tabs.iter() {
            out.push((tab.id.clone(), false));
            if tab.split_web.is_some() {
                out.push((tab.id.clone(), true));
            }
        }
        out
    };
    for (tab_id, split) in panes {
        apply_shield_pane(state, &tab_id, split, true);
        retune_youtube(state, &tab_id, split);
    }
}

/// The YouTube skipper follows Shield on a pane (YouTubeAds.
/// scripts): on while Shield runs there, off while it does
/// not, swapped only when that changes.
fn retune_youtube(state: &Shared, tab_id: &str, split: bool) {
    let (web, host, key) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let (host, web, key) = if split {
            (
                tab.shield_host_split.clone(),
                tab.split_web.clone(),
                tab.yt_key_split.clone(),
            )
        } else {
            (
                tab.shield_host.clone(),
                Some(tab.web.clone()),
                tab.yt_key.clone(),
            )
        };
        (web, host, key)
    };
    let want = if shield_pane_on(state, host.as_deref()) {
        "on"
    } else {
        "off"
    };
    if key == want {
        return;
    }
    let old: Vec<webkit6::UserScript> = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        if split {
            tab.yt_key_split = want.to_string();
            std::mem::take(&mut tab.yt_scripts_split)
        } else {
            tab.yt_key = want.to_string();
            std::mem::take(&mut tab.yt_scripts)
        }
    };
    let Some(web) = web else { return };
    if let Some(manager) = web.user_content_manager() {
        for script in &old {
            manager.remove_script(script);
        }
        if want == "on" {
            let script = UserScript::new(
                &search_core::youtube::skipper_script(search_core::youtube::HOSTS),
                UserContentInjectedFrames::AllFrames,
                UserScriptInjectionTime::Start,
                &[],
                &[],
            );
            manager.add_script(&script);
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
                if split {
                    tab.yt_scripts_split = vec![script];
                } else {
                    tab.yt_scripts = vec![script];
                }
            }
        }
    }
}

/// A pane's main frame is going somewhere: remember its host
/// and tune it (Shield.tune). The host is kept even while a
/// list is still compiling.
fn tune_shield_pane(state: &Shared, tab_id: &str, split: bool, uri: &str) {
    let host = search_core::prefs::host_of(uri);
    {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if split {
                tab.shield_host_split = host;
            } else {
                tab.shield_host = host;
            }
        }
    }
    apply_shield_pane(state, tab_id, split, false);
    retune_youtube(state, tab_id, split);
}

/// Load a pane's page, holding the first loads of the launch
/// until the built-in list is ready — at most a second, once
/// (Shield.whenReady). Later loads go at once.
fn shield_load(state: &Shared, tab_id: &str, split: bool, url: &str) {
    let hold = {
        let settled = *state.shield_settled.lock().unwrap();
        let preparing = *state.shield_preparing.lock().unwrap();
        !settled && preparing
    };
    if hold {
        state
            .held_loads
            .lock()
            .unwrap()
            .push((tab_id.to_string(), split, url.to_string()));
    } else {
        load_pane(state, tab_id, split, url);
    }
}

fn load_pane(state: &Shared, tab_id: &str, split: bool, url: &str) {
    let web = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        if split {
            tab.split_web.clone().unwrap_or_else(|| tab.web.clone())
        } else {
            tab.web.clone()
        }
    };
    web.load_uri(url);
}

/// The first loads are held no longer: the list is ready, it
/// failed, or the second is up.
fn settle_release(state: &Shared) {
    {
        let mut settled = state.shield_settled.lock().unwrap();
        if *settled {
            return;
        }
        *settled = true;
    }
    *state.shield_preparing.lock().unwrap() = false;
    let held: Vec<(String, bool, String)> =
        std::mem::take(&mut *state.held_loads.lock().unwrap());
    for (tab_id, split, url) in held {
        load_pane(state, &tab_id, split, &url);
    }
}

/// Compile the built-in list (Shield.compile): its identifier
/// is the hash of its rules, as the dictionary order is not
/// stable between launches.
fn shield_compile_builtin(state: &Shared) {
    if !state.prefs.lock().unwrap().blocker_enabled {
        settle_release(state);
        return;
    }
    *state.shield_preparing.lock().unwrap() = true;
    let json = search_core::shield::default_rules_json();
    let identifier = format!("office-shield-{}", sha256_hex(json.as_bytes()));
    let source = gtk4::glib::Bytes::from(json.as_bytes());
    let store = shield_store();
    let state_cb = state.clone();
    // The starter list's old identifier goes too, once.
    store.clone().remove(FILTER_ID, None::<&gtk4::gio::Cancellable>, move |_| {
        let state_save = state_cb.clone();
        let store_save = store.clone();
        let identifier_save = identifier.clone();
        store.save(
            &identifier,
            &source,
            None::<&gtk4::gio::Cancellable>,
            move |result| {
                match result {
                    Ok(filter) => {
                        let previous = state_save
                            .shield_builtin_id
                            .lock()
                            .unwrap()
                            .replace(identifier_save.clone());
                        *state_save.shield_builtin.lock().unwrap() = Some(filter);
                        *state_save.shield_trouble.lock().unwrap() = None;
                        if let Some(old) = previous {
                            if old != identifier_save {
                                store_save.remove(
                                    &old,
                                    None::<&gtk4::gio::Cancellable>,
                                    |_| {},
                                );
                            }
                        }
                        apply_shield_all(&state_save);
                    }
                    Err(error) => {
                        let text = format!("{error}");
                        eprintln!("content filter failed to compile: {text}");
                        *state_save.shield_trouble.lock().unwrap() = Some(text);
                    }
                }
                settle_release(&state_save);
            },
        );
    });
}

/// Compile what is on: the built-in list, and the user's own
/// while enabled. The first loads wait at most a second for
/// the built-in list to be ready.
fn compile_filter(state: &Shared) {
    let enabled = state.prefs.lock().unwrap().blocker_enabled;
    if !enabled {
        settle_release(state);
        return;
    }
    {
        let settled = *state.shield_settled.lock().unwrap();
        if !settled {
            let state_wait = state.clone();
            gtk4::glib::timeout_add_local_once(
                std::time::Duration::from_secs(1),
                move || settle_release(&state_wait),
            );
        }
    }
    shield_compile_builtin(state);
    custom_compile(state);
}

/// Where subscription downloads are kept between runs
/// (CustomFilters' cache folder).
fn custom_cache_dir() -> std::path::PathBuf {
    search_core::paths::data_dir().join("Shield Filters")
}

fn custom_cache_file(url: &str) -> std::path::PathBuf {
    custom_cache_dir().join(sha256_hex(url.as_bytes()))
}

fn custom_cache_date(url: &str) -> Option<u64> {
    let modified = std::fs::metadata(custom_cache_file(url)).ok()?.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// The settings switch, told the moment it moves.
fn custom_toggled(state: &Shared, on: bool) {
    if on {
        custom_start(state);
    } else {
        custom_set_enabled_off(state);
    }
}

/// Switched on from Settings: compile what's cached, then
/// look for list updates that are due.
fn custom_start(state: &Shared) {
    {
        let lists = state.prefs.lock().unwrap().filter_lists.clone();
        let mut custom = state.custom.lock().unwrap();
        for list in &lists {
            if let Some(date) = custom_cache_date(list) {
                custom.last_updated.insert(list.clone(), date);
            }
        }
    }
    custom_compile(state);
    custom_update(state, false);
}

/// Switched off: the custom lists come off every pane, and no
/// refresh or compile answers over the switch.
fn custom_set_enabled_off(state: &Shared) {
    {
        let mut custom = state.custom.lock().unwrap();
        custom.revision += 1;
        custom.refresh_gen += 1;
        custom.updating = false;
        custom.refreshing = false;
        custom.compiling = false;
    }
    let old_ids: Vec<String> = {
        let mut ids = state.shield_custom_ids.lock().unwrap();
        std::mem::take(&mut *ids)
    };
    *state.shield_custom.lock().unwrap() = Vec::new();
    let store = shield_store();
    for id in old_ids {
        store.remove(&id, None::<&gtk4::gio::Cancellable>, |_| {});
    }
    apply_shield_all(state);
    refresh_custom_status(state);
}

/// Save My filters (Settings), and recompile.
fn custom_save_my_filters(state: &Shared, text: &str) {
    {
        let mut prefs = state.prefs.lock().unwrap();
        if prefs.my_filters == text {
            return;
        }
        prefs.my_filters = text.to_string();
        prefs.save(&state.prefs_path);
    }
    custom_compile(state);
}

/// Add a subscription (Settings): normalized, not already
/// there. Returns whether it was added.
fn custom_add_list(state: &Shared, text: &str) -> bool {
    let Some(url) = search_core::filter_rules::subscription_url(text) else {
        return false;
    };
    {
        let mut prefs = state.prefs.lock().unwrap();
        if prefs.filter_lists.contains(&url) {
            return false;
        }
        prefs.filter_lists.push(url);
        prefs.save(&state.prefs_path);
    }
    custom_compile(state);
    custom_update(state, false);
    true
}

/// Remove a subscription (Settings): its cache goes with it.
fn custom_remove_list(state: &Shared, url: &str) {
    {
        let mut prefs = state.prefs.lock().unwrap();
        prefs.filter_lists.retain(|list| list != url);
        prefs.filter_attempts.remove(url);
        prefs.save(&state.prefs_path);
    }
    {
        let mut custom = state.custom.lock().unwrap();
        custom.list_trouble.remove(url);
        custom.last_updated.remove(url);
    }
    let _ = std::fs::remove_file(custom_cache_file(url));
    custom_compile(state);
    custom_schedule(state);
}

/// Compile the user's lists: My filters first, then each
/// cached subscription, converted on a thread (a big list
/// takes a while) and saved chunk by chunk. The last working
/// set stays installed until every new chunk is ready.
fn custom_compile(state: &Shared) {
    let (enabled, my_filters, lists) = {
        let prefs = state.prefs.lock().unwrap();
        (
            prefs.custom_filters_enabled,
            prefs.my_filters.clone(),
            prefs.filter_lists.clone(),
        )
    };
    let gen = {
        let mut custom = state.custom.lock().unwrap();
        custom.revision += 1;
        custom.revision
    };
    if !enabled {
        return;
    }
    {
        let mut custom = state.custom.lock().unwrap();
        custom.compiling = true;
    }
    refresh_custom_status(state);
    // (chunks, count, skipped) from the conversion thread.
    let slot: Arc<
        Mutex<Option<(Vec<(String, String)>, usize, usize)>>,
    > = Arc::new(Mutex::new(None));
    let slot_thread = slot.clone();
    std::thread::spawn(move || {
        let mut texts = vec![my_filters];
        for url in &lists {
            if let Ok(text) = std::fs::read_to_string(custom_cache_file(url)) {
                texts.push(text);
            }
        }
        let converted = search_core::filter_rules::convert(&texts.join("\n"));
        let mut chunks: Vec<(String, String)> = Vec::new();
        for (index, chunk) in converted.chunks.iter().enumerate() {
            let json = serde_json::to_string(&serde_json::Value::Array(chunk.clone()))
                .unwrap_or_else(|_| "[]".to_string());
            let identifier = format!(
                "office-shield-custom-{}-{}",
                sha256_hex(json.as_bytes()),
                index + 1
            );
            chunks.push((identifier, json));
        }
        *slot_thread.lock().unwrap() =
            Some((chunks, converted.count, converted.skipped));
    });
    let state_done = state.clone();
    gtk4::glib::timeout_add_local(
        std::time::Duration::from_millis(100),
        move || match slot.lock().unwrap().take() {
            Some((chunks, count, skipped)) => {
                custom_save_chunks(&state_done, gen, chunks, count, skipped, 0, Vec::new());
                gtk4::glib::ControlFlow::Break
            }
            None => gtk4::glib::ControlFlow::Continue,
        },
    );
}

/// Save the converted chunks one at a time; a newer compile
/// (a bumped revision) abandons the rest.
fn custom_save_chunks(
    state: &Shared,
    gen: u64,
    chunks: Vec<(String, String)>,
    count: usize,
    skipped: usize,
    index: usize,
    mut saved: Vec<UserContentFilter>,
) {
    if state.custom.lock().unwrap().revision != gen {
        return;
    }
    if index >= chunks.len() {
        custom_install(state, gen, chunks, count, skipped, saved);
        return;
    }
    let (identifier, json) = &chunks[index];
    let source = gtk4::glib::Bytes::from(json.as_bytes());
    let store = shield_store();
    let state_save = state.clone();
    let chunks_save = chunks.clone();
    let identifier_save = identifier.clone();
    store.save(
        identifier,
        &source,
        None::<&gtk4::gio::Cancellable>,
        move |result| match result {
            Ok(filter) => {
                saved.push(filter);
                let _ = &identifier_save;
                custom_save_chunks(
                    &state_save,
                    gen,
                    chunks_save,
                    count,
                    skipped,
                    index + 1,
                    saved,
                );
            }
            Err(error) => {
                custom_compile_failed(&state_save, gen, &format!("{error}"));
            }
        },
    );
}

/// Every chunk saved: the new set goes in, the counts are
/// said, and identifiers no longer in use leave the store.
fn custom_install(
    state: &Shared,
    gen: u64,
    chunks: Vec<(String, String)>,
    count: usize,
    skipped: usize,
    filters: Vec<UserContentFilter>,
) {
    if state.custom.lock().unwrap().revision != gen {
        return;
    }
    let new_ids: Vec<String> = chunks.iter().map(|(id, _)| id.clone()).collect();
    let old_ids = {
        let mut ids = state.shield_custom_ids.lock().unwrap();
        std::mem::replace(&mut *ids, new_ids.clone())
    };
    *state.shield_custom.lock().unwrap() = filters;
    {
        let mut custom = state.custom.lock().unwrap();
        custom.rule_count = count;
        custom.skipped_count = skipped;
        custom.trouble = None;
        custom.compiling = false;
    }
    let store = shield_store();
    for old in old_ids {
        if !new_ids.contains(&old) {
            store.remove(&old, None::<&gtk4::gio::Cancellable>, |_| {});
        }
    }
    apply_shield_all(state);
    refresh_custom_status(state);
}

fn custom_compile_failed(state: &Shared, gen: u64, message: &str) {
    let mut custom = state.custom.lock().unwrap();
    if custom.revision != gen {
        return;
    }
    custom.trouble = Some(message.to_string());
    custom.compiling = false;
    drop(custom);
    refresh_custom_status(state);
}

/// The rules line in Settings, kept current while it is up:
/// the count, and what is being said about refreshes.
fn refresh_custom_status(state: &Shared) {
    let Some(label) = state.custom_status.lock().unwrap().clone() else {
        return;
    };
    let (text, detail) = {
        let custom = state.custom.lock().unwrap();
        let detail = custom.trouble.clone().or_else(|| {
            if custom.refreshing {
                Some("Updating subscriptions…".to_string())
            } else if custom.compiling {
                Some("Preparing filters, this can take a few minutes…".to_string())
            } else {
                None
            }
        });
        (
            format!("{} rules, {} skipped", custom.rule_count, custom.skipped_count),
            detail,
        )
    };
    label.set_text(&match detail {
        Some(detail) => format!("{text}\n{detail}"),
        None => text,
    });
}

/// Refresh the subscriptions that are due (daily): compile
/// from the cache first so a slow subscription never holds up
/// the rules already available. One refresh at a time.
fn custom_update(state: &Shared, force: bool) {
    let (enabled, due) = {
        let prefs = state.prefs.lock().unwrap();
        let cutoff = now_ms() as f64 / 1000.0 - 86_400.0;
        let due = prefs
            .filter_lists
            .iter()
            .filter(|url| force || prefs.filter_attempts.get(*url).copied().unwrap_or(0.0) <= cutoff)
            .cloned()
            .collect::<Vec<String>>();
        (prefs.custom_filters_enabled, due)
    };
    if !enabled {
        return;
    }
    {
        let mut custom = state.custom.lock().unwrap();
        if custom.updating {
            return;
        }
        if due.is_empty() {
            drop(custom);
            custom_schedule(state);
            return;
        }
        custom.updating = true;
        custom.refreshing = true;
    }
    // Each due list's attempt is written down before it goes
    // out, as on the Mac.
    {
        let now = now_ms() as f64 / 1000.0;
        let mut prefs = state.prefs.lock().unwrap();
        for url in &due {
            prefs.filter_attempts.insert(url.clone(), now);
        }
        prefs.save(&state.prefs_path);
    }
    refresh_custom_status(state);
    let slot: Arc<Mutex<Option<Vec<(String, Result<(), String>)>>>> =
        Arc::new(Mutex::new(None));
    let slot_thread = slot.clone();
    let due_thread = due.clone();
    std::thread::spawn(move || {
        let mut results = Vec::new();
        for url in &due_thread {
            results.push((url.clone(), custom_fetch_one(url)));
        }
        *slot_thread.lock().unwrap() = Some(results);
    });
    let state_done = state.clone();
    gtk4::glib::timeout_add_local(
        std::time::Duration::from_millis(200),
        move || match slot.lock().unwrap().take() {
            Some(results) => {
                let mut changed = false;
                {
                    let mut custom = state_done.custom.lock().unwrap();
                    custom.updating = false;
                    custom.refreshing = false;
                    let now = now_ms() / 1000;
                    for (url, result) in &results {
                        match result {
                            Ok(()) => {
                                changed = true;
                                custom.last_updated.insert(url.clone(), now);
                                custom.list_trouble.remove(url);
                            }
                            Err(message) => {
                                custom
                                    .list_trouble
                                    .insert(url.clone(), message.clone());
                            }
                        }
                    }
                }
                if changed {
                    custom_compile(&state_done);
                }
                custom_schedule(&state_done);
                refresh_custom_status(&state_done);
                gtk4::glib::ControlFlow::Break
            }
            None => gtk4::glib::ControlFlow::Continue,
        },
    );
}

/// One subscription down: fetched, checked, and written to the
/// cache atomically. The errors are CustomFilters' words.
fn custom_fetch_one(url: &str) -> Result<(), String> {
    let bytes = https_get(url)?;
    if bytes.len() > 50_000_000 {
        return Err("Filter lists can be up to 50 MB".to_string());
    }
    if std::str::from_utf8(&bytes).is_err() {
        return Err("The list isn't UTF-8 text".to_string());
    }
    let dir = custom_cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{e}"))?;
    let file = custom_cache_file(url);
    let tmp = dir.join("downloading");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{e}"))?;
    std::fs::rename(&tmp, &file).map_err(|e| format!("{e}"))
}

/// The next refresh, a day at most from the earliest attempt.
fn custom_schedule(state: &Shared) {
    let gen = {
        let mut custom = state.custom.lock().unwrap();
        custom.refresh_gen += 1;
        custom.refresh_gen
    };
    let wait_secs: Option<u64> = {
        let prefs = state.prefs.lock().unwrap();
        if !prefs.custom_filters_enabled || prefs.filter_lists.is_empty() {
            return;
        }
        let earliest = prefs
            .filter_lists
            .iter()
            .map(|url| prefs.filter_attempts.get(url).copied().unwrap_or(0.0))
            .fold(f64::INFINITY, f64::min);
        let now = now_ms() as f64 / 1000.0;
        let wait = (earliest + 86_400.0 - now).clamp(0.0, 86_400.0);
        Some(wait as u64)
    };
    let Some(wait) = wait_secs else { return };
    let state_after = state.clone();
    gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_secs(wait),
        move || {
            if state_after.custom.lock().unwrap().refresh_gen == gen {
                custom_update(&state_after, false);
            }
        },
    );
}

const HTTPS_REFUSED: &str = "The server refused the HTTPS download";
const HTTPS_TOO_LARGE: &str = "Filter lists can be up to 50 MB";

/// One HTTPS GET of a subscription address: redirects only to
/// other subscription addresses, 2xx only, 50 MB at most.
/// Written out because gio has no HTTP client; the lists are
/// plain text over HTTP/1.1 (chunked or content-length).
fn https_get(url: &str) -> Result<Vec<u8>, String> {
    use std::io::{Read, Write};
    let mut current = url.to_string();
    for _ in 0..10 {
        let (host, port, path) = https_parts(&current).ok_or(HTTPS_REFUSED)?;
        let stream = https_connect(&host, port)?;
        let connector =
            native_tls::TlsConnector::new().map_err(|_| HTTPS_REFUSED.to_string())?;
        let mut tls = connector
            .connect(&host, stream)
            .map_err(|_| HTTPS_REFUSED.to_string())?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Search\r\n\
             Accept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        tls.write_all(request.as_bytes())
            .map_err(|_| HTTPS_REFUSED.to_string())?;
        let mut raw: Vec<u8> = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            match tls.read(&mut buf) {
                Ok(0) => break,
                Ok(read) => {
                    raw.extend_from_slice(&buf[..read]);
                    if raw.len() > 50_000_000 {
                        return Err(HTTPS_TOO_LARGE.to_string());
                    }
                }
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&raw).to_string();
        let status: u16 = text
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.parse().ok())
            .ok_or(HTTPS_REFUSED)?;
        let header = |name: &str| -> Option<String> {
            text.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.trim().eq_ignore_ascii_case(name) {
                    Some(value.trim().to_string())
                } else {
                    None
                }
            })
        };
        if [301, 302, 303, 307, 308].contains(&status) {
            let location = header("location").ok_or(HTTPS_REFUSED)?;
            let absolute = resolve_redirect(&current, &location);
            current = search_core::filter_rules::subscription_url(&absolute)
                .ok_or(HTTPS_REFUSED)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(HTTPS_REFUSED.to_string());
        }
        let body_start = text.find("\r\n\r\n").map(|at| at + 4).unwrap_or(text.len());
        let body = &raw[body_start..];
        if header("transfer-encoding")
            .map(|value| value.to_lowercase().contains("chunked"))
            .unwrap_or(false)
        {
            return decode_chunked(body).ok_or(HTTPS_REFUSED.to_string());
        }
        return Ok(body.to_vec());
    }
    Err(HTTPS_REFUSED.to_string())
}

fn https_parts(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let host = &inner[..close];
        let tail = &inner[close + 1..];
        let port = if tail.is_empty() {
            443
        } else {
            tail.strip_prefix(':')?.parse().ok()?
        };
        (host.to_string(), port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host.to_string(), port.parse().ok()?),
            None => (authority.to_string(), 443),
        }
    };
    let mut path = rest[authority_end..].to_string();
    if path.is_empty() {
        path = "/".to_string();
    } else if path.starts_with('?') {
        path = format!("/{path}");
    }
    Some((host, port, path))
}

fn https_connect(host: &str, port: u16) -> Result<std::net::TcpStream, String> {
    use std::net::ToSocketAddrs;
    let mut addrs = (host, port)
        .to_socket_addrs()
        .map_err(|_| HTTPS_REFUSED.to_string())?;
    let addr = addrs.next().ok_or(HTTPS_REFUSED)?;
    let stream = std::net::TcpStream::connect_timeout(
        &addr,
        std::time::Duration::from_secs(15),
    )
    .map_err(|_| HTTPS_REFUSED.to_string())?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(15)));
    Ok(stream)
}

fn resolve_redirect(current: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    let origin_end = current
        .get(9..)
        .and_then(|tail| tail.find('/').map(|at| at + 9))
        .unwrap_or(current.len());
    if let Some(rest) = location.strip_prefix('/') {
        format!("{}/{}", &current[..origin_end], rest)
    } else {
        format!("{current}{location}")
    }
}

fn decode_chunked(body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&rest[..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.trim().split(';').next()?, 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if rest.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}
/// its space's own when set, else Settings', else ~/Downloads.
/// A session no space claims (the default store) is the first
/// space's.
/// The paused-sites list in Settings, rebuilt from the
/// preferences (ShieldSettings' ForEach).
fn rebuild_paused_list(state: &Shared) {
    let Some(box_) = state.paused_box.lock().unwrap().clone() else {
        return;
    };
    clear_box(&box_);
    let paused = {
        let prefs = state.prefs.lock().unwrap();
        let mut sites = prefs.blocker_paused.clone();
        sites.sort();
        sites
    };
    for host in paused {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let label = Label::new(Some(&host));
        label.set_hexpand(true);
        label.set_xalign(0.0);
        let remove = Button::with_label("Remove");
        remove.add_css_class("search-door");
        remove.set_tooltip_text(Some(&format!("Remove {host} from sites Shield is off for")));
        {
            let state_remove = state.clone();
            let host_remove = host.clone();
            remove.connect_clicked(move |_| {
                {
                    let mut prefs = state_remove.prefs.lock().unwrap();
                    search_core::shield::pause(&mut prefs.blocker_paused, &host_remove, false);
                    prefs.save(&state_remove.prefs_path);
                }
                apply_shield_all(&state_remove);
                rebuild_paused_list(&state_remove);
            });
        }
        row.append(&label);
        row.append(&remove);
        box_.append(&row);
    }
}

/// The subscription list in Settings, rebuilt from the
/// preferences and the last looks' answers.
fn rebuild_filter_list(state: &Shared) {
    let Some(box_) = state.filter_list_box.lock().unwrap().clone() else {
        return;
    };
    clear_box(&box_);
    let lists = state.prefs.lock().unwrap().filter_lists.clone();
    for url in lists {
        let (status, trouble) = {
            let custom = state.custom.lock().unwrap();
            (
                custom.last_updated.get(&url).copied(),
                custom.list_trouble.get(&url).cloned(),
            )
        };
        let status_text = match (trouble, status) {
            (Some(trouble), Some(date)) => {
                format!("{trouble}. Last updated {}", format_epoch(date))
            }
            (Some(trouble), None) => trouble,
            (None, Some(date)) => format!("Last updated {}", format_epoch(date)),
            (None, None) => String::new(),
        };
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let label = Label::new(Some(&url));
        label.set_hexpand(true);
        label.set_xalign(0.0);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        let status_label = Label::new(Some(&status_text));
        status_label.add_css_class("search-settings-caption");
        let remove = Button::with_label("Remove");
        remove.add_css_class("search-door");
        remove.set_tooltip_text(Some(&format!("Remove subscription {url}")));
        {
            let state_remove = state.clone();
            let url_remove = url.clone();
            remove.connect_clicked(move |_| {
                custom_remove_list(&state_remove, &url_remove);
                rebuild_filter_list(&state_remove);
            });
        }
        row.append(&label);
        row.append(&status_label);
        row.append(&remove);
        box_.append(&row);
    }
}

/// An epoch second as an abbreviated date and short time, as
/// the Mac formats a list's last update.
fn format_epoch(secs: u64) -> String {
    // Civil-from-days (Howard Hinnant's algorithm).
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let hour24 = tod / 3600;
    let minute = (tod % 3600) / 60;
    let (hour, suffix) = if hour24 == 0 {
        (12, "AM")
    } else if hour24 < 12 {
        (hour24, "AM")
    } else if hour24 == 12 {
        (12, "PM")
    } else {
        (hour24 - 12, "PM")
    };
    format!(
        "{} {}, {} at {}:{:02} {}",
        MONTHS[(month - 1) as usize],
        day,
        year,
        hour,
        minute,
        suffix
    )
}

/// Keep WebKit's download object (and its session) by its
/// record, so it can be cancelled and retried.
fn retain_webkit_download(
    state: &Shared,
    id: u64,
    session: &NetworkSession,
    download: &webkit6::Download,
) {
    state.engines.lock().unwrap().insert(
        id,
        EngineCtl {
            pause: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            session: session.clone(),
            download: Some(download.clone()),
        },
    );
}

/// Let go of a finished WebKit download object; the session
/// stays by the record for a retry.
fn drop_webkit_download(state: &Shared, id: u64) {
    if let Some(ctl) = state.engines.lock().unwrap().get_mut(&id) {
        ctl.download = None;
    }
}

/// Refresh the downloads panel if it is up (progress ticks do
/// not know its widgets; the rebuild is the refresh).
fn refresh_downloads_panel_soft(state: &Shared) {
    if let Some((popover, list, search)) =
        stored_panel_widgets(state, PanelKind::Downloads)
    {
        if popover.is_visible() {
            refresh_panel(state, PanelKind::Downloads, &list, &search);
        }
    }
}

/// What the streaming engine tells the main thread.
enum EngineEvent {
    Progress(u64, u64),
    Paused(u64, u64),
    Done,
    Failed(String),
}

/// Start (or resume) the streaming engine for a record: its
/// cookies are gathered from the session first, then its own
/// thread fetches, with a Range when resuming.
fn engine_start(
    state: &Shared,
    id: u64,
    url: &str,
    path: &str,
    session: &NetworkSession,
) {
    let resume_from = {
        let store = state.downloads.lock().unwrap();
        match store.get(id) {
            Some(record) if record.received > 0 => std::fs::metadata(path)
                .map(|meta| meta.len())
                .unwrap_or(0),
            _ => 0,
        }
    };
    let state_cookies = state.clone();
    let url_owned = url.to_string();
    let path_owned = path.to_string();
    let session_owned = session.clone();
    let spawn = move |cookies: Vec<(String, String, String, String)>| {
        engine_spawn(
            &state_cookies,
            id,
            &url_owned,
            &path_owned,
            &session_owned,
            cookies,
            resume_from,
        );
    };
    match session.cookie_manager() {
        Some(manager) => {
            manager.cookies(url, None::<&gtk4::gio::Cancellable>, move |result| {
                let cookies = result
                    .unwrap_or_default()
                    .iter()
                    .map(|cookie| {
                        let mut cookie = cookie.clone();
                        (
                            cookie.name().map(|s| s.to_string()).unwrap_or_default(),
                            cookie.value().map(|s| s.to_string()).unwrap_or_default(),
                            cookie.domain().map(|s| s.to_string()).unwrap_or_default(),
                            cookie.path().map(|s| s.to_string()).unwrap_or_default(),
                        )
                    })
                    .collect();
                spawn(cookies);
            });
        }
        None => spawn(Vec::new()),
    }
}

fn engine_spawn(
    state: &Shared,
    id: u64,
    url: &str,
    path: &str,
    session: &NetworkSession,
    cookies: Vec<(String, String, String, String)>,
    resume_from: u64,
) {
    use std::sync::atomic::AtomicBool;
    let pause = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    state.engines.lock().unwrap().insert(
        id,
        EngineCtl {
            pause: pause.clone(),
            cancel: cancel.clone(),
            session: session.clone(),
            download: None,
        },
    );
    let slot: Arc<Mutex<Option<EngineEvent>>> = Arc::new(Mutex::new(None));
    let slot_thread = slot.clone();
    let url_owned = url.to_string();
    let path_owned = path.to_string();
    std::thread::spawn(move || {
        engine_stream(
            &url_owned,
            &path_owned,
            &cookies,
            resume_from,
            &pause,
            &cancel,
            &slot_thread,
        );
    });
    let state_done = state.clone();
    gtk4::glib::timeout_add_local(
        std::time::Duration::from_millis(200),
        move || match slot.lock().unwrap().take() {
            Some(event) => {
                let finished = engine_apply(&state_done, id, event);
                if finished {
                    gtk4::glib::ControlFlow::Break
                } else {
                    gtk4::glib::ControlFlow::Continue
                }
            }
            None => {
                // The thread may have been left without an
                // event (cancelled from the panel): stop
                // polling when the controls are gone.
                if state_done.engines.lock().unwrap().contains_key(&id) {
                    gtk4::glib::ControlFlow::Continue
                } else {
                    gtk4::glib::ControlFlow::Break
                }
            }
        },
    );
}

/// One engine event, applied. Returns whether the download is
/// over (the poller stops).
fn engine_apply(state: &Shared, id: u64, event: EngineEvent) -> bool {
    match event {
        EngineEvent::Progress(received, total) => {
            let mut store = state.downloads.lock().unwrap();
            store.set_progress(id, received, total);
            drop(store);
            refresh_downloads_panel_soft(state);
            false
        }
        EngineEvent::Paused(received, total) => {
            let mut store = state.downloads.lock().unwrap();
            store.set_progress(id, received, total);
            store.set_state(id, search_core::downloads::DownloadState::Paused);
            store.save(&state.downloads_path);
            drop(store);
            refresh_downloads_panel_soft(state);
            true
        }
        EngineEvent::Done => {
            {
                let mut store = state.downloads.lock().unwrap();
                if let Some(record) = store.get(id) {
                    let total = record.total;
                    let received = record.received;
                    if total > 0 {
                        store.set_progress(id, total, total);
                    } else {
                        store.set_progress(id, received, received);
                    }
                }
                store.finish(id);
                store.save(&state.downloads_path);
            }
            state.engines.lock().unwrap().remove(&id);
            refresh_downloads_panel_soft(state);
            true
        }
        EngineEvent::Failed(message) => {
            {
                let mut store = state.downloads.lock().unwrap();
                store.fail(id, &message);
                store.save(&state.downloads_path);
            }
            state.engines.lock().unwrap().remove(&id);
            refresh_downloads_panel_soft(state);
            true
        }
    }
}

/// The streaming engine itself (Fetching's fetch, in
/// miniature): one request at a time, redirecting only to
/// http and https, streaming to the file, pausing between
/// reads and resuming by Range. Reports through the slot; the
/// last event wins until the poller takes it.
fn engine_stream(
    url: &str,
    path: &str,
    cookies: &[(String, String, String, String)],
    resume_from: u64,
    pause: &std::sync::atomic::AtomicBool,
    cancel: &std::sync::atomic::AtomicBool,
    slot: &Mutex<Option<EngineEvent>>,
) {
    use std::io::{Read, Write};
    use std::net::ToSocketAddrs;
    use std::sync::atomic::Ordering;
    let mut current_url = url.to_string();
    let mut received = resume_from;
    let mut total: u64 = 0;
    'redirects: for _ in 0..10 {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let Some((scheme, host, port, req_path)) = engine_url_parts(&current_url) else {
            *slot.lock().unwrap() = Some(EngineEvent::Failed(
                "The server refused the download".to_string(),
            ));
            return;
        };
        let addr = match (host.as_str(), port).to_socket_addrs() {
            Ok(mut addrs) => match addrs.next() {
                Some(addr) => addr,
                None => {
                    *slot.lock().unwrap() = Some(EngineEvent::Failed(
                        "Connection lost".to_string(),
                    ));
                    return;
                }
            },
            Err(_) => {
                *slot.lock().unwrap() =
                    Some(EngineEvent::Failed("Connection lost".to_string()));
                return;
            }
        };
        let stream = match std::net::TcpStream::connect_timeout(
            &addr,
            std::time::Duration::from_secs(15),
        ) {
            Ok(stream) => stream,
            Err(error) => {
                *slot.lock().unwrap() = Some(EngineEvent::Failed(
                    engine_error(&error),
                ));
                return;
            }
        };
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(15)));
        // Cookies for this host and path (the snapshot was
        // gathered for the original address; redirects re-match).
        let cookie_header = cookies
            .iter()
            .filter(|(_, _, domain, cpath)| {
                let domain = domain.strip_prefix('.').unwrap_or(domain);
                (host == *domain || host.ends_with(&format!(".{domain}")))
                    && req_path.starts_with(cpath.as_str())
            })
            .map(|(name, value, _, _)| format!("{name}={value}"))
            .collect::<Vec<String>>()
            .join("; ");
        let mut request = format!(
            "GET {req_path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Search\r\nAccept-Encoding: identity\r\nConnection: close\r\n"
        );
        if !cookie_header.is_empty() {
            request += &format!("Cookie: {cookie_header}\r\n");
        }
        if received > 0 {
            request += &format!("Range: bytes={received}-\r\n");
        }
        request += "\r\n";
        // Connect (TLS when https), then read the headers.
        let mut reader: Box<dyn Read> = match scheme.as_str() {
            "https" => {
                let connector = match native_tls::TlsConnector::new() {
                    Ok(connector) => connector,
                    Err(_) => {
                        *slot.lock().unwrap() = Some(EngineEvent::Failed(
                            "The server refused the download".to_string(),
                        ));
                        return;
                    }
                };
                match connector.connect(&host, stream) {
                    Ok(tls) => {
                        let mut tls = tls;
                        if tls.write_all(request.as_bytes()).is_err() {
                            *slot.lock().unwrap() = Some(EngineEvent::Failed(
                                "Connection lost".to_string(),
                            ));
                            return;
                        }
                        Box::new(tls)
                    }
                    Err(_) => {
                        *slot.lock().unwrap() = Some(EngineEvent::Failed(
                            "The server refused the download".to_string(),
                        ));
                        return;
                    }
                }
            }
            _ => {
                let mut stream = stream;
                if stream.write_all(request.as_bytes()).is_err() {
                    *slot.lock().unwrap() = Some(EngineEvent::Failed(
                        "Connection lost".to_string(),
                    ));
                    return;
                }
                Box::new(stream)
            }
        };
        // Headers, byte by byte until the blank line (lists of
        // downloads are not headers-first problems; the body
        // after them streams below).
        let mut head: Vec<u8> = Vec::new();
        let mut byte = [0u8; 1];
        let mut header_done = false;
        while head.len() < 65536 {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            match reader.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    head.push(byte[0]);
                    if head.ends_with(b"\r\n\r\n") {
                        header_done = true;
                        break;
                    }
                }
                Err(error) => {
                    *slot.lock().unwrap() =
                        Some(EngineEvent::Failed(engine_error(&error)));
                    return;
                }
            }
        }
        if !header_done {
            *slot.lock().unwrap() =
                Some(EngineEvent::Failed("Connection lost".to_string()));
            return;
        }
        let head_text = String::from_utf8_lossy(&head).to_string();
        let status: u16 = head_text
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.parse().ok())
            .unwrap_or(0);
        let header = |name: &str| -> Option<String> {
            head_text.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.trim().eq_ignore_ascii_case(name) {
                    Some(value.trim().to_string())
                } else {
                    None
                }
            })
        };
        if [301, 302, 303, 307, 308].contains(&status) {
            let Some(location) = header("location") else {
                *slot.lock().unwrap() = Some(EngineEvent::Failed(format!(
                    "The server returned {status}"
                )));
                return;
            };
            current_url = resolve_redirect(&current_url, &location);
            if !current_url.starts_with("http://") && !current_url.starts_with("https://") {
                *slot.lock().unwrap() = Some(EngineEvent::Failed(
                    "The server refused the download".to_string(),
                ));
                return;
            }
            continue 'redirects;
        }
        let content_length: u64 = header("content-length")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let append = match status {
            200 => {
                received = 0;
                total = content_length;
                false
            }
            206 => {
                total = header("content-range")
                    .and_then(|value| {
                        value
                            .rsplit('/')
                            .next()
                            .and_then(|total| total.trim().parse::<u64>().ok())
                    })
                    .unwrap_or_else(|| received + content_length);
                true
            }
            416 => {
                if total > 0 && received >= total {
                    *slot.lock().unwrap() = Some(EngineEvent::Done);
                } else {
                    *slot.lock().unwrap() = Some(EngineEvent::Failed(
                        "The server doesn't let this download resume.".to_string(),
                    ));
                }
                return;
            }
            other => {
                *slot.lock().unwrap() = Some(EngineEvent::Failed(format!(
                    "The server returned {other}"
                )));
                return;
            }
        };
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .open(path)
        {
            Ok(file) => file,
            Err(error) => {
                *slot.lock().unwrap() =
                    Some(EngineEvent::Failed(format!("{error}")));
                return;
            }
        };
        *slot.lock().unwrap() = Some(EngineEvent::Progress(received, total));
        let expected_end = if total > 0 { Some(total) } else { None };
        let mut buf = [0u8; 16384];
        loop {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if pause.load(Ordering::SeqCst) {
                let _ = file.flush();
                *slot.lock().unwrap() =
                    Some(EngineEvent::Paused(received, total));
                return;
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(read) => {
                    if file.write_all(&buf[..read]).is_err() {
                        *slot.lock().unwrap() = Some(EngineEvent::Failed(
                            "The file couldn't be written".to_string(),
                        ));
                        return;
                    }
                    received += read as u64;
                    *slot.lock().unwrap() =
                        Some(EngineEvent::Progress(received, total));
                }
                Err(error) => {
                    if cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    if pause.load(Ordering::SeqCst) {
                        continue;
                    }
                    *slot.lock().unwrap() =
                        Some(EngineEvent::Failed(engine_error(&error)));
                    return;
                }
            }
        }
        if let Some(end) = expected_end {
            if received < end {
                *slot.lock().unwrap() =
                    Some(EngineEvent::Failed("Connection lost".to_string()));
                return;
            }
        }
        *slot.lock().unwrap() = Some(EngineEvent::Done);
        return;
    }
    *slot.lock().unwrap() = Some(EngineEvent::Failed(
        "The server refused the download".to_string(),
    ));
}

fn engine_error(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::TimedOut {
        "The download timed out.".to_string()
    } else {
        "Connection lost".to_string()
    }
}

/// (scheme, host, port, path with query) for the engine.
fn engine_url_parts(url: &str) -> Option<(String, String, u16, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let host = &inner[..close];
        let tail = &inner[close + 1..];
        let port = if tail.is_empty() {
            if scheme == "https" { 443 } else { 80 }
        } else {
            tail.strip_prefix(':')?.parse().ok()?
        };
        (host.to_string(), port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host.to_string(), port.parse().ok()?),
            None => (
                authority.to_string(),
                if scheme == "https" { 443 } else { 80 },
            ),
        }
    };
    if host.is_empty() {
        return None;
    }
    let mut path = rest[authority_end..].to_string();
    if path.is_empty() {
        path = "/".to_string();
    } else if path.starts_with('?') {
        path = format!("/{path}");
    }
    Some((scheme, host, port, path))
}

/// Pause a downloading engine record; it answers with a Paused
/// event when its thread stops between reads.
fn download_pause(state: &Shared, id: u64) {
    if let Some(ctl) = state.engines.lock().unwrap().get(&id) {
        ctl.pause.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Resume a paused engine record by Range (Fetching.resume).
fn download_resume(state: &Shared, id: u64) {
    let (url, path, session) = {
        let store = state.downloads.lock().unwrap();
        let Some(record) = store.get(id) else {
            return;
        };
        (
            record.url.clone(),
            record.path.clone(),
            state
                .engines
                .lock()
                .unwrap()
                .get(&id)
                .map(|ctl| ctl.session.clone())
                .or_else(|| any_download_session(state)),
        )
    };
    let Some(session) = session else {
        return;
    };
    {
        let mut store = state.downloads.lock().unwrap();
        store.set_state(id, search_core::downloads::DownloadState::InProgress);
        store.save(&state.downloads_path);
    }
    engine_start(state, id, &url, &path, &session);
}

/// Retry a failed download from the beginning (Fetching.retry):
/// the engine starts over; WebKit's downloads replay in a
/// helper view against their chosen destination.
fn download_retry(state: &Shared, id: u64) {
    let record = {
        let store = state.downloads.lock().unwrap();
        store.get(id).cloned()
    };
    let Some(record) = record else {
        return;
    };
    {
        let mut store = state.downloads.lock().unwrap();
        store.restart(id);
        store.save(&state.downloads_path);
    }
    if record.resumable {
        let _ = std::fs::remove_file(&record.path);
        let session = state
            .engines
            .lock()
            .unwrap()
            .get(&id)
            .map(|ctl| ctl.session.clone())
            .or_else(|| any_download_session(state));
        if let Some(session) = session {
            engine_start(state, id, &record.url, &record.path, &session);
        }
    } else if let Some(session) = state
        .engines
        .lock()
        .unwrap()
        .get(&id)
        .map(|ctl| ctl.session.clone())
        .or_else(|| any_download_session(state))
    {
        *state.retry_destination.lock().unwrap() =
            Some((session.clone(), record.path.clone(), id));
        let helper = WebView::builder().network_session(&session).build();
        state.download_helpers.lock().unwrap().push(helper.clone());
        helper.load_uri(&record.url);
    }
    refresh_downloads_panel_soft(state);
}

/// Cancel a download and let go of its record and partial file
/// (Fetching.cancel: the entry is cleared).
fn download_cancel(state: &Shared, id: u64) {
    let ctl = state.engines.lock().unwrap().remove(&id);
    if let Some(ctl) = &ctl {
        ctl.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(download) = &ctl.download {
            download.cancel();
        }
    }
    let path = {
        let mut store = state.downloads.lock().unwrap();
        let path = store.get(id).map(|record| record.path.clone());
        store.remove(id);
        store.save(&state.downloads_path);
        path
    };
    if let Some(path) = path {
        if !path.is_empty() {
            let _ = std::fs::remove_file(&path);
        }
    }
    refresh_downloads_panel_soft(state);
}

fn any_download_session(state: &Shared) -> Option<NetworkSession> {
    if let Some(session) = state.download_sessions.lock().unwrap().first() {
        return Some(session.clone());
    }
    current_web(state).and_then(|web| web.network_session())
}

fn downloads_folder_for(state: &Shared, session: &NetworkSession) -> std::path::PathBuf {
    let space_folder = {
        let spaces = state.spaces.lock().unwrap();
        spaces
            .iter()
            .find(|space| space.session.as_ref() == Some(session))
            .or_else(|| spaces.first())
            .map(|space| space.downloads.clone())
            .unwrap_or_default()
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    state
        .prefs
        .lock()
        .unwrap()
        .folder_for_download(&space_folder, &home)
}

/// A download's destination is chosen, by the folder or by the
/// save dialog: record it, and either hand http(s) to the
/// streaming engine (ours to pause) or let WebKit write it.
fn download_chosen(
    state: &Shared,
    session: &NetworkSession,
    download: &webkit6::Download,
    record_slot: &Arc<Mutex<Option<u64>>>,
    url: &str,
    filename: &str,
    path: &str,
) {
    let id = {
        let mut store = state.downloads.lock().unwrap();
        let id = store.add(url, filename, path);
        store.save(&state.downloads_path);
        id
    };
    *record_slot.lock().unwrap() = Some(id);
    if url.starts_with("http://") || url.starts_with("https://") {
        // The streaming engine takes the bytes WebKit was asked
        // for, and this download is let go.
        {
            let mut store = state.downloads.lock().unwrap();
            store.set_resumable(id, true);
            store.save(&state.downloads_path);
        }
        download.cancel();
        engine_start(state, id, url, path, session);
    } else {
        retain_webkit_download(state, id, session, download);
        download.set_destination(path);
    }
    refresh_downloads_panel_soft(state);
}

fn wire_downloads(state: &Shared, session: &NetworkSession) {
    {
        let wired = state.download_sessions.lock().unwrap();
        if wired.iter().any(|wired| wired == session) {
            return;
        }
    }
    let state_dl = state.clone();
    session.connect_download_started(move |session, download| {
        let state_cb = state_dl.clone();
        let session_dl = session.clone();
        let window = state_dl.window.clone();
        let record_id: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
        let url_for_record = download
            .request()
            .and_then(|request| request.uri())
            .or_else(|| {
                download
                    .response()
                    .and_then(|response| response.uri())
            })
            .map(|uri| uri.to_string())
            .unwrap_or_default();
        // Progress for WebKit's own downloads (blob and data):
        // the record is told as it comes in, the panel at most
        // twice a second.
        {
            let state_prog = state_dl.clone();
            let record_prog = record_id.clone();
            let last_refresh: Arc<Mutex<u64>> = Arc::new(Mutex::new(0));
            let dl_prog = download.clone();
            download.connect_estimated_progress_notify(move |_| {
                let Some(id) = *record_prog.lock().unwrap() else {
                    return;
                };
                let received = dl_prog.received_data_length();
                let fraction = dl_prog.estimated_progress();
                let total = if fraction > 0.0 {
                    (received as f64 / fraction).round() as u64
                } else {
                    0
                };
                {
                    let mut store = state_prog.downloads.lock().unwrap();
                    if store
                        .get(id)
                        .map(|record| record.resumable)
                        .unwrap_or(false)
                    {
                        return;
                    }
                    store.set_progress(id, received, total);
                }
                let now = now_ms();
                let mut last = last_refresh.lock().unwrap();
                if now - *last >= 500 {
                    *last = now;
                    refresh_downloads_panel_soft(&state_prog);
                }
            });
        }
        let record_for_dialog = record_id.clone();
        download.connect_decide_destination(move |download, suggested| {
            // A retry claimed this download: its destination is
            // already chosen, no dialog (Fetching.retry).
            {
                let claimed = {
                    let mut flag = state_cb.retry_destination.lock().unwrap();
                    match flag.take() {
                        Some((flag_session, path, id))
                            if flag_session == session_dl =>
                        {
                            Some((path, id))
                        }
                        other => {
                            *flag = other;
                            None
                        }
                    }
                };
                if let Some((path, id)) = claimed {
                    *record_for_dialog.lock().unwrap() = Some(id);
                    state_cb.download_helpers.lock().unwrap().clear();
                    download.set_destination(&path);
                    retain_webkit_download(&state_cb, id, &session_dl, download);
                    return true;
                }
            }
            let folder = downloads_folder_for(&state_cb, &session_dl);
            let made = std::fs::create_dir_all(&folder);
            let asks = state_cb.prefs.lock().unwrap().asks_where_to_save;
            if made.is_ok() && !asks {
                // Straight into the downloads folder, under a
                // free name (the Mac's decideDestination default).
                let name = search_core::downloads::file_name(suggested);
                let path = search_core::downloads::free_path(&folder, &name);
                download_chosen(
                    &state_cb,
                    &session_dl,
                    download,
                    &record_for_dialog,
                    &url_for_record,
                    &name,
                    &path.to_string_lossy(),
                );
                return true;
            }
            let dialog = gtk4::FileDialog::builder()
                .title("Save download")
                .initial_name(suggested)
                .initial_folder(&gtk4::gio::File::for_path(&folder))
                .build();
            let dl = download.clone();
            let state_save = state_cb.clone();
            let record_slot = record_for_dialog.clone();
            let suggested_owned = suggested.to_string();
            let url_owned = url_for_record.clone();
            let session_owned = session_dl.clone();
            dialog.save(
                Some(&window),
                None::<&gtk4::gio::Cancellable>,
                move |result| match result {
                    Ok(file) => {
                        let path = file
                            .path()
                            .map(|path| path.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        download_chosen(
                            &state_save,
                            &session_owned,
                            &dl,
                            &record_slot,
                            &url_owned,
                            &suggested_owned,
                            &path,
                        );
                    }
                    Err(_) => dl.cancel(),
                },
            );
            true
        });
        {
            let state_fin = state_dl.clone();
            let record_fin = record_id.clone();
            download.connect_finished(move |_| {
                if let Some(id) = *record_fin.lock().unwrap() {
                    let engine = {
                        let mut store = state_fin.downloads.lock().unwrap();
                        let engine = store
                            .get(id)
                            .map(|record| record.resumable)
                            .unwrap_or(false);
                        if !engine {
                            store.finish(id);
                            if let Some(total) = store.get(id).map(|r| r.total) {
                                if total > 0 {
                                    store.set_progress(id, total, total);
                                }
                            }
                            store.save(&state_fin.downloads_path);
                        }
                        engine
                    };
                    if !engine {
                        drop_webkit_download(&state_fin, id);
                        refresh_downloads_panel_soft(&state_fin);
                    }
                }
            });
        }
        {
            let state_fail = state_dl.clone();
            let record_fail = record_id.clone();
            download.connect_failed(move |_, error| {
                if let Some(id) = *record_fail.lock().unwrap() {
                    let engine = {
                        let mut store = state_fail.downloads.lock().unwrap();
                        let engine = store
                            .get(id)
                            .map(|record| record.resumable)
                            .unwrap_or(false);
                        if !engine {
                            store.fail(id, &error.to_string());
                            store.save(&state_fail.downloads_path);
                        }
                        engine
                    };
                    if !engine {
                        drop_webkit_download(&state_fail, id);
                        refresh_downloads_panel_soft(&state_fail);
                    }
                }
            });
        }
        let _ = &record_id;
    });
    state
        .download_sessions
        .lock()
        .unwrap()
        .push(session.clone());
}

fn run_find(state: &Shared) {
    let Some(web) = current_web(state) else {
        return;
    };
    let Some(controller) = web.find_controller() else {
        return;
    };
    let text = state.find_entry.text();
    if text.is_empty() {
        controller.search_finish();
        state.find_label.set_text("");
        return;
    }
    let options = (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits();
    controller.search(&text, options, 0);
}

fn show_find(state: &Shared) {
    state.pill.set_visible(false);
    state.find_bar.set_visible(true);
    run_find(state);
    state.find_entry.grab_focus();
    state.find_entry.select_region(0, -1);
}

fn hide_find(state: &Shared) {
    state.find_bar.set_visible(false);
    if let Some(controller) = current_web(state).and_then(|web| web.find_controller()) {
        controller.search_finish();
    }
    state.find_label.set_text("");
    state.entry.grab_focus();
}

fn next_id() -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where a site's icon is kept between runs, by host.
fn favicon_cache_path(url: &str) -> Option<std::path::PathBuf> {
    let host = search_core::prefs::host_of(url)?;
    Some(
        search_core::paths::data_dir()
            .join("favicons")
            .join(format!("{host}.png")),
    )
}

/// A site's cached icon as a small image, when one is kept.
fn favicon_image(url: &str) -> Option<gtk4::Image> {
    let texture = cached_favicon(url)?;
    let image = gtk4::Image::new();
    image.set_paintable(Some(&texture));
    image.set_pixel_size(16);
    image.set_valign(gtk4::Align::Center);
    Some(image)
}

fn cached_favicon(url: &str) -> Option<gtk4::gdk::Texture> {
    let path = favicon_cache_path(url)?;
    gtk4::gdk::Texture::from_filename(&path).ok()
}

/// Download a site's icon when it has none kept: the page's own
/// link first, then /favicon.ico. WebKitGTK's favicon database
/// stays empty in this build, so the browser asks itself.
fn maybe_fetch_favicon(state: &Shared, tab_id: &str, page_url: &str) {
    let Some(host) = search_core::prefs::host_of(page_url) else {
        return;
    };
    if cached_favicon(page_url).is_some() {
        return;
    }
    {
        let mut fetching = state.favicon_fetching.lock().unwrap();
        if !fetching.insert(host.clone()) {
            return;
        }
    }
    let Some(web) = tab_web(state, tab_id) else {
        state.favicon_fetching.lock().unwrap().remove(&host);
        return;
    };
    let Some(origin) = search_core::prefs::origin_of(page_url) else {
        state.favicon_fetching.lock().unwrap().remove(&host);
        return;
    };
    let fallback = format!("{origin}/favicon.ico");
    // The page loads its own icon (WebKit's networking, TLS and
    // all), draws it small, and posts the PNG back. Cross-origin
    // icons need the site's CORS blessing to be drawable; the
    // retry without it only helps same-origin ones.
    let script = format!(
        "(function(){{var l=document.querySelector('link[rel~=\"icon\"]');var u=l?l.href:{};var done=false;function send(v){{if(done)return;done=true;try{{window.webkit.messageHandlers.officeFavicon.postMessage(v)}}catch(e){{}}}}function attempt(cors){{var i=new Image();if(cors)i.crossOrigin='anonymous';i.onload=function(){{try{{var c=document.createElement('canvas');c.width=48;c.height=48;c.getContext('2d').drawImage(i,0,0,48,48);send(c.toDataURL('image/png'))}}catch(e){{if(cors)attempt(false);else send('')}}}};i.onerror=function(){{if(cors)attempt(false);else send('')}};i.src=u}}attempt(true);setTimeout(function(){{send('')}},10000);}})()",
        js_literal(&fallback)
    );
    web.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        |_| {},
    );
}

/// What the icon loader answered with: a PNG data URL, or empty
/// when the site has no usable icon and the letter stays.
fn favicon_message(state: &Shared, tab_id: &str, value: &webkit6::javascriptcore::Value) {
    let url = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.url.clone())
            .unwrap_or_default()
    };
    if let Some(host) = search_core::prefs::host_of(&url) {
        state.favicon_fetching.lock().unwrap().remove(&host);
    }
    let data_url = value.to_string();
    let Some(encoded) = data_url.strip_prefix("data:image/png;base64,") else {
        return;
    };
    let Some(bytes) = search_core::import::decode_base64(encoded) else {
        return;
    };
    let Ok(texture) = gtk4::gdk::Texture::from_bytes(&gtk4::glib::Bytes::from(&bytes[..]))
    else {
        return;
    };
    store_favicon(&url, &texture);
    {
        let tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) {
            tab.mark_icon.set_paintable(Some(&texture));
            tab.mark_stack.set_visible_child_name("icon");
        }
    }
    refresh_bookmarks_bar(state);
}

fn store_favicon(url: &str, texture: &gtk4::gdk::Texture) {
    let Some(path) = favicon_cache_path(url) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = texture.save_to_png(path.as_path());
}

/// The letter shown in a tab's mark until its favicon arrives: the
/// first letter of the title, else of the host.
fn mark_text(title: &str, url: &str) -> String {
    for source in [title, url] {
        if let Some(ch) = source.chars().find(|c| c.is_alphanumeric()) {
            return ch.to_uppercase().collect();
        }
    }
    "\u{2022}".to_string()
}

fn tab_display(title: &str, url: &str, private: bool, name: &str) -> String {
    let base = if !name.is_empty() {
        name.to_string()
    } else if !title.is_empty() {
        title.to_string()
    } else if url.is_empty() || url == "about:blank" {
        "New Tab".to_string()
    } else {
        display_host_path(url)
    };
    if private {
        format!("{base} (private)")
    } else {
        base
    }
}

/// The partner pane's wiring: the same handlers as the primary
/// (forms watcher, veil, context menu, requests), plus its own
/// address, title, history, zoom, Dusk, and icon, kept apart
/// from the primary page's. The pane is a page beside the page,
/// driven through the same address field when focused.
fn wire_split_web(state: &Shared, tab_id: &str, web: &WebView) {
    register_tab_handlers(state, tab_id.to_string(), web, true);
    wire_split_drop(state, web);
    wire_web_menu(state, tab_id.to_string(), web);
    wire_web_requests(state, tab_id.to_string(), web, true);
    let state_w = state.clone();
    let id_w = tab_id.to_string();
    web.connect_load_changed(move |web, event| {
        match event {
            webkit6::LoadEvent::Started => {
                let focused = {
                    let tabs = state_w.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id_w)
                        .map(|tab| tab.split_focus)
                        .unwrap_or(false)
                };
                if focused {
                    let mut tabs = state_w.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_w) {
                        tab.tls_bad = false;
                    }
                }
                let uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                let private = {
                    let tabs = state_w.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id_w)
                        .map(|tab| tab.private)
                        .unwrap_or(false)
                };
                apply_pane_settings(&state_w, web, private, &uri);
                apply_veil_sheet_to(&state_w, &id_w, &uri, web, true);
            }
            webkit6::LoadEvent::Committed => {
                let uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                page_committed(&state_w, &id_w, true, &uri);
                state_w.portal.lock().unwrap().learn(&id_w, &uri);
            }
            webkit6::LoadEvent::Finished => {
                let page_url = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                let page_title = web.title().unwrap_or_default().to_string();
                let is_private = {
                    let mut tabs = state_w.tabs.lock().unwrap();
                    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_w) else {
                        return;
                    };
                    let private = tab.private;
                    // The partner was put to sleep with its tab:
                    // this finish is the blank, not a page.
                    if tab.asleep && page_url == "about:blank" {
                        return;
                    }
                    // The Trouble page finishing is not a page:
                    // it must not overwrite the partner's address.
                    if tab.trouble_showing
                        && tab.failure_split
                        && (page_url.is_empty() || page_url == "about:blank")
                    {
                        return;
                    }
                    tab.split_url = page_url.clone();
                    if !page_title.is_empty() {
                        tab.split_title = page_title.clone();
                    }
                    private
                };
                if !is_private && !page_url.is_empty() && page_url != "about:blank" {
                    let mut history = state_w.history.lock().unwrap();
                    history.record(&page_url, &page_title);
                    history.save(&state_w.history_path);
                    drop(history);
                    refresh_completion(&state_w);
                }
                let visible = state_w
                    .stack
                    .visible_child_name()
                    .map(|name| name.to_string());
                let focused = {
                    let tabs = state_w.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id_w)
                        .map(|tab| tab.split_focus)
                        .unwrap_or(false)
                };
                if visible.as_deref() == Some(id_w.as_str()) && focused {
                    state_w.entry.set_text(&page_url);
                    update_bookmark_icon(&state_w);
                    update_lock_icon(&state_w);
                }
                save_session(&state_w);
                settle_dusk_web(&state_w, &id_w, web, &page_url);
                maybe_fetch_favicon(&state_w, &id_w, &page_url);
            }
            _ => {}
        }
    });
    let state_tls = state.clone();
    let id_tls = tab_id.to_string();
    web.connect_load_failed_with_tls_errors(move |_, failed_uri, _, _| {
        captive_tls_failed(&state_tls, &id_tls, true, failed_uri);
        let focused = {
            let tabs = state_tls.tabs.lock().unwrap();
            tabs.iter()
                .find(|tab| tab.id == id_tls)
                .map(|tab| tab.split_focus)
                .unwrap_or(false)
        };
        if focused {
            let mut tabs = state_tls.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_tls) {
                tab.tls_bad = true;
            }
        }
        false
    });
}

/// Give a tab its partner pane: a second page beside the first,
/// focused, loading the given address now or when first shown.
fn attach_split(state: &Shared, tab_id: &str, url: &str, load_now: bool, focus_partner: bool) {
    let (partner, pane) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let partner = match &tab.session {
            Some(session) => WebView::builder().network_session(session).build(),
            None => WebView::new(),
        };
        (partner, tab.pane.clone())
    };
    if let Some(session) = partner.network_session() {
        wire_downloads(state, &session);
    }
    wire_split_web(state, tab_id, &partner);
    pane.set_end_child(Some(&partner));
    {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.split_focus = focus_partner;
            tab.split_url = url.to_string();
            tab.split_web = Some(partner.clone());
            tab.split_loaded = load_now;
        }
    }
    tune_shield_pane(state, tab_id, true, url);
    if load_now && !url.is_empty() && url != "about:blank" {
        shield_load(state, tab_id, true, url);
    }
}

/// Split the tab, or separate it back into one page: the partner
/// opens on the primary page and takes the address field.
fn toggle_split(state: &Shared, tab_id: &str) {
    let (is_split, url, pane) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.split_web.is_some(), tab.url.clone(), tab.pane.clone())
    };
    if is_split {
        pane.set_end_child(None::<&gtk4::Widget>);
        {
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.split_web = None;
                tab.split_focus = false;
                tab.split_url = String::new();
                tab.split_title = String::new();
                tab.split_loaded = false;
            }
        }
        if current_tab_id(state).as_deref() == Some(tab_id) {
            if let Some(web) = current_web(state) {
                web.grab_focus();
            }
        }
    } else {
        attach_split(state, tab_id, &url, true, true);
    }
    save_session(state);
}

/// A tab let go on a page's side (Browser.pair on the Mac):
/// the two share one tab row here, the carried page as the
/// partner pane. On the right the page on screen keeps its
/// row and the carried page joins it; on the left the carried
/// tab stays primary and the page on screen joins it, so the
/// pair reads the same either way. Pinned tabs stay out of it.
/// A tab let go on this page joins the tab on screen on that
/// side (pair_on_drop). The target sits on the web view, where
/// drops land: one on the stack would never be reached.
fn wire_split_drop(state: &Shared, web: &WebView) {
    let drop = gtk4::DropTarget::new(
        gtk4::glib::types::Type::STRING,
        gtk4::gdk::DragAction::MOVE,
    );
    drop.set_preload(true);
    let state_drop = state.clone();
    let web_drop = web.clone();
    drop.connect_drop(move |_, value, x, _| {
        let Ok(dragged) = value.get::<String>() else {
            return false;
        };
        let width = f64::from(web_drop.allocation().width());
        let on_left = width > 0.0 && x < width / 2.0;
        pair_on_drop(&state_drop, &dragged, on_left)
    });
    web.add_controller(drop);
}

fn pair_on_drop(state: &Shared, dragged_id: &str, on_left: bool) -> bool {
    let Some(front_id) = current_tab_id(state) else {
        return false;
    };
    if front_id == dragged_id {
        return false;
    }
    let (dragged_url, dragged_private, dragged_split, dragged_pinned) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == dragged_id) else {
            return false;
        };
        (
            tab.url.clone(),
            tab.private,
            tab.split_web.is_some(),
            tab.pinned,
        )
    };
    let (front_url, front_private, front_split, front_pinned) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == front_id) else {
            return false;
        };
        (
            tab.url.clone(),
            tab.private,
            tab.split_web.is_some(),
            tab.pinned,
        )
    };
    if dragged_split
        || front_split
        || dragged_private != front_private
        || dragged_pinned
        || front_pinned
        || dragged_url.is_empty()
        || dragged_url == "about:blank"
    {
        return false;
    }
    if on_left {
        attach_split(state, dragged_id, &front_url, true, false);
        close_tab_recorded(state, &front_id, false);
        select_tab(state, dragged_id);
    } else {
        attach_split(state, &front_id, &dragged_url, true, true);
        close_tab_recorded(state, dragged_id, false);
    }
    save_session(state);
    true
}

/// Hand the address field to the other pane.
fn flip_pane_focus(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let flipped = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) else {
            return;
        };
        if tab.split_web.is_none() {
            false
        } else {
            tab.split_focus = !tab.split_focus;
            true
        }
    };
    if flipped {
        let front = {
            let tabs = state.tabs.lock().unwrap();
            tabs.iter()
                .find(|tab| tab.id == id)
                .map(|tab| front_url(tab).to_string())
                .unwrap_or_default()
        };
        state.entry.set_text(&front);
        update_bookmark_icon(state);
        update_lock_icon(state);
        if let Some(web) = current_web(state) {
            web.grab_focus();
        }
    }
}

fn select_tab(state: &Shared, id: &str) {
    {
        let space = {
            let tabs = state.tabs.lock().unwrap();
            tabs.iter().find(|tab| tab.id == id).map(|tab| tab.space.clone())
        };
        if let Some(space) = space {
            state
                .space_front
                .lock()
                .unwrap()
                .insert(space, id.to_string());
        }
    }
    state.stack.set_visible_child_name(id);
    let (row, url, needs_load, split_load) = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) else {
            return;
        };
        tab.touched_ms = now_ms();
        let was_asleep = tab.asleep;
        let needs_load = !tab.loaded || was_asleep;
        if was_asleep {
            // Waking: undim the row, and let the load below bring
            // the page back (scroll restored at load finish).
            tab.asleep = false;
            tab.label.set_opacity(1.0);
        }
        // The partner loads alongside: first showing after a
        // restore, or waking from sleep with its tab.
        let split_load = match (&tab.split_web, was_asleep || !tab.split_loaded) {
            (Some(partner), true) if !tab.split_url.is_empty() && tab.split_url != "about:blank" => {
                tab.split_loaded = true;
                Some((partner.clone(), tab.split_url.clone()))
            }
            _ => None,
        };
        let front = front_url(tab).to_string();
        (tab.row.clone(), front, needs_load, split_load)
    };
    state.list.select_row(Some(&row));
    if let Some((_, partner_url)) = split_load {
        shield_load(state, id, true, &partner_url);
    }
    if needs_load && !url.is_empty() && url != "about:blank" {
        let primary = {
            let mut tabs = state.tabs.lock().unwrap();
            match tabs.iter_mut().find(|tab| tab.id == id) {
                Some(tab) => {
                    tab.loaded = true;
                    Some(tab.web.clone())
                }
                None => None,
            }
        };
        // The address the primary pane holds (the entry shows
        // the focused pane's, which may be the partner's).
        let primary_url = {
            let tabs = state.tabs.lock().unwrap();
            tabs.iter()
                .find(|tab| tab.id == id)
                .map(|tab| tab.url.clone())
                .unwrap_or_default()
        };
        if let Some(web) = primary {
            if !primary_url.is_empty() && primary_url != "about:blank" {
                arm_kept_session(state, id, &web);
                shield_load(state, id, false, &primary_url);
            }
        }
    }
    if !url.is_empty() {
        state.entry.set_text(&url);
    }
    update_bookmark_icon(state);
    update_lock_icon(state);
    if state.find_bar.is_visible() {
        run_find(state);
    }
    save_session(state);
    // A try that was waiting for the tab to be looked at goes now
    // (DNSRetry.shown).
    let waiting = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.retry.waiting_for_sight())
            .unwrap_or(false)
    };
    if waiting {
        fire_retry(state, id);
    }
}

/// The page-side handlers every pane gets: the hide-element
/// picker, the forms watcher, and the icon loader, registered
/// on this webview's content manager. partner panes keep
/// their own address and rules apart from the primary's.
fn register_tab_handlers(state: &Shared, id: String, web: &WebView, partner: bool) {
    // The hide-element picker lives in the page from the start, so
    // the first click of a pointing session always lands. It only
    // speaks when pointed with.
    if let Some(manager) = web.user_content_manager() {
        manager.register_script_message_handler("officeVeil", None);
        let picker = UserScript::new(
            search_core::curtain::PICKER_JS,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        manager.add_script(&picker);
        let state_msg = state.clone();
        let id_msg = id.clone();
        let web_src = web.clone();
        manager.connect_script_message_received(Some("officeVeil"), move |_, value| {
            veil_message(&state_msg, &id_msg, value, &web_src, partner);
        });
    }
    // The Mac app's forms script, watching sign-ins: what was
    // sent, whether the boxes are still there, and filling.
    if let Some(manager) = web.user_content_manager() {
        manager.register_script_message_handler("officeForms", None);
        let forms = UserScript::new(
            search_core::passwords::FORMS_JS,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        manager.add_script(&forms);
        let state_msg = state.clone();
        let id_msg = id.clone();
        manager.connect_script_message_received(Some("officeForms"), move |_, value| {
            forms_message(&state_msg, &id_msg, value);
        });
        manager.register_script_message_handler("officeFavicon", None);
        let state_fav = state.clone();
        let id_fav = id.clone();
        manager.connect_script_message_received(Some("officeFavicon"), move |_, value| {
            favicon_message(&state_fav, &id_fav, value);
        });
    }
    // Dusk's page script reporting what it measured and
    // whether it darkened, as the Mac's DuskRelay receives.
    if let Some(manager) = web.user_content_manager() {
        manager.register_script_message_handler("officeDusk", None);
        let state_dusk = state.clone();
        let id_dusk = id.clone();
        let web_dusk = web.clone();
        manager.connect_script_message_received(Some("officeDusk"), move |_, value| {
            dusk_message(&state_dusk, &id_dusk, value, &web_dusk, partner);
        });
    }
    // The selection relay: what the page has selected is told
    // on the right-click itself, before the menu opens, so the
    // Go to item can be named for the address in it.
    if let Some(manager) = web.user_content_manager() {
        manager.register_script_message_handler("officeSelection", None);
        let selection = UserScript::new(
            search_core::selection::SELECTION_JS,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        manager.add_script(&selection);
        let state_sel = state.clone();
        let id_sel = id.clone();
        manager.connect_script_message_received(Some("officeSelection"), move |_, value| {
            selection_message(&state_sel, &id_sel, value);
        });
        // The Trouble page's Try again.
        manager.register_script_message_handler("officeTrouble", None);
        let state_retry = state.clone();
        let id_retry = id.clone();
        manager.connect_script_message_received(Some("officeTrouble"), move |_, _| {
            retry_trouble(&state_retry, &id_retry, partner);
        });
        // YouTube's settings menu stops at its end instead of
        // scrolling the page on (YouTubeMenus, in YouTubeAds.
        // swift): always, every frame; it does nothing off
        // YouTube's hosts.
        let menus = UserScript::new(
            &search_core::youtube::menus_script(search_core::youtube::HOSTS),
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        manager.add_script(&menus);
    }
}

/// The page context menu every pane gets (see add_tab).
fn wire_web_menu(state: &Shared, id: String, web: &WebView) {
    {
        let state = state.clone();
        let id_menu = id.clone();
        web.connect_context_menu(move |web, menu, hit| {
            let state = state.clone();
            let id = id_menu.clone();
            let web = web.clone();
            let link = hit.link_uri().map(|uri| uri.to_string());
            let image = hit.image_uri().map(|uri| uri.to_string());
            let media = hit.media_uri().map(|uri| uri.to_string());
            let mut had_target = false;
            if let Some(uri) = &link {
                had_target = true;
                let state_open = state.clone();
                let uri_open = uri.clone();
                menu.append(&ctx_item(
                    "search-open-link",
                    "Open Link in New Tab",
                    move || {
                        add_tab(&state_open, &uri_open, "", false, true);
                    },
                ));
                let state_private = state.clone();
                let uri_private = uri.clone();
                menu.append(&ctx_item(
                    "search-open-private",
                    "Open Link in Private Tab",
                    move || {
                        add_tab(&state_private, &uri_private, "", true, true);
                    },
                ));
                let uri_copy = uri.clone();
                menu.append(&ctx_item("search-copy-link", "Copy Link Address", move || {
                    copy_text(&uri_copy);
                }));
            }
            if let Some(uri) = &image {
                had_target = true;
                let uri_copy = uri.clone();
                menu.append(&ctx_item("search-copy-image", "Copy Image Address", move || {
                    copy_text(&uri_copy);
                }));
                let web_save = web.clone();
                let uri_save = uri.clone();
                menu.append(&ctx_item("search-save-image", "Save Image As…", move || {
                    let _ = web_save.download_uri(&uri_save);
                }));
            }
            if let Some(uri) = &media {
                had_target = true;
                let web_save = web.clone();
                let uri_save = uri.clone();
                menu.append(&ctx_item("search-save-media", "Save Media As…", move || {
                    let _ = web_save.download_uri(&uri_save);
                }));
            }
            if had_target {
                menu.append(&webkit6::ContextMenuItem::new_separator());
            }
            if !hit.context_is_editable() {
                let state_hide = state.clone();
                let id_hide = id.clone();
                let web_hide = web.clone();
                menu.append(&ctx_item("search-hide-element", "Hide Element…", move || {
                    let picking = {
                        let tabs = state_hide.tabs.lock().unwrap();
                        tabs.iter().find(|tab| tab.id == id_hide).map(|tab| tab.picking).unwrap_or(false)
                    };
                    if !picking {
                        toggle_picking_in(&state_hide, &id_hide, &web_hide);
                    }
                }));
            }
            {
                let selection = {
                    let tabs = state.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id)
                        .map(|tab| (tab.selection_text.clone(), tab.selection_at_ms))
                        .unwrap_or_default()
                };
                if now_ms().saturating_sub(selection.1) <= search_core::selection::FRESH_MS {
                    if let Some(url) = search_core::selection::url_in(&selection.0) {
                        let item_title = search_core::selection::title(&url);
                        let state_go = state.clone();
                        let item = ctx_item("search-go-selection", &item_title, move || {
                            add_tab(&state_go, &url, "", false, true);
                        });
                        menu.append(&item);
                    }
                }
            }
            let extras = <WebView as webkit6::prelude::WebViewExt>::settings(&web)
                .map(|settings| settings.property::<bool>("enable-developer-extras"))
                .unwrap_or(false);
            let has_inspect = menu
                .items()
                .iter()
                .any(|item| item.stock_action() == webkit6::ContextMenuAction::InspectElement);
            if extras && !has_inspect {
                let web_inspect = web.clone();
                menu.append(&ctx_item("search-inspect", "Inspect Element", move || {
                    if let Some(inspector) = web_inspect.inspector() {
                        inspector.show();
                    }
                }));
            }
            let state_card = state.clone();
            let id_card = id.clone();
            menu.append(&ctx_item("search-site-info", "Site Information…", move || {
                show_site_card(&state_card, &id_card);
            }));
            // FALSE shows the customized menu; TRUE would
            // prevent it (WebKitWebView::context-menu docs).
            false
        });
    }
}

/// Whether the tab's page is in sight: the live tab, in a window
/// that shows (DNSRetry's `inSight`).
fn tab_in_sight(state: &Shared, tab_id: &str) -> bool {
    current_tab_id(state).as_deref() == Some(tab_id) && state.window.is_visible()
}

/// Supersede a tab's retry timer: the pending try itself stays
/// (the network changing, or the tab being looked at, can still
/// fire it), only the countdown is gone.
fn cancel_retry_timer(state: &Shared, tab_id: &str) {
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        tab.retry_gen += 1;
    }
}

/// Arm a tab's next retry for its wait. Supersedes any countdown
/// already armed.
fn arm_retry_timer(state: &Shared, tab_id: &str, wait_ms: u64) {
    let gen = {
        let mut tabs = state.tabs.lock().unwrap();
        match tabs.iter_mut().find(|tab| tab.id == tab_id) {
            Some(tab) => {
                tab.retry_gen += 1;
                tab.retry_gen
            }
            None => return,
        }
    };
    let state_timer = state.clone();
    let id_timer = tab_id.to_string();
    gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_millis(wait_ms),
        move || {
            let live = {
                let tabs = state_timer.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == id_timer)
                    .map(|tab| tab.retry_gen == gen)
                    .unwrap_or(false)
            };
            if live {
                fire_retry(&state_timer, &id_timer);
            }
        },
    );
}

/// The time has come, the tab was looked at, or the network
/// changed: ask for the failed page again, if it is still the
/// failed page and the tab is in sight.
fn fire_retry(state: &Shared, tab_id: &str) {
    let in_sight = tab_in_sight(state, tab_id);
    let load = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        if tab.failure.is_none() {
            return;
        }
        let failed = tab.failed_at.clone();
        if failed.is_none() || failed.as_deref() != tab.retry.url() {
            tab.retry.stop();
            return;
        }
        match tab.retry.fire(in_sight) {
            search_core::dns_retry::Fire::Reload => {
                let split = tab.failure_split;
                let web = match (split, &tab.split_web) {
                    (true, Some(partner)) => partner.clone(),
                    _ => tab.web.clone(),
                };
                Some((web, failed.unwrap()))
            }
            _ => None,
        }
    };
    if let Some((web, url)) = load {
        // The failed page was replaced by Trouble, so a reload
        // would reload Trouble: ask for the address again.
        web.load_uri(&url);
    }
}

/// The Trouble page's Try again: counts as a try when one was
/// pending, and asks for the failed address either way.
fn retry_trouble(state: &Shared, tab_id: &str, split: bool) {
    let load = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        tab.retry_gen += 1;
        tab.retry.fire(true);
        let web = match (split, &tab.split_web) {
            (true, Some(partner)) => partner.clone(),
            _ => tab.web.clone(),
        };
        tab.failed_at.clone().map(|url| (web, url))
    };
    if let Some((web, url)) = load {
        web.load_uri(&url);
    }
}

/// Put the Trouble page up in the pane that failed: what there is
/// to say when the page never came, and Try again.
fn show_trouble(state: &Shared, tab_id: &str, split: bool) {
    let dark = current_dark(state);
    let load = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let Some(message) = &tab.failure else {
            return;
        };
        let web = match (split, &tab.split_web) {
            (true, Some(partner)) => partner.clone(),
            _ => tab.web.clone(),
        };
        Some((web, search_core::dns_retry::trouble_html(message, dark)))
    };
    if let Some((web, html)) = load {
        // Deferred to idle: WebKit commits its own error page
        // after the load-failed signal returns, and would
        // overwrite a Trouble page loaded from inside it.
        gtk4::glib::idle_add_local_once(move || {
            web.load_html(&html, None);
        });
    }
}

/// A page arrived in a pane: the failed page it replaced is no
/// longer failed. Only a real page counts — the Trouble page
/// itself commits as about:blank.
fn page_committed(state: &Shared, tab_id: &str, split: bool, uri: &str) {
    if !(uri.starts_with("http://") || uri.starts_with("https://")) {
        return;
    }
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        if tab.trouble_showing && tab.failure_split == split {
            tab.trouble_showing = false;
            tab.failure = None;
            tab.failed_at = None;
            tab.retry.stop();
            tab.retry_gen += 1;
        }
    }
}

/// A load failed: a lookup failure goes to the tab's retries and
/// says so honestly; anything else stops them and says what
/// happened. Either way the pane shows Trouble.
fn handle_load_failed(
    state: &Shared,
    tab_id: &str,
    split: bool,
    failed_uri: &str,
    error: &gtk4::glib::Error,
) {
    let domain = error.domain().as_str().to_string();
    let code = error.code();
    let message = error.message().to_string();
    if std::env::var_os("SEARCH_LINUX_DNS_DEBUG").is_some() {
        eprintln!("[dns] {failed_uri} domain={domain} code={code} message={message:?}");
    }
    if search_core::dns_retry::is_cancelled(&domain, code) || failed_uri.is_empty() {
        return;
    }
    let in_sight = tab_in_sight(state, tab_id);
    // Asked before the tab lock is taken (the history lock is its
    // own): has this host been visited before?
    let known = search_core::prefs::host_of(failed_uri)
        .map(|host| state.history.lock().unwrap().known_host(&host))
        .unwrap_or(false);
    let wait = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        tab.trouble_showing = true;
        tab.failure_split = split;
        tab.failed_at = Some(failed_uri.to_string());
        // A tab with no title yet is named for the site that
        // failed, while it is failing.
        if tab.title.is_empty() {
            if let Some(host) = search_core::prefs::host_of(failed_uri) {
                tab.title = host;
                tab.label.set_text(&tab_display(
                    &tab.title.clone(),
                    &tab.url.clone(),
                    tab.private,
                    &tab.name.clone(),
                ));
                tab.mark.set_text(&mark_text(&tab.title.clone(), &tab.url.clone()));
            }
        }
        if search_core::dns_retry::is_lookup_failure(&domain, code, &message) {
            let (text, failed) =
                tab.retry.failed(failed_uri, &|_| known, in_sight);
            tab.failure = Some(text.to_string());
            match failed {
                search_core::dns_retry::Failed::Wait(wait) => Some(wait),
                _ => None,
            }
        } else {
            tab.retry.stop();
            tab.failure =
                Some(search_core::dns_retry::message_for(&domain, code, &message).to_string());
            None
        }
    };
    match wait {
        Some(wait) => arm_retry_timer(state, tab_id, wait),
        None => cancel_retry_timer(state, tab_id),
    }
    show_trouble(state, tab_id, split);
    // A failure a sign-in network makes: look now (coalesced
    // inside captive_run, and silent while the watcher is off).
    if search_core::captive::looks_like_gateway(&domain, code, &message) {
        captive_run(state, false);
    }
}

/// The Settings switch, told the moment it moves.
fn captive_toggled(state: &Shared, on: bool) {
    captive_set_enabled(state, on);
}

/// Switched on in Settings, and running; off, and forgotten.
/// The network's shape is asked of the monitor, as the Mac's
/// path monitor answers first thing.
fn captive_set_enabled(state: &Shared, on: bool) {
    let action = {
        let mut portal = state.portal.lock().unwrap();
        if on {
            portal.set_enabled(true);
            let up = gtk4::gio::NetworkMonitor::default().is_network_available();
            portal.path_changed(up)
        } else {
            portal.set_enabled(false);
            search_core::captive::PathAction::Clear
        }
    };
    sync_portal_bar(state);
    if let search_core::captive::PathAction::ProbeAfter(ms) = action {
        captive_probe_after(state, ms, true);
    }
}

/// One look, this long from now.
fn captive_probe_after(state: &Shared, wait_ms: u64, force: bool) {
    let state_after = state.clone();
    gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_millis(wait_ms),
        move || captive_run(&state_after, force),
    );
}

/// The bar shows exactly while a sign-in is offered.
fn sync_portal_bar(state: &Shared) {
    let show = state.portal.lock().unwrap().portal_url().is_some();
    state.portal_bar.set_visible(show);
}

/// Look now: one look at a time (on its own thread, the network
/// being slow), none within two seconds of the last unless
/// forced, and nothing at all while off.
fn captive_run(state: &Shared, force: bool) {
    {
        let mut portal = state.portal.lock().unwrap();
        if !portal.should_run(force, now_ms()) {
            return;
        }
        portal.begin_run();
    }
    let slot: Arc<Mutex<Option<search_core::captive::Outcome>>> =
        Arc::new(Mutex::new(None));
    let slot_thread = slot.clone();
    std::thread::spawn(move || {
        let outcome = captive_probe();
        *slot_thread.lock().unwrap() = Some(outcome);
    });
    let state_done = state.clone();
    gtk4::glib::timeout_add_local(
        std::time::Duration::from_millis(100),
        move || match slot.lock().unwrap().take() {
            Some(outcome) => {
                captive_apply(&state_done, outcome);
                gtk4::glib::ControlFlow::Break
            }
            None => gtk4::glib::ControlFlow::Continue,
        },
    );
}

/// A look came back: the portal's state takes it, the bar
/// follows, and a certificate failure that was waiting on this
/// look is answered.
fn captive_apply(state: &Shared, outcome: search_core::captive::Outcome) {
    let behind = state.portal.lock().unwrap().apply(outcome, now_ms());
    if std::env::var_os("SEARCH_LINUX_CAPTIVE_DEBUG").is_some() {
        eprintln!("[captive] behind={behind}");
    }
    sync_portal_bar(state);
    let pending = state.portal_tls_pending.lock().unwrap().take();
    if behind {
        if let Some((tab_id, split)) = pending {
            captive_wifi_failure(state, &tab_id, split);
        }
    }
}

/// A page whose certificate is a sign-in network's: let go, and
/// say so where the page would have been.
fn captive_wifi_failure(state: &Shared, tab_id: &str, split: bool) {
    {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        let at = tab
            .failed_at
            .clone()
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| tab.url.clone());
        tab.retry.stop();
        tab.retry_gen += 1;
        tab.trouble_showing = true;
        tab.failure_split = split;
        tab.failed_at = Some(at);
        tab.failure = Some(search_core::captive::WIFI_FAILURE.to_string());
    }
    show_trouble(state, tab_id, split);
}

/// A certificate failed: if a sign-in network could be what put
/// it there, asked first (and only with Wi-Fi sign-in on). A
/// fresh-enough look answers at once; otherwise the page waits
/// on the look's answer. Public names only — the sign-in's own
/// name, and local and private ones, get the ordinary handling.
fn captive_tls_failed(state: &Shared, tab_id: &str, split: bool, uri: &str) {
    let Some(host) = search_core::prefs::host_of(uri) else {
        return;
    };
    let cached = {
        let portal = state.portal.lock().unwrap();
        if !portal.is_on()
            || !search_core::captive::may_be_intercepted(&host, &portal.portal_hosts())
        {
            return;
        }
        portal.confirm_cached(now_ms())
    };
    match cached {
        Some(true) => captive_wifi_failure(state, tab_id, split),
        _ => {
            *state.portal_tls_pending.lock().unwrap() = Some((tab_id.to_string(), split));
            captive_run(state, false);
        }
    }
}

/// One look: the two fixed addresses, on this thread, nothing
/// read from either beyond the verdict and nothing kept.
fn captive_probe() -> search_core::captive::Outcome {
    let https = captive_secure_leg();
    let plain = captive_plain_leg();
    let outcome = search_core::captive::combine(&plain, &https);
    if std::env::var_os("SEARCH_LINUX_CAPTIVE_DEBUG").is_some() {
        eprintln!("[captive] plain={plain:?} https={https:?} outcome={outcome:?}");
    }
    outcome
}

/// The plain leg: Apple's page, same-host redirects followed,
/// a cross-host one noted and not followed.
fn captive_plain_leg() -> search_core::captive::Leg {
    use search_core::captive::Leg;
    use std::io::{Read, Write};
    let mut path = "/hotspot-detect.html".to_string();
    for _ in 0..5 {
        let Some(mut stream) = captive_plain_connect() else {
            return Leg::Silent;
        };
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: captive.apple.com\r\n\
             User-Agent: Search/captive-probe\r\nConnection: close\r\n\r\n"
        );
        if stream.write_all(request.as_bytes()).is_err() {
            return Leg::Silent;
        }
        let mut raw: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    raw.extend_from_slice(&buf[..read]);
                    if raw.len() > 65536 {
                        break;
                    }
                }
            }
        }
        let text = String::from_utf8_lossy(&raw).to_string();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|word| word.parse::<u16>().ok());
        let header = |name: &str| -> Option<String> {
            text.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.trim().eq_ignore_ascii_case(name) {
                    Some(value.trim().to_string())
                } else {
                    None
                }
            })
        };
        if let Some(status) = status {
            if [301, 302, 303, 307, 308].contains(&status) {
                if let Some(location) = header("location") {
                    let absolute = captive_resolve(&location);
                    match search_core::prefs::host_of(&absolute) {
                        Some(host) if host.eq_ignore_ascii_case("captive.apple.com") => {
                            path = captive_path(&absolute);
                            continue;
                        }
                        _ => return Leg::Redirected(Some(absolute)),
                    }
                }
            }
        }
        let body_start = text.find("\r\n\r\n").map(|at| at + 4).unwrap_or(text.len());
        let body = &text[body_start..];
        let take = body.len().min(2048);
        return search_core::captive::classify_plain(status, &body.as_bytes()[..take]);
    }
    Leg::Silent
}

fn captive_plain_connect() -> Option<std::net::TcpStream> {
    use std::net::ToSocketAddrs;
    let mut addrs = ("captive.apple.com", 80).to_socket_addrs().ok()?;
    let addr = addrs.next()?;
    let stream = std::net::TcpStream::connect_timeout(
        &addr,
        std::time::Duration::from_secs(6),
    )
    .ok()?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(6)));
    Some(stream)
}

fn captive_resolve(location: &str) -> String {
    if location.contains("://") {
        location.to_string()
    } else if let Some(rest) = location.strip_prefix('/') {
        format!("http://captive.apple.com/{rest}")
    } else {
        format!("http://captive.apple.com/{location}")
    }
}

fn captive_path(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    match rest.find('/') {
        Some(at) => rest[at..].to_string(),
        None => "/".to_string(),
    }
}

/// The secure leg: only the certificate matters, and any answer
/// through a trusted handshake is the real thing.
fn captive_secure_leg() -> search_core::captive::Leg {
    use search_core::captive::Leg;
    use std::io::{Read, Write};
    let addr: std::net::SocketAddr = match "8.8.8.8:443".parse() {
        Ok(addr) => addr,
        Err(_) => return Leg::Silent,
    };
    let stream = match std::net::TcpStream::connect_timeout(
        &addr,
        std::time::Duration::from_secs(6),
    ) {
        Ok(stream) => stream,
        Err(_) => return Leg::Silent,
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(6)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(6)));
    let connector = match native_tls::TlsConnector::new() {
        Ok(connector) => connector,
        Err(_) => return Leg::Silent,
    };
    match connector.connect("8.8.8.8", stream) {
        Ok(mut tls) => {
            let _ = tls.write_all(
                b"GET / HTTP/1.0\r\nHost: 8.8.8.8\r\nUser-Agent: Search/captive-probe\r\nConnection: close\r\n\r\n",
            );
            let mut buf = [0u8; 1024];
            let _ = tls.read(&mut buf);
            Leg::Clear
        }
        Err(native_tls::HandshakeError::Failure(error)) => {
            // A timeout mid-handshake is silence, as on the Mac;
            // a refused handshake is a certificate that isn't
            // the site's.
            use std::error::Error as _;
            let mut timed_out = false;
            let mut source = error.source();
            while let Some(err) = source {
                if let Some(io) = err.downcast_ref::<std::io::Error>() {
                    timed_out = io.kind() == std::io::ErrorKind::TimedOut;
                    break;
                }
                source = err.source();
            }
            if timed_out {
                Leg::Silent
            } else {
                Leg::Intercepted
            }
        }
        Err(native_tls::HandshakeError::WouldBlock(_)) => Leg::Silent,
    }
}

/// The requests every pane answers the same way: permissions,
/// notifications, printing, certificate failures, the site's
/// own icon, form submits, and HTTP authentication.
fn wire_web_requests(state: &Shared, id: String, web: &WebView, split: bool) {
    {
        // A page that never came: retries for a failed lookup,
        // Trouble either way (see handle_load_failed).
        let state_fail = state.clone();
        let id_fail = id.clone();
        web.connect_load_failed(move |_, _, failed_uri, error| {
            handle_load_failed(&state_fail, &id_fail, split, failed_uri, error);
            false
        });
    }
    {
        let state = state.clone();
        let id_perm = id.clone();
        web.connect_permission_request(move |web, request| {
            permission_decided(&state, &id_perm, web, request)
        });
    }
    {
        let state = state.clone();
        let id_note = id.clone();
        web.connect_show_notification(move |_, notification| {
            let view_notification = gtk4::gio::Notification::new(&notification.title().unwrap_or_default());
            if let Some(body) = notification.body() {
                view_notification.set_body(Some(&body));
            }
            let tag = notification
                .tag()
                .map(|tag| tag.to_string())
                .unwrap_or_else(|| format!("search-notification-{}", notification.id()));
            if let Some(app) = state.window.application() {
                app.send_notification(Some(&tag), &view_notification);
            }
            let state_click = state.clone();
            let id_click = id_note.clone();
            notification.connect_clicked(move |_| {
                select_tab(&state_click, &id_click);
                state_click.window.present();
            });
            true
        });
    }
    {
        let window = state.window.clone();
        web.connect_print(move |_, operation| {
            operation.run_dialog(Some(&window));
            true
        });
    }
    {
        let state = state.clone();
        let id_tls = id.clone();
        web.connect_load_failed_with_tls_errors(move |_, failed_uri, _, _| {
            captive_tls_failed(&state, &id_tls, split, failed_uri);
            {
                let mut tabs = state.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_tls) {
                    tab.tls_bad = true;
                }
            }
            update_lock_icon(&state);
            false
        });
    }
    {
        // The site's icon, when WebKit has one: onto the tab's
        // mark, into the cache, and into the bookmarks bar.
        let state = state.clone();
        let id_fav = id.clone();
        web.connect_favicon_notify(move |web| {
            let Some(texture) = web.favicon() else {
                return;
            };
            let url = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
            store_favicon(&url, &texture);
            {
                let tabs = state.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter().find(|tab| tab.id == id_fav) {
                    tab.mark_icon.set_paintable(Some(&texture));
                    tab.mark_stack.set_visible_child_name("icon");
                }
            }
            refresh_bookmarks_bar(&state);
        });
    }
    {
        // A form on its way out: let the script say what is in
        // its boxes before the page goes. And tell the tab's
        // retries where its frame is going, and how (DNSRetry):
        // a form is never asked for again by itself.
        let state_nav = state.clone();
        let id_nav = id.clone();
        web.connect_decide_policy(move |web, decision, kind| {
            if kind == webkit6::PolicyDecisionType::NavigationAction {
                if let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() {
                    if let Some(mut action) = nav.navigation_action() {
                        let nav_type = action.navigation_type();
                        if nav_type == webkit6::NavigationType::FormSubmitted {
                            web.evaluate_javascript(
                                "window.__officeForms && window.__officeForms.sent && window.__officeForms.sent();",
                                None,
                                None,
                                None::<&gtk4::gio::Cancellable>,
                                |_| {},
                            );
                        }
                        // The Trouble page itself navigates as
                        // about:blank and must not end the tries;
                        // only web addresses are tracked. (No
                        // main-frame flag exists on the action, so
                        // subframe navigations of the same kinds
                        // are tracked too.)
                        if nav_type != webkit6::NavigationType::Other {
                            if let Some(request) = action.request() {
                                if let Some(uri) = request.uri() {
                                    let uri = uri.to_string();
                                    if uri.starts_with("http://") || uri.starts_with("https://") {
                                        let method = request
                                            .http_method()
                                            .map(|method| method.to_string());
                                        let form = matches!(
                                            nav_type,
                                            webkit6::NavigationType::FormSubmitted
                                                | webkit6::NavigationType::FormResubmitted
                                        );
                                        let mut tabs = state_nav.tabs.lock().unwrap();
                                        if let Some(tab) =
                                            tabs.iter_mut().find(|tab| tab.id == id_nav)
                                        {
                                            tab.retry.going_to(&uri, method.as_deref(), form);
                                        }
                                        drop(tabs);
                                        // Shield tunes the pane for
                                        // its new host (Shield.tune).
                                        tune_shield_pane(&state_nav, &id_nav, split, &uri);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            false
        });
    }
    {
        // HTTP authentication: a password read this run answers
        // at once. Otherwise WebKit asks as usual, the cache is
        // warmed for next time, and what was given may be kept.
        let state_auth = state.clone();
        let id_auth = id.clone();
        web.connect_authenticate(move |_, request| {
            let state = state_auth.clone();
            let id = id_auth.clone();
            let host = request.host().map(|text| text.to_string()).unwrap_or_default();
            let hint = request
                .proposed_credential()
                .map(|mut credential| credential.username().map(|text| text.to_string()).unwrap_or_default())
                .unwrap_or_default();
            let cached = {
                let cache = state.passwords_cache.lock().unwrap();
                let kept: Vec<search_core::passwords::Kept> =
                    cache.iter().map(|(item, _)| item.clone()).collect();
                search_core::passwords::pick(&kept, &host, &hint).map(|picked| {
                    let secret = cache
                        .iter()
                        .find(|(item, _)| item == picked)
                        .map(|(_, secret)| secret.clone())
                        .unwrap_or_default();
                    (picked.user.clone(), secret)
                })
            };
            if let Some((user, secret)) = cached {
                if !secret.is_empty() {
                    let credential = webkit6::Credential::new(
                        &user,
                        &secret,
                        webkit6::CredentialPersistence::None,
                    );
                    request.authenticate(Some(&credential));
                    return true;
                }
            }
            request.set_can_save_credentials(true);
            let state_capture = state.clone();
            let id_capture = id.clone();
            request.connect_authenticated(move |request, credential| {
                let mut credential = credential.clone();
                let (user, password) = (
                    credential.username().map(|text| text.to_string()),
                    credential.password().map(|text| text.to_string()),
                );
                let (Some(user), Some(password)) = (user, password) else {
                    return;
                };
                if password.is_empty() {
                    return;
                }
                let private = {
                    let tabs = state_capture.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id_capture)
                        .map(|tab| tab.private)
                        .unwrap_or(false)
                };
                if private {
                    return;
                }
                let host = request.host().map(|text| text.to_string()).unwrap_or_default();
                if host.is_empty() {
                    return;
                }
                offer_save(
                    &state_capture,
                    &id_capture,
                    SentSignIn {
                        host: bare_host(&host),
                        user,
                        password,
                        at_ms: now_ms(),
                    },
                );
            });
            warm_password_cache(&state_auth);
            false
        });
    }
}

fn add_tab(
    state: &Shared,
    url: &str,
    title: &str,
    private: bool,
    load_now: bool,
) -> String {
    let space = current_space_id(state);
    add_tab_pinned(state, url, title, private, load_now, false, "", "", &space, 0, 0)
}

fn add_tab_pinned(
    state: &Shared,
    url: &str,
    title: &str,
    private: bool,
    load_now: bool,
    pinned: bool,
    name: &str,
    split_url: &str,
    space: &str,
    touched_secs: u64,
    let_go_secs: u64,
) -> String {
    let id = format!("tab-{}", next_id());
    let (web, session) = if private {
        let session = NetworkSession::new_ephemeral();
        (
            WebView::builder().network_session(&session).build(),
            Some(session),
        )
    } else if let Some(space_session) = space_session(state, space) {
        (
            WebView::builder()
                .network_session(&space_session)
                .build(),
            Some(space_session),
        )
    } else {
        (WebView::new(), None)
    };
    if let Some(tab_session) = &session {
        wire_downloads(state, tab_session);
    } else if let Some(default_session) = web.network_session() {
        wire_downloads(state, &default_session);
    }
    register_tab_handlers(state, id.clone(), &web, false);
    wire_split_drop(state, &web);
    let row = ListBoxRow::new();
    let row_box = GtkBox::new(Orientation::Horizontal, 6);
    let mark = Label::new(Some(&mark_text(if name.is_empty() { title } else { name }, url)));
    mark.add_css_class("search-tab-mark");
    mark.set_valign(gtk4::Align::Center);
    let mark_icon = gtk4::Image::new();
    mark_icon.set_pixel_size(16);
    mark_icon.set_valign(gtk4::Align::Center);
    let mark_stack = gtk4::Stack::new();
    mark_stack.add_named(&mark, Some("letter"));
    mark_stack.add_named(&mark_icon, Some("icon"));
    mark_stack.set_visible_child_name("letter");
    if let Some(texture) = cached_favicon(url) {
        mark_icon.set_paintable(Some(&texture));
        mark_stack.set_visible_child_name("icon");
    }
    row_box.append(&mark_stack);
    let label = Label::new(Some(&tab_display(title, url, private, name)));
    label.add_css_class("search-tab-title");
    label.set_hexpand(true);
    label.set_xalign(0.0);
    label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let rename_entry = Entry::new();
    rename_entry.add_css_class("search-tab-title");
    rename_entry.set_hexpand(true);
    rename_entry.set_visible(false);
    {
        let state_a = state.clone();
        let id_a = id.clone();
        rename_entry.connect_activate(move |_| commit_rename(&state_a, &id_a));
        let state_b = state.clone();
        let id_b = id.clone();
        let focus = gtk4::EventControllerFocus::new();
        focus.connect_leave(move |_| commit_rename(&state_b, &id_b));
        rename_entry.add_controller(focus);
        let state_c = state.clone();
        let id_c = id.clone();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk4::gdk::Key::Escape {
                cancel_rename(&state_c, &id_c);
                Propagation::Stop
            } else {
                Propagation::Proceed
            }
        });
        rename_entry.add_controller(keys);
    }
    let close = Button::from_icon_name("window-close-symbolic");
    close.add_css_class("search-tab-close");
    close.set_visible(!pinned);
    row_box.append(&label);
    row_box.append(&rename_entry);
    row_box.append(&close);
    row.set_child(Some(&row_box));
    {
        // Dragging a tab by its row carries its id; dropping it
        // on another row reorders them (see move_tab_to). The
        // source sits on the row and its children: a press lands
        // on the label, and events travel up from there.
        row.add_controller(tab_drag_source(&id));
        label.add_controller(tab_drag_source(&id));
        mark_stack.add_controller(tab_drag_source(&id));
        let drop = gtk4::DropTarget::new(
            gtk4::glib::types::Type::STRING,
            gtk4::gdk::DragAction::MOVE,
        );
        drop.set_preload(true);
        let state_drop = state.clone();
        let id_drop = id.clone();
        let row_drop = row.clone();
        drop.connect_drop(move |_, value, _, y| {
            let Ok(dragged) = value.get::<String>() else {
                return false;
            };
            if dragged == id_drop {
                return false;
            }
            let before = y * 2.0 < f64::from(row_drop.allocation().height());
            move_tab_to(&state_drop, &dragged, &id_drop, before);
            true
        });
        row.add_controller(drop);
    }
    {
        let state = state.clone();
        let id_for_close = id.clone();
        close.connect_clicked(move |_| close_tab(&state, &id_for_close));
    }
    {
        // The tab's own menu, as the Mac's right-click on a tab is:
        // reload, duplicate, the site card, and closing.
        let state = state.clone();
        let id_menu = id.clone();
        let row_menu = row.clone();
        let gesture = gtk4::GestureClick::new();
        gesture.set_button(3);
        gesture.connect_pressed(move |_, _, x, y| {
            select_tab(&state, &id_menu);
            let group = gtk4::gio::SimpleActionGroup::new();
            tabmenu_action(&group, "reload", &state, &id_menu, &|state, id| {
                if let Some(web) = tab_web(state, id) {
                    web.reload();
                }
            });
            tabmenu_action(&group, "duplicate", &state, &id_menu, &|state, id| {
                duplicate_tab(state, id);
            });
            tabmenu_action(&group, "rename", &state, &id_menu, &|state, id| {
                begin_rename(state, id);
            });
            tabmenu_action(&group, "copy-address", &state, &id_menu, &|state, id| {
                if let Some(tab) = state.tabs.lock().unwrap().iter().find(|tab| tab.id == id) {
                    copy_text(&tab.url);
                }
            });
            tabmenu_action(&group, "copy-markdown", &state, &id_menu, &|state, id| {
                let markdown = {
                    let tabs = state.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id)
                        .map(|tab| {
                            let shown = if !tab.name.is_empty() {
                                tab.name.clone()
                            } else if !tab.title.is_empty() {
                                tab.title.clone()
                            } else {
                                tab.url.clone()
                            };
                            format!("[{}]({})", shown, tab.url)
                        })
                        .unwrap_or_default()
                };
                if !markdown.is_empty() {
                    copy_text(&markdown);
                }
            });
            tabmenu_action(&group, "paste-go", &state, &id_menu, &|state, id| {
                paste_and_go_tab(state, id);
            });
            tabmenu_action(&group, "stop-sound", &state, &id_menu, &|state, id| {
                if let Some(web) = tab_web(state, id) {
                    web.evaluate_javascript(
                        "document.querySelectorAll('video,audio').forEach(function(m){m.pause()})",
                        None,
                        None,
                        None::<&gtk4::gio::Cancellable>,
                        |_| {},
                    );
                }
            });
            tabmenu_action(&group, "site-info", &state, &id_menu, &|state, id| {
                show_site_card(state, id);
            });
            tabmenu_action(&group, "pin-toggle", &state, &id_menu, &|state, id| {
                set_pinned(state, id);
            });
            tabmenu_action(&group, "split-toggle", &state, &id_menu, &|state, id| {
                toggle_split(state, id);
            });
            tabmenu_action(&group, "pane-flip", &state, &id_menu, &|state, id| {
                let _ = id;
                flip_pane_focus(state);
            });
            tabmenu_action(&group, "close", &state, &id_menu, &|state, id| {
                close_tab(state, id);
            });
            tabmenu_action(&group, "close-others", &state, &id_menu, &|state, id| {
                close_others(state, id);
            });
            let (now_pinned, now_private, now_split) = {
                let tabs = state.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == id_menu)
                    .map(|tab| (tab.pinned, tab.private, tab.split_web.is_some()))
                    .unwrap_or_default()
            };
            let menu = gtk4::gio::Menu::new();
            let mut items: Vec<(&str, &str)> = vec![
                ("Reload Tab", "tabmenu.reload"),
                ("Duplicate Tab", "tabmenu.duplicate"),
                ("Rename Tab…", "tabmenu.rename"),
                ("Site Information…", "tabmenu.site-info"),
                ("Copy Address", "tabmenu.copy-address"),
                ("Copy as Markdown Link", "tabmenu.copy-markdown"),
                ("Paste and Go", "tabmenu.paste-go"),
                ("Stop Sound in Tab", "tabmenu.stop-sound"),
            ];
            if !now_private {
                items.push((if now_pinned { "Unpin Tab" } else { "Pin Tab" }, "tabmenu.pin-toggle"));
            }
            items.push((
                if now_split { "Separate Split Tabs" } else { "Split Tab" },
                "tabmenu.split-toggle",
            ));
            if now_split {
                items.push(("Focus Other Pane", "tabmenu.pane-flip"));
            }
            items.push(("Close Tab", "tabmenu.close"));
            items.push(("Close Others", "tabmenu.close-others"));
            for (label, action_name) in items {
                menu.append(Some(label), Some(action_name));
            }
            row_menu.insert_action_group("tabmenu", Some(&group));
            let popover = gtk4::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(&row_menu);
            popover.set_pointing_to(Some(&gtk4::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            *state.tab_menu.lock().unwrap() = Some(popover.clone().upcast());
            popover.popup();
        });
        row_box.add_controller(gesture);
    }
    {
        let state = state.clone();
        let id_title = id.clone();
        let label_title = label.clone();
        web.connect_notify_local(Some("title"), move |web, _| {
            let title = web.title().unwrap_or_default().to_string();
            let (url, private_tab, tab_name) = {
                let tabs = state.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == id_title)
                    .map(|tab| (tab.url.clone(), tab.private, tab.name.clone()))
                    .unwrap_or_default()
            };
            label_title.set_text(&tab_display(&title, &url, private_tab, &tab_name));
            {
                let mut tabs = state.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_title) {
                    let shown = if tab.name.is_empty() {
                        title.clone()
                    } else {
                        tab.name.clone()
                    };
                    tab.mark.set_text(&mark_text(&shown, &tab.url));
                    tab.title = title;
                }
            }
            save_session(&state);
        });
    }
    {
        let state = state.clone();
        let id_load = id.clone();
        let entry = state.entry.clone();
        let stack = state.stack.clone();
        web.connect_load_changed(move |web, event| {
            if event == webkit6::LoadEvent::Started {
                {
                    let mut tabs = state.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_load) {
                        tab.reading = false;
                        tab.tls_bad = false;
                        tab.dusk_darkened = false;
                        tab.dusk_native = None;
                    }
                }
                let started_uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                install_dusk_script(&state, &id_load, web, &started_uri);
                apply_veil_sheet(&state, &id_load, &started_uri);
                apply_site_settings(&state, &id_load, &started_uri);
            } else if event == webkit6::LoadEvent::Committed {
                // The woken page committed: its kept
                // sessionStorage copy goes (a blank page on
                // the way there doesn't count).
                let uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                if uri != "about:blank" {
                    clear_kept_session(&state, &id_load, web);
                }
                // A real page in place of a failed one ends the
                // failure (the Trouble page commits about:blank).
                page_committed(&state, &id_load, false, &uri);
                // A tab the sign-in bar sent: where it landed is
                // the sign-in page to offer again.
                state.portal.lock().unwrap().learn(&id_load, &uri);
            } else if event == webkit6::LoadEvent::Finished {
                let page_url = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                let page_title = web.title().unwrap_or_default().to_string();
                // A tab being put to sleep loads about:blank on
                // purpose: that finish is not a page, and must not
                // overwrite the tab's address, title, or history.
                let going_asleep = {
                    let tabs = state.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == id_load)
                        .map(|tab| tab.asleep && page_url == "about:blank")
                        .unwrap_or(false)
                };
                if going_asleep {
                    return;
                }
                // The Trouble page finishing is not a page: it
                // must not overwrite the tab's address or history.
                {
                    let tabs = state.tabs.lock().unwrap();
                    let showing_trouble = tabs
                        .iter()
                        .find(|tab| tab.id == id_load)
                        .map(|tab| {
                            tab.trouble_showing
                                && !tab.failure_split
                                && (page_url.is_empty() || page_url == "about:blank")
                        })
                        .unwrap_or(false);
                    if showing_trouble {
                        return;
                    }
                }
                {
                    let mut tabs = state.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_load) {
                        tab.url = page_url.clone();
                        if !page_title.is_empty() {
                            tab.title = page_title.clone();
                        }
                        tab.loaded = true;
                        let shown = if tab.name.is_empty() {
                            tab.title.clone()
                        } else {
                            tab.name.clone()
                        };
                        tab.mark.set_text(&mark_text(&shown, &tab.url));
                        tab.label
                            .set_text(&tab_display(&tab.title, &tab.url, tab.private, &tab.name));
                    }
                }
                let visible = stack.visible_child_name().map(|n| n.to_string());
                if visible.as_deref() == Some(id_load.as_str()) {
                    let front = {
                        let tabs = state.tabs.lock().unwrap();
                        tabs.iter()
                            .find(|tab| tab.id == id_load)
                            .map(|tab| front_url(tab).to_string())
                            .unwrap_or_else(|| page_url.clone())
                    };
                    entry.set_text(&front);
                    update_bookmark_icon(&state);
                    update_lock_icon(&state);
                }
                record_history(&state, &id_load);
                // A page arrived while the sign-in bar is up:
                // one more look, shortly (CaptivePortal.checkSoon).
                if state.portal.lock().unwrap().portal_url().is_some() {
                    captive_probe_after(
                        &state,
                        search_core::captive::SOON_MS,
                        false,
                    );
                }
                save_session(&state);
                // A tab waking from sleep lands back where it was.
                let wake_scroll = {
                    let mut tabs = state.tabs.lock().unwrap();
                    tabs.iter_mut()
                        .find(|tab| tab.id == id_load)
                        .and_then(|tab| tab.sleep_scroll.take())
                };
                if let Some(y) = wake_scroll {
                    web.evaluate_javascript(
                        &format!("window.scrollTo(0,{y});"),
                        None,
                        None,
                        None::<&gtk4::gio::Cancellable>,
                        |_| {},
                    );
                }
                settle_dusk_web(&state, &id_load, web, &page_url);
                maybe_fetch_favicon(&state, &id_load, &page_url);
                settle_sign_in(&state, &id_load);
                if let Ok(new_name) = std::env::var("SEARCH_LINUX_RENAME") {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static RENAMING: AtomicBool = AtomicBool::new(false);
                    if !RENAMING.swap(true, Ordering::Relaxed) {
                        begin_rename(&state, &id_load);
                        {
                            let tabs = state.tabs.lock().unwrap();
                            if let Some(tab) =
                                tabs.iter().find(|tab| tab.id == id_load)
                            {
                                tab.rename_entry.set_text(&new_name);
                            }
                        }
                        let state_done = state.clone();
                        let id_done = id_load.clone();
                        gtk4::glib::timeout_add_local_once(
                            std::time::Duration::from_millis(600),
                            move || commit_rename(&state_done, &id_done),
                        );
                    }
                }
                if std::env::var_os("SEARCH_LINUX_SPLIT").is_some() {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static SPLITTING: AtomicBool = AtomicBool::new(false);
                    if !SPLITTING.swap(true, Ordering::Relaxed) {
                        toggle_split(&state, &id_load);
                    }
                }
                if let Ok(space_id) = std::env::var("SEARCH_LINUX_CLOSE_SPACE") {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static CLOSING: AtomicBool = AtomicBool::new(false);
                    if !CLOSING.swap(true, Ordering::Relaxed) {
                        let state_close = state.clone();
                        gtk4::glib::timeout_add_local_once(
                            std::time::Duration::from_millis(1000),
                            move || close_space(&state_close, &space_id),
                        );
                    }
                }
                if std::env::var_os("SEARCH_LINUX_SLEEP_NOW").is_some() {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static SLEEPING: AtomicBool = AtomicBool::new(false);
                    if !SLEEPING.swap(true, Ordering::Relaxed) {
                        sleep_tab(&state, &id_load, true);
                    }
                }
                if std::env::var_os("SEARCH_LINUX_SLEEP_NOW").is_some()
                    && std::env::var_os("SEARCH_LINUX_WAKE_AFTER").is_some()
                {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static WAKING: AtomicBool = AtomicBool::new(false);
                    if !WAKING.swap(true, Ordering::Relaxed) {
                        let state_wake = state.clone();
                        let id_wake = id_load.clone();
                        gtk4::glib::timeout_add_local_once(
                            std::time::Duration::from_millis(2000),
                            move || select_tab(&state_wake, &id_wake),
                        );
                    }
                }
                if std::env::var_os("SEARCH_LINUX_SHOW_CERT").is_some() {
                    show_certificate(&state, &id_load);
                }
                if std::env::var_os("SEARCH_LINUX_CLEAR_DATA").is_some() {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static CLEARED: AtomicBool = AtomicBool::new(false);
                    if !CLEARED.swap(true, Ordering::Relaxed) {
                        clear_site_data(&state);
                    }
                }
                if let Ok(pair) = std::env::var("SEARCH_LINUX_TEST_PASSWORD") {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static SEEDED: AtomicBool = AtomicBool::new(false);
                    if !SEEDED.swap(true, Ordering::Relaxed) {
                        if let (Some((user, pass)), Some(host)) = (
                            pair.split_once(':'),
                            search_core::prefs::host_of(&page_url),
                        ) {
                            let state_seed = state.clone();
                            let id_seed = id_load.clone();
                            let (user, pass, host) = (user.to_string(), pass.to_string(), host);
                            gtk4::glib::MainContext::default().spawn_local(async move {
                                match passwords::SecretStore::open().await {
                                    Some(store) => {
                                        if let Err(error) = store.save(&host, &user, &pass).await {
                                            eprintln!("passwords test seed: save failed: {error}");
                                        }
                                    }
                                    None => eprintln!("passwords test seed: no store"),
                                }
                                // Let the page settle (a restored
                                // tab can load twice) before filling.
                                let state_fill = state_seed.clone();
                                let id_fill = id_seed.clone();
                                gtk4::glib::timeout_add_local_once(
                                    std::time::Duration::from_millis(2500),
                                    move || found_sign_in(&state_fill, &id_fill),
                                );
                            });
                        }
                    }
                }
                if let Ok(which) = std::env::var("SEARCH_LINUX_SHOW_CARD") {
                    let page = match which.as_str() {
                        "security" => CardPage::Security,
                        "permissions" => CardPage::Permissions,
                        _ => CardPage::Front,
                    };
                    show_site_card_page(&state, &id_load, page);
                }
                if std::env::var_os("SEARCH_LINUX_SHOW_READER").is_some() {
                    use std::sync::atomic::{AtomicBool, Ordering};
                    static DONE: AtomicBool = AtomicBool::new(false);
                    if !DONE.swap(true, Ordering::Relaxed) {
                        toggle_reader(&state);
                    }
                }
            }
        });
    }
    {
        let state = state.clone();
        let id_find = id.clone();
        if let Some(controller) = web.find_controller() {
            controller.connect_counted_matches(move |_, count| {
                if current_tab_id(&state).as_deref() == Some(id_find.as_str()) {
                    if count == 0 {
                        state.find_label.set_text("Not found");
                    } else {
                        state
                            .find_label
                            .set_text(&format!("{count} matches"));
                    }
                }
            });
        }
    }

    wire_web_menu(state, id.clone(), &web);
    wire_web_requests(state, id.clone(), &web, false);
    let pane = gtk4::Paned::new(Orientation::Horizontal);
    pane.set_wide_handle(true);
    pane.set_start_child(Some(&web));
    {
        let pane_center = pane.clone();
        let centered = std::rc::Rc::new(std::cell::Cell::new(false));
        pane.connect_map(move |pane| {
            if !centered.get() {
                centered.set(true);
                let width = pane.width();
                if width > 1 {
                    pane_center.set_position(width / 2);
                }
            }
        });
    }
    state.stack.add_named(&pane, Some(&id));
    state.list.append(&row);
    state.tabs.lock().unwrap().push(TabState {
        id: id.clone(),
        web: web.clone(),
        pane: pane.clone(),
        split_web: None,
        split_focus: false,
        split_url: String::new(),
        split_title: String::new(),
        split_loaded: false,
        space: space.to_string(),
        row,
        label,
        mark: mark.clone(),
        mark_icon: mark_icon.clone(),
        mark_stack: mark_stack.clone(),
        close: close.clone(),
        name: name.to_string(),
        rename_entry: rename_entry.clone(),
        pinned,
        private,
        loaded: false,
        reading: false,
        dusk_darkened: false,
        dusk_native: None,
        dusk_script: None,
        touched_ms: if touched_secs > 0 {
            touched_secs.saturating_mul(1000)
        } else {
            now_ms()
        },
        let_go_ms: let_go_secs.saturating_mul(1000),
        asleep: false,
        sleep_scroll: None,
        kept_storage: None,
        kept_script: None,
        picking: false,
        tls_bad: false,
        selection_text: String::new(),
        selection_at_ms: 0,
        failure: None,
        failed_at: None,
        trouble_showing: false,
        failure_split: false,
        retry: search_core::dns_retry::Retry::default(),
        retry_gen: 0,
        shield_host: None,
        shield_host_split: None,
        shield_on: false,
        shield_on_split: false,
        yt_scripts: Vec::new(),
        yt_scripts_split: Vec::new(),
        yt_key: String::new(),
        yt_key_split: String::new(),
        sent: None,
        named: None,
        veil_sheet: None,
        veil_sheet_split: None,
        url: url.to_string(),
        title: title.to_string(),
        session,
    });
    if !split_url.is_empty() {
        // Restored split: the partner exists but loads only when
        // the tab is first shown, like a dormant tab.
        attach_split(state, &id, split_url, false, false);
    }
    tune_shield_pane(state, &id, false, url);
    if load_now {
        select_tab(state, &id);
        {
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                tab.loaded = true;
            }
        }
        shield_load(state, &id, false, url);
    }
    save_session(state);
    id
}

/// Put the sidebar rows back in tab order after a pin moved one,
/// showing only the current space's tabs: pinned at the head,
/// then the rest, each in its own order. Other spaces' rows are
/// parked out of the list until their space comes on screen.
fn sync_sidebar_order(state: &Shared) {
    let current = current_space_id(state);
    let rows: Vec<(gtk4::ListBoxRow, bool)> = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .map(|tab| (tab.row.clone(), tab.space == current))
            .collect()
    };
    for (row, shown) in rows {
        if row.parent().is_some() {
            state.list.remove(&row);
        }
        if shown {
            state.list.append(&row);
        }
    }
}

/// A drag source carrying a tab's id.
fn tab_drag_source(id: &str) -> gtk4::DragSource {
    let drag = gtk4::DragSource::new();
    drag.set_actions(gtk4::gdk::DragAction::MOVE);
    drag.set_content(Some(&gtk4::gdk::ContentProvider::for_value(
        &gtk4::glib::Value::from(id),
    )));
    drag
}

/// Move a dragged tab onto another: only among peers (same
/// space, same pin), as the Mac's move(_:within:to:) does.
fn move_tab_to(state: &Shared, dragged_id: &str, target_id: &str, before: bool) {
    {
        let mut tabs = state.tabs.lock().unwrap();
        let (Some(drag_pos), Some(target_pos)) = (
            tabs.iter().position(|tab| tab.id == dragged_id),
            tabs.iter().position(|tab| tab.id == target_id),
        ) else {
            return;
        };
        if tabs[drag_pos].space != tabs[target_pos].space
            || tabs[drag_pos].pinned != tabs[target_pos].pinned
            || drag_pos == target_pos
        {
            return;
        }
        let tab = tabs.remove(drag_pos);
        let target_pos = tabs
            .iter()
            .position(|tab| tab.id == target_id)
            .unwrap_or(tabs.len());
        let insert_at = if before {
            target_pos
        } else {
            target_pos + 1
        };
        let insert_at = insert_at.min(tabs.len());
        tabs.insert(insert_at, tab);
    }
    sync_sidebar_order(state);
    save_session(state);
}

/// Pin or unpin a tab, moving it to the head block or back to the
/// head of the loose tabs, as the Mac does. Private tabs cannot
/// be pinned: their page must not outlive them in the row.
fn set_pinned(state: &Shared, id: &str) {
    let (now_pinned, close_button) = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(pos) = tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if tabs[pos].private {
            return;
        }
        let pinning = !tabs[pos].pinned;
        let close_button = tabs[pos].close.clone();
        let mut tab = tabs.remove(pos);
        tab.pinned = pinning;
        if !pinning {
            // Let go of: the closing clock starts here.
            tab.let_go_ms = now_ms();
        }
        let at = if pinning {
            // After the last pin, so letters never move under the hand.
            tabs.iter().filter(|other| other.pinned).count()
        } else {
            tabs.iter().position(|other| !other.pinned).unwrap_or(tabs.len())
        };
        tabs.insert(at, tab);
        (pinning, close_button)
    };
    close_button.set_visible(!now_pinned);
    sync_sidebar_order(state);
    save_session(state);
}

/// Why a tab must stay awake, checked without asking its page —
/// nil when nothing keeps it. The typed-input check needs the
/// page, so sleep_tab asks it last, after this says the way is
/// clear. Mirrors the Mac's `awake(because:)` (Sleep.swift),
/// minus split pairs and bench tabs, which Linux does not have.
fn awake_reason(state: &Shared, tab_id: &str) -> Option<&'static str> {
    let visible = current_tab_id(state).as_deref() == Some(tab_id);
    let downloads_busy = state.downloads.lock().unwrap().any_in_progress();
    let tabs = state.tabs.lock().unwrap();
    let tab = tabs.iter().find(|tab| tab.id == tab_id)?;
    if visible {
        return Some("on screen");
    }
    // A pin in the space on screen stays up; a parked space's
    // pins sleep like any tab, as on the Mac.
    if tab.pinned && tab.space == current_space_id(state) {
        return Some("pinned");
    }
    if tab.private {
        return Some("private");
    }
    if tab.reading {
        return Some("reader");
    }
    if tab.picking {
        return Some("pointing");
    }
    if tab.asleep {
        return Some("already asleep");
    }
    if !tab.loaded {
        return Some("not loaded yet");
    }
    if tab.url.is_empty() || tab.url == "about:blank" {
        return Some("blank");
    }
    if tab.web.is_loading() {
        return Some("still loading");
    }
    if tab.web.is_playing_audio() {
        return Some("playing sound");
    }
    if let Some(partner) = &tab.split_web {
        if partner.is_loading() {
            return Some("still loading");
        }
        if partner.is_playing_audio() {
            return Some("playing sound");
        }
    }
    if downloads_busy {
        return Some("downloading");
    }
    if let Some(host) = Curtain::host_of(&tab.url) {
        if state.prefs.lock().unwrap().awake_kept(&host) {
            return Some("kept awake");
        }
    }
    None
}

/// Before the woken page's scripts: its kept
/// sessionStorage back in place, for this document only
/// (see kept).
fn arm_kept_session(state: &Shared, tab_id: &str, web: &WebView) {
    let json = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.kept_storage.clone())
    };
    let Some(json) = json else {
        return;
    };
    let Some(manager) = web.user_content_manager() else {
        return;
    };
    let old = {
        let mut tabs = state.tabs.lock().unwrap();
        tabs.iter_mut()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.kept_script.take())
    };
    if let Some(old) = old {
        manager.remove_script(&old);
    }
    let script = UserScript::new(
        &search_core::kept::restore_script(&json),
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    manager.add_script(&script);
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        tab.kept_script = Some(script);
    }
}

/// The woken page committed: its kept copy goes, and the
/// restore script with it, so a later page never gets it.
fn clear_kept_session(state: &Shared, tab_id: &str, web: &WebView) {
    let old = {
        let mut tabs = state.tabs.lock().unwrap();
        match tabs.iter_mut().find(|tab| tab.id == tab_id) {
            Some(tab) => {
                tab.kept_storage = None;
                tab.kept_script.take()
            }
            None => None,
        }
    };
    if let Some(script) = old {
        if let Some(manager) = web.user_content_manager() {
            manager.remove_script(&script);
        }
    }
}

/// Anything typed into the page, password boxes aside:
/// such a page is not put to sleep.
const TYPED_JS: &str = "(function(){var f=document.querySelectorAll('input,textarea,select');for(var i=0;i<f.length;i++){var e=f[i];if(e.type==='password')continue;if('value' in e&&e.value!==e.defaultValue)return 'typed'}return ''})()";

/// Put a tab to sleep: ask the page for anything typed and for
/// its scroll, then let the page go. The title, address, and
/// back-forward history stay; selecting the tab wakes it (see
/// select_tab). `force` is the screenshot hook's way past the
/// on-screen rule. Unlike the Mac there is no snapshot picture
/// — the sleep is lighter here, and honestly so. Its
/// sessionStorage is carried over, as on the Mac (see kept).
fn sleep_tab(state: &Shared, tab_id: &str, force: bool) {
    if !force {
        if let Some(_reason) = awake_reason(state, tab_id) {
            return;
        }
    }
    // The partner pane is asked first: typing there holds
    // the tab too, as typing in the primary does below.
    let partner = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.split_web.clone())
    };
    match partner {
        Some(partner) => {
            let state_p = state.clone();
            let tab_p = tab_id.to_string();
            partner.evaluate_javascript(
                TYPED_JS,
                None,
                None,
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    let typed = result.map(|value| value.to_string() == "typed").unwrap_or(false);
                    if !typed {
                        sleep_tab_primary(&state_p, &tab_p, force);
                    }
                },
            );
        }
        None => sleep_tab_primary(state, tab_id, force),
    }
}

/// The primary pane asked for typed input, its scroll read
/// and its sessionStorage kept, then both panes let go.
fn sleep_tab_primary(state: &Shared, tab_id: &str, force: bool) {
    let Some(primary) = ({
        let tabs = state.tabs.lock().unwrap();
        tabs.iter().find(|tab| tab.id == tab_id).map(|tab| tab.web.clone())
    }) else {
        return;
    };
    let state_typed = state.clone();
    let tab_typed = tab_id.to_string();
    primary.evaluate_javascript(
        TYPED_JS,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let typed = result.map(|value| value.to_string() == "typed").unwrap_or(false);
            if typed {
                return;
            }
            // Looked at since the sweep chose it? Then it stays.
            if awake_reason(&state_typed, &tab_typed).is_some() && !force {
                return;
            }
            let Some(primary) = ({
                let tabs = state_typed.tabs.lock().unwrap();
                tabs.iter().find(|tab| tab.id == tab_typed).map(|tab| tab.web.clone())
            }) else {
                return;
            };
            // Read the page's sessionStorage before its view
            // goes (never a private tab's), to be written back
            // on waking, as on the Mac.
            let is_private = {
                let tabs = state_typed.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == tab_typed)
                    .map(|tab| tab.private)
                    .unwrap_or(false)
            };
            let state_cap = state_typed.clone();
            let tab_cap = tab_typed.clone();
            let primary_cap = primary.clone();
            let primary_scroll = primary_cap.clone();
            primary_cap.evaluate_javascript(
                if is_private {
                    "null"
                } else {
                    search_core::kept::READ_JS
                },
                None,
                None,
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    let captured = if is_private {
                        None
                    } else {
                        result.ok().and_then(|value| {
                            let text = value.to_string();
                            if text == "null" || text.is_empty() {
                                None
                            } else {
                                search_core::kept::capture(text.to_string())
                            }
                        })
                    };
                    let state_scroll = state_cap.clone();
                    let tab_scroll = tab_cap.clone();
                    primary_scroll.evaluate_javascript(
                        "window.scrollY",
                        None,
                        None,
                        None::<&gtk4::gio::Cancellable>,
                        move |result| {
                            let scroll = result
                                .ok()
                                .and_then(|value| value.to_string().parse::<f64>().ok());
                            let (primary, partner) = {
                                let mut tabs = state_scroll.tabs.lock().unwrap();
                                match tabs.iter_mut().find(|tab| tab.id == tab_scroll) {
                                    Some(tab) => {
                                        tab.asleep = true;
                                        tab.sleep_scroll = scroll;
                                        tab.kept_storage = captured;
                                        tab.split_loaded = false;
                                        tab.label.set_opacity(0.55);
                                        (tab.web.clone(), tab.split_web.clone())
                                    }
                                    None => return,
                                }
                            };
                            primary.load_uri("about:blank");
                            if let Some(partner) = partner {
                                partner.load_uri("about:blank");
                            }
                        },
                    );
                },
            );
        },
    );
}

/// Why a tab stays open however long it is left, nil when
/// nothing keeps it (Closing.swift's stays(because:), minus
/// groups and bench tabs, which Linux does not have). An asleep
/// or never-loaded tab is no keep: those are the ones that go.
fn stays_reason(state: &Shared, tab_id: &str) -> Option<&'static str> {
    let visible = current_tab_id(state).as_deref() == Some(tab_id);
    let downloads_busy = state.downloads.lock().unwrap().any_in_progress();
    let tabs = state.tabs.lock().unwrap();
    let tab = tabs.iter().find(|tab| tab.id == tab_id)?;
    if visible {
        return Some("on screen");
    }
    if tab.pinned {
        return Some("pinned");
    }
    if !tab.name.is_empty() {
        return Some("named");
    }
    if tab.private {
        return Some("private");
    }
    if tab.url.is_empty() || tab.url == "about:blank" {
        return Some("blank");
    }
    if tab.reading {
        return Some("reader");
    }
    if tab.picking {
        return Some("pointing");
    }
    if tab.web.is_loading() {
        return Some("still loading");
    }
    if tab.web.is_playing_audio() {
        return Some("playing sound");
    }
    if let Some(partner) = &tab.split_web {
        if partner.is_loading() {
            return Some("still loading");
        }
        if partner.is_playing_audio() {
            return Some("playing sound");
        }
    }
    if downloads_busy {
        return Some("downloading");
    }
    if let Some(host) = Curtain::host_of(&tab.url) {
        if state.prefs.lock().unwrap().awake_kept(&host) {
            return Some("kept awake");
        }
    }
    None
}

/// Every tab left alone past its time closes, in this space's
/// row and the others' (Closing.swift's closeLeftAlone). At
/// launch, and then with each look for tabs to sleep.
fn close_left_alone(state: &Shared) {
    let Some(wait) = state.prefs.lock().unwrap().tab_life_secs() else {
        return;
    };
    let since = now_ms().saturating_sub(wait * 1000);
    let due: Vec<String> = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .filter(|tab| tab.touched_ms.max(tab.let_go_ms) <= since)
            .map(|tab| tab.id.clone())
            .collect()
    };
    for id in due {
        retire_tab(state, &id, since);
    }
}

/// Ask the page whether it holds something typed, as sleeping
/// does, and close only when neither pane does. Then it looks
/// again: the tab may have been looked at while the page
/// answered.
fn retire_tab(state: &Shared, tab_id: &str, since: u64) {
    if stays_reason(state, tab_id).is_some() {
        return;
    }
    let partner = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.split_web.clone())
    };
    match partner {
        Some(partner) => {
            let state_p = state.clone();
            let tab_p = tab_id.to_string();
            partner.evaluate_javascript(
                TYPED_JS,
                None,
                None,
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    let typed = result.map(|value| value.to_string() == "typed").unwrap_or(false);
                    if !typed {
                        retire_primary(&state_p, &tab_p, since);
                    }
                },
            );
        }
        None => retire_primary(state, tab_id, since),
    }
}

fn retire_primary(state: &Shared, tab_id: &str, since: u64) {
    let Some(primary) = ({
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.web.clone())
    }) else {
        return;
    };
    let state_p = state.clone();
    let tab_p = tab_id.to_string();
    primary.evaluate_javascript(
        TYPED_JS,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let typed = result.map(|value| value.to_string() == "typed").unwrap_or(false);
            if typed {
                return;
            }
            let still_due = stays_reason(&state_p, &tab_p).is_none()
                && {
                    let tabs = state_p.tabs.lock().unwrap();
                    tabs.iter()
                        .find(|tab| tab.id == tab_p)
                        .map(|tab| tab.touched_ms.max(tab.let_go_ms) <= since)
                        .unwrap_or(false)
                };
            if still_due {
                archive_tab(&state_p, &tab_p);
                close_tab(&state_p, &tab_p);
            }
        },
    );
}

/// Closing one by itself: into the archive first. Never a
/// private tab, which nothing keeps.
fn archive_tab(state: &Shared, tab_id: &str) {
    let (url, title, private) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.url.clone(), tab.title.clone(), tab.private)
    };
    if private {
        return;
    }
    let mut archive = state.archive.lock().unwrap();
    archive.add(&url, &title, now_ms() / 1000);
    archive.save(&state.archive_path);
}

/// The once-a-minute look: tabs left alone past the chosen wait
/// are put to sleep, one by one.
fn sweep_sleep(state: &Shared) {
    close_left_alone(state);
    let (enabled, wait_ms) = {
        let prefs = state.prefs.lock().unwrap();
        (prefs.sleeps_tabs, prefs.sleep_after_secs() * 1000)
    };
    if !enabled {
        return;
    }
    let now = now_ms();
    let idle: Vec<String> = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .filter(|tab| now.saturating_sub(tab.touched_ms) >= wait_ms)
            .map(|tab| tab.id.clone())
            .collect()
    };
    for id in idle {
        sleep_tab(state, &id, false);
    }
}

/// Start renaming a tab in its row: the title label steps aside
/// for a field holding its name (empty when it never had one,
/// the page's title showing as the placeholder).
fn begin_rename(state: &Shared, tab_id: &str) {
    let mut tabs = state.tabs.lock().unwrap();
    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
        return;
    };
    tab.rename_entry.set_text(&tab.name);
    if tab.name.is_empty() {
        tab.rename_entry.set_placeholder_text(Some(&tab.title));
    }
    tab.label.set_visible(false);
    tab.rename_entry.set_visible(true);
    tab.rename_entry.grab_focus();
    tab.rename_entry.select_region(0, -1);
}

/// Finish a rename: what the field holds becomes the tab's name
/// (empty clears it), and the row draws it again.
fn commit_rename(state: &Shared, tab_id: &str) {
    let (entry, label, mark) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        if !gtk4::prelude::WidgetExt::is_visible(&tab.rename_entry) {
            return;
        }
        (tab.rename_entry.clone(), tab.label.clone(), tab.mark.clone())
    };
    let new_name = entry.text().trim().to_string();
    {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if new_name.is_empty() && !tab.name.is_empty() {
                // Its name taken away: let go of, like an unpin.
                tab.let_go_ms = now_ms();
            }
            tab.name = new_name;
            let shown = if tab.name.is_empty() {
                tab.title.clone()
            } else {
                tab.name.clone()
            };
            mark.set_text(&mark_text(&shown, &tab.url));
            label.set_text(&tab_display(&tab.title, &tab.url, tab.private, &tab.name));
        }
    }
    entry.set_visible(false);
    label.set_visible(true);
    save_session(state);
}

/// Abandon a rename: the field goes back to holding the name it
/// started with, so the focus-leave commit that follows is a
/// no-op, and the row draws the title again.
fn cancel_rename(state: &Shared, tab_id: &str) {
    let mut tabs = state.tabs.lock().unwrap();
    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
        return;
    };
    tab.rename_entry.set_text(&tab.name.clone());
    tab.rename_entry.set_visible(false);
    tab.label.set_visible(true);
}

fn close_tab(state: &Shared, id: &str) {
    close_tab_recorded(state, id, true);
}

/// Close a tab, remembering it for reopening unless this close
/// is a merge (a tab dropped onto a page to split with it).
fn close_tab_recorded(state: &Shared, id: &str, record: bool) {
    // A pinned tab is not closed outright: closing puts it down
    // as a loose tab. Only Unpin (or closing again) removes it.
    let is_pinned = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter().find(|tab| tab.id == id).map(|tab| tab.pinned).unwrap_or(false)
    };
    if is_pinned {
        set_pinned(state, id);
        return;
    }
    let removed = {
        let mut tabs = state.tabs.lock().unwrap();
        let pos = tabs.iter().position(|tab| tab.id == id);
        pos.map(|pos| tabs.remove(pos))
    };
    let Some(tab) = removed else { return };
    if record && !tab.private && !tab.url.is_empty() && tab.url != "about:blank" {
        let mut recent = state.recent_closed.lock().unwrap();
        recent.insert(
            0,
            search_core::session::Entry {
                url: tab.url.clone(),
                title: tab.title.clone(),
                pinned: false,
                name: tab.name.clone(),
                split_url: if tab.split_web.is_some() {
                    tab.split_url.clone()
                } else {
                    String::new()
                },
                space: tab.space.clone(),
                touched: tab.touched_ms / 1000,
                let_go: tab.let_go_ms / 1000,
            },
        );
        recent.truncate(search_core::session::RECENTLY_CLOSED_CAP);
    }
    state.stack.remove(&tab.pane);
    if tab.row.parent().is_some() {
        state.list.remove(&tab.row);
    }
    if state.tabs.lock().unwrap().is_empty() {
        add_tab(state, "about:blank", "", false, true);
    } else if state.stack.visible_child_name().is_none() {
        // Land in this space if it still has tabs; otherwise the
        // first tab anywhere, switching to its space to show it.
        let current = current_space_id(state);
        let fallback = {
            let tabs = state.tabs.lock().unwrap();
            tabs.iter()
                .find(|tab| tab.space == current)
                .or_else(|| tabs.first())
                .map(|tab| (tab.id.clone(), tab.space.clone()))
        };
        if let Some((id, space)) = fallback {
            if space == current {
                select_tab(state, &id);
            } else {
                switch_space(state, &space);
            }
        }
    }
    save_session(state);
}

/// A forced scheme from the environment (screenshot runs), if any.
fn forced_dark() -> Option<bool> {
    let text = std::env::var("SEARCH_LINUX_COLOR_SCHEME").ok()?;
    match search_core::design::Look::parse(&text) {
        Some(search_core::design::Look::Dark) => Some(true),
        Some(search_core::design::Look::Light) => Some(false),
        _ => None,
    }
}

/// Load the design tokens as the app stylesheet for the resolved
/// scheme. GTK does not evaluate color definitions inside media
/// queries, so the provider is reloaded when the system scheme
/// changes; with no override the window follows the system, as the
/// Mac app follows the Mac under its "System" look.
fn make_design_provider(pref_look: Look) -> (gtk4::CssProvider, bool) {
    let settings = gtk4::Settings::default();
    if let (Some(settings), Some(forced)) = (&settings, forced_dark()) {
        settings.set_gtk_application_prefer_dark_theme(forced);
    }
    let system_dark = settings
        .as_ref()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(false);
    let dark = forced_dark().unwrap_or_else(|| pref_look.resolve(system_dark));
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&search_core::design::stylesheet(dark));
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::StyleContext::add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    (provider, dark)
}

fn apply_look(state: &Shared, look: Look) {
    {
        let mut prefs = state.prefs.lock().unwrap();
        prefs.look = look;
        prefs.save(&state.prefs_path);
    }
    if forced_dark().is_some() {
        return;
    }
    let system_dark = gtk4::Settings::default()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(false);
    let dark = look.resolve(system_dark);
    if look != Look::System {
        if let Some(settings) = gtk4::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
    }
    state.css.load_from_string(&current_stylesheet(state, dark));
    *state.dark_frame.lock().unwrap() = dark;
    refresh_all_dusk(state);
}

fn set_blocker_enabled(state: &Shared, enabled: bool) {
    {
        let mut prefs = state.prefs.lock().unwrap();
        prefs.blocker_enabled = enabled;
        prefs.save(&state.prefs_path);
    }
    if enabled {
        compile_filter(state);
    } else {
        // Off everywhere at once, on the next request (Shield).
        apply_shield_all(state);
        settle_release(state);
    }
}

/// One labelled switch row in a settings card, writing through
/// to the preferences.
fn settings_toggle_row(
    card: &GtkBox,
    text: &str,
    initial: bool,
    state: &Shared,
    apply: fn(&mut Prefs, bool),
    after: fn(&Shared, bool),
) {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    let label = Label::new(Some(text));
    label.set_hexpand(true);
    label.set_xalign(0.0);
    let switch = gtk4::Switch::new();
    switch.set_active(initial);
    row.append(&label);
    row.append(&switch);
    card.append(&row);
    let state = state.clone();
    switch.connect_state_set(move |_, on| {
        {
            let mut prefs = state.prefs.lock().unwrap();
            apply(&mut prefs, on);
            prefs.save(&state.prefs_path);
        }
        after(&state, on);
        Propagation::Proceed
    });
}

const KEYWORD_HINT: &str =
    "A word before your search sends it to that site: \"yt cats\"";

fn keyword_detail_for(
    word: &str,
    template: &str,
    among: &[search_core::keyword::Keyword],
) -> String {
    if word.trim().is_empty() && template.trim().is_empty() {
        return "Type a word, like yt, then the site's search address with %s where the words you type go"
            .to_string();
    }
    if let Some(problem) = search_core::keyword::problem(word, template, among) {
        return problem;
    }
    let probe = search_core::keyword::Keyword::new(
        word.trim(),
        &search_core::keyword::address(template),
    );
    format!("{} will search {}", word.trim(), probe.name())
}

fn keyword_detail_update(
    state: &Shared,
    draft: &Option<String>,
    word_entry: &Entry,
    address_entry: &Entry,
    detail: &Label,
) {
    let word = word_entry.text();
    let addr = address_entry.text();
    if draft.is_none() && word.trim().is_empty() && addr.trim().is_empty() {
        detail.set_text(KEYWORD_HINT);
        return;
    }
    let among: Vec<search_core::keyword::Keyword> = state
        .prefs
        .lock()
        .unwrap()
        .keywords
        .iter()
        .filter(|k| Some(&k.id) != draft.as_ref())
        .cloned()
        .collect();
    detail.set_text(&keyword_detail_for(&word, &addr, &among));
}

fn refresh_keyword_list(
    state: &Shared,
    list: &GtkBox,
    word_entry: &Entry,
    address_entry: &Entry,
    detail: &Label,
    save_button: &Button,
    cancel_button: &Button,
    draft: &std::rc::Rc<std::cell::RefCell<Option<String>>>,
    refresh: &std::rc::Rc<dyn Fn()>,
) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let keywords = state.prefs.lock().unwrap().keywords.clone();
    for keyword in &keywords {
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let edit_button = Button::new();
        edit_button.add_css_class("search-door");
        edit_button.set_hexpand(true);
        let inner = GtkBox::new(Orientation::Horizontal, 8);
        inner.set_halign(gtk4::Align::Start);
        let word_label = Label::new(Some(&keyword.keyword));
        word_label.set_size_request(64, -1);
        word_label.set_xalign(0.0);
        inner.append(&word_label);
        let arrow = Label::new(Some("\u{2192}"));
        arrow.add_css_class("search-settings-caption");
        inner.append(&arrow);
        let template_label = Label::new(Some(&keyword.template));
        template_label.set_hexpand(true);
        template_label.set_xalign(0.0);
        template_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        inner.append(&template_label);
        edit_button.set_child(Some(&inner));
        row.append(&edit_button);
        let delete_button = Button::from_icon_name("window-close-symbolic");
        delete_button.add_css_class("search-door");
        delete_button.set_tooltip_text(Some("Remove shortcut"));
        row.append(&delete_button);
        list.append(&row);
        {
            let draft = draft.clone();
            let word_entry = word_entry.clone();
            let address_entry = address_entry.clone();
            let save_button = save_button.clone();
            let cancel_button = cancel_button.clone();
            let id = keyword.id.clone();
            let word_text = keyword.keyword.clone();
            let template_text = keyword.template.clone();
            edit_button.connect_clicked(move |_| {
                *draft.borrow_mut() = Some(id.clone());
                word_entry.set_text(&word_text);
                address_entry.set_text(&template_text);
                save_button.set_label("Save");
                cancel_button.set_visible(true);
            });
        }
        {
            let state = state.clone();
            let draft = draft.clone();
            let word_entry = word_entry.clone();
            let address_entry = address_entry.clone();
            let detail = detail.clone();
            let save_button = save_button.clone();
            let cancel_button = cancel_button.clone();
            let refresh = refresh.clone();
            let id = keyword.id.clone();
            delete_button.connect_clicked(move |_| {
                {
                    let mut prefs = state.prefs.lock().unwrap();
                    prefs.keywords.retain(|k| k.id != id);
                    prefs.save(&state.prefs_path);
                }
                let was_draft = draft.borrow().as_deref() == Some(id.as_str());
                if was_draft {
                    *draft.borrow_mut() = None;
                    word_entry.set_text("");
                    address_entry.set_text("");
                    save_button.set_label("Add");
                    cancel_button.set_visible(false);
                    detail.set_text(KEYWORD_HINT);
                }
                refresh();
            });
        }
    }
}

fn settings_page(title: &str, caption: &str) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 12);
    page.add_css_class("search-settings-page");
    let pad = search_core::design::metrics::SETTINGS_PAD as i32;
    page.set_margin_start(pad);
    page.set_margin_end(pad);
    page.set_margin_top(pad);
    page.set_margin_bottom(pad);
    let heading = Label::new(Some(title));
    heading.add_css_class("search-settings-title");
    heading.set_xalign(0.0);
    let caption = Label::new(Some(caption));
    caption.add_css_class("search-settings-caption");
    caption.set_xalign(0.0);
    caption.set_wrap(true);
    page.append(&heading);
    page.append(&caption);
    page
}

fn settings_card() -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 8);
    card.add_css_class("search-settings-card");
    card
}

fn open_settings(state: &Shared) {
    if let Some(existing) = state.settings_window.lock().unwrap().as_ref() {
        existing.present();
        return;
    }
    let window = gtk4::Window::builder()
        .title("Search Settings")
        .default_width(720)
        .default_height(520)
        .transient_for(&state.window)
        .build();
    window.add_css_class("search-app");

    let body = GtkBox::new(Orientation::Horizontal, 0);
    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    sidebar.add_css_class("search-sidebar");
    sidebar.set_size_request(
        search_core::design::metrics::SETTINGS_SIDEBAR as i32,
        -1,
    );
    let list = ListBox::new();
    list.add_css_class("search-tabs");
    list.set_selection_mode(gtk4::SelectionMode::Single);
    sidebar.append(&list);
    let stack = Stack::new();
    stack.set_hexpand(true);
    body.append(&sidebar);
    body.append(&stack);
    window.set_child(Some(&body));

    // Appearance: light, dark, or the system's own.
    let appearance = settings_page(
        "Appearance",
        "Light, dark, or whatever your system is doing.",
    );
    let card = settings_card();
    let segments = GtkBox::new(Orientation::Horizontal, 0);
    let light_b = gtk4::ToggleButton::with_label("Light");
    let dark_b = gtk4::ToggleButton::with_label("Dark");
    let system_b = gtk4::ToggleButton::with_label("System");
    for button in [&light_b, &dark_b, &system_b] {
        button.add_css_class("search-segment");
    }
    dark_b.set_group(Some(&light_b));
    system_b.set_group(Some(&light_b));
    match state.prefs.lock().unwrap().look {
        Look::Light => light_b.set_active(true),
        Look::Dark => dark_b.set_active(true),
        Look::System => system_b.set_active(true),
    }
    segments.append(&light_b);
    segments.append(&dark_b);
    segments.append(&system_b);
    card.append(&segments);
    let dusk_row = GtkBox::new(Orientation::Horizontal, 8);
    dusk_row.set_margin_top(10);
    let dusk_label = Label::new(Some("Darken pages that stay light"));
    dusk_label.set_hexpand(true);
    dusk_label.set_xalign(0.0);
    let dusk_switch = gtk4::Switch::new();
    dusk_switch.set_active(state.prefs.lock().unwrap().dusk);
    dusk_row.append(&dusk_label);
    dusk_row.append(&dusk_switch);
    card.append(&dusk_row);
    let dusk_note = Label::new(Some(
        "Pages with no dark look of their own are darkened too, while Search is dark. Ctrl+Shift+D for the site you're on.",
    ));
    dusk_note.add_css_class("search-settings-caption");
    dusk_note.set_xalign(0.0);
    dusk_note.set_wrap(true);
    card.append(&dusk_note);
    {
        let state = state.clone();
        dusk_switch.connect_state_set(move |_, on| {
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.dusk = on;
                prefs.save(&state.prefs_path);
            }
            refresh_all_dusk(&state);
            Propagation::Proceed
        });
    }
    appearance.append(&card);
    // Pages scroll when they outgrow the window (Privacy did).
    let appearance_scroll = gtk4::ScrolledWindow::builder()
        .child(&appearance)
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    stack.add_named(&appearance_scroll, Some("appearance"));
    for (button, look) in [
        (&light_b, Look::Light),
        (&dark_b, Look::Dark),
        (&system_b, Look::System),
    ] {
        let state = state.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                apply_look(&state, look);
            }
        });
    }

    // General: the search engine.
    let general = settings_page(
        "General",
        "Where words go when they are not an address.",
    );
    let card = settings_card();
    let engine_caption = Label::new(Some("Search engine"));
    engine_caption.add_css_class("search-settings-caption");
    engine_caption.set_xalign(0.0);
    card.append(&engine_caption);
    let titles: Vec<&str> = search_core::engine::Engine::ALL
        .iter()
        .map(|engine| engine.title())
        .collect();
    let dropdown = gtk4::DropDown::from_strings(&titles);
    let current_engine = state.prefs.lock().unwrap().engine;
    let current_index = search_core::engine::Engine::ALL
        .iter()
        .position(|engine| *engine == current_engine)
        .unwrap_or(0);
    dropdown.set_selected(current_index as u32);
    card.append(&dropdown);
    let custom_entry = Entry::new();
    custom_entry.add_css_class("search-entry");
    custom_entry.set_text(&state.prefs.lock().unwrap().custom_engine);
    custom_entry.set_placeholder_text(Some("https://example.com/?q=%s"));
    custom_entry.set_visible(current_engine == search_core::engine::Engine::Custom);
    card.append(&custom_entry);
    let custom_caption = Label::new(Some("Custom: use %s where the words go."));
    custom_caption.add_css_class("search-settings-caption");
    custom_caption.set_xalign(0.0);
    card.append(&custom_caption);
    let bar_row = GtkBox::new(Orientation::Horizontal, 8);
    let bar_label = Label::new(Some("Show bookmarks bar"));
    bar_label.set_hexpand(true);
    bar_label.set_xalign(0.0);
    let bar_switch = gtk4::Switch::new();
    bar_switch.set_active(state.prefs.lock().unwrap().bookmarks_bar);
    bar_row.append(&bar_label);
    bar_row.append(&bar_switch);
    card.append(&bar_row);
    let sleep_row = GtkBox::new(Orientation::Horizontal, 8);
    sleep_row.set_margin_top(4);
    let sleep_label = Label::new(Some("Put tabs to sleep"));
    sleep_label.set_hexpand(true);
    sleep_label.set_xalign(0.0);
    let sleep_switch = gtk4::Switch::new();
    sleep_switch.set_active(state.prefs.lock().unwrap().sleeps_tabs);
    sleep_row.append(&sleep_label);
    sleep_row.append(&sleep_switch);
    card.append(&sleep_row);
    let pace_row = GtkBox::new(Orientation::Horizontal, 8);
    let pace_label = Label::new(Some("How soon tabs sleep"));
    pace_label.set_hexpand(true);
    pace_label.set_xalign(0.0);
    let pace_dropdown = gtk4::DropDown::from_strings(&["Later", "Normal", "Sooner"]);
    let current_pace = state.prefs.lock().unwrap().sleep_pace.clone();
    pace_dropdown.set_selected(match current_pace.as_str() {
        "later" => 0,
        "sooner" => 2,
        _ => 1,
    });
    pace_row.append(&pace_label);
    pace_row.append(&pace_dropdown);
    card.append(&pace_row);
    let pace_note = Label::new(Some(match current_pace.as_str() {
        "later" => "After two hours away.",
        "sooner" => "After ten minutes away.",
        _ => "After half an hour away.",
    }));
    pace_note.add_css_class("search-settings-caption");
    pace_note.set_xalign(0.0);
    card.append(&pace_note);
    let life_row = GtkBox::new(Orientation::Horizontal, 8);
    life_row.set_margin_top(4);
    let life_label = Label::new(Some("Close tabs left alone"));
    life_label.set_hexpand(true);
    life_label.set_xalign(0.0);
    let life_dropdown = gtk4::DropDown::from_strings(&[
        "Never",
        "After 12 hours",
        "After a day",
        "After a week",
        "After a month",
    ]);
    let current_life = state.prefs.lock().unwrap().tab_life.clone();
    life_dropdown.set_selected(match current_life.as_str() {
        "12h" => 1,
        "day" => 2,
        "week" => 3,
        "month" => 4,
        _ => 0,
    });
    life_row.append(&life_label);
    life_row.append(&life_dropdown);
    card.append(&life_row);
    let life_note = Label::new(Some(
        "Tabs Search closes land in Archived Tabs for 30 days.",
    ));
    life_note.add_css_class("search-settings-caption");
    life_note.set_xalign(0.0);
    card.append(&life_note);
    {
        let state = state.clone();
        life_dropdown.connect_notify_local(Some("selected"), move |dropdown, _| {
            let value = match dropdown.selected() {
                1 => "12h",
                2 => "day",
                3 => "week",
                4 => "month",
                _ => "never",
            };
            let mut prefs = state.prefs.lock().unwrap();
            prefs.tab_life = value.to_string();
            prefs.save(&state.prefs_path);
        });
    }
    {
        let state = state.clone();
        sleep_switch.connect_state_set(move |_, on| {
            let mut prefs = state.prefs.lock().unwrap();
            prefs.sleeps_tabs = on;
            prefs.save(&state.prefs_path);
            Propagation::Proceed
        });
    }
    {
        let state = state.clone();
        let pace_note = pace_note.clone();
        pace_dropdown.connect_notify_local(Some("selected"), move |dropdown, _| {
            let (pace, detail) = match dropdown.selected() {
                0 => ("later", "After two hours away."),
                2 => ("sooner", "After ten minutes away."),
                _ => ("normal", "After half an hour away."),
            };
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.sleep_pace = pace.to_string();
                prefs.save(&state.prefs_path);
            }
            pace_note.set_text(detail);
        });
    }
    // Site shortcuts: a word before the words sends them to
    // that site instead of the default engine.
    let keywords_caption = Label::new(Some("Site shortcuts"));
    keywords_caption.add_css_class("search-settings-caption");
    keywords_caption.set_xalign(0.0);
    keywords_caption.set_margin_top(10);
    card.append(&keywords_caption);
    let keyword_detail = Label::new(Some(KEYWORD_HINT));
    keyword_detail.add_css_class("search-settings-caption");
    keyword_detail.set_xalign(0.0);
    keyword_detail.set_wrap(true);
    card.append(&keyword_detail);
    let keyword_list = GtkBox::new(Orientation::Vertical, 2);
    keyword_list.set_margin_top(4);
    card.append(&keyword_list);
    let keyword_word = Entry::new();
    keyword_word.add_css_class("search-entry");
    keyword_word.set_size_request(70, -1);
    keyword_word.set_placeholder_text(Some("word"));
    let keyword_arrow = Label::new(Some("\u{2192}"));
    keyword_arrow.add_css_class("search-settings-caption");
    let keyword_address = Entry::new();
    keyword_address.add_css_class("search-entry");
    keyword_address.set_hexpand(true);
    keyword_address.set_placeholder_text(Some("address"));
    let keyword_save = Button::with_label("Add");
    keyword_save.add_css_class("search-door");
    let keyword_cancel = Button::with_label("Cancel");
    keyword_cancel.add_css_class("search-door");
    keyword_cancel.set_visible(false);
    let keyword_editor = GtkBox::new(Orientation::Horizontal, 8);
    keyword_editor.set_margin_top(4);
    keyword_editor.append(&keyword_word);
    keyword_editor.append(&keyword_arrow);
    keyword_editor.append(&keyword_address);
    keyword_editor.append(&keyword_save);
    keyword_editor.append(&keyword_cancel);
    card.append(&keyword_editor);
    let keyword_draft: std::rc::Rc<std::cell::RefCell<Option<String>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let refresh_cell: std::rc::Rc<std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let refresh_keywords: std::rc::Rc<dyn Fn()> = {
        let cell = refresh_cell.clone();
        std::rc::Rc::new(move || {
            let inner = cell.borrow().clone().expect("keyword refresh ready");
            inner();
        })
    };
    {
        let state = state.clone();
        let keyword_list = keyword_list.clone();
        let keyword_word = keyword_word.clone();
        let keyword_address = keyword_address.clone();
        let keyword_detail = keyword_detail.clone();
        let keyword_save = keyword_save.clone();
        let keyword_cancel = keyword_cancel.clone();
        let keyword_draft = keyword_draft.clone();
        let refresh = refresh_keywords.clone();
        let inner: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
            refresh_keyword_list(
                &state,
                &keyword_list,
                &keyword_word,
                &keyword_address,
                &keyword_detail,
                &keyword_save,
                &keyword_cancel,
                &keyword_draft,
                &refresh,
            );
        });
        *refresh_cell.borrow_mut() = Some(inner);
    }
    {
        let state = state.clone();
        let draft = keyword_draft.clone();
        let word_entry = keyword_word.clone();
        let address_entry = keyword_address.clone();
        let detail = keyword_detail.clone();
        keyword_word.connect_changed(move |_| {
            let draft_now = draft.borrow().clone();
            keyword_detail_update(&state, &draft_now, &word_entry, &address_entry, &detail);
        });
    }
    {
        let state = state.clone();
        let draft = keyword_draft.clone();
        let word_entry = keyword_word.clone();
        let address_entry = keyword_address.clone();
        let detail = keyword_detail.clone();
        keyword_address.connect_changed(move |_| {
            let draft_now = draft.borrow().clone();
            keyword_detail_update(&state, &draft_now, &word_entry, &address_entry, &detail);
        });
    }
    {
        let state = state.clone();
        let draft = keyword_draft.clone();
        let word_entry = keyword_word.clone();
        let address_entry = keyword_address.clone();
        let detail = keyword_detail.clone();
        let save_button = keyword_save.clone();
        let cancel_button = keyword_cancel.clone();
        let refresh = refresh_keywords.clone();
        keyword_save.connect_clicked(move |_| {
            let word = word_entry.text();
            let addr = address_entry.text();
            let draft_id = draft.borrow().clone();
            let among: Vec<search_core::keyword::Keyword> = state
                .prefs
                .lock()
                .unwrap()
                .keywords
                .iter()
                .filter(|k| Some(&k.id) != draft_id.as_ref())
                .cloned()
                .collect();
            if let Some(problem) = search_core::keyword::problem(&word, &addr, &among) {
                detail.set_text(&problem);
                return;
            }
            let saved = search_core::keyword::Keyword {
                id: draft_id
                    .clone()
                    .unwrap_or_else(|| search_core::keyword::Keyword::new("", "").id),
                keyword: word.trim().to_string(),
                template: search_core::keyword::address(&addr),
            };
            {
                let mut prefs = state.prefs.lock().unwrap();
                if let Some(pos) = prefs.keywords.iter().position(|k| k.id == saved.id) {
                    prefs.keywords[pos] = saved;
                } else {
                    prefs.keywords.push(saved);
                }
                prefs.save(&state.prefs_path);
            }
            *draft.borrow_mut() = None;
            word_entry.set_text("");
            address_entry.set_text("");
            save_button.set_label("Add");
            cancel_button.set_visible(false);
            detail.set_text(KEYWORD_HINT);
            refresh();
        });
    }
    {
        let draft = keyword_draft.clone();
        let word_entry = keyword_word.clone();
        let address_entry = keyword_address.clone();
        let detail = keyword_detail.clone();
        let save_button = keyword_save.clone();
        let cancel_button = keyword_cancel.clone();
        keyword_cancel.connect_clicked(move |_| {
            *draft.borrow_mut() = None;
            word_entry.set_text("");
            address_entry.set_text("");
            save_button.set_label("Add");
            cancel_button.set_visible(false);
            detail.set_text(KEYWORD_HINT);
        });
    }
    refresh_keywords();
    let spaces_row = GtkBox::new(Orientation::Horizontal, 8);
    spaces_row.set_margin_top(4);
    let spaces_label = Label::new(Some("Spaces"));
    spaces_label.set_hexpand(true);
    spaces_label.set_xalign(0.0);
    let spaces_switch = gtk4::Switch::new();
    spaces_switch.set_active(state.prefs.lock().unwrap().spaces_on);
    spaces_row.append(&spaces_label);
    spaces_row.append(&spaces_switch);
    card.append(&spaces_row);
    let spaces_note = Label::new(Some(
        "Separate sets of tabs, each signed in on its own. Ctrl+1 to Ctrl+9 switches.",
    ));
    spaces_note.add_css_class("search-settings-caption");
    spaces_note.set_xalign(0.0);
    spaces_note.set_wrap(true);
    card.append(&spaces_note);
    {
        let state = state.clone();
        spaces_switch.connect_state_set(move |_, on| {
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.spaces_on = on;
                prefs.save(&state.prefs_path);
            }
            if on {
                refresh_space_buttons(&state);
            } else {
                switch_space(&state, search_core::session::FIRST_SPACE_ID);
                refresh_space_buttons(&state);
            }
            Propagation::Proceed
        });
    }
    let downloads_row = GtkBox::new(Orientation::Horizontal, 8);
    downloads_row.set_margin_top(4);
    let downloads_caption = {
        let chosen = state.prefs.lock().unwrap().downloads_dir.clone();
        if chosen.is_empty() {
            let home = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            home.join("Downloads").to_string_lossy().into_owned()
        } else {
            chosen
        }
    };
    let downloads_label = Label::new(Some(&format!("Downloads folder: {downloads_caption}")));
    downloads_label.set_hexpand(true);
    downloads_label.set_xalign(0.0);
    downloads_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let downloads_button = Button::with_label("Choose…");
    downloads_button.add_css_class("search-door");
    downloads_row.append(&downloads_label);
    downloads_row.append(&downloads_button);
    card.append(&downloads_row);
    {
        let state = state.clone();
        let downloads_label = downloads_label.clone();
        downloads_button.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::builder()
                .title("Downloads folder")
                .build();
            let state_done = state.clone();
            let label_done = downloads_label.clone();
            let parent = state.window.clone();
            dialog.select_folder(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if let Ok(file) = result {
                        if let Some(path) = file.path() {
                            let text = path.to_string_lossy().into_owned();
                            {
                                let mut prefs = state_done.prefs.lock().unwrap();
                                prefs.downloads_dir = text.clone();
                                prefs.save(&state_done.prefs_path);
                            }
                            label_done.set_text(&format!("Downloads folder: {text}"));
                        }
                    }
                },
            );
        });
    }
    let ask_row = GtkBox::new(Orientation::Horizontal, 8);
    ask_row.set_margin_top(4);
    let ask_label = Label::new(Some("Ask where to save each download"));
    ask_label.set_hexpand(true);
    ask_label.set_xalign(0.0);
    let ask_switch = gtk4::Switch::new();
    ask_switch.set_active(state.prefs.lock().unwrap().asks_where_to_save);
    ask_row.append(&ask_label);
    ask_row.append(&ask_switch);
    card.append(&ask_row);
    {
        let state = state.clone();
        ask_switch.connect_state_set(move |_, on| {
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.asks_where_to_save = on;
                prefs.save(&state.prefs_path);
            }
            Propagation::Proceed
        });
    }
    let import_button = Button::with_label("Import from another browser…");
    import_button.add_css_class("search-door");
    import_button.set_halign(gtk4::Align::Start);
    import_button.set_margin_top(4);
    {
        let state = state.clone();
        import_button.connect_clicked(move |_| open_import(&state));
    }
    card.append(&import_button);
    general.append(&card);
    {
        let state = state.clone();
        bar_switch.connect_state_set(move |_, on| {
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.bookmarks_bar = on;
                prefs.save(&state.prefs_path);
            }
            refresh_bookmarks_bar(&state);
            Propagation::Proceed
        });
    }
    let general_scroll = gtk4::ScrolledWindow::builder()
        .child(&general)
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    stack.add_named(&general_scroll, Some("general"));
    {
        let state = state.clone();
        let custom_entry = custom_entry.clone();
        dropdown.connect_notify_local(Some("selected"), move |dropdown, _| {
            let index = dropdown.selected() as usize;
            let Some(engine) = search_core::engine::Engine::ALL.get(index) else {
                return;
            };
            {
                let mut prefs = state.prefs.lock().unwrap();
                prefs.engine = *engine;
                prefs.save(&state.prefs_path);
            }
            custom_entry.set_visible(*engine == search_core::engine::Engine::Custom);
        });
    }
    {
        let state = state.clone();
        custom_entry.connect_changed(move |entry| {
            let mut prefs = state.prefs.lock().unwrap();
            prefs.custom_engine = entry.text().to_string();
            prefs.save(&state.prefs_path);
        });
    }

    // Privacy: the blocker toggle. The full lists and per-site
    // pauses land with the blocker step in Tier B.
    let privacy = settings_page(
        "Privacy",
        "Blocking runs before the page, inside the engine.",
    );
    let card = settings_card();
    let row = GtkBox::new(Orientation::Horizontal, 8);
    let row_label = Label::new(Some("Block ads and trackers"));
    row_label.set_hexpand(true);
    row_label.set_xalign(0.0);
    let switch = gtk4::Switch::new();
    switch.set_active(state.prefs.lock().unwrap().blocker_enabled);
    row.append(&row_label);
    row.append(&switch);
    card.append(&row);
    {
        let prefs = state.prefs.lock().unwrap();
        let (offer, fill, notifications, captive) = (
            prefs.passwords_offer,
            prefs.passwords_fill,
            prefs.site_notifications,
            prefs.captive_portals,
        );
        drop(prefs);
        settings_toggle_row(
            &card,
            "Offer to save passwords",
            offer,
            state,
            |prefs, on| {
                prefs.passwords_offer = on;
            },
            |_, _| {},
        );
        settings_toggle_row(
            &card,
            "Fill saved passwords",
            fill,
            state,
            |prefs, on| {
                prefs.passwords_fill = on;
            },
            |_, _| {},
        );
        settings_toggle_row(
            &card,
            "Let sites show notifications",
            notifications,
            state,
            |prefs, on| {
                prefs.site_notifications = on;
            },
            |_, _| {},
        );
        settings_toggle_row(
            &card,
            "Wi-Fi sign-in",
            captive,
            state,
            |prefs, on| {
                prefs.captive_portals = on;
            },
            captive_toggled,
        );
    }
    // Shield's sites and lists (ShieldSettings on the Mac).
    {
        let caption = |text: &str| -> Label {
            let label = Label::new(Some(text));
            label.add_css_class("search-settings-caption");
            label.set_xalign(0.0);
            label.set_wrap(true);
            label.set_margin_top(10);
            label
        };
        card.append(&caption("Sites it's off for"));
        card.append(&caption("Includes subdomains. Open pages change when reloaded."));
        let paused_box = GtkBox::new(Orientation::Vertical, 2);
        *state.paused_box.lock().unwrap() = Some(paused_box.clone());
        card.append(&paused_box);
        rebuild_paused_list(state);
        let add_row = GtkBox::new(Orientation::Horizontal, 8);
        let site_entry = Entry::new();
        site_entry.set_placeholder_text(Some("example.com"));
        site_entry.set_size_request(145, -1);
        let site_add = Button::with_label("Add");
        site_add.add_css_class("search-door");
        add_row.append(&site_entry);
        add_row.append(&site_add);
        card.append(&add_row);
        let add_site = |state: &Shared, entry: &Entry| {
            let text = entry.text().to_string();
            if let Some(host) = search_core::shield::normalized_host(&text) {
                let mut prefs = state.prefs.lock().unwrap();
                search_core::shield::pause(&mut prefs.blocker_paused, &host, true);
                prefs.save(&state.prefs_path);
                drop(prefs);
                entry.set_text("");
                apply_shield_all(state);
                rebuild_paused_list(state);
            }
        };
        {
            let state_add = state.clone();
            let entry_add = site_entry.clone();
            site_add.connect_clicked(move |_| add_site(&state_add, &entry_add));
        }
        {
            let state_add = state.clone();
            let entry_add = site_entry.clone();
            site_entry.connect_activate(move |_| add_site(&state_add, &entry_add));
        }

        let custom_initial = state.prefs.lock().unwrap().custom_filters_enabled;
        settings_toggle_row(
            &card,
            "Use my own filters",
            custom_initial,
            state,
            |prefs, on| {
                prefs.custom_filters_enabled = on;
            },
            custom_toggled,
        );
        card.append(&caption(
            "Add rules and filter lists in uBlock Origin or Adblock Plus syntax.",
        ));
        if custom_initial {
            let my_filters_header = GtkBox::new(Orientation::Horizontal, 8);
            my_filters_header.set_margin_top(10);
            let my_filters_label = Label::new(Some("My filters"));
            my_filters_label.set_hexpand(true);
            my_filters_label.set_xalign(0.0);
            let save_filters = Button::with_label("Save");
            save_filters.add_css_class("search-door");
            save_filters.set_sensitive(false);
            my_filters_header.append(&my_filters_label);
            my_filters_header.append(&save_filters);
            card.append(&my_filters_header);

            let buffer = gtk4::TextBuffer::new(None);
            let my_filters_text = state.prefs.lock().unwrap().my_filters.clone();
            buffer.set_text(&my_filters_text);
            let text_view = gtk4::TextView::with_buffer(&buffer);
            text_view.add_css_class("search-mono");
            let scrolled = gtk4::ScrolledWindow::builder()
                .child(&text_view)
                .min_content_height(100)
                .build();
            scrolled.set_size_request(-1, 100);
            card.append(&scrolled);
            card.append(&caption(
                "Enter one filter per line. Exceptions apply to custom filters only. \
                 Use Sites it's off for to turn off all Shield blocking for a site.",
            ));
            {
                let state_watch = state.clone();
                let save_watch = save_filters.clone();
                buffer.connect_changed(move |buffer| {
                    let saved = state_watch.prefs.lock().unwrap().my_filters.clone();
                    let (start, end) = buffer.bounds();
                    save_watch.set_sensitive(buffer.text(&start, &end, false) != saved.as_str());
                });
            }
            {
                let state_save = state.clone();
                let buffer_save = buffer.clone();
                save_filters.connect_clicked(move |_| {
                    let (start, end) = buffer_save.bounds();
                    let text = buffer_save.text(&start, &end, false).to_string();
                    custom_save_my_filters(&state_save, &text);
                });
            }

            card.append(&caption("Filter subscriptions"));
            card.append(&caption("Add an HTTPS filter list URL."));
            let sub_row = GtkBox::new(Orientation::Horizontal, 8);
            let sub_entry = Entry::new();
            sub_entry.set_hexpand(true);
            sub_entry.set_placeholder_text(Some("https://example.com/filters.txt"));
            let sub_add = Button::with_label("Add");
            sub_add.add_css_class("search-door");
            sub_row.append(&sub_entry);
            sub_row.append(&sub_add);
            card.append(&sub_row);
            let add_subscription = |state: &Shared, entry: &Entry| {
                let text = entry.text().to_string();
                if custom_add_list(state, &text) {
                    entry.set_text("");
                }
                rebuild_filter_list(state);
            };
            {
                let state_sub = state.clone();
                let entry_sub = sub_entry.clone();
                sub_add.connect_clicked(move |_| add_subscription(&state_sub, &entry_sub));
            }
            {
                let state_sub = state.clone();
                let entry_sub = sub_entry.clone();
                sub_entry.connect_activate(move |_| add_subscription(&state_sub, &entry_sub));
            }
            let filter_list_box = GtkBox::new(Orientation::Vertical, 2);
            *state.filter_list_box.lock().unwrap() = Some(filter_list_box.clone());
            card.append(&filter_list_box);
            rebuild_filter_list(state);

            let rules_row = GtkBox::new(Orientation::Horizontal, 8);
            rules_row.set_margin_top(8);
            let status_label = Label::new(None);
            status_label.set_hexpand(true);
            status_label.set_xalign(0.0);
            status_label.set_wrap(true);
            *state.custom_status.lock().unwrap() = Some(status_label.clone());
            let update_now = Button::with_label("Update now");
            update_now.add_css_class("search-door");
            update_now.set_sensitive(
                !state.prefs.lock().unwrap().filter_lists.is_empty(),
            );
            {
                let state_update = state.clone();
                update_now.connect_clicked(move |_| custom_update(&state_update, true));
            }
            rules_row.append(&status_label);
            rules_row.append(&update_now);
            card.append(&rules_row);
            refresh_custom_status(state);
        }
    }
    let passwords_button = Button::with_label("Passwords…");
    passwords_button.add_css_class("search-door");
    passwords_button.set_halign(gtk4::Align::Start);
    passwords_button.set_tooltip_text(Some("Passwords kept by Search"));
    {
        let state = state.clone();
        passwords_button.connect_clicked(move |_| open_passwords(&state));
    }
    card.append(&passwords_button);
    let clear_button = Button::with_label("Clear cookies and site data…");
    clear_button.add_css_class("search-door");
    clear_button.set_halign(gtk4::Align::Start);
    clear_button.set_margin_top(4);
    clear_button.set_tooltip_text(Some("Sign out of everything, as the Mac's Clear Browsing Data does"));
    {
        let state = state.clone();
        clear_button.connect_clicked(move |_| {
            let dialog = gtk4::AlertDialog::builder().build();
            dialog.set_message("Clear cookies and site data?");
            dialog.set_detail("This signs you out of everything: cookies, caches and stored site data are removed. This can't be undone.");
            dialog.set_buttons(&["Cancel", "Clear"]);
            dialog.set_cancel_button(0);
            dialog.set_default_button(0);
            let state_clear = state.clone();
            let parent = state.window.clone();
            dialog.choose(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if result == Ok(1) {
                        clear_site_data(&state_clear);
                    }
                },
            );
        });
    }
    card.append(&clear_button);
    privacy.append(&card);
    let privacy_scroll = gtk4::ScrolledWindow::builder()
        .child(&privacy)
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    stack.add_named(&privacy_scroll, Some("privacy"));
    {
        let state = state.clone();
        switch.connect_state_set(move |_, on| {
            set_blocker_enabled(&state, on);
            Propagation::Proceed
        });
    }

    for label_text in ["Appearance", "General", "Privacy"] {
        let row = ListBoxRow::new();
        let label = Label::new(Some(label_text));
        label.set_xalign(0.0);
        row.set_child(Some(&label));
        list.append(&row);
    }
    {
        let stack = stack.clone();
        list.connect_row_selected(move |_list, selected| {
            let Some(row) = selected else { return };
            let index = row.index();
            let name = ["appearance", "general", "privacy"]
                .get(index as usize)
                .copied()
                .unwrap_or("appearance");
            stack.set_visible_child_name(name);
        });
    }
    if let Some(first) = list.row_at_index(0) {
        list.select_row(Some(&first));
    }
    stack.set_visible_child_name("appearance");

    {
        let state = state.clone();
        window.connect_close_request(move |_| {
            *state.settings_window.lock().unwrap() = None;
            Propagation::Proceed
        });
    }
    *state.settings_window.lock().unwrap() = Some(window.clone());
    window.present();
}

fn open_bookmark_url(state: &Shared, url: &str) {
    if let Some(web) = current_web(state) {
        web.load_uri(url);
    } else {
        add_tab(state, url, "", false, true);
    }
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn flatten_sites(nodes: &[Bookmark], out: &mut Vec<(String, String)>) {
    for node in nodes {
        match node {
            Bookmark::Site { title, url } => out.push((title.clone(), url.clone())),
            Bookmark::Folder { children, .. } => flatten_sites(children, out),
        }
    }
}

/// A small menu of sites under `parent`, for a bookmarks-bar folder
/// or the overflow row. Sites open in the current tab.
fn show_sites_popover(state: &Shared, parent: &Button, title: &str, sites: &[(String, String)]) {
    let popover = gtk4::Popover::new();
    popover.set_parent(parent);
    popover.set_position(gtk4::PositionType::Bottom);
    let content = GtkBox::new(Orientation::Vertical, 6);
    content.set_margin_start(10);
    content.set_margin_end(10);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_size_request(280, -1);
    let heading = Label::new(Some(title));
    heading.add_css_class("search-settings-title");
    heading.set_xalign(0.0);
    content.append(&heading);
    let list = GtkBox::new(Orientation::Vertical, 2);
    for (site_title, url) in sites {
        let (row, open, _delete) = panel_row_shell(
            if site_title.is_empty() { url } else { site_title },
            &display_host_path(url),
            Some(url),
            false,
        );
        let state = state.clone();
        let popover = popover.clone();
        let url = url.clone();
        open.connect_clicked(move |_| {
            open_bookmark_url(&state, &url);
            popover.popdown();
        });
        list.append(&row);
    }
    if sites.is_empty() {
        let empty = Label::new(Some("Empty folder"));
        empty.add_css_class("search-settings-caption");
        empty.set_xalign(0.0);
        list.append(&empty);
    }
    content.append(&list);
    popover.set_child(Some(&content));
    popover.popup();
}

fn bar_button(state: &Shared, node: &Bookmark) -> Button {
    match node {
        Bookmark::Site { title, url } => {
            let button = Button::new();
            button.add_css_class("search-bar-item");
            button.set_tooltip_text(Some(url.as_str()));
            let inner = GtkBox::new(Orientation::Horizontal, 6);
            if let Some(icon) = favicon_image(url) {
                inner.append(&icon);
            }
            let label = Label::new(Some(title));
            label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            label.set_max_width_chars(24);
            inner.append(&label);
            button.set_child(Some(&inner));
            let state = state.clone();
            let url = url.clone();
            button.connect_clicked(move |_| open_bookmark_url(&state, &url));
            button
        }
        Bookmark::Folder { title, children } => {
            let button = Button::with_label(&format!("{title} \u{25be}"));
            button.add_css_class("search-bar-item");
            button.set_tooltip_text(Some(title.as_str()));
            let mut sites = Vec::new();
            flatten_sites(children, &mut sites);
            let state = state.clone();
            let title = title.clone();
            button.connect_clicked(move |button| {
                show_sites_popover(&state, button, &title, &sites);
            });
            button
        }
    }
}

/// Rebuild the bookmarks bar from the top level of the bookmarks:
/// the first roots inline, the rest behind the overflow menu, as
/// Chrome and Safari lay the row out. Hidden unless asked for.
fn refresh_bookmarks_bar(state: &Shared) {
    let bar = &state.bookmarks_bar;
    clear_box(bar);
    if !state.prefs.lock().unwrap().bookmarks_bar {
        bar.set_visible(false);
        return;
    }
    let roots = state.bookmarks.lock().unwrap().roots.clone();
    if roots.is_empty() {
        bar.set_visible(false);
        return;
    }
    bar.set_visible(true);
    for node in roots.iter().take(14) {
        bar.append(&bar_button(state, node));
    }
    if roots.len() > 14 {
        let mut sites = Vec::new();
        flatten_sites(&roots[14..], &mut sites);
        let overflow = Button::with_label("\u{00bb}");
        overflow.add_css_class("search-bar-item");
        let state = state.clone();
        overflow.connect_clicked(move |button| {
            show_sites_popover(&state, button, "More bookmarks", &sites);
        });
        bar.append(&overflow);
    }
}

fn panel_row_shell(
    title: &str,
    caption: &str,
    url: Option<&str>,
    show_delete: bool,
) -> (GtkBox, Button, Button) {
    let row = GtkBox::new(Orientation::Horizontal, 4);
    let open = Button::new();
    open.add_css_class("search-panel-row");
    open.set_hexpand(true);
    let outer = GtkBox::new(Orientation::Horizontal, 8);
    outer.set_hexpand(true);
    if let Some(url) = url {
        if let Some(icon) = favicon_image(url) {
            outer.append(&icon);
        }
    }
    let inner = GtkBox::new(Orientation::Vertical, 1);
    inner.set_hexpand(true);
    let title_label = Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_hexpand(true);
    title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let caption_label = Label::new(Some(caption));
    caption_label.add_css_class("search-panel-caption");
    caption_label.set_xalign(0.0);
    caption_label.set_hexpand(true);
    caption_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    inner.append(&title_label);
    inner.append(&caption_label);
    outer.append(&inner);
    open.set_child(Some(&outer));
    let delete = Button::from_icon_name("window-close-symbolic");
    delete.add_css_class("search-door");
    delete.set_valign(gtk4::Align::Center);
    delete.set_visible(show_delete);
    row.append(&open);
    row.append(&delete);
    (row, open, delete)
}

fn close_panel(state: &Shared, kind: PanelKind) {
    let popover = {
        let panels = state.panels.lock().unwrap();
        match kind {
            PanelKind::Bookmarks => panels.bookmarks.clone(),
            PanelKind::History => panels.history.clone(),
            PanelKind::Downloads => panels.downloads.clone(),
            PanelKind::Archive => panels.archive.clone(),
        }
    };
    if let Some(popover) = popover {
        popover.popdown();
    }
}

fn refresh_panel(state: &Shared, kind: PanelKind, list: &GtkBox, search: &Entry) {
    match kind {
        PanelKind::History => refresh_history_panel(state, list, search),
        PanelKind::Bookmarks => refresh_bookmarks_panel(state, list, search),
        PanelKind::Downloads => refresh_downloads_panel(state, list, search),
        PanelKind::Archive => refresh_archive_panel(state, list, search),
    }
}

fn empty_panel_label(list: &GtkBox, text: &str) {
    let label = Label::new(Some(text));
    label.add_css_class("search-settings-caption");
    label.set_xalign(0.0);
    list.append(&label);
}

fn refresh_history_panel(state: &Shared, list: &GtkBox, search: &Entry) {
    clear_box(list);
    let needle = search.text().to_lowercase();
    let visits = state.history.lock().unwrap().all_by_last(300);
    let mut shown = 0;
    for visit in &visits {
        if !needle.is_empty()
            && !visit.url.to_lowercase().contains(&needle)
            && !visit.title.to_lowercase().contains(&needle)
        {
            continue;
        }
        shown += 1;
        let (row, open, delete) = panel_row_shell(
            if visit.title.is_empty() {
                &visit.url
            } else {
                &visit.title
            },
            &display_host_path(&visit.url),
            Some(&visit.url),
            true,
        );
        {
            let state = state.clone();
            let url = visit.url.clone();
            open.connect_clicked(move |_| {
                open_bookmark_url(&state, &url);
                close_panel(&state, PanelKind::History);
            });
        }
        {
            let state = state.clone();
            let list = list.clone();
            let search = search.clone();
            let url = visit.url.clone();
            delete.connect_clicked(move |_| {
                let mut history = state.history.lock().unwrap();
                history.remove(&url);
                history.save(&state.history_path);
                drop(history);
                refresh_completion(&state);
                refresh_history_panel(&state, &list, &search);
            });
        }
        list.append(&row);
    }
    if shown == 0 {
        empty_panel_label(list, "No visits match.");
    }
}

fn local_dt(secs: u64) -> gtk4::glib::DateTime {
    gtk4::glib::DateTime::from_unix_local(secs as i64)
        .unwrap_or_else(|_| gtk4::glib::DateTime::from_unix_local(0).expect("the epoch"))
}

/// The local day an epoch second falls on.
fn local_day(secs: u64) -> (i32, u32, u32) {
    let dt = local_dt(secs);
    (dt.year(), dt.month() as u32, dt.day_of_month() as u32)
}

/// A day's name as the Mac's lists give it (When.day): Today,
/// Yesterday, or the day and month.
fn day_caption(secs: u64, now: u64) -> String {
    let day = local_day(secs);
    if day == local_day(now) {
        return "Today".to_string();
    }
    let yesterday = local_dt(now).add_days(-1).unwrap_or_else(|_| local_dt(now));
    if day == (
        yesterday.year(),
        yesterday.month() as u32,
        yesterday.day_of_month() as u32,
    ) {
        return "Yesterday".to_string();
    }
    local_dt(secs)
        .format("%-d %B")
        .unwrap_or_default()
        .to_string()
}

/// The time of day (When.clock).
fn clock_text(secs: u64) -> String {
    local_dt(secs)
        .format("%-I:%M %p")
        .unwrap_or_default()
        .to_string()
}

/// From the list: a tab of its own in front, and out of the
/// archive (Browser.reopen on the Mac).
fn reopen_archived(state: &Shared, id: u64, url: &str) {
    {
        let mut archive = state.archive.lock().unwrap();
        archive.remove(id);
        archive.save(&state.archive_path);
    }
    add_tab(state, url, "", false, true);
    close_panel(state, PanelKind::Archive);
}

/// History › Archived Tabs…, in a panel: a search, each day's
/// name, then its tabs; a click opens one again.
fn refresh_archive_panel(state: &Shared, list: &GtkBox, search: &Entry) {
    clear_box(list);
    let needle = search.text();
    let now = now_ms() / 1000;
    let listed = state.archive.lock().unwrap().listed(&needle, now);
    if listed.is_empty() {
        let text = if needle.trim().is_empty() {
            if state.prefs.lock().unwrap().tab_life_secs().is_none() {
                "Tabs never close by themselves (Settings › Tabs)."
            } else {
                "Nothing yet. Tabs Search closes for you land here."
            }
        } else {
            "Nothing matches."
        };
        empty_panel_label(list, text);
        return;
    }
    let mut current_day: Option<(i32, u32, u32)> = None;
    for tab in &listed {
        let day = local_day(tab.closed);
        if current_day != Some(day) {
            current_day = Some(day);
            let caption = Label::new(Some(&day_caption(tab.closed, now)));
            caption.add_css_class("search-settings-caption");
            caption.set_xalign(0.0);
            caption.set_margin_top(10);
            caption.set_margin_bottom(4);
            list.append(&caption);
        }
        let site = tab.site();
        let clock = clock_text(tab.closed);
        let sub = if site.is_empty() {
            clock
        } else {
            format!("{site} · {clock}")
        };
        let (row, open, delete) = panel_row_shell(&tab.label(), &sub, Some(&tab.url), true);
        {
            let state = state.clone();
            let id = tab.id;
            let url = tab.url.clone();
            open.connect_clicked(move |_| reopen_archived(&state, id, &url));
        }
        {
            let state = state.clone();
            let list = list.clone();
            let search = search.clone();
            let id = tab.id;
            delete.connect_clicked(move |_| {
                {
                    let mut archive = state.archive.lock().unwrap();
                    archive.remove(id);
                    archive.save(&state.archive_path);
                }
                refresh_archive_panel(&state, &list, &search);
            });
        }
        list.append(&row);
    }
}

/// The name of a new folder, asked in a small popover over the
/// button that asked (the Mac's Ask.name sheet): inside `parent`,
/// or at the top level for an empty path. An empty name makes none.
fn ask_new_folder(
    state: &Shared,
    parent: Vec<usize>,
    anchor: &impl IsA<gtk4::Widget>,
    list: &GtkBox,
    search: &Entry,
) {
    let popover = gtk4::Popover::new();
    popover.set_parent(anchor);
    popover.set_position(gtk4::PositionType::Top);
    let content = GtkBox::new(Orientation::Vertical, 8);
    content.set_margin_start(10);
    content.set_margin_end(10);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_size_request(240, -1);
    let heading = Label::new(Some("New Folder"));
    heading.add_css_class("search-settings-title");
    heading.set_xalign(0.0);
    content.append(&heading);
    let entry = Entry::new();
    entry.add_css_class("search-entry");
    entry.set_placeholder_text(Some("Folder name"));
    content.append(&entry);
    let buttons = GtkBox::new(Orientation::Horizontal, 6);
    buttons.set_halign(gtk4::Align::End);
    let cancel = Button::with_label("Cancel");
    cancel.add_css_class("search-door");
    let make = Button::with_label("Make");
    make.add_css_class("search-door");
    buttons.append(&cancel);
    buttons.append(&make);
    content.append(&buttons);
    popover.set_child(Some(&content));
    {
        let popover = popover.clone();
        cancel.connect_clicked(move |_| popover.popdown());
    }
    {
        let state = state.clone();
        let popover = popover.clone();
        let entry = entry.clone();
        let list = list.clone();
        let search = search.clone();
        let parent = parent.clone();
        make.connect_clicked(move |_| {
            finish_new_folder(&state, &parent, &popover, &entry, &list, &search)
        });
    }
    {
        let state = state.clone();
        let popover = popover.clone();
        let entry = entry.clone();
        let list = list.clone();
        let search = search.clone();
        entry.clone().connect_activate(move |_| {
            finish_new_folder(&state, &parent, &popover, &entry, &list, &search)
        });
    }
    popover.popup();
    entry.grab_focus();
}

fn finish_new_folder(
    state: &Shared,
    parent: &[usize],
    popover: &gtk4::Popover,
    entry: &Entry,
    list: &GtkBox,
    search: &Entry,
) {
    let name = entry.text();
    {
        let mut bookmarks = state.bookmarks.lock().unwrap();
        if bookmarks.add_folder(&name, parent) {
            bookmarks.save(&state.bookmarks_path);
        }
    }
    state.bookmark_collapsed.lock().unwrap().remove(parent);
    popover.popdown();
    refresh_completion(state);
    refresh_bookmarks_bar(state);
    refresh_bookmarks_panel(state, list, search);
}

fn refresh_bookmarks_panel(state: &Shared, list: &GtkBox, search: &Entry) {
    clear_box(list);
    let needle = search.text().to_lowercase();
    if !needle.is_empty() {
        // Searching shows matching sites flat, folders away.
        let sites = state.bookmarks.lock().unwrap().sites();
        let mut shown = 0;
        for (title, url) in &sites {
            if !url.to_lowercase().contains(&needle)
                && !title.to_lowercase().contains(&needle)
            {
                continue;
            }
            shown += 1;
            let (row, open, delete) = panel_row_shell(
                if title.is_empty() { url } else { title },
                &display_host_path(url),
                Some(url),
                true,
            );
            {
                let state = state.clone();
                let url = url.clone();
                open.connect_clicked(move |_| {
                    open_bookmark_url(&state, &url);
                    close_panel(&state, PanelKind::Bookmarks);
                });
            }
            {
                let state = state.clone();
                let list = list.clone();
                let search = search.clone();
                let url = url.clone();
                delete.connect_clicked(move |_| {
                    let mut bookmarks = state.bookmarks.lock().unwrap();
                    bookmarks.remove_url(&url);
                    bookmarks.save(&state.bookmarks_path);
                    drop(bookmarks);
                    refresh_completion(&state);
                    refresh_bookmarks_bar(&state);
                    refresh_bookmarks_panel(&state, &list, &search);
                });
            }
            list.append(&row);
        }
        if shown == 0 {
            empty_panel_label(list, "No bookmarks match.");
        }
        return;
    }
    let roots = state.bookmarks.lock().unwrap().roots.clone();
    if roots.is_empty() {
        empty_panel_label(list, "No bookmarks yet.");
        return;
    }
    let collapsed = state.bookmark_collapsed.lock().unwrap().clone();
    bookmark_rows(state, list, search, &roots, Vec::new(), 0, &collapsed);
}

/// One level of the bookmarks tree in the panel: sites open,
/// folders fold (BookmarksPanel on the Mac).
fn bookmark_rows(
    state: &Shared,
    list: &GtkBox,
    search: &Entry,
    nodes: &[Bookmark],
    path: Vec<usize>,
    depth: i32,
    collapsed: &std::collections::HashSet<Vec<usize>>,
) {
    for (index, node) in nodes.iter().enumerate() {
        let mut here = path.clone();
        here.push(index);
        match node {
            Bookmark::Site { title, url } => {
                let (row, open, delete) = panel_row_shell(
                    if title.is_empty() { url } else { title },
                    &display_host_path(url),
                    Some(url),
                    true,
                );
                row.set_margin_start(depth * 18);
                {
                    let state = state.clone();
                    let url = url.clone();
                    open.connect_clicked(move |_| {
                        open_bookmark_url(&state, &url);
                        close_panel(&state, PanelKind::Bookmarks);
                    });
                }
                {
                    let state = state.clone();
                    let list = list.clone();
                    let search = search.clone();
                    let path = here.clone();
                    delete.connect_clicked(move |_| {
                        let mut bookmarks = state.bookmarks.lock().unwrap();
                        bookmarks.remove_at(&path);
                        bookmarks.save(&state.bookmarks_path);
                        drop(bookmarks);
                        refresh_completion(&state);
                        refresh_bookmarks_bar(&state);
                        refresh_bookmarks_panel(&state, &list, &search);
                    });
                }
                list.append(&row);
            }
            Bookmark::Folder { title, children } => {
                let shut = collapsed.contains(&here);
                let count = search_core::bookmarks::count(children);
                let caption = if children.is_empty() {
                    "Empty folder".to_string()
                } else if count == 1 {
                    "1 bookmark".to_string()
                } else {
                    format!("{count} bookmarks")
                };
                let row = GtkBox::new(Orientation::Horizontal, 4);
                row.set_margin_start(depth * 18);
                let chevron = Button::from_icon_name(if shut {
                    "pan-right-symbolic"
                } else {
                    "pan-down-symbolic"
                });
                chevron.add_css_class("search-door");
                chevron.set_valign(gtk4::Align::Center);
                row.append(&chevron);
                let open = Button::new();
                open.add_css_class("search-panel-row");
                open.set_hexpand(true);
                let outer = GtkBox::new(Orientation::Horizontal, 8);
                outer.set_hexpand(true);
                let icon = gtk4::Image::from_icon_name("folder-symbolic");
                icon.set_pixel_size(16);
                icon.set_valign(gtk4::Align::Center);
                outer.append(&icon);
                let inner = GtkBox::new(Orientation::Vertical, 1);
                inner.set_hexpand(true);
                let title_label = Label::new(Some(title));
                title_label.set_xalign(0.0);
                title_label.set_hexpand(true);
                title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                let caption_label = Label::new(Some(&caption));
                caption_label.add_css_class("search-panel-caption");
                caption_label.set_xalign(0.0);
                caption_label.set_hexpand(true);
                caption_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                inner.append(&title_label);
                inner.append(&caption_label);
                outer.append(&inner);
                open.set_child(Some(&outer));
                row.append(&open);
                let delete = Button::from_icon_name("window-close-symbolic");
                delete.add_css_class("search-door");
                delete.set_valign(gtk4::Align::Center);
                row.append(&delete);
                list.append(&row);
                let toggle = |state: &Shared, list: &GtkBox, search: &Entry, path: Vec<usize>| {
                    let mut collapsed = state.bookmark_collapsed.lock().unwrap();
                    if !collapsed.remove(&path) {
                        collapsed.insert(path);
                    }
                    drop(collapsed);
                    refresh_bookmarks_panel(state, list, search);
                };
                {
                    let state = state.clone();
                    let list = list.clone();
                    let search = search.clone();
                    let path = here.clone();
                    chevron.connect_clicked(move |_| {
                        toggle(&state, &list, &search, path.clone())
                    });
                }
                {
                    let state = state.clone();
                    let list = list.clone();
                    let search = search.clone();
                    let path = here.clone();
                    open.connect_clicked(move |_| {
                        toggle(&state, &list, &search, path.clone())
                    });
                }
                {
                    let state = state.clone();
                    let list = list.clone();
                    let search = search.clone();
                    let path = here.clone();
                    let title = title.clone();
                    let held = !children.is_empty();
                    let count = search_core::bookmarks::count(children);
                    delete.connect_clicked(move |_| {
                        if held {
                            // A folder with anything in it asks
                            // first: it all goes with it.
                            let detail = match count {
                                0 => "The empty folders in it go too.".to_string(),
                                1 => "The bookmark in it goes too.".to_string(),
                                n => format!("The {n} bookmarks in it go too."),
                            };
                            let dialog = gtk4::AlertDialog::builder().build();
                            dialog.set_message(&format!("Remove \u{201c}{title}\u{201d}?"));
                            dialog.set_detail(&detail);
                            dialog.set_buttons(&["Cancel", "Remove"]);
                            dialog.set_cancel_button(0);
                            dialog.set_default_button(0);
                            let state_done = state.clone();
                            let list_done = list.clone();
                            let search_done = search.clone();
                            let path_done = path.clone();
                            let parent = state_done.window.clone();
                            dialog.choose(
                                Some(&parent),
                                None::<&gtk4::gio::Cancellable>,
                                move |result| {
                                    if result == Ok(1) {
                                        remove_bookmark_at(
                                            &state_done,
                                            &list_done,
                                            &search_done,
                                            &path_done,
                                        );
                                    }
                                },
                            );
                        } else {
                            remove_bookmark_at(&state, &list, &search, &path);
                        }
                    });
                }
                if !shut {
                    let controls = GtkBox::new(Orientation::Horizontal, 4);
                    controls.set_margin_start(depth * 18 + 34);
                    controls.set_margin_top(2);
                    let inside = Button::with_label("New Folder Inside…");
                    inside.add_css_class("search-door");
                    {
                        let state = state.clone();
                        let list = list.clone();
                        let search = search.clone();
                        let path = here.clone();
                        let anchor = inside.clone();
                        inside.connect_clicked(move |_| {
                            ask_new_folder(&state, path.clone(), &anchor, &list, &search)
                        });
                    }
                    controls.append(&inside);
                    list.append(&controls);
                    bookmark_rows(state, list, search, children, here, depth + 1, collapsed);
                }
            }
        }
    }
}

fn remove_bookmark_at(state: &Shared, list: &GtkBox, search: &Entry, path: &[usize]) {
    state
        .bookmark_collapsed
        .lock()
        .unwrap()
        .retain(|held| !held.starts_with(path));
    let mut bookmarks = state.bookmarks.lock().unwrap();
    bookmarks.remove_at(path);
    bookmarks.save(&state.bookmarks_path);
    drop(bookmarks);
    refresh_completion(state);
    refresh_bookmarks_bar(state);
    refresh_bookmarks_panel(state, list, search);
}

/// The text box inside a panel row's open button, where a
/// row's own controls go (progress, Pause and the rest).
fn panel_row_inner(open: &Button) -> Option<GtkBox> {
    let outer = open.child()?.downcast::<GtkBox>().ok()?;
    outer.last_child()?.downcast::<GtkBox>().ok()
}

/// One download row's actions under its caption (FetchRow on
/// the Mac): Pause and Cancel while downloading, Resume, Retry
/// and Remove when held or failed.
fn download_row_controls(
    state: &Shared,
    record: &search_core::downloads::Record,
) -> Option<GtkBox> {
    let row = GtkBox::new(Orientation::Horizontal, 4);
    row.set_margin_top(4);
    let id = record.id;
    let button = |label: &str| -> Button {
        let button = Button::with_label(label);
        button.add_css_class("search-door");
        button
    };
    match record.state {
        DownloadState::InProgress => {
            if record.resumable {
                let pause = button("Pause");
                let state_pause = state.clone();
                pause.connect_clicked(move |_| download_pause(&state_pause, id));
                row.append(&pause);
            }
            let cancel = button("Cancel");
            let state_cancel = state.clone();
            cancel.connect_clicked(move |_| download_cancel(&state_cancel, id));
            row.append(&cancel);
        }
        DownloadState::Paused => {
            if record.resumable && std::path::Path::new(&record.path).exists() {
                let resume = button("Resume");
                let state_resume = state.clone();
                resume.connect_clicked(move |_| download_resume(&state_resume, id));
                row.append(&resume);
            }
            let remove = button("Remove");
            let state_remove = state.clone();
            remove.connect_clicked(move |_| download_remove_partial(&state_remove, id));
            row.append(&remove);
        }
        DownloadState::Failed => {
            if !record.url.is_empty() {
                let retry = button("Retry");
                let state_retry = state.clone();
                retry.connect_clicked(move |_| download_retry(&state_retry, id));
                row.append(&retry);
            }
            let remove = button("Remove");
            let state_remove = state.clone();
            remove.connect_clicked(move |_| download_remove_partial(&state_remove, id));
            row.append(&remove);
        }
        DownloadState::Done | DownloadState::Cancelled => {}
    }
    if row.first_child().is_some() {
        Some(row)
    } else {
        None
    }
}

/// Remove a held or failed record and its partial file.
fn download_remove_partial(state: &Shared, id: u64) {
    download_cancel(state, id);
}

fn refresh_downloads_panel(state: &Shared, list: &GtkBox, search: &Entry) {
    clear_box(list);
    let needle = search.text().to_lowercase();
    let records = state.downloads.lock().unwrap().records.clone();
    let mut shown = 0;
    for record in &records {
        if !needle.is_empty()
            && !record.filename.to_lowercase().contains(&needle)
            && !record.url.to_lowercase().contains(&needle)
        {
            continue;
        }
        shown += 1;
        let (caption, icon) = match record.state {
            DownloadState::InProgress => (
                format!("Downloading \u{00b7} {}", record.amount()),
                Some("emblem-downloads-symbolic"),
            ),
            DownloadState::Paused => (
                format!("Paused \u{00b7} {}", record.amount()),
                Some("emblem-downloads-symbolic"),
            ),
            DownloadState::Done => {
                let caption = if record.path.is_empty() {
                    "Done".to_string()
                } else {
                    format!(
                        "{} \u{00b7} Done",
                        display_host_path(&record.path)
                    )
                };
                (caption, None)
            }
            DownloadState::Failed => {
                let caption = if record.error.is_empty() {
                    "Failed".to_string()
                } else {
                    format!("Failed: {}", record.error)
                };
                (caption, Some("dialog-error-symbolic"))
            }
            DownloadState::Cancelled => ("Cancelled".to_string(), None),
        };
        let (row, open, delete) =
            panel_row_shell(&record.filename, &caption, icon, true);
        if let Some(inner) = panel_row_inner(&open) {
            if matches!(
                record.state,
                DownloadState::InProgress | DownloadState::Paused
            ) {
                if let Some(fraction) = record.fraction() {
                    let bar = gtk4::ProgressBar::new();
                    bar.set_fraction(fraction);
                    bar.set_margin_top(4);
                    inner.append(&bar);
                }
            }
        }
        // The actions sit under the row, outside the open
        // button: a button inside a button never fires in GTK.
        let controls = download_row_controls(state, record);
        {
            let state = state.clone();
            let path = record.path.clone();
            let url = record.url.clone();
            let done = record.state == DownloadState::Done;
            open.connect_clicked(move |_| {
                if !done {
                    return;
                }
                if !path.is_empty() {
                    let file = gtk4::gio::File::for_path(&path);
                    let launcher = gtk4::FileLauncher::new(Some(&file));
                    launcher.launch(
                        Some(&state.window),
                        None::<&gtk4::gio::Cancellable>,
                        |_| {},
                    );
                } else if !url.is_empty() {
                    open_bookmark_url(&state, &url);
                }
                close_panel(&state, PanelKind::Downloads);
            });
        }
        {
            let state = state.clone();
            let list = list.clone();
            let search = search.clone();
            let id = record.id;
            let live = matches!(
                record.state,
                DownloadState::InProgress | DownloadState::Paused
            );
            delete.connect_clicked(move |_| {
                if live {
                    // Cancelling stops the engine and clears
                    // the partial file with the record.
                    download_cancel(&state, id);
                } else {
                    let mut store = state.downloads.lock().unwrap();
                    store.remove(id);
                    store.save(&state.downloads_path);
                    drop(store);
                }
                refresh_downloads_panel(&state, &list, &search);
            });
        }
        match controls {
            Some(controls) => {
                let wrap = GtkBox::new(Orientation::Vertical, 0);
                wrap.append(&row);
                wrap.append(&controls);
                list.append(&wrap);
            }
            None => list.append(&row),
        }
    }
    if shown == 0 {
        empty_panel_label(list, "Nothing downloaded yet.");
    }
}

fn build_panel(
    state: &Shared,
    kind: PanelKind,
    parent: &impl IsA<gtk4::Widget>,
) -> (gtk4::Popover, GtkBox, Entry) {
    let (title, footer) = match kind {
        PanelKind::History => ("History", Some("Clear history")),
        PanelKind::Downloads => ("Downloads", Some("Clear finished")),
        PanelKind::Archive => ("Archived Tabs", Some("Clear")),
        PanelKind::Bookmarks => ("Bookmarks", Some("New Folder…")),
    };
    let popover = gtk4::Popover::new();
    popover.set_parent(parent);
    popover.set_position(gtk4::PositionType::Top);
    let content = GtkBox::new(Orientation::Vertical, 8);
    content.set_margin_start(10);
    content.set_margin_end(10);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_size_request(360, -1);
    let header_row = GtkBox::new(Orientation::Horizontal, 6);
    let heading = Label::new(Some(title));
    heading.add_css_class("search-settings-title");
    heading.set_xalign(0.0);
    heading.set_hexpand(true);
    let close = Button::from_icon_name("window-close-symbolic");
    close.add_css_class("search-door");
    {
        let popover = popover.clone();
        close.connect_clicked(move |_| popover.popdown());
    }
    header_row.append(&heading);
    header_row.append(&close);
    content.append(&header_row);
    let search = Entry::new();
    search.add_css_class("search-entry");
    search.set_placeholder_text(Some("Filter"));
    content.append(&search);
    let list = GtkBox::new(Orientation::Vertical, 2);
    list.set_margin_top(2);
    let scroller = ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_size_request(-1, 260);
    scroller.set_vexpand(false);
    content.append(&scroller);
    if let Some(footer_text) = footer {
        let footer_button = Button::with_label(footer_text);
        footer_button.add_css_class("search-door");
        footer_button.set_halign(gtk4::Align::Start);
        let state = state.clone();
        let list = list.clone();
        let search = search.clone();
        let anchor = footer_button.clone();
        footer_button.connect_clicked(move |_| {
            match kind {
                PanelKind::History => {
                    let mut history = state.history.lock().unwrap();
                    history.clear();
                    history.save(&state.history_path);
                }
                PanelKind::Downloads => {
                    let mut store = state.downloads.lock().unwrap();
                    store.clear_finished();
                    store.save(&state.downloads_path);
                }
                PanelKind::Archive => {
                    let mut archive = state.archive.lock().unwrap();
                    archive.clear();
                    archive.save(&state.archive_path);
                }
                PanelKind::Bookmarks => {
                    ask_new_folder(&state, Vec::new(), &anchor, &list, &search);
                }
            }
            refresh_panel(&state, kind, &list, &search);
        });
        content.append(&footer_button);
    }
    popover.set_child(Some(&content));
    {
        let state = state.clone();
        let list = list.clone();
        let search = search.clone();
        search.clone().connect_changed(move |_| refresh_panel(&state, kind, &list, &search));
    }
    {
        let mut panels = state.panels.lock().unwrap();
        match kind {
            PanelKind::Bookmarks => panels.bookmarks = Some(popover.clone()),
            PanelKind::History => panels.history = Some(popover.clone()),
            PanelKind::Downloads => panels.downloads = Some(popover.clone()),
            PanelKind::Archive => panels.archive = Some(popover.clone()),
        }
    }
    (popover, list, search)
}

fn stored_panel_widgets(
    state: &Shared,
    kind: PanelKind,
) -> Option<(gtk4::Popover, GtkBox, Entry)> {
    let panels = state.panels.lock().unwrap();
    let popover = match kind {
        PanelKind::Bookmarks => panels.bookmarks.clone()?,
        PanelKind::History => panels.history.clone()?,
        PanelKind::Downloads => panels.downloads.clone()?,
        PanelKind::Archive => panels.archive.clone()?,
    };
    let content = popover.child()?;
    let content = content.downcast::<GtkBox>().ok()?;
    // Children: header row, search entry, scroller, optional footer.
    let mut iter = content.first_child();
    let mut search_entry: Option<Entry> = None;
    let mut list_box: Option<GtkBox> = None;
    while let Some(child) = iter {
        if let Ok(entry) = child.clone().downcast::<Entry>() {
            search_entry = Some(entry);
        } else if let Ok(scroller) = child.clone().downcast::<ScrolledWindow>() {
            // The scroller wraps its child in a viewport; the
            // list box is a step or two down.
            let mut node = scroller.child();
            for _ in 0..3 {
                let Some(inner) = node else { break };
                if let Ok(list) = inner.clone().downcast::<GtkBox>() {
                    list_box = Some(list);
                    break;
                }
                node = inner.first_child();
            }
        }
        iter = child.next_sibling();
    }
    Some((popover, list_box?, search_entry?))
}

/// The host as the Mac keeps it: lower-cased, without its www.
fn bare_host(host: &str) -> String {
    let host = host.to_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

fn cache_insert(state: &Shared, kept: search_core::passwords::Kept, secret: String) {
    let mut cache = state.passwords_cache.lock().unwrap();
    cache.retain(|(item, _)| *item != kept);
    cache.push((kept, secret));
}

/// Read every kept password once per run, after something has
/// already proved the user to the keyring (a fill, the panel, or
/// an HTTP challenge), so later challenges answer at once.
fn warm_password_cache(state: &Shared) {
    {
        let mut warmed = state.passwords_warmed.lock().unwrap();
        if *warmed {
            return;
        }
        *warmed = true;
    }
    let state = state.clone();
    gtk4::glib::MainContext::default().spawn_local(async move {
        let Some(store) = passwords::SecretStore::open().await else {
            return;
        };
        for (path, kept) in store.list().await {
            if let Ok(secret) = store.secret(&path).await {
                cache_insert(&state, kept, secret);
            }
        }
    });
}

/// What the forms script said: a sign-in sent, a first step's
/// name, the boxes gone, or a sign-in found waiting.
fn selection_message(state: &Shared, tab_id: &str, value: &webkit6::javascriptcore::Value) {
    let text = js_string(value, "text");
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        tab.selection_text = text;
        tab.selection_at_ms = now_ms();
    }
}

fn forms_message(state: &Shared, tab_id: &str, value: &webkit6::javascriptcore::Value) {
    match js_string(value, "kind").as_str() {
        "submit" => {
            sent_sign_in(
                state,
                tab_id,
                &js_string(value, "user"),
                &js_string(value, "password"),
            );
        }
        "name" => {
            let user = js_string(value, "user");
            let host = {
                let tabs = state.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == tab_id)
                    .and_then(|tab| search_core::prefs::host_of(&tab.url))
            };
            if let (Some(host), false) = (host, user.is_empty()) {
                let mut tabs = state.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
                    tab.named = Some((search_core::passwords::site_of(&host), user, now_ms()));
                }
            }
        }
        "settled" => settle_later(state, tab_id),
        "form" => found_sign_in(state, tab_id),
        _ => {}
    }
}

fn sent_sign_in(state: &Shared, tab_id: &str, user: &str, password: &str) {
    if password.is_empty() {
        return;
    }
    // The host now, while the page is still the sign-in page.
    let (host, named_user) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let host = search_core::prefs::host_of(&tab.url);
        let named = tab
            .named
            .as_ref()
            .and_then(|(site, name, at)| {
                (now_ms() - *at < 300_000 && host.as_deref().map(search_core::passwords::site_of) == Some(site.clone()))
                    .then(|| name.clone())
            })
            .unwrap_or_default();
        (host, named)
    };
    let Some(host) = host else { return };
    let user = if user.is_empty() { named_user } else { user.to_string() };
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        tab.sent = Some(SentSignIn {
            host: bare_host(&host),
            user,
            password: password.to_string(),
            at_ms: now_ms(),
        });
    }
}

/// The boxes went away without a new page: judge it a moment
/// later, as the Mac does, once a refused sign-in would have put
/// its form back.
fn settle_later(state: &Shared, tab_id: &str) {
    let stamp = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter().find(|tab| tab.id == tab_id).and_then(|tab| tab.sent.as_ref().map(|sent| sent.at_ms))
    };
    let Some(stamp) = stamp else { return };
    let state = state.clone();
    let tab_id = tab_id.to_string();
    gtk4::glib::timeout_add_local_once(
        std::time::Duration::from_millis(1500),
        move || {
            let still = {
                let tabs = state.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == tab_id)
                    .and_then(|tab| tab.sent.as_ref().map(|sent| sent.at_ms))
            };
            if still == Some(stamp) {
                settle_sign_in(&state, &tab_id);
            }
        },
    );
}

/// The page has moved on. If a password went out recently and
/// there is no longer a box for it, that is a sign-in that took,
/// worth offering to keep.
fn settle_sign_in(state: &Shared, tab_id: &str) {
    let (web, pending, private) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.web.clone(), tab.sent.as_ref().map(|sent| (sent.host.clone(), sent.user.clone(), sent.password.clone(), sent.at_ms)), tab.private)
    };
    let Some((host, user, password, at_ms)) = pending else {
        return;
    };
    let fresh = now_ms() - at_ms < 45_000;
    if !fresh || private {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.sent = None;
        }
        return;
    }
    let state_eval = state.clone();
    let tab_id_eval = tab_id.to_string();
    web.evaluate_javascript(
        "!!(window.__officeForms && window.__officeForms.hasPassword())",
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let still_there = result
                .map(|value| value.to_string() == "true")
                .unwrap_or(false);
            if still_there {
                // Refused, or a second step: judge again shortly.
                let state_again = state_eval.clone();
                let tab_again = tab_id_eval.clone();
                gtk4::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(3000),
                    move || settle_sign_in(&state_again, &tab_again),
                );
                return;
            }
            {
                let mut tabs = state_eval.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id_eval) {
                    tab.sent = None;
                }
            }
            offer_save(
                &state_eval,
                &tab_id_eval,
                SentSignIn {
                    host,
                    user,
                    password,
                    at_ms,
                },
            );
        },
    );
}

/// "Save this password?" — unless it is already kept, was refused
/// with Never for this site, or passwords are off in Settings.
fn offer_save(state: &Shared, tab_id: &str, sent: SentSignIn) {
    let site = search_core::passwords::site_of(&sent.host);
    {
        let prefs = state.prefs.lock().unwrap();
        if !prefs.passwords_offer
            || prefs.password_never.iter().any(|never| never == &site)
        {
            return;
        }
    }
    let state_ask = state.clone();
    let sent_ask = SentSignIn {
        host: sent.host.clone(),
        user: sent.user.clone(),
        password: sent.password.clone(),
        at_ms: sent.at_ms,
    };
    let tab_id = tab_id.to_string();
    gtk4::glib::MainContext::default().spawn_local(async move {
        let Some(store) = passwords::SecretStore::open().await else {
            eprintln!("passwords: offer for {} dropped, no Secret Service", sent_ask.host);
            return;
        };
        if store
            .same_password(&sent_ask.host, &sent_ask.user, &sent_ask.password)
            .await
        {
            return;
        }
        let dialog = gtk4::AlertDialog::builder().build();
        let who = if sent_ask.user.is_empty() {
            sent_ask.host.clone()
        } else {
            format!("{} for {}", sent_ask.host, sent_ask.user)
        };
        dialog.set_message(&format!("Save this password for {who}?"));
        dialog.set_detail("Kept in your desktop's password storage, under Search.");
        dialog.set_buttons(&["Never for This Site", "Not Now", "Save"]);
        dialog.set_cancel_button(1);
        dialog.set_default_button(2);
        let choice = dialog.choose_future(Some(&state_ask.window)).await;
        match choice {
            Ok(2) => {
                let kept = search_core::passwords::Kept {
                    server: sent_ask.host.clone(),
                    user: sent_ask.user.clone(),
                    created: (now_ms() / 1000) as i64,
                };
                match store.save(&sent_ask.host, &sent_ask.user, &sent_ask.password).await {
                    Ok(()) => {
                        cache_insert(&state_ask, kept, sent_ask.password.clone());
                        let _ = tab_id;
                    }
                    Err(error) => eprintln!("passwords: save failed: {error}"),
                }
            }
            Ok(0) => {
                let mut prefs = state_ask.prefs.lock().unwrap();
                if !prefs.password_never.contains(&site) {
                    prefs.password_never.push(site.clone());
                }
                prefs.save(&state_ask.prefs_path);
            }
            _ => {}
        }
    });
}

/// The sign-in box's name as it stands, and whether its password
/// box is still empty: what the fill decision is made from.
const PREAD_JS: &str = "(function(){var p=document.querySelector('input[type=\"password\"],input[autocomplete~=\"current-password\" i]');if(!p)return '{}';var f=p.form||document;var ins=f.querySelectorAll('input');var user='';for(var i=0;i<ins.length;i++){var b=ins[i];if(b===p)break;var t=(b.type||'text').toLowerCase();if(['text','email','tel',''].indexOf(t)>=0&&(b.getAttribute('autocomplete')||'').toLowerCase().indexOf('new-password')<0)user=b.value;}return JSON.stringify({user:user,passEmpty:!p.value});})()";

fn found_sign_in(state: &Shared, tab_id: &str) {
    if !state.prefs.lock().unwrap().passwords_fill {
        return;
    }
    let (web, host) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.web.clone(), search_core::prefs::host_of(&tab.url))
    };
    let Some(host) = host else { return };
    let state_fill = state.clone();
    let tab_id_fill = tab_id.to_string();
    web.evaluate_javascript(
        PREAD_JS,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let text = result.map(|value| value.to_string()).unwrap_or_default();
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let user_hint = parsed["user"].as_str().unwrap_or("").to_string();
            if parsed["passEmpty"].as_bool() != Some(true) {
                return;
            }
            let state = state_fill.clone();
            let tab_id = tab_id_fill.clone();
            gtk4::glib::MainContext::default().spawn_local(async move {
                let Some(store) = passwords::SecretStore::open().await else {
                    return;
                };
                let list = store.list().await;
                let kept: Vec<search_core::passwords::Kept> =
                    list.iter().map(|(_, item)| item.clone()).collect();
                let Some(picked) = search_core::passwords::pick(&kept, &host, &user_hint) else {
                    return;
                };
                let picked = picked.clone();
                let item = list
                    .iter()
                    .find(|(_, item)| *item == picked)
                    .map(|(path, _)| path.clone());
                let Some(item) = item else { return };
                let Ok(secret) = store.secret(&item).await else {
                    eprintln!("passwords fill: secret unreadable for {}", picked.user);
                    return;
                };
                cache_insert(&state, picked.clone(), secret.clone());
                if let Some(web) = tab_web(&state, &tab_id) {
                    let script = format!(
                        "window.__officeForms && window.__officeForms.fill({}, {});",
                        js_literal(&picked.user),
                        js_literal(&secret)
                    );
                    web.evaluate_javascript(
                        &script,
                        None,
                        None,
                        None::<&gtk4::gio::Cancellable>,
                        |_| {},
                    );
                }
            });
        },
    );
}

/// The Passwords window: every kept password by site, as the
/// Mac's panel draws it. A password is read only when copied,
/// which is when the keyring proves who is asking.
fn open_passwords(state: &Shared) {
    let window = gtk4::Window::new();
    window.set_title(Some("Passwords"));
    window.set_default_size(520, 480);
    window.set_transient_for(Some(&state.window));
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_start(14);
    content.set_margin_end(14);
    content.set_margin_top(14);
    content.set_margin_bottom(14);
    let title = Label::new(Some("Passwords"));
    title.add_css_class("search-settings-title");
    title.set_xalign(0.0);
    content.append(&title);
    let hunt = Entry::new();
    hunt.add_css_class("search-entry");
    hunt.set_placeholder_text(Some("Search sites and accounts"));
    content.append(&hunt);
    let list = GtkBox::new(Orientation::Vertical, 2);
    let scroller = ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_vexpand(true);
    scroller.set_min_content_height(220);
    content.append(&scroller);
    let add_row = GtkBox::new(Orientation::Horizontal, 6);
    let site_entry = Entry::new();
    site_entry.add_css_class("search-entry");
    site_entry.set_placeholder_text(Some("Site"));
    site_entry.set_hexpand(true);
    let user_entry = Entry::new();
    user_entry.add_css_class("search-entry");
    user_entry.set_placeholder_text(Some("Username"));
    user_entry.set_hexpand(true);
    let pass_entry = Entry::new();
    pass_entry.add_css_class("search-entry");
    pass_entry.set_placeholder_text(Some("Password"));
    pass_entry.set_hexpand(true);
    pass_entry.set_visibility(false);
    let add_button = Button::with_label("Add");
    add_button.add_css_class("search-door");
    add_row.append(&site_entry);
    add_row.append(&user_entry);
    add_row.append(&pass_entry);
    add_row.append(&add_button);
    content.append(&add_row);
    let count = Label::new(None);
    count.add_css_class("search-panel-caption");
    count.set_xalign(0.0);
    content.append(&count);
    let note = Label::new(Some(
        "Kept in your desktop's password storage (the Secret Service), under Search.",
    ));
    note.add_css_class("search-settings-caption");
    note.set_xalign(0.0);
    note.set_wrap(true);
    content.append(&note);
    let bring_in = Button::with_label("Bring in from another browser…");
    bring_in.add_css_class("search-door");
    bring_in.set_halign(gtk4::Align::Start);
    {
        let state = state.clone();
        bring_in.connect_clicked(move |_| {
            open_import(&state);
        });
    }
    content.append(&bring_in);
    window.set_child(Some(&content));

    let state_list = state.clone();
    let list_rows = list.clone();
    let count_label = count.clone();
    let hunt_for_list = hunt.clone();
    refresh_password_list(&state_list, &list_rows, &count_label, &hunt_for_list.text());
    {
        let state_hunt = state.clone();
        let list_hunt = list.clone();
        let count_hunt = count.clone();
        hunt.connect_changed(move |entry| {
            refresh_password_list(&state_hunt, &list_hunt, &count_hunt, &entry.text());
        });
    }
    {
        let state_add = state.clone();
        let list_add = list.clone();
        let count_add = count.clone();
        let hunt_add = hunt.clone();
        add_button.connect_clicked(move |_| {
            let site_text = site_entry.text().to_string();
            let user = user_entry.text().to_string();
            let password = pass_entry.text().to_string();
            let host = search_core::prefs::host_of(&site_text)
                .unwrap_or_else(|| bare_host(site_text.trim()));
            if host.is_empty() || password.is_empty() {
                return;
            }
            site_entry.set_text("");
            user_entry.set_text("");
            pass_entry.set_text("");
            let state_save = state_add.clone();
            let list_save = list_add.clone();
            let count_save = count_add.clone();
            let hunt_save = hunt_add.clone();
            gtk4::glib::MainContext::default().spawn_local(async move {
                if let Some(store) = passwords::SecretStore::open().await {
                    if store.save(&host, &user, &password).await.is_ok() {
                        cache_insert(
                            &state_save,
                            search_core::passwords::Kept {
                                server: host,
                                user,
                                created: (now_ms() / 1000) as i64,
                            },
                            password,
                        );
                    }
                }
                refresh_password_list(&state_save, &list_save, &count_save, &hunt_save.text());
            });
        });
    }
    window.present();
}

fn refresh_password_list(state: &Shared, list: &GtkBox, count: &Label, needle: &str) {
    let needle = needle.to_lowercase();
    let state = state.clone();
    let list = list.clone();
    let count = count.clone();
    gtk4::glib::MainContext::default().spawn_local(async move {
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let Some(store) = passwords::SecretStore::open().await else {
            let note = Label::new(Some(
                "No password storage is available on this desktop. Search uses the freedesktop Secret Service (GNOME Keyring, KWallet, or similar).",
            ));
            note.add_css_class("search-settings-caption");
            note.set_wrap(true);
            note.set_xalign(0.0);
            list.append(&note);
            count.set_text("");
            return;
        };
        let stored = store.list().await;
        warm_password_cache(&state);
        let shown: Vec<&passwords::Stored> = stored
            .iter()
            .filter(|(_, item)| {
                needle.is_empty()
                    || item.server.to_lowercase().contains(&needle)
                    || item.user.to_lowercase().contains(&needle)
            })
            .collect();
        if shown.is_empty() {
            let note = Label::new(Some(if stored.is_empty() {
                "Nothing kept yet. Sign in somewhere and say yes, or add one above."
            } else {
                "Nothing matches."
            }));
            note.add_css_class("search-settings-caption");
            note.set_xalign(0.0);
            list.append(&note);
        }
        let mut servers: Vec<String> = shown.iter().map(|(_, item)| item.server.clone()).collect();
        servers.sort();
        servers.dedup();
        for server in &servers {
            let header = card_header(server);
            header.set_margin_top(6);
            list.append(&header);
            for (path, item) in shown.iter().filter(|(_, item)| &item.server == server) {
                let row = GtkBox::new(Orientation::Horizontal, 6);
                row.set_margin_start(10);
                let user_label = Label::new(Some(if item.user.is_empty() {
                    "(no username)"
                } else {
                    &item.user
                }));
                user_label.add_css_class("search-card-rowlabel");
                user_label.set_xalign(0.0);
                user_label.set_hexpand(true);
                user_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                row.append(&user_label);
                let copy = Button::with_label("Copy");
                copy.add_css_class("search-door");
                {
                    let state_copy = state.clone();
                    let path_copy = path.clone();
                    copy.connect_clicked(move |_| {
                        let state_secret = state_copy.clone();
                        let path_secret = path_copy.clone();
                        gtk4::glib::MainContext::default().spawn_local(async move {
                            if let Some(store) = passwords::SecretStore::open().await {
                                if let Ok(secret) = store.secret(&path_secret).await {
                                    copy_text(&secret);
                                    let copied = secret.clone();
                                    gtk4::glib::timeout_add_local_once(
                                        std::time::Duration::from_secs(90),
                                        move || {
                                            if let Some(display) = gtk4::gdk::Display::default() {
                                                let clipboard = display.clipboard();
                                                clipboard.set_text("");
                                                let _ = copied;
                                            }
                                        },
                                    );
                                }
                            }
                            let _ = &state_secret;
                        });
                    });
                }
                let forget = Button::with_label("Forget");
                forget.add_css_class("search-door");
                {
                    let state_forget = state.clone();
                    let path_forget = path.clone();
                    let list_forget = list.clone();
                    let count_forget = count.clone();
                    forget.connect_clicked(move |_| {
                        let dialog = gtk4::AlertDialog::builder().build();
                        dialog.set_message("Remove this password?");
                        dialog.set_detail("It is taken out of your password storage. This can't be undone.");
                        dialog.set_buttons(&["Cancel", "Remove"]);
                        dialog.set_cancel_button(0);
                        dialog.set_default_button(0);
                        let state_forget = state_forget.clone();
                        let path_forget = path_forget.clone();
                        let list_forget = list_forget.clone();
                        let count_forget = count_forget.clone();
                        let parent = state_forget.window.clone();
                        dialog.choose(
                            Some(&parent),
                            None::<&gtk4::gio::Cancellable>,
                            move |result| {
                                if result != Ok(1) {
                                    return;
                                }
                                let state_done = state_forget.clone();
                                let list_done = list_forget.clone();
                                let count_done = count_forget.clone();
                                let path_done = path_forget.clone();
                                gtk4::glib::MainContext::default().spawn_local(async move {
                                    if let Some(store) = passwords::SecretStore::open().await {
                                        let _ = store.forget(&path_done).await;
                                    }
                                    refresh_password_list(&state_done, &list_done, &count_done, "");
                                });
                            },
                        );
                    });
                }
                row.append(&copy);
                row.append(&forget);
                list.append(&row);
            }
        }
        let total = stored.len();
        count.set_text(&format!(
            "{}",
            if total == 1 {
                "1 password".to_string()
            } else {
                format!("{total} passwords")
            }
        ));
    });
}

/// One chosen source at one profile (or every profile), and
/// which kinds ride along.
struct ImportSelection {
    source: search_core::import::Source,
    profile: Option<std::path::PathBuf>,
    bookmarks: bool,
    history: bool,
    passwords: bool,
}

#[derive(Default)]
struct ImportOutcome {
    bookmarks: Vec<search_core::bookmarks::Bookmark>,
    history: Vec<(String, String, u64)>,
    logins: Vec<search_core::import::Login>,
    never: Vec<String>,
    notes: Vec<String>,
}

/// Read everything the selections ask for, on a worker thread:
/// profile files are copied before they are read, so the other
/// browser can keep running.
fn collect_import(
    selections: Vec<ImportSelection>,
    passphrase: &str,
) -> ImportOutcome {
    use search_core::import::{Kind, Source};
    let mut out = ImportOutcome::default();
    for selection in &selections {
        let Source { kind, root, .. } = &selection.source;
        let mut profiles = search_core::import::profiles_of(&selection.source);
        if let Some(only) = &selection.profile {
            profiles.retain(|path| path == only);
        }
        match kind {
            Kind::Chromium => {
                let key = if selection.passwords {
                    // Linux builds write no Local State key; their
                    // basic store unwraps under the stretched
                    // passphrase directly.
                    let local_state_key = std::fs::read_to_string(root.join("Local State"))
                        .ok()
                        .and_then(|text| {
                            search_core::import::chromium_key(&text, passphrase)
                        });
                    Some(local_state_key.unwrap_or_else(|| {
                        search_core::import::linux_basic_key(passphrase)
                    }))
                } else {
                    None
                };
                for profile in &profiles {
                    if selection.bookmarks {
                        if let Ok(text) =
                            std::fs::read_to_string(profile.join("Bookmarks"))
                        {
                            out.bookmarks
                                .extend(search_core::import::chromium_bookmarks(&text));
                        }
                    }
                    if selection.history {
                        if let Some(copy) =
                            search_core::import::snapshot(&profile.join("History"))
                        {
                            out.history.extend(search_core::import::chromium_history(
                                &copy, 3000,
                            ));
                        }
                    }
                    if selection.passwords {
                        if let Some(key) = &key {
                            for name in ["Login Data", "Login Data For Account"] {
                                if let Some(copy) =
                                    search_core::import::snapshot(&profile.join(name))
                                {
                                    out.logins.extend(search_core::import::chromium_logins(
                                        &copy, key,
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            Kind::Mozilla => {
                for profile in &profiles {
                    if selection.bookmarks || selection.history {
                        if let Some(copy) =
                            search_core::import::snapshot(&profile.join("places.sqlite"))
                        {
                            if selection.bookmarks {
                                out.bookmarks.extend(search_core::import::mozilla_bookmarks(
                                    &copy,
                                ));
                            }
                            if selection.history {
                                out.history.extend(search_core::import::mozilla_history(
                                    &copy, 3000,
                                ));
                            }
                        }
                    }
                    if selection.passwords {
                        match search_core::import::mozilla_logins(profile) {
                            Ok((logins, never)) => {
                                out.logins.extend(logins);
                                out.never.extend(never);
                            }
                            Err(search_core::import::MozillaTrouble::PrimaryPassword) => {
                                out.notes.push(
                                    "Firefox has a primary password set; export a CSV from Firefox and bring that in instead."
                                        .to_string(),
                                );
                            }
                            Err(search_core::import::MozillaTrouble::Unreadable) => {}
                        }
                    }
                }
            }
        }
    }
    out
}

/// The passphrase Chromium's Local State key is wrapped with: the
/// one its own keyring entry holds when there is one, and
/// Chromium's long-standing fallback when there is not.
async fn chromium_passphrase(selections: &[ImportSelection]) -> String {
    use search_core::import::Kind;
    let needed = selections
        .iter()
        .any(|sel| sel.passwords && sel.source.kind == Kind::Chromium);
    if !needed {
        return String::new();
    }
    if let Some(store) = passwords::SecretStore::open().await {
        for selection in selections.iter().filter(|sel| sel.source.kind == Kind::Chromium) {
            for app in selection.source.app_names {
                if let Some(secret) = store.find_secret(&[("application", app)]).await {
                    if !secret.is_empty() {
                        return secret;
                    }
                }
            }
        }
    }
    "peanuts".to_string()
}

async fn keep_imported_passwords(
    state: &Shared,
    logins: &[search_core::import::Login],
) -> usize {
    let Some(store) = passwords::SecretStore::open().await else {
        eprintln!("import: no Secret Service to keep passwords in");
        return 0;
    };
    let mut kept = 0;
    for login in logins {
        if store.save(&login.host, &login.user, &login.password).await.is_ok() {
            cache_insert(
                state,
                search_core::passwords::Kept {
                    server: login.host.clone(),
                    user: login.user.clone(),
                    created: (now_ms() / 1000) as i64,
                },
                login.password.clone(),
            );
            kept += 1;
        }
    }
    kept
}

/// Run an import to its end and say what came over.
fn run_import(
    state: &Shared,
    selections: Vec<ImportSelection>,
    label: Option<Label>,
    button: Option<Button>,
) {
    let state = state.clone();
    gtk4::glib::MainContext::default().spawn_local(async move {
        if let Some(button) = &button {
            button.set_sensitive(false);
        }
        if let Some(label) = &label {
            label.set_text("Reading…");
        }
        let passphrase = chromium_passphrase(&selections).await;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(collect_import(selections, &passphrase));
        });
        let mut outcome = ImportOutcome::default();
        loop {
            match receiver.try_recv() {
                Ok(found) => {
                    outcome = found;
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    gtk4::glib::timeout_future(std::time::Duration::from_millis(50)).await;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        let mut parts: Vec<String> = Vec::new();
        if !outcome.bookmarks.is_empty() {
            let added = {
                let mut bookmarks = state.bookmarks.lock().unwrap();
                let added = search_core::import::merge_bookmarks(
                    &mut bookmarks,
                    std::mem::take(&mut outcome.bookmarks),
                );
                bookmarks.save(&state.bookmarks_path);
                added
            };
            refresh_bookmarks_bar(&state);
            parts.push(format!(
                "{added} bookmark{}",
                if added == 1 { "" } else { "s" }
            ));
        }
        if !outcome.history.is_empty() {
            let count = outcome.history.len();
            {
                let mut history = state.history.lock().unwrap();
                for (url, title, at) in &outcome.history {
                    history.record_at(url, title, *at);
                }
                history.save(&state.history_path);
            }
            refresh_completion(&state);
            parts.push(format!("{count} history entries"));
        }
        if !outcome.never.is_empty() {
            let mut prefs = state.prefs.lock().unwrap();
            for host in &outcome.never {
                let site = search_core::passwords::site_of(host);
                if !prefs.password_never.contains(&site) {
                    prefs.password_never.push(site);
                }
            }
            prefs.save(&state.prefs_path);
        }
        if !outcome.logins.is_empty() {
            let kept = keep_imported_passwords(&state, &outcome.logins).await;
            if kept > 0 {
                parts.push(format!(
                    "{kept} password{}",
                    if kept == 1 { "" } else { "s" }
                ));
            }
        }
        parts.extend(outcome.notes.iter().cloned());
        let text = if parts.is_empty() {
            "Nothing to bring over.".to_string()
        } else {
            parts.join(" · ")
        };
        eprintln!("import: {text}");
        if let Some(label) = &label {
            label.set_text(&text);
        }
        if let Some(button) = &button {
            button.set_sensitive(true);
        }
    });
}

/// Bring things over: another browser's profiles on this machine,
/// or a bookmarks or passwords file.
fn open_import(state: &Shared) {
    let window = gtk4::Window::new();
    window.set_title(Some("Import"));
    window.set_default_size(560, 520);
    window.set_transient_for(Some(&state.window));
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_start(14);
    content.set_margin_end(14);
    content.set_margin_top(14);
    content.set_margin_bottom(14);
    let title = Label::new(Some("Bring things over"));
    title.add_css_class("search-settings-title");
    title.set_xalign(0.0);
    content.append(&title);
    let caption = Label::new(Some(
        "Bookmarks, history, and passwords from another browser on this machine, or from a file. Copies are read; nothing there changes.",
    ));
    caption.add_css_class("search-settings-caption");
    caption.set_xalign(0.0);
    caption.set_wrap(true);
    content.append(&caption);

    type SourceRow = (
        search_core::import::Source,
        gtk4::CheckButton,
        gtk4::DropDown,
        Vec<std::path::PathBuf>,
    );
    let mut sources: Vec<SourceRow> = Vec::new();
    let mut all = search_core::import::chromium_sources();
    all.extend(search_core::import::mozilla_sources());
    for source in all {
        let profiles = search_core::import::profiles_of(&source);
        if profiles.is_empty() {
            continue;
        }
        let row = GtkBox::new(Orientation::Horizontal, 8);
        let check = gtk4::CheckButton::with_label(source.name);
        check.set_active(true);
        check.set_hexpand(true);
        row.append(&check);
        let mut names = vec!["All profiles".to_string()];
        for profile in &profiles {
            names.push(
                profile
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Profile".to_string()),
            );
        }
        let dropdown = gtk4::DropDown::from_strings(
            &names.iter().map(|name| name.as_str()).collect::<Vec<_>>(),
        );
        row.append(&dropdown);
        content.append(&row);
        sources.push((source, check, dropdown, profiles));
    }
    if sources.is_empty() {
        let none = Label::new(Some("No other browser's profiles were found on this machine."));
        none.add_css_class("search-settings-caption");
        none.set_xalign(0.0);
        content.append(&none);
    }
    let kinds = GtkBox::new(Orientation::Horizontal, 14);
    let bookmarks_check = gtk4::CheckButton::with_label("Bookmarks");
    bookmarks_check.set_active(true);
    let history_check = gtk4::CheckButton::with_label("History");
    history_check.set_active(true);
    let passwords_check = gtk4::CheckButton::with_label("Passwords");
    passwords_check.set_active(true);
    kinds.append(&bookmarks_check);
    kinds.append(&history_check);
    kinds.append(&passwords_check);
    content.append(&kinds);

    let files = GtkBox::new(Orientation::Horizontal, 8);
    let bookmarks_file = Button::with_label("Bookmarks file…");
    bookmarks_file.add_css_class("search-door");
    let passwords_file = Button::with_label("Passwords file…");
    passwords_file.add_css_class("search-door");
    files.append(&bookmarks_file);
    files.append(&passwords_file);
    content.append(&files);

    let result = Label::new(None);
    result.add_css_class("search-settings-caption");
    result.set_xalign(0.0);
    result.set_wrap(true);
    result.set_vexpand(true);
    content.append(&result);

    let import_button = Button::with_label("Import");
    import_button.add_css_class("search-door");
    import_button.set_halign(gtk4::Align::End);
    content.append(&import_button);
    window.set_child(Some(&content));

    let rows = std::rc::Rc::new(sources);
    {
        let rows = rows.clone();
        let state = state.clone();
        let result = result.clone();
        let button = import_button.clone();
        let bookmarks_check = bookmarks_check.clone();
        let history_check = history_check.clone();
        let passwords_check = passwords_check.clone();
        import_button.connect_clicked(move |_| {
            let mut selections = Vec::new();
            for (source, check, dropdown, profiles) in rows.iter() {
                if !check.is_active() {
                    continue;
                }
                let picked = dropdown.selected() as usize;
                let profile = if picked == 0 || picked > profiles.len() {
                    None
                } else {
                    Some(profiles[picked - 1].clone())
                };
                selections.push(ImportSelection {
                    source: source.clone(),
                    profile,
                    bookmarks: bookmarks_check.is_active(),
                    history: history_check.is_active(),
                    passwords: passwords_check.is_active(),
                });
            }
            run_import(
                &state,
                selections,
                Some(result.clone()),
                Some(button.clone()),
            );
        });
    }
    {
        let state = state.clone();
        let result = result.clone();
        let button = bookmarks_file.clone();
        bookmarks_file.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::new();
            let parent = state.window.clone();
            let state_open = state.clone();
            let result_open = result.clone();
            dialog.open(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |chosen| {
                    let Ok(file) = chosen else { return };
                    let Some(path) = file.path() else { return };
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        result_open.set_text("That file couldn't be read.");
                        return;
                    };
                    let found = search_core::bookmarks::parse(&text);
                    let added = {
                        let mut bookmarks = state_open.bookmarks.lock().unwrap();
                        let added =
                            search_core::import::merge_bookmarks(&mut bookmarks, found);
                        bookmarks.save(&state_open.bookmarks_path);
                        added
                    };
                    refresh_bookmarks_bar(&state_open);
                    result_open.set_text(&format!(
                        "Kept {added} bookmark{} from the file.",
                        if added == 1 { "" } else { "s" }
                    ));
                },
            );
            let _ = &button;
        });
    }
    {
        let state = state.clone();
        let result = result.clone();
        passwords_file.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::new();
            let parent = state.window.clone();
            let state_open = state.clone();
            let result_open = result.clone();
            dialog.open(
                Some(&parent),
                None::<&gtk4::gio::Cancellable>,
                move |chosen| {
                    let Ok(file) = chosen else { return };
                    let Some(path) = file.path() else { return };
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        result_open.set_text("That file couldn't be read.");
                        return;
                    };
                    let logins = search_core::import::parse_passwords_csv(&text);
                    let state_keep = state_open.clone();
                    let result_keep = result_open.clone();
                    result_keep.set_text("Reading…");
                    gtk4::glib::MainContext::default().spawn_local(async move {
                        let kept = keep_imported_passwords(&state_keep, &logins).await;
                        result_keep.set_text(&format!(
                            "Kept {kept} password{} from the file.",
                            if kept == 1 { "" } else { "s" }
                        ));
                    });
                },
            );
        });
    }
    window.present();
}

/// Paste and Go: whatever is on the clipboard, taken as an
/// address (or words for the search engine), loaded in the tab.
fn paste_and_go_tab(state: &Shared, tab_id: &str) {
    let Some(display) = gtk4::gdk::Display::default() else {
        return;
    };
    let clipboard = display.clipboard();
    let state_paste = state.clone();
    let tab_paste = tab_id.to_string();
    gtk4::glib::MainContext::default().spawn_local(async move {
        if let Ok(Some(text)) = clipboard.read_text_future().await {
            let (template, keywords) = {
                let prefs = state_paste.prefs.lock().unwrap();
                (prefs.search_template(), prefs.keywords.clone())
            };
            let target = search_core::address::normalize_with_keywords(
                text.trim(),
                &template,
                &keywords,
            );
            if let Some(web) = tab_web(&state_paste, &tab_paste) {
                web.load_uri(&target);
            }
        }
    });
}

fn copy_text(text: &str) {
    if let Some(display) = gtk4::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

/// One item for a page's context menu, backed by a plain action so
/// it can carry the browser's own work into WebKit's menu.
fn ctx_item(name: &str, label: &str, f: impl Fn() + 'static) -> webkit6::ContextMenuItem {
    let action = gtk4::gio::SimpleAction::new(name, None);
    action.connect_activate(move |_, _| f());
    webkit6::ContextMenuItem::from_gaction(&action, label, None)
}

fn tab_web(state: &Shared, id: &str) -> Option<WebView> {
    state
        .tabs
        .lock()
        .unwrap()
        .iter()
        .find(|tab| tab.id == id)
        .map(focused_web)
}

fn tabmenu_action(
    group: &gtk4::gio::SimpleActionGroup,
    name: &'static str,
    state: &Shared,
    id: &str,
    f: &'static (dyn Fn(&Shared, &str) + Send + Sync),
) {
    let simple = gtk4::gio::SimpleAction::new(name, None);
    let state = state.clone();
    let id = id.to_string();
    simple.connect_activate(move |_, _| f(&state, &id));
    group.add_action(&simple);
}

fn duplicate_tab(state: &Shared, id: &str) {
    let found = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| (tab.url.clone(), tab.title.clone(), tab.private))
    };
    if let Some((url, title, private)) = found {
        add_tab(state, &url, &title, private, true);
    }
}

fn close_others(state: &Shared, id: &str) {
    let others: Vec<String> = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .filter(|tab| tab.id != id && !tab.pinned)
            .map(|tab| tab.id.clone())
            .collect()
    };
    for other in others {
        close_tab(state, &other);
    }
}

/// The pill's lock, saying what the front page's connection is
/// worth. Hidden where there is no http or https page.
fn update_lock_icon(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let (url, tls_bad) = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| (front_url(tab).to_string(), tab.tls_bad))
            .unwrap_or_default()
    };
    if url.starts_with("https://") && !tls_bad {
        state.lock_button.set_icon_name("channel-secure-symbolic");
        state.lock_button.set_visible(true);
    } else if url.starts_with("http://") || url.starts_with("https://") {
        state.lock_button.set_icon_name("channel-insecure-symbolic");
        state.lock_button.set_visible(true);
    } else {
        state.lock_button.set_visible(false);
    }
}

fn tab_zoom_level(state: &Shared, id: &str) -> f64 {
    tab_web(state, id).map(|web| web.zoom_level()).unwrap_or(1.0)
}

fn set_tab_zoom(state: &Shared, id: &str, level: f64) {
    let level = level.clamp(0.25, 5.0);
    let (web, host, private) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        (
            tab.web.clone(),
            search_core::prefs::host_of(&tab.url),
            tab.private,
        )
    };
    web.set_zoom_level(level);
    if !private {
        if let Some(host) = host {
            let mut prefs = state.prefs.lock().unwrap();
            prefs.set_zoom(&host, level);
            prefs.save(&state.prefs_path);
        }
    }
}

fn zoom_step(state: &Shared, id: &str, factor: f64) {
    let level = tab_zoom_level(state, id) * factor;
    set_tab_zoom(state, id, level);
}

/// What a fresh page inherits from its site: the remembered size,
/// and whether it may play sound by itself. A private tab keeps
/// neither, as on the Mac.
fn apply_site_settings(state: &Shared, tab_id: &str, uri: &str) {
    let (web, private) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        (tab.web.clone(), tab.private)
    };
    apply_pane_settings(state, &web, private, uri);
}

/// One pane's zoom and autoplay, remembered per site.
fn apply_pane_settings(state: &Shared, web: &WebView, private: bool, uri: &str) {
    if private {
        return;
    }
    let Some(host) = search_core::prefs::host_of(uri) else {
        return;
    };
    let (zoom, allowed) = {
        let prefs = state.prefs.lock().unwrap();
        (prefs.zoom_for(&host), prefs.autoplay_allowed(&host))
    };
    if (web.zoom_level() - zoom).abs() > 0.001 {
        web.set_zoom_level(zoom);
    }
    if let Some(settings) = <WebView as webkit6::prelude::WebViewExt>::settings(&web) {
        settings.set_media_playback_requires_user_gesture(!allowed);
    }
}

/// The site the tab is on, as a person says it: the host without
/// its www, or what the page is when it has no host.
fn site_name(url: &str) -> String {
    if let Some(host) = search_core::prefs::host_of(url) {
        return host.strip_prefix("www.").unwrap_or(&host).to_string();
    }
    if url.starts_with("file://") {
        return "File".to_string();
    }
    url.split(':').next().unwrap_or(url).to_string()
}

/// What there is to say about the connection: its title and what
/// it means, in the Mac card's words.
fn safety_for(url: &str, tls_bad: bool) -> Option<(&'static str, &'static str)> {
    if url.starts_with("https://") {
        if tls_bad {
            Some((
                "Connection is not secure",
                "This site's certificate isn't trusted by this computer. Someone could be reading what you send.",
            ))
        } else {
            Some((
                "Connection is secure",
                "Your information (for example, passwords or credit card numbers) is private when it is sent to this site.",
            ))
        }
    } else if url.starts_with("http://") {
        Some((
            "Connection is not secure",
            "Don't enter passwords or credit card numbers here: anything sent to this site can be read on the way.",
        ))
    } else {
        None
    }
}

/// A page asking for a device, a place, or the right to notify:
/// allowed or refused as the site card decided, asked once when
/// it has not, and never remembered for a private tab.
fn permission_decided(
    state: &Shared,
    tab_id: &str,
    web: &WebView,
    request: &webkit6::PermissionRequest,
) -> bool {
    let uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
    let Some(origin) = search_core::prefs::origin_of(&uri) else {
        request.deny();
        return true;
    };
    let kinds: Vec<(&'static str, &'static str)> =
        if let Some(media) = request.downcast_ref::<webkit6::UserMediaPermissionRequest>() {
            let mut kinds = Vec::new();
            if media.is_for_video_device() {
                kinds.push(("camera", "Camera"));
            }
            if media.is_for_audio_device() {
                kinds.push(("microphone", "Microphone"));
            }
            kinds
        } else if request.downcast_ref::<webkit6::GeolocationPermissionRequest>().is_some() {
            vec![("location", "Location")]
        } else if request.downcast_ref::<webkit6::NotificationPermissionRequest>().is_some() {
            vec![("notifications", "Notifications")]
        } else {
            request.deny();
            return true;
        };
    if kinds.is_empty() {
        request.deny();
        return true;
    }
    let private = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter().find(|tab| tab.id == tab_id).map(|tab| tab.private).unwrap_or(false)
    };
    let (notifications_on, decided) = {
        let prefs = state.prefs.lock().unwrap();
        let decided = kinds
            .iter()
            .map(|(kind, _)| prefs.site_permission(&origin, kind))
            .collect::<Vec<_>>();
        (prefs.site_notifications, decided)
    };
    if kinds.iter().any(|(kind, _)| *kind == "notifications") && !notifications_on {
        request.deny();
        return true;
    }
    if decided.iter().all(|choice| *choice == Some(true)) {
        request.allow();
        return true;
    }
    if decided.iter().any(|choice| *choice == Some(false)) {
        request.deny();
        return true;
    }
    let what = kinds
        .iter()
        .map(|(_, label)| label.to_lowercase())
        .collect::<Vec<_>>()
        .join(" and ");
    let host = origin.split("://").nth(1).unwrap_or(&origin).to_string();
    let dialog = gtk4::AlertDialog::builder().build();
    dialog.set_message(&format!("{host} wants to use your {what}"));
    dialog.set_buttons(&["Refuse", "Allow"]);
    dialog.set_cancel_button(0);
    dialog.set_default_button(0);
    let state_ask = state.clone();
    let origin_ask = origin.clone();
    let kinds_ask: Vec<String> = kinds.iter().map(|(kind, _)| kind.to_string()).collect();
    let request = request.clone();
    dialog.choose(
        Some(&state.window),
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let allowed = result == Ok(1);
            if allowed {
                request.allow();
            } else {
                request.deny();
            }
            if !private {
                let mut prefs = state_ask.prefs.lock().unwrap();
                for kind in &kinds_ask {
                    prefs.set_site_permission(&origin_ask, kind, Some(allowed));
                }
                prefs.save(&state_ask.prefs_path);
            }
        },
    );
    true
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardPage {
    Front,
    Security,
    Permissions,
}

fn card_popover(state: &Shared) -> Option<(gtk4::Popover, String)> {
    state.site_card.lock().unwrap().clone()
}

/// The card under the address, about one tab. Shown again puts it
/// away, as the Mac's does.
fn show_site_card(state: &Shared, tab_id: &str) {
    let showing = match card_popover(state) {
        Some((popover, owner)) => owner == tab_id && popover.is_visible(),
        None => false,
    };
    if showing {
        if let Some((popover, _)) = card_popover(state) {
            popover.popdown();
        }
        return;
    }
    show_site_card_page(state, tab_id, CardPage::Front);
}

fn show_site_card_page(state: &Shared, tab_id: &str, page: CardPage) {
    let popover = match card_popover(state) {
        Some((popover, _)) => popover,
        None => {
            let popover = gtk4::Popover::new();
            popover.set_parent(&state.pill.clone().upcast::<gtk4::Widget>());
            popover.set_position(gtk4::PositionType::Bottom);
            *state.site_card.lock().unwrap() = Some((popover.clone(), tab_id.to_string()));
            popover
        }
    };
    *state.site_card.lock().unwrap() = Some((popover.clone(), tab_id.to_string()));
    let content = build_card(state, tab_id, page);
    popover.set_child(Some(&content));
    state.pill.set_visible(true);
    popover.popup();
}

fn card_header(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.add_css_class("search-card-header");
    label.set_xalign(0.0);
    label.set_hexpand(true);
    label
}

fn card_row(text: &str, f: impl Fn() + 'static) -> Button {
    let button = Button::new();
    button.add_css_class("search-panel-row");
    button.set_hexpand(true);
    let label = Label::new(Some(text));
    label.add_css_class("search-card-rowlabel");
    label.set_xalign(0.0);
    label.set_hexpand(true);
    button.set_child(Some(&label));
    button.connect_clicked(move |_| f());
    button
}

fn card_switch_row(text: &str, active: bool) -> (GtkBox, gtk4::Switch, Label) {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_margin_start(10);
    row.set_margin_end(10);
    let label = Label::new(Some(text));
    label.add_css_class("search-card-rowlabel");
    label.set_xalign(0.0);
    label.set_hexpand(true);
    let hint = Label::new(None);
    hint.add_css_class("search-panel-caption");
    hint.set_visible(false);
    let switch = gtk4::Switch::new();
    switch.set_active(active);
    switch.set_valign(gtk4::Align::Center);
    row.append(&label);
    row.append(&hint);
    row.append(&switch);
    (row, switch, hint)
}

/// A paragraph laid out at the card's width, one label per line:
/// a wrapped GtkLabel still measures to its longest line, which
/// stretches the popover instead of wrapping.
fn wrapped_note(text: &str) -> GtkBox {
    let column = GtkBox::new(Orientation::Vertical, 0);
    column.set_margin_start(10);
    column.set_margin_end(10);
    let mut line = String::new();
    let flush = |line: &mut String, column: &GtkBox| {
        if line.is_empty() {
            return;
        }
        let label = Label::new(Some(line.as_str()));
        label.add_css_class("search-card-detail");
        label.set_xalign(0.0);
        column.append(&label);
        line.clear();
    };
    for word in text.split_whitespace() {
        if !line.is_empty() && line.len() + 1 + word.len() > 36 {
            flush(&mut line, &column);
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    flush(&mut line, &column);
    column
}

fn build_card(state: &Shared, tab_id: &str, page: CardPage) -> GtkBox {
    let (url, tls_bad, private) = {
        let tabs = state.tabs.lock().unwrap();
        let tab = tabs.iter().find(|tab| tab.id == tab_id);
        tab.map(|tab| (tab.url.clone(), tab.tls_bad, tab.private))
            .unwrap_or_default()
    };
    let host = search_core::prefs::host_of(&url);
    let origin = search_core::prefs::origin_of(&url);
    let content = GtkBox::new(Orientation::Vertical, 4);
    content.set_margin_start(4);
    content.set_margin_end(4);
    content.set_margin_top(6);
    content.set_margin_bottom(6);
    content.set_size_request(240, -1);

    match page {
        CardPage::Security => {
            let _ = &private;
            content.append(&card_header(&site_name(&url)));
            if let Some((title, detail)) = safety_for(&url, tls_bad) {
                let title_label = Label::new(Some(title));
                title_label.add_css_class("search-card-rowlabel");
                title_label.set_xalign(0.0);
                title_label.set_hexpand(true);
                title_label.set_margin_start(10);
                title_label.set_margin_end(10);
                content.append(&title_label);
                let note = wrapped_note(detail);
                note.set_margin_bottom(4);
                content.append(&note);
            }
            if url.starts_with("https://") {
                let state_cert = state.clone();
                let id_cert = tab_id.to_string();
                let cert_label = if tls_bad {
                    "Show Certificate (Not Valid)…"
                } else {
                    "Show Certificate…"
                };
                content.append(&card_row(cert_label, move || {
                    if let Some((popover, _)) = card_popover(&state_cert) {
                        popover.popdown();
                    }
                    show_certificate(&state_cert, &id_cert);
                }));
            }
        }
        CardPage::Permissions => {
            if let Some(origin) = &origin {
                content.append(&card_header(origin));
                if private {
                    let note = wrapped_note("Permissions aren't saved in a private tab.");
                    note.set_margin_top(4);
                    note.set_margin_bottom(6);
                    content.append(&note);
                } else {
                    let notifications_on = state.prefs.lock().unwrap().site_notifications;
                    for (kind, label) in [
                        ("camera", "Camera"),
                        ("microphone", "Microphone"),
                        ("location", "Location"),
                        ("notifications", "Notifications"),
                    ] {
                        let row = GtkBox::new(Orientation::Horizontal, 6);
                        row.set_margin_start(10);
                        row.set_margin_end(10);
                        let kind_label = Label::new(Some(label));
                        kind_label.add_css_class("search-card-rowlabel");
                        kind_label.set_xalign(0.0);
                        kind_label.set_hexpand(true);
                        row.append(&kind_label);
                        let current = state
                            .prefs
                            .lock()
                            .unwrap()
                            .site_permission(origin, kind);
                        let mut previous: Option<gtk4::ToggleButton> = None;
                        for (choice, value) in [
                            ("Ask", None),
                            ("Allow", Some(true)),
                            ("Refuse", Some(false)),
                        ] {
                            let toggle = gtk4::ToggleButton::with_label(choice);
                            toggle.add_css_class("search-card-choice");
                            if let Some(previous) = &previous {
                                toggle.set_group(Some(previous));
                            }
                            toggle.set_active(current == value);
                            if kind == "notifications" && !notifications_on {
                                toggle.set_sensitive(false);
                            }
                            previous = Some(toggle.clone());
                            let state_choice = state.clone();
                            let origin_choice = origin.clone();
                            let kind_choice = kind.to_string();
                            toggle.connect_toggled(move |button| {
                                if button.is_active() {
                                    let mut prefs = state_choice.prefs.lock().unwrap();
                                    prefs.set_site_permission(&origin_choice, &kind_choice, value);
                                    prefs.save(&state_choice.prefs_path);
                                }
                            });
                            row.append(&toggle);
                        }
                        content.append(&row);
                    }
                    if !notifications_on {
                        content.append(&wrapped_note(
                            "Notifications are off in Settings › Privacy.",
                        ));
                    }
                }
            }
        }
        CardPage::Front => {
            content.append(&card_header(&site_name(&url)));
            if let Some((title, _)) = safety_for(&url, tls_bad) {
                let state_deep = state.clone();
                let id_deep = tab_id.to_string();
                content.append(&card_row(title, move || {
                    show_site_card_page(&state_deep, &id_deep, CardPage::Security);
                }));
            }
            let copy_url = url.clone();
            let state_copy = state.clone();
            content.append(&card_row("Copy Address", move || {
                copy_text(&copy_url);
                if let Some((popover, _)) = card_popover(&state_copy) {
                    popover.popdown();
                }
            }));
            content.append(&gtk4::Separator::new(Orientation::Horizontal));
            {
                let state_print = state.clone();
                let id_print = tab_id.to_string();
                content.append(&card_row("Print…", move || {
                    if let Some((popover, _)) = card_popover(&state_print) {
                        popover.popdown();
                    }
                    if let Some(web) = tab_web(&state_print, &id_print) {
                        web.evaluate_javascript(
                            "window.print();",
                            None,
                            None,
                            None::<&gtk4::gio::Cancellable>,
                            |_| {},
                        );
                    }
                }));
            }
            // Zoom, as a menu puts a control on one of its lines:
            // the name, the steps, and the number for actual size.
            let zoom_row = GtkBox::new(Orientation::Horizontal, 6);
            zoom_row.set_margin_start(10);
            zoom_row.set_margin_end(6);
            let zoom_label = Label::new(Some("Zoom"));
            zoom_label.add_css_class("search-card-rowlabel");
            zoom_label.set_xalign(0.0);
            zoom_label.set_hexpand(true);
            zoom_row.append(&zoom_label);
            let percent = Button::with_label(&format!(
                "{}%",
                (tab_zoom_level(state, tab_id) * 100.0).round() as i32
            ));
            percent.add_css_class("search-card-step");
            percent.set_tooltip_text(Some("Actual Size"));
            {
                let state_reset = state.clone();
                let id_reset = tab_id.to_string();
                let percent_reset = percent.clone();
                percent.connect_clicked(move |_| {
                    set_tab_zoom(&state_reset, &id_reset, 1.0);
                    percent_reset.set_label("100%");
                });
            }
            let minus = Button::with_label("−");
            minus.add_css_class("search-card-step");
            minus.set_tooltip_text(Some("Zoom Out"));
            {
                let state_step = state.clone();
                let id_step = tab_id.to_string();
                let percent_step = percent.clone();
                minus.connect_clicked(move |_| {
                    zoom_step(&state_step, &id_step, 1.0 / 1.1);
                    percent_step.set_label(&format!(
                        "{}%",
                        (tab_zoom_level(&state_step, &id_step) * 100.0).round() as i32
                    ));
                });
            }
            let plus = Button::with_label("+");
            plus.add_css_class("search-card-step");
            plus.set_tooltip_text(Some("Zoom In"));
            {
                let state_step = state.clone();
                let id_step = tab_id.to_string();
                let percent_step = percent.clone();
                plus.connect_clicked(move |_| {
                    zoom_step(&state_step, &id_step, 1.1);
                    percent_step.set_label(&format!(
                        "{}%",
                        (tab_zoom_level(&state_step, &id_step) * 100.0).round() as i32
                    ));
                });
            }
            zoom_row.append(&minus);
            zoom_row.append(&percent);
            zoom_row.append(&plus);
            content.append(&zoom_row);

            if !private && state.prefs.lock().unwrap().blocker_enabled {
                if let Some(host) = &host {
                    let paused = state.prefs.lock().unwrap().blocker_paused_on(host);
                    let (row, switch, _hint) =
                        card_switch_row("Block Ads and Trackers", !paused);
                    let state_block = state.clone();
                    let id_block = tab_id.to_string();
                    let host_block = host.clone();
                    switch.connect_active_notify(move |switch| {
                        let on = switch.is_active();
                        {
                            let mut prefs = state_block.prefs.lock().unwrap();
                            if on {
                                search_core::shield::resume_on(
                                    &mut prefs.blocker_paused,
                                    &host_block,
                                );
                            } else {
                                search_core::shield::pause(
                                    &mut prefs.blocker_paused,
                                    &host_block,
                                    true,
                                );
                            }
                            prefs.save(&state_block.prefs_path);
                        }
                        apply_shield_all(&state_block);
                        rebuild_paused_list(&state_block);
                        if let Some(web) = tab_web(&state_block, &id_block) {
                            web.reload();
                        }
                    });
                    content.append(&row);
                }
            }
            {
                let dusk_on = state.prefs.lock().unwrap().dusk
                    && !*state.dusk_paused.lock().unwrap();
                let frame_dark = *state.dark_frame.lock().unwrap();
                if dusk_on && frame_dark && host.is_some() {
                    let darkened = {
                        let tabs = state.tabs.lock().unwrap();
                        tabs.iter()
                            .find(|tab| tab.id == tab_id)
                            .map(|tab| tab.dusk_darkened)
                            .unwrap_or(false)
                    };
                    let (row, switch, _hint) = card_switch_row("Darken This Site", darkened);
                    let state_dusk = state.clone();
                    let id_dusk = tab_id.to_string();
                    let url_dusk = url.clone();
                    switch.connect_active_notify(move |switch| {
                        let on = switch.is_active();
                        if let Some(dusk_host) = Curtain::host_of(&url_dusk) {
                            let (native, is_private) = {
                                let tabs = state_dusk.tabs.lock().unwrap();
                                tabs.iter()
                                    .find(|tab| tab.id == id_dusk)
                                    .map(|tab| (tab.dusk_native, tab.private))
                                    .unwrap_or((None, false))
                            };
                            if is_private {
                                let known_dark = state_dusk
                                    .dusk_seen
                                    .lock()
                                    .unwrap()
                                    .get(&dusk_host)
                                    .map(|light| !light);
                                if let Some(web) = tab_web(&state_dusk, &id_dusk) {
                                    web.evaluate_javascript(
                                        &search_core::dusk::forced_script(
                                            &dusk_host,
                                            on,
                                            known_dark,
                                        ),
                                        None,
                                        None,
                                        None::<&gtk4::gio::Cancellable>,
                                        |_| {},
                                    );
                                }
                                return;
                            }
                            let measured_light = native.map(|dark| !dark).unwrap_or_else(|| {
                                state_dusk
                                    .dusk_seen
                                    .lock()
                                    .unwrap()
                                    .get(&dusk_host)
                                    .copied()
                                    .unwrap_or(true)
                            });
                            let mut prefs = state_dusk.prefs.lock().unwrap();
                            prefs.set_dusk_choice(&dusk_host, on, measured_light);
                            prefs.save(&state_dusk.prefs_path);
                        }
                        redusk_tab(&state_dusk, &id_dusk);
                    });
                    content.append(&row);
                }
            }
            if !private && host.is_some() {
                if let Some(awake_host) = Curtain::host_of(&url) {
                    let kept = state.prefs.lock().unwrap().awake_kept(&awake_host);
                    let (row, switch, _hint) = card_switch_row("Keep This Site Awake", kept);
                    let state_awake = state.clone();
                    let host_awake = awake_host.clone();
                    switch.connect_active_notify(move |switch| {
                        let on = switch.is_active();
                        let mut prefs = state_awake.prefs.lock().unwrap();
                        prefs.set_awake(&host_awake, on);
                        prefs.save(&state_awake.prefs_path);
                    });
                    content.append(&row);
                }
            }
            if origin.is_some() && host.is_some() {
                let state_perm = state.clone();
                let id_perm = tab_id.to_string();
                content.append(&card_row("Site Permissions", move || {
                    show_site_card_page(&state_perm, &id_perm, CardPage::Permissions);
                }));
            }
            if !private {
                if let Some(host) = &host {
                    let allowed = state.prefs.lock().unwrap().autoplay_allowed(host);
                    let (row, switch, hint) = card_switch_row("Play Sound by Itself", allowed);
                    let state_sound = state.clone();
                    let host_sound = host.clone();
                    switch.connect_active_notify(move |switch| {
                        let on = switch.is_active();
                        {
                            let mut prefs = state_sound.prefs.lock().unwrap();
                            prefs.set_autoplay(&host_sound, on);
                            prefs.save(&state_sound.prefs_path);
                        }
                        hint.set_text("from the next page");
                        hint.set_visible(true);
                    });
                    content.append(&row);
                }
            }
        }
    }
    {
        // Back, from one step in; on the front page this closes
        // nothing and is simply absent (added only below).
        if page != CardPage::Front {
            let state_back = state.clone();
            let id_back = tab_id.to_string();
            let back_page = if page == CardPage::Security {
                "Back"
            } else {
                "Back"
            };
            content.append(&card_row(back_page, move || {
                show_site_card_page(&state_back, &id_back, CardPage::Front);
            }));
        }
    }
    content
}

/// The system's word on a site's certificate, in a dialog of its
/// own: who it was issued to and by, and whether it is trusted.
fn show_certificate(state: &Shared, tab_id: &str) {
    let url = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.url.clone())
            .unwrap_or_default()
    };
    let Some(host) = search_core::prefs::host_of(&url) else {
        return;
    };
    let port = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .and_then(|authority| authority.rsplit(':').next())
        .filter(|text| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
        .and_then(|text| text.parse::<u16>().ok())
        .unwrap_or(443);
    let window = state.window.clone();
    gtk4::glib::MainContext::default().spawn_local(async move {
        let text = fetch_cert_text(&host, port).await;
        let dialog = gtk4::AlertDialog::builder().build();
        dialog.set_message("Certificate");
        dialog.set_detail(&text);
        dialog.set_buttons(&["Close"]);
        dialog.set_default_button(0);
        dialog.show(Some(&window));
    });
}

async fn fetch_cert_text(host: &str, port: u16) -> String {
    use gtk4::gio::prelude::*;
    let client = gtk4::gio::SocketClient::new();
    let address = gtk4::gio::NetworkAddress::new(host, port);
    let Ok(stream) = client.connect_future(&address).await else {
        return "The certificate couldn't be fetched.".to_string();
    };
    let Ok(tls) = gtk4::gio::TlsClientConnection::new(&stream, Some(&address)) else {
        return "The certificate couldn't be fetched.".to_string();
    };
    tls.set_property("validation-flags", &gtk4::gio::TlsCertificateFlags::empty());
    let _ = tls.handshake_future(gtk4::glib::Priority::DEFAULT).await;
    let Some(cert) = tls.peer_certificate() else {
        return "This site presented no certificate.".to_string();
    };
    // The accessors, not the GObject properties: this build's
    // certificate type has no serial-number property, and
    // reading one panics. Validity dates stand in for it.
    let subject = cert.subject_name().unwrap_or_default().to_string();
    let issuer = cert.issuer_name().unwrap_or_default().to_string();
    let day = |when: Option<gtk4::glib::DateTime>| {
        when.and_then(|date| date.format("%d %B %Y").ok())
            .unwrap_or_default()
    };
    let from = day(cert.not_valid_before());
    let until = day(cert.not_valid_after());
    let trusted = tls.peer_certificate_errors().is_empty();
    format!(
        "Issued to: {subject}\nIssued by: {issuer}\nValid: {from} to {until}\n{}",
        if trusted {
            "This certificate is trusted."
        } else {
            "This certificate has problems."
        }
    )
}

fn toggle_panel(state: &Shared, kind: PanelKind, parent: &impl IsA<gtk4::Widget>) {
    let (popover, list, search) = match stored_panel_widgets(state, kind) {
        Some(found) => found,
        None => build_panel(state, kind, parent),
    };
    if popover.is_visible() {
        popover.popdown();
    } else {
        refresh_panel(state, kind, &list, &search);
        popover.popup();
    }
}

fn current_dark(state: &Shared) -> bool {
    if let Some(forced) = forced_dark() {
        return forced;
    }
    let look = state.prefs.lock().unwrap().look;
    let system_dark = gtk4::Settings::default()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(false);
    look.resolve(system_dark)
}

/// Toggle reading mode on the front tab. On, the page script guesses
/// the article and presents it in the reader sheet. Off, the page
/// reloads, because the article replaced the page's own drawing.
fn toggle_reader(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let Some(web) = current_web(state) else {
        return;
    };
    let reading = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.reading)
            .unwrap_or(false)
    };
    if reading {
        web.reload();
        return;
    }
    let look = if current_dark(state) { "dark" } else { "light" };
    let state_cb = state.clone();
    web.evaluate_javascript(
        &search_core::reader::script_for(look),
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        move |result| match result {
            Ok(value) => {
                let text = value.to_string();
                if text.contains("read") {
                    let mut tabs = state_cb.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                        tab.reading = true;
                    }
                } else {
                    eprintln!("reader: script answered {text:?}");
                }
            }
            Err(error) => eprintln!("reader: script failed: {error}"),
        },
    );
}

fn js_string(value: &webkit6::javascriptcore::Value, property: &str) -> String {
    let Some(property_value) = value.object_get_property(property) else {
        return String::new();
    };
    let text = property_value.to_string();
    if text == "undefined" {
        String::new()
    } else {
        text.to_string()
    }
}

/// A pick from the hide-element picker: hide the thing on this site,
/// keep it hidden, and take it off the page in front of you now.
fn veil_message(state: &Shared, tab_id: &str, value: &webkit6::javascriptcore::Value, web: &WebView, partner: bool) {
    let trouble = js_string(value, "trouble");
    if !trouble.is_empty() {
        eprintln!("hide elements: {trouble}");
        return;
    }
    if js_string(value, "off") == "true" {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.picking = false;
        }
        return;
    }
    let selector = js_string(value, "selector");
    if selector.is_empty() {
        return;
    }
    let label = js_string(value, "label");
    let note = js_string(value, "note");
    let (url, web) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        let pane_url = if partner {
            tab.split_url.clone()
        } else {
            tab.url.clone()
        };
        (pane_url, web.clone())
    };
    {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.picking = false;
        }
    }
    let Some(host) = Curtain::host_of(&url) else {
        return;
    };
    let css = {
        let mut curtain = state.curtain.lock().unwrap();
        curtain.hide(&selector, &label, &note, &host);
        curtain.save(&search_core::paths::hidden_file());
        curtain.css(Some(&host), None)
    };
    web.evaluate_javascript(
        &search_core::curtain::style_script(&css),
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        |_| {},
    );
}

fn js_bool(value: &webkit6::javascriptcore::Value, property: &str) -> Option<bool> {
    let property_value = value.object_get_property(property)?;
    match property_value.to_string().as_ref() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// A page saying whether it is darkened, and what it
/// measured (see the Mac's DuskRelay). Frames asking to be
/// told are not answered in frame: WebKitGTK evaluates in
/// the top frame only, so a framed page is not darkened on
/// its own — known, and left for a frame-aware binding.
fn dusk_message(
    state: &Shared,
    tab_id: &str,
    value: &webkit6::javascriptcore::Value,
    web: &WebView,
    partner: bool,
) {
    if js_bool(value, "frame") == Some(true) {
        return;
    }
    let on = js_bool(value, "on").unwrap_or(false);
    let dark = js_bool(value, "dark").unwrap_or(false);
    let known = js_bool(value, "known") == Some(true);
    let uri = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
    let host = Curtain::host_of(&uri);
    // Which pane the address field drives owns the tab's
    // Dusk state; the other pane only reports its site's
    // measuring.
    let (drives, private) = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| (tab.split_focus == partner, tab.private))
            .unwrap_or((false, false))
    };
    if known {
        if drives {
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.dusk_native = Some(dark);
            }
        }
        // A private tab remembers nothing, not even this.
        if !private {
            if let Some(host) = &host {
                state
                    .dusk_seen
                    .lock()
                    .unwrap()
                    .insert(host.clone(), !dark);
            }
        }
    }
    if drives {
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            tab.dusk_darkened = on;
        }
    }
}

/// Whether Dusk is doing anything at all: switched on in
/// Settings and not paused for now (Ctrl+Alt+Shift+D).
fn dusk_active(state: &Shared) -> bool {
    state.prefs.lock().unwrap().dusk && !*state.dusk_paused.lock().unwrap()
}

/// The config a page on `host` is told when it should be
/// taken over from its first frame, or None when it should
/// be left to its own colours: the Mac's `script(for:)`.
/// (The snapshot look sends its own script for a site
/// first seen to be light.)
fn dusk_wanted_config(state: &Shared, host: &str) -> Option<String> {
    if !dusk_active(state) || !*state.dark_frame.lock().unwrap() {
        return None;
    }
    let (choice, seen_light) = {
        let prefs = state.prefs.lock().unwrap();
        let seen = state.dusk_seen.lock().unwrap().get(host).copied();
        (prefs.dusk_override(host), seen)
    };
    match choice {
        Some(false) => None,
        Some(true) => Some(search_core::dusk::config_json(
            host,
            choice,
            seen_light.map(|light| !light),
        )),
        None => {
            if seen_light == Some(true) {
                Some(search_core::dusk::config_json(host, None, Some(false)))
            } else {
                None
            }
        }
    }
}

/// Whether a page on `host` is still to be looked at from
/// outside it: on, the frame dark, and neither switched nor
/// known light (the Mac's `unsure`).
fn dusk_unsure(state: &Shared, host: &str) -> bool {
    dusk_active(state)
        && *state.dark_frame.lock().unwrap()
        && state.prefs.lock().unwrap().dusk_override(host).is_none()
        && state.dusk_seen.lock().unwrap().get(host).copied() != Some(true)
}

fn clear_dusk_script(state: &Shared, tab_id: &str, web: &WebView) {
    let old = {
        let mut tabs = state.tabs.lock().unwrap();
        tabs.iter_mut()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.dusk_script.take())
    };
    if let Some(script) = old {
        if let Some(manager) = web.user_content_manager() {
            manager.remove_script(&script);
        }
    }
}

/// Before the document: a site known to be light is
/// darkened from its first frame, never seen white, as on
/// the Mac. The previous page's script is taken off first:
/// it names another site.
fn install_dusk_script(state: &Shared, tab_id: &str, web: &WebView, url: &str) {
    let Some(host) = Curtain::host_of(url) else {
        return;
    };
    clear_dusk_script(state, tab_id, web);
    let Some(config) = dusk_wanted_config(state, &host) else {
        return;
    };
    let Some(manager) = web.user_content_manager() else {
        return;
    };
    let script = UserScript::new(
        &search_core::dusk::page_script(&config),
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    manager.add_script(&script);
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
        tab.dusk_script = Some(script);
    }
}

/// Whether a snapshot of a page is dark: how much of it is
/// light, the Mac's `look` in Rust. None when there is no
/// picture to be had.
fn snapshot_dark(texture: &gtk4::gdk::Texture) -> Option<bool> {
    fn linear(c: u8) -> f32 {
        let v = c as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    let (width, height) = (texture.width(), texture.height());
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut downloader = gtk4::gdk::TextureDownloader::new(texture);
    downloader.set_format(gtk4::gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let stride = stride as usize;
    if stride < (width as usize) * 4 || bytes.len() < stride * height as usize {
        return None;
    }
    let mut lit = 0usize;
    for y in 0..height as usize {
        let row = &bytes[y * stride..];
        for x in 0..width as usize {
            let i = x * 4;
            let luminance =
                0.2126 * linear(row[i]) + 0.7152 * linear(row[i + 1]) + 0.0722 * linear(row[i + 2]);
            if luminance > 0.35 {
                lit += 1;
            }
        }
    }
    Some(lit * 2 < (width * height) as usize)
}

/// A page on a site not known to be light, looked at from
/// outside it as it is drawn. Light, and it is darkened
/// now, and every page of the site after it from its first
/// frame; dark, and it is left with nothing in it.
fn dusk_look(state: &Shared, tab_id: &str, web: &WebView, url: &str) {
    let Some(host) = Curtain::host_of(url) else {
        return;
    };
    if !dusk_unsure(state, &host) {
        return;
    }
    let darkened = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.dusk_darkened)
            .unwrap_or(false)
    };
    if darkened {
        return;
    }
    let state_look = state.clone();
    let id_look = tab_id.to_string();
    let host_look = host.clone();
    let url_look = url.to_string();
    let web_look = web.clone();
    <WebView as webkit6::prelude::WebViewExt>::snapshot(
        &web,
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
        let Ok(texture) = result else {
            return;
        };
        let Some(dark) = snapshot_dark(&texture) else {
            return;
        };
        let url_now = web_look
            .uri()
            .map(|uri| uri.to_string())
            .unwrap_or_default();
        if url_now != url_look || !dusk_unsure(&state_look, &host_look) {
            return;
        }
        let private = {
            let mut tabs = state_look.tabs.lock().unwrap();
            match tabs.iter_mut().find(|tab| tab.id == id_look) {
                Some(tab) => {
                    tab.dusk_native = Some(dark);
                    tab.private
                }
                None => return,
            }
        };
        // A private tab remembers nothing, not even this.
        if !private {
            state_look
                .dusk_seen
                .lock()
                .unwrap()
                .insert(host_look.clone(), !dark);
        }
        if !dark {
            let config = search_core::dusk::config_json(&host_look, None, Some(false));
            web_look.evaluate_javascript(
                &search_core::dusk::page_script(&config),
                None,
                None,
                None::<&gtk4::gio::Cancellable>,
                |_| {},
            );
        }
    });
}

/// The darkening as it now stands, into the page showing:
/// taken over, let go, or, for a site not known yet,
/// looked at.
fn settle_dusk_web(state: &Shared, tab_id: &str, web: &WebView, url: &str) {
    let Some(host) = Curtain::host_of(url) else {
        return;
    };
    if dusk_unsure(state, &host) {
        dusk_look(state, tab_id, web, url);
        return;
    }
    let script = match dusk_wanted_config(state, &host) {
        Some(config) => search_core::dusk::page_script(&config),
        None => search_core::dusk::LET_GO.to_string(),
    };
    web.evaluate_javascript(
        &script,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        |_| {},
    );
}

/// Re-settle one tab's primary page, for a hand switch of
/// its site's darkening.
fn redusk_tab(state: &Shared, tab_id: &str) {
    let Some(web) = tab_web(state, tab_id) else {
        return;
    };
    let url = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.url.clone())
            .unwrap_or_default()
    };
    settle_dusk_web(state, tab_id, &web, &url);
}

/// Re-settle every open page, for the frame going dark or
/// light, Dusk itself being switched, and the pause.
fn refresh_all_dusk(state: &Shared) {
    let pages: Vec<(String, WebView, String)> = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .map(|tab| (tab.id.clone(), tab.web.clone(), tab.url.clone()))
            .collect()
    };
    for (id, web, url) in pages {
        settle_dusk_web(state, &id, &web, &url);
    }
}

/// Cookies, caches, local storage — everything a site left
/// behind, as the Mac's clearSites does. The safe binding's
/// manual half wraps the C fetch and remove. The front page
/// reloads once done, signed out of everything.
fn clear_site_data(state: &Shared) {
    let Some(manager) = current_web(state)
        .and_then(|web| web.network_session())
        .and_then(|session| session.website_data_manager())
    else {
        return;
    };
    // The binding wants Send callbacks; the app state is not
    // one, so it rides in a thread guard — the finishes arrive
    // on this same main loop, where the guard lets it be read.
    // (The one-call clear with no timespan limit took the cookies
    // but left local storage behind, so: fetch every record,
    // then remove exactly those.)
    let guarded = gtk4::glib::thread_guard::ThreadGuard::new(state.clone());
    let manager_remove = manager.clone();
    manager.fetch(
        webkit6::WebsiteDataTypes::ALL,
        None::<&gtk4::gio::Cancellable>,
        move |result| {
            let Ok(records) = result else {
                return;
            };
            let refs: Vec<&webkit6::WebsiteData> = records.iter().collect();
            manager_remove.remove(
                webkit6::WebsiteDataTypes::ALL,
                &refs,
                None::<&gtk4::gio::Cancellable>,
                move |result| {
                    if result.is_ok() {
                        if let Some(web) = current_web(guarded.get_ref()) {
                            web.reload();
                        }
                    }
                },
            );
        },
    );
}

/// Ctrl+Shift+D: darken this site, or let it go, against
/// what it measured — kept only when it goes against the
/// measuring. A private tab's page is forced, kept nowhere.
fn toggle_dusk_site(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let (url, darkened, native, private) = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| (tab.url.clone(), tab.dusk_darkened, tab.dusk_native, tab.private))
            .unwrap_or_default()
    };
    let Some(host) = Curtain::host_of(&url) else {
        return;
    };
    if !dusk_active(state) || !*state.dark_frame.lock().unwrap() {
        return;
    }
    let on = !darkened;
    if private {
        let known_dark = state
            .dusk_seen
            .lock()
            .unwrap()
            .get(&host)
            .map(|light| !light);
        if let Some(web) = tab_web(state, &id) {
            web.evaluate_javascript(
                &search_core::dusk::forced_script(&host, on, known_dark),
                None,
                None,
                None::<&gtk4::gio::Cancellable>,
                |_| {},
            );
        }
        return;
    }
    let measured_light = native.map(|dark| !dark).unwrap_or_else(|| {
        state
            .dusk_seen
            .lock()
            .unwrap()
            .get(&host)
            .copied()
            .unwrap_or(true)
    });
    {
        let mut prefs = state.prefs.lock().unwrap();
        prefs.set_dusk_choice(&host, on, measured_light);
        prefs.save(&state.prefs_path);
    }
    redusk_tab(state, &id);
}

fn apply_veil_sheet(state: &Shared, tab_id: &str, uri: &str) {
    let web = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == tab_id) else {
            return;
        };
        tab.web.clone()
    };
    apply_veil_sheet_to(state, tab_id, uri, &web, false);
}

/// One pane's veil: swap its sheet for the rules of the site it
/// is on, before the page draws.
fn apply_veil_sheet_to(state: &Shared, tab_id: &str, uri: &str, web: &WebView, partner: bool) {
    let host = Curtain::host_of(uri);
    let css = state
        .curtain
        .lock()
        .unwrap()
        .css(host.as_deref(), None);
    let old_sheet = {
        let mut tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        if partner {
            tab.veil_sheet_split.take()
        } else {
            tab.veil_sheet.take()
        }
    };
    let Some(manager) = web.user_content_manager() else {
        return;
    };
    if let Some(old) = old_sheet {
        manager.remove_style_sheet(&old);
    }
    if !css.is_empty() {
        let sheet = UserStyleSheet::new(
            &css,
            UserContentInjectedFrames::AllFrames,
            UserStyleLevel::Author,
            &[],
            &[],
        );
        manager.add_style_sheet(&sheet);
        let mut tabs = state.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == tab_id) {
            if partner {
                tab.veil_sheet_split = Some(sheet);
            } else {
                tab.veil_sheet = Some(sheet);
            }
        }
    }
}

/// Point at a thing to hide it, or stop pointing, in the
/// front tab's focused pane. The picker script lives in the
/// page from the start; only its pointing is toggled.
fn toggle_picking(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let Some(web) = current_web(state) else {
        return;
    };
    toggle_picking_in(state, &id, &web);
}

/// The same, in a chosen pane (a split partner pointed at from
/// its own context menu).
fn toggle_picking_in(state: &Shared, id: &str, web: &WebView) {
    let picking = {
        let tabs = state.tabs.lock().unwrap();
        tabs.iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.picking)
            .unwrap_or(false)
    };
    let script = if picking {
        "window.__officeVeil && window.__officeVeil.off();"
    } else {
        "window.__officeVeil && window.__officeVeil.on();"
    };
    web.evaluate_javascript(
        script,
        None,
        None,
        None::<&gtk4::gio::Cancellable>,
        |_| {},
    );
    let mut tabs = state.tabs.lock().unwrap();
    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
        tab.picking = !picking;
    }
}

/// Bring back the last thing hidden on this site, in the
/// focused pane.
fn undo_veil(state: &Shared) {
    let Some(id) = current_tab_id(state) else {
        return;
    };
    let (url, partner, web) = {
        let tabs = state.tabs.lock().unwrap();
        match tabs.iter().find(|tab| tab.id == id) {
            Some(tab) => (
                front_url(tab).to_string(),
                tab.split_focus && tab.split_web.is_some(),
                focused_web(tab),
            ),
            None => return,
        }
    };
    let Some(host) = Curtain::host_of(&url) else {
        return;
    };
    let mut curtain = state.curtain.lock().unwrap();
    if curtain.undo(&host).is_some() {
        curtain.save(&search_core::paths::hidden_file());
    }
    drop(curtain);
    apply_veil_sheet_to(state, &id, &url, &web, partner);
}

fn reopen_closed(state: &Shared) {
    let entry = {
        let mut recent = state.recent_closed.lock().unwrap();
        if recent.is_empty() {
            None
        } else {
            Some(recent.remove(0))
        }
    };
    if let Some(entry) = entry {
        let space = search_core::session::space_of(&entry);
        let space = {
            let spaces = state.spaces.lock().unwrap();
            if spaces.iter().any(|candidate| candidate.id == space) {
                space
            } else {
                current_space_id(state)
            }
        };
        if space != current_space_id(state) {
            switch_space(state, &space);
        }
        add_tab_pinned(state, &entry.url, &entry.title, false, true, false, &entry.name, &entry.split_url, &space, entry.touched, entry.let_go);
        save_session(state);
    }
}

/// Let a drag on `widget` move the window, as a drag on the
/// titlebar area does on the Mac. GTK hands that move only to
/// the titlebar widget itself, so the column borrows GDK's
/// toplevel move for its empty air: the helm row, and the tab
/// column below the last tab.
fn add_window_drag<W: IsA<gtk4::Widget> + Clone>(widget: &W, window: &ApplicationWindow) {
    let gesture = GestureDrag::new();
    gesture.set_button(1);
    let window = window.clone();
    let for_gesture = widget.clone();
    gesture.connect_drag_begin(move |gesture, start_x, start_y| {
        if let Some(hit) = for_gesture.pick(start_x, start_y, gtk4::PickFlags::DEFAULT) {
            if hit.clone().downcast::<gtk4::Scrollbar>().is_ok() {
                return;
            }
            // A press on a tab row is the tab's drag, not the
            // window's move: deny, so the row's drag source
            // takes the sequence instead.
            let mut node: Option<gtk4::Widget> = Some(hit);
            while let Some(widget) = node {
                if widget.clone().downcast::<ListBoxRow>().is_ok() {
                    let _ = gesture.set_state(gtk4::EventSequenceState::Denied);
                    return;
                }
                node = widget.parent();
            }
        }
        let Some(event) = gesture.current_event() else { return };
        let Some((x, y)) = event.position() else { return };
        let Some(device) = event.device() else { return };
        if let Some(surface) = window.surface() {
            if let Ok(toplevel) = surface.downcast::<gtk4::gdk::Toplevel>() {
                toplevel.begin_move(&device, 1, x, y, event.time());
            }
        }
    });
    widget.add_controller(gesture);
}

fn build_ui(app: &Application) {
    let initial_prefs = Prefs::load(&search_core::paths::prefs_file());
    let (css_provider, initial_dark) = make_design_provider(initial_prefs.look);
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Search")
        .default_width(1180)
        .default_height(780)
        .build();
    window.add_css_class("search-app");

    // The traffic lights and the helm doors sit in the column's
    // first row, as on the Mac, where they keep their corner and
    // the page card rises beside them to the card gap. Only a
    // hairline titlebar remains, for dragging the window. There
    // is no header bar across the page, and the address field
    // floats over the page when summoned.
    let helm = GtkBox::new(Orientation::Horizontal, 6);
    helm.add_css_class("search-helm");
    helm.set_size_request(
        search_core::design::metrics::SIDE as i32,
        search_core::design::metrics::STRIP as i32,
    );
    helm.set_margin_start(search_core::design::metrics::TRAFFIC_LEAD as i32);
    let close_light = Button::from_icon_name("window-close-symbolic");
    let min_light = Button::from_icon_name("window-minimize-symbolic");
    let max_light = Button::from_icon_name("window-maximize-symbolic");
    for (light, tip) in [
        (&close_light, "Close"),
        (&min_light, "Minimize"),
        (&max_light, "Maximize"),
    ] {
        light.add_css_class("search-door");
        light.set_valign(gtk4::Align::Center);
        light.set_tooltip_text(Some(tip));
        helm.append(light);
    }
    let back = Button::from_icon_name("go-previous-symbolic");
    let forward = Button::from_icon_name("go-next-symbolic");
    let reload = Button::from_icon_name("view-refresh-symbolic");
    for door in [&back, &forward, &reload] {
        door.add_css_class("search-door");
        door.add_css_class("search-helm-door");
        door.set_valign(gtk4::Align::Center);
    }
    helm.append(&back);
    helm.append(&forward);
    helm.append(&reload);
    let drag = GtkBox::new(Orientation::Horizontal, 0);
    drag.add_css_class("search-drag");
    drag.set_size_request(-1, search_core::design::metrics::CARD_GAP as i32);
    window.set_titlebar(Some(&drag));
    add_window_drag(&helm, &window);
    {
        let window = window.clone();
        close_light.connect_clicked(move |_| window.close());
    }
    {
        let window = window.clone();
        min_light.connect_clicked(move |_| window.minimize());
    }
    {
        let window = window.clone();
        max_light.connect_clicked(move |_| {
            if window.is_maximized() {
                window.unmaximize();
            } else {
                window.maximize();
            }
        });
    }

    let body = gtk4::Paned::new(Orientation::Horizontal);
    body.set_wide_handle(false);
    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    sidebar.add_css_class("search-sidebar");
    sidebar.set_size_request(search_core::design::metrics::SIDE as i32, -1);
    let list = ListBox::new();
    list.add_css_class("search-tabs");
    list.set_selection_mode(gtk4::SelectionMode::Single);
    let scroller = ScrolledWindow::new();
    scroller.add_css_class("search-sidebar-scroll");
    scroller.add_css_class("search-tabs-scroll");
    let tabs_box = GtkBox::new(Orientation::Vertical, 0);
    tabs_box.add_css_class("search-tabs-column");
    tabs_box.append(&list);
    scroller.set_child(Some(&tabs_box));
    add_window_drag(&scroller, &window);
    scroller.set_min_content_width(search_core::design::metrics::SIDE_MIN as i32);
    scroller.set_vexpand(true);
    scroller.set_min_content_height(200);
    scroller.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    sidebar.append(&helm);
    sidebar.append(&scroller);
    // The space buttons, shown while spaces are on: a letter
    // apiece above New Tab, the current one washed.
    let space_box = GtkBox::new(Orientation::Horizontal, 6);
    space_box.set_hexpand(true);
    space_box.set_halign(gtk4::Align::Center);
    space_box.set_visible(false);
    let sidebar_new = Button::new();
    sidebar_new.add_css_class("search-door");
    sidebar_new.set_tooltip_text(Some("New Tab"));
    {
        let row = GtkBox::new(Orientation::Horizontal, 6);
        let plus = Label::new(Some("+"));
        plus.add_css_class("search-newtab-plus");
        plus.set_xalign(0.5);
        let new_label = Label::new(Some("New tab"));
        new_label.add_css_class("search-newtab-label");
        new_label.set_xalign(0.0);
        row.append(&plus);
        row.append(&new_label);
        sidebar_new.set_child(Some(&row));
        row.set_margin_start(search_core::design::metrics::TAB_LEAD as i32);
    }
    sidebar_new.set_margin_start(search_core::design::metrics::TAB_SPACING as i32);
    sidebar_new.set_margin_end(search_core::design::metrics::TAB_SPACING as i32);
    sidebar_new.set_margin_top(1);
    sidebar_new.set_margin_bottom(search_core::design::metrics::TAB_GAP as i32);
    tabs_box.append(&sidebar_new);
    let bottom_row = GtkBox::new(Orientation::Horizontal, 4);
    bottom_row.set_margin_start(8);
    bottom_row.set_margin_end(8);
    bottom_row.set_margin_top(4);
    bottom_row.set_margin_bottom(6);
    // The sidebar's tools sit behind its menu button. The row's
    // centre belongs to the spaces, each a profile of its own.
    let menu_button = MenuButton::new();
    menu_button.set_child(Some(&gtk4::Image::from_icon_name("view-more-symbolic")));
    menu_button.add_css_class("search-door");
    menu_button.set_tooltip_text(Some("More"));
    let menu_popover = Popover::new();
    menu_popover.set_position(gtk4::PositionType::Top);
    let menu_box = GtkBox::new(Orientation::Vertical, 2);
    menu_box.add_css_class("search-menu-box");
    menu_popover.set_child(Some(&menu_box));
    menu_button.set_popover(Some(&menu_popover));
    let menu_item = |icon: &str, text: &str| {
        let button = Button::new();
        button.add_css_class("search-door");
        button.add_css_class("search-menu-item");
        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.append(&gtk4::Image::from_icon_name(icon));
        let label = Label::new(Some(text));
        label.set_xalign(0.0);
        row.append(&label);
        button.set_child(Some(&row));
        button
    };
    let bookmarks_button = menu_item("user-bookmarks-symbolic", "Bookmarks");
    let history_button = menu_item("document-open-recent-symbolic", "History");
    let archive_button = menu_item("document-recent-symbolic", "Archived Tabs");
    let downloads_button = menu_item("folder-download-symbolic", "Downloads");
    let export_button = menu_item("document-save-symbolic", "Export Bookmarks…");
    let settings_button = menu_item("preferences-system-symbolic", "Settings");
    menu_box.append(&bookmarks_button);
    menu_box.append(&history_button);
    menu_box.append(&archive_button);
    menu_box.append(&downloads_button);
    menu_box.append(&export_button);
    menu_box.append(&settings_button);
    bottom_row.append(&menu_button);
    bottom_row.append(&space_box);
    let bottom_spacer = GtkBox::new(Orientation::Horizontal, 0);
    bottom_spacer.set_size_request(26, -1);
    bottom_row.append(&bottom_spacer);
    sidebar.append(&bottom_row);
    let stack = Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    let card_gap = search_core::design::metrics::CARD_GAP as i32;
    let card = GtkBox::new(Orientation::Vertical, 0);
    card.add_css_class("search-page-card");
    card.set_margin_start(card_gap);
    card.set_margin_end(card_gap);
    card.set_margin_top(card_gap);
    card.set_margin_bottom(card_gap);
    card.set_hexpand(true);
    card.set_vexpand(true);
    card.append(&stack);
    let overlay = gtk4::Overlay::new();
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);
    overlay.set_child(Some(&card));

    // The address field, summoned by Ctrl+L like the Mac's field:
    // a floating pill over the page, hidden the rest of the time.
    let pill = GtkBox::new(Orientation::Horizontal, 4);
    pill.add_css_class("search-address-pill");
    pill.set_halign(gtk4::Align::Center);
    pill.set_valign(gtk4::Align::Start);
    pill.set_margin_top(10);
    let lock_button = Button::from_icon_name("channel-secure-symbolic");
    lock_button.add_css_class("search-door");
    lock_button.set_tooltip_text(Some("Site information"));
    lock_button.set_visible(false);
    let entry = Entry::new();
    entry.add_css_class("search-entry-plain");
    entry.set_size_request(search_core::design::metrics::FIELD_WIDTH as i32, -1);
    entry.set_placeholder_text(Some("Search or enter address"));
    let bookmark_button = Button::from_icon_name("non-starred-symbolic");
    bookmark_button.add_css_class("search-door");
    bookmark_button.set_tooltip_text(Some("Bookmark this page"));
    let reader_button = Button::with_label("Reader");
    reader_button.add_css_class("search-door");
    reader_button.set_tooltip_text(Some("Reader mode"));
    pill.append(&lock_button);
    pill.append(&entry);
    pill.append(&reader_button);
    pill.append(&bookmark_button);
    pill.set_visible(false);
    overlay.add_overlay(&pill);
    let announce_box = GtkBox::new(Orientation::Horizontal, 4);
    announce_box.add_css_class("search-address-pill");
    announce_box.set_halign(gtk4::Align::Center);
    announce_box.set_valign(gtk4::Align::Start);
    announce_box.set_margin_top(10);
    let announce_label = Label::new(None);
    announce_box.append(&announce_label);
    announce_box.set_visible(false);
    overlay.add_overlay(&announce_box);

    let find_bar = GtkBox::new(Orientation::Horizontal, 6);
    find_bar.add_css_class("search-findbar-card");
    find_bar.set_halign(gtk4::Align::End);
    find_bar.set_valign(gtk4::Align::Start);
    find_bar.set_margin_top(10);
    find_bar.set_margin_end(10);
    let find_caption = Label::new(Some("Find"));
    let find_entry = Entry::new();
    find_entry.add_css_class("search-find-entry");
    find_entry.set_hexpand(true);
    let find_label = Label::new(None);
    let find_prev = Button::with_label("Previous");
    let find_next = Button::with_label("Next");
    let find_close = Button::from_icon_name("window-close-symbolic");
    for door in [&find_prev, &find_next, &find_close] {
        door.add_css_class("search-door");
    }
    find_bar.append(&find_caption);
    find_bar.append(&find_entry);
    find_bar.append(&find_label);
    find_bar.append(&find_prev);
    find_bar.append(&find_next);
    find_bar.append(&find_close);
    find_bar.set_visible(false);
    overlay.add_overlay(&find_bar);

    // The Wi-Fi sign-in bar: a pill at the foot of the window,
    // over nothing the page needs (CaptivePortalBar).
    let portal_bar = GtkBox::new(Orientation::Horizontal, 12);
    portal_bar.add_css_class("search-portal-bar");
    portal_bar.set_halign(gtk4::Align::Center);
    portal_bar.set_valign(gtk4::Align::End);
    portal_bar.set_margin_bottom(18);
    let portal_icon = gtk4::Image::from_icon_name("network-wireless-symbolic");
    portal_icon.set_pixel_size(11);
    portal_icon.set_valign(gtk4::Align::Center);
    let portal_text = Label::new(Some("Wi-Fi sign-in required"));
    portal_text.set_valign(gtk4::Align::Center);
    let portal_open = Button::with_label("Open Login Page");
    portal_open.add_css_class("search-portal-open");
    let portal_dismiss = Button::from_icon_name("window-close-symbolic");
    portal_dismiss.add_css_class("search-portal-dismiss");
    portal_dismiss.set_tooltip_text(Some("Dismiss"));
    portal_bar.append(&portal_icon);
    portal_bar.append(&portal_text);
    portal_bar.append(&portal_open);
    portal_bar.append(&portal_dismiss);
    portal_bar.set_visible(false);
    overlay.add_overlay(&portal_bar);

    let right = GtkBox::new(Orientation::Vertical, 0);
    right.set_hexpand(true);
    let bookmarks_bar = GtkBox::new(Orientation::Horizontal, 2);
    bookmarks_bar.add_css_class("search-bookmarksbar");
    bookmarks_bar.set_margin_start(10);
    bookmarks_bar.set_margin_end(10);
    bookmarks_bar.set_margin_top(2);
    bookmarks_bar.set_margin_bottom(2);
    bookmarks_bar.set_visible(false);
    right.append(&bookmarks_bar);
    right.append(&overlay);
    body.set_start_child(Some(&sidebar));
    body.set_end_child(Some(&right));
    body.set_position(
        search_core::design::metrics::SIDE as i32
            + search_core::design::metrics::TRAFFIC_LEAD as i32,
    );
    window.set_child(Some(&body));

    // Address completion from bookmarks and history. Column 0 is the
    // display text the default matcher runs on; column 1 is the URL.
    let completion_model = gtk4::ListStore::new(&[
        String::static_type(),
        String::static_type(),
    ]);
    let completion = EntryCompletion::new();
    completion.set_model(Some(&completion_model));
    completion.set_text_column(0);
    completion.set_minimum_key_length(2);
    entry.set_completion(Some(&completion));

    let state: Shared = Arc::new(State {
        window: window.clone(),
        stack,
        list: list.clone(),
        entry: entry.clone(),
        find_bar,
        portal_bar,
        portal_tls_pending: Mutex::new(None),
        portal: Mutex::new(search_core::captive::Portal::default()),
        pill,
        announce_box,
        find_entry: find_entry.clone(),
        find_label,
        bookmark_button: bookmark_button.clone(),
        lock_button: lock_button.clone(),
        site_card: Mutex::new(None),
        tab_menu: Mutex::new(None),
        completion_model,
        css: css_provider.clone(),
        tabs: Mutex::new(Vec::new()),
        history: Mutex::new(History::load(&search_core::paths::history_file())),
        bookmarks: Mutex::new(Bookmarks::load(&search_core::paths::bookmarks_file())),
        bookmark_collapsed: Mutex::new(std::collections::HashSet::new()),
        shield_builtin: Mutex::new(None),
        shield_builtin_id: Mutex::new(None),
        shield_custom: Mutex::new(Vec::new()),
        shield_custom_ids: Mutex::new(Vec::new()),
        shield_preparing: Mutex::new(false),
        shield_settled: Mutex::new(false),
        held_loads: Mutex::new(Vec::new()),
        shield_trouble: Mutex::new(None),
        custom: Mutex::new(CustomState::default()),
        paused_box: Mutex::new(None),
        custom_status: Mutex::new(None),
        filter_list_box: Mutex::new(None),
        download_sessions: Mutex::new(Vec::new()),
        engines: Mutex::new(std::collections::HashMap::new()),
        retry_destination: Mutex::new(None),
        download_helpers: Mutex::new(Vec::new()),
        prefs: Mutex::new(initial_prefs),
        prefs_path: search_core::paths::prefs_file(),
        settings_window: Mutex::new(None),
        downloads: Mutex::new(DownloadStore::load(
            &search_core::paths::downloads_file(),
        )),
        downloads_path: search_core::paths::downloads_file(),
        passwords_cache: Mutex::new(Vec::new()),
        passwords_warmed: Mutex::new(false),
        favicon_fetching: Mutex::new(std::collections::HashSet::new()),
        spaces: Mutex::new(vec![SpaceState {
            id: search_core::session::FIRST_SPACE_ID.to_string(),
            name: "Personal".to_string(),
            colour: 0,
            strength: String::new(),
            gradient: None,
            downloads: String::new(),
            session: None,
        }]),
        current_space: Mutex::new(search_core::session::FIRST_SPACE_ID.to_string()),
        space_front: Mutex::new(std::collections::HashMap::new()),
        space_box: space_box.clone(),
        space_menu: Mutex::new(None),
        recent_closed: Mutex::new(Vec::new()),
        bookmarks_bar,
        panels: Mutex::new(Panels::default()),
        curtain: Mutex::new(Curtain::load(&search_core::paths::hidden_file())),
        dark_frame: Mutex::new(initial_dark),
        dusk_seen: Mutex::new(std::collections::HashMap::new()),
        dusk_paused: Mutex::new(false),
        session_path: search_core::paths::session_file(),
        history_path: search_core::paths::history_file(),
        bookmarks_path: search_core::paths::bookmarks_file(),
        archive: Mutex::new(search_core::archive::Archive::load(
            &search_core::paths::archive_file(),
        )),
        archive_path: search_core::paths::archive_file(),
    });
    SHARED.with(|shared| *shared.borrow_mut() = Some(state.clone()));



    {
        let state = state.clone();
        completion.connect_match_selected(move |_, model, iter| {
            let url: String = model
                .get_value(iter, 1)
                .get()
                .unwrap_or_else(|_| String::new());
            if !url.is_empty() {
                if let Some(web) = current_web(&state) {
                    web.load_uri(&url);
                }
                state.entry.set_text(&url);
                return Propagation::Stop;
            }
            Propagation::Proceed
        });
    }
    {
        let state = state.clone();
        list.connect_row_selected(move |_, selected| {
            if let Some(row) = selected {
                let id = state
                    .tabs
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|tab| tab.row == *row)
                    .map(|tab| tab.id.clone());
                if let Some(id) = id {
                    select_tab(&state, &id);
                }
            }
        });
    }
    {
        let state = state.clone();
        entry.connect_activate(move |entry| {
            let (template, keywords) = {
                let prefs = state.prefs.lock().unwrap();
                (prefs.search_template(), prefs.keywords.clone())
            };
            let typed = entry.text().to_string();
            let target =
                search_core::address::normalize_with_keywords(&typed, &template, &keywords);
            // Typed without a scheme, sent as the field guessed
            // it: a lookup failure here is a typo until the site
            // is a known one (DNSRetry.typedGuess).
            let guessed = !typed.contains("://")
                && search_core::address::host_form(typed.trim()).is_some();
            if guessed {
                if let Some(current) = current_tab_id(&state) {
                    let mut tabs = state.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == current) {
                        tab.retry.typed_guess(&target);
                    }
                }
            }
            if let Some(web) = current_web(&state) {
                web.load_uri(&target);
            }
            state.pill.set_visible(false);
        });
    }
    {
        let state = state.clone();
        lock_button.connect_clicked(move |_| {
            if let Some(id) = current_tab_id(&state) {
                show_site_card(&state, &id);
            }
        });
    }
    {
        let state = state.clone();
        back.connect_clicked(move |_| {
            if let Some(web) = current_web(&state) {
                web.go_back();
            }
        });
    }
    {
        let state = state.clone();
        forward.connect_clicked(move |_| {
            if let Some(web) = current_web(&state) {
                web.go_forward();
            }
        });
    }
    {
        let state = state.clone();
        reload.connect_clicked(move |_| {
            if let Some(web) = current_web(&state) {
                web.reload();
            }
        });
    }
    {
        let state = state.clone();
        bookmark_button.connect_clicked(move |_| toggle_bookmark(&state));
    }
    {
        let state = state.clone();
        reader_button.connect_clicked(move |_| toggle_reader(&state));
    }
    {
        let state = state.clone();
        let menu_popover = menu_popover.clone();
        settings_button.connect_clicked(move |_| {
            let existing = state.settings_window.lock().unwrap().take();
            match existing {
                Some(window) => window.close(),
                None => open_settings(&state),
            }
            menu_popover.popdown();
        });
    }
    {
        let state = state.clone();
        let menu_button = menu_button.clone();
        let menu_popover = menu_popover.clone();
        bookmarks_button.connect_clicked(move |_| {
            toggle_panel(&state, PanelKind::Bookmarks, &menu_button);
            menu_popover.popdown();
        });
    }
    {
        let state = state.clone();
        let menu_button = menu_button.clone();
        let menu_popover = menu_popover.clone();
        history_button.connect_clicked(move |_| {
            toggle_panel(&state, PanelKind::History, &menu_button);
            menu_popover.popdown();
        });
    }
    {
        let state = state.clone();
        let menu_button = menu_button.clone();
        let menu_popover = menu_popover.clone();
        archive_button.connect_clicked(move |_| {
            toggle_panel(&state, PanelKind::Archive, &menu_button);
            menu_popover.popdown();
        });
    }
    {
        let state = state.clone();
        let menu_button = menu_button.clone();
        let menu_popover = menu_popover.clone();
        downloads_button.connect_clicked(move |_| {
            toggle_panel(&state, PanelKind::Downloads, &menu_button);
            menu_popover.popdown();
        });
    }
    {
        let state = state.clone();
        let menu_popover = menu_popover.clone();
        export_button.connect_clicked(move |_| {
            menu_popover.popdown();
            export_bookmarks(&state);
        });
    }
    {
        let state = state.clone();
        sidebar_new.connect_clicked(move |_| {
            add_tab(&state, "about:blank", "", false, true);
        });
    }
    {
        let state = state.clone();
        find_entry.connect_changed(move |_| run_find(&state));
    }
    {
        let state = state.clone();
        find_entry.connect_activate(move |_| {
            if let Some(controller) =
                current_web(&state).and_then(|web| web.find_controller())
            {
                controller.search_next();
            }
        });
    }
    {
        let state = state.clone();
        find_prev.connect_clicked(move |_| {
            if let Some(controller) =
                current_web(&state).and_then(|web| web.find_controller())
            {
                controller.search_previous();
            }
        });
    }
    {
        let state = state.clone();
        find_next.connect_clicked(move |_| {
            if let Some(controller) =
                current_web(&state).and_then(|web| web.find_controller())
            {
                controller.search_next();
            }
        });
    }
    {
        let state = state.clone();
        find_close.connect_clicked(move |_| hide_find(&state));
    }
    {
        // Open Login Page / dismiss, as the bar acts on the Mac.
        let state_open = state.clone();
        portal_open.connect_clicked(move |_| {
            let url = state_open.portal.lock().unwrap().open_target();
            let opened = add_tab(&state_open, &url, "", false, true);
            state_open.portal.lock().unwrap().note_opened(&opened);
        });
        let state_dismiss = state.clone();
        portal_dismiss.connect_clicked(move |_| {
            state_dismiss.portal.lock().unwrap().dismiss();
            sync_portal_bar(&state_dismiss);
        });
    }
    {
        let state = state.clone();
        let find_keys = EventControllerKey::new();
        find_keys.connect_key_pressed(move |_, key, _, _| {
            if key == Key::Escape {
                hide_find(&state);
                Propagation::Stop
            } else {
                Propagation::Proceed
            }
        });
        find_entry.add_controller(find_keys);
    }
    {
        let state = state.clone();
        let entry_keys = EventControllerKey::new();
        entry_keys.connect_key_pressed(move |_, key, _, _| {
            if key == Key::Escape {
                state.pill.set_visible(false);
                Propagation::Stop
            } else {
                Propagation::Proceed
            }
        });
        entry.add_controller(entry_keys);
    }

    // Keyboard: focus the field, new and private tabs, close tab,
    // bookmark, and find. The full shortcut table from the Mac app
    // arrives with the settings port.
    let keys = EventControllerKey::new();
    {
        let state = state.clone();
        let entry = entry.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let control = modifiers.contains(ModifierType::CONTROL_MASK);
            if !control {
                return Propagation::Proceed;
            }
            if key == Key::N && modifiers.contains(ModifierType::SHIFT_MASK) {
                add_tab(&state, "about:blank", "", true, true);
                return Propagation::Stop;
            }
            if key == Key::T && modifiers.contains(ModifierType::SHIFT_MASK) {
                reopen_closed(&state);
                return Propagation::Stop;
            }
            if key == Key::R && modifiers.contains(ModifierType::SHIFT_MASK) {
                toggle_reader(&state);
                return Propagation::Stop;
            }
            if key == Key::D
                && modifiers.contains(ModifierType::SHIFT_MASK)
                && modifiers.contains(ModifierType::ALT_MASK)
            {
                {
                    let mut paused = state.dusk_paused.lock().unwrap();
                    *paused = !*paused;
                }
                refresh_all_dusk(&state);
                return Propagation::Stop;
            }
            if key == Key::D && modifiers.contains(ModifierType::SHIFT_MASK) {
                toggle_dusk_site(&state);
                return Propagation::Stop;
            }
            if key == Key::Tab && modifiers.contains(ModifierType::SHIFT_MASK) {
                flip_pane_focus(&state);
                return Propagation::Stop;
            }
            if key == Key::H && modifiers.contains(ModifierType::SHIFT_MASK) {
                toggle_picking(&state);
                return Propagation::Stop;
            }
            if key == Key::Z && modifiers.contains(ModifierType::SHIFT_MASK) {
                undo_veil(&state);
                return Propagation::Stop;
            }
            if Key::from_name("0").as_ref() == Some(&key) {
                if let Some(id) = current_tab_id(&state) {
                    set_tab_zoom(&state, &id, 1.0);
                }
                return Propagation::Stop;
            }
            // Ctrl+1..9: the spaces, as in Arc and on the Mac.
            for digit in 1..=9u32 {
                if Key::from_name(&digit.to_string()).as_ref() == Some(&key) {
                    if state.prefs.lock().unwrap().spaces_on {
                        let target = {
                            let spaces = state.spaces.lock().unwrap();
                            spaces
                                .get((digit - 1) as usize)
                                .map(|space| space.id.clone())
                        };
                        if let Some(id) = target {
                            switch_space(&state, &id);
                        }
                    }
                    return Propagation::Stop;
                }
            }
            // Plain-letter shortcuts match the lowercase
            // keysyms: with no Shift held a letter key sends
            // 't', not 'T' — the Shift arms above keep the
            // uppercase constants they need.
            match key {
                Key::l => {
                    state.pill.set_visible(true);
                    entry.grab_focus();
                    entry.select_region(0, -1);
                    Propagation::Stop
                }
                Key::t => {
                    add_tab(&state, "about:blank", "", false, true);
                    Propagation::Stop
                }
                Key::w => {
                    if let Some(name) = current_tab_id(&state) {
                        close_tab(&state, &name);
                    }
                    Propagation::Stop
                }
                Key::d => {
                    toggle_bookmark(&state);
                    Propagation::Stop
                }
                Key::f => {
                    show_find(&state);
                    Propagation::Stop
                }
                Key::comma => {
                    open_settings(&state);
                    Propagation::Stop
                }
                Key::equal | Key::plus => {
                    if let Some(id) = current_tab_id(&state) {
                        zoom_step(&state, &id, 1.1);
                    }
                    Propagation::Stop
                }
                Key::minus => {
                    if let Some(id) = current_tab_id(&state) {
                        zoom_step(&state, &id, 1.0 / 1.1);
                    }
                    Propagation::Stop
                }
                _ => Propagation::Proceed,
            }
        });
    }
    // Capture phase, or the shortcuts only fire while the
    // window itself has focus — with a tab, the page, or a
    // field focused they would never arrive.
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    window.add_controller(keys);

    // The network changed or came back: every retry counting
    // down, in sight, goes now (DNSRetry.networkChanged). The
    // captive-portal watcher listens on the same monitor.
    {
        let state_net = state.clone();
        let monitor = gtk4::gio::NetworkMonitor::default();
        monitor.connect_network_changed(move |_, available| {
            if !available {
                return;
            }
            let waiting: Vec<String> = {
                let tabs = state_net.tabs.lock().unwrap();
                tabs.iter()
                    .filter(|tab| tab.retry.timer_armed())
                    .map(|tab| tab.id.clone())
                    .collect()
            };
            for tab_id in waiting {
                if tab_in_sight(&state_net, &tab_id) {
                    cancel_retry_timer(&state_net, &tab_id);
                    fire_retry(&state_net, &tab_id);
                }
            }
        });
    }

    // The same monitor carries the captive watcher's path: a
    // new network (or the same one back) settles, then looks;
    // no network at all forgets the sign-in. Silent while off.
    {
        let state_path = state.clone();
        let monitor = gtk4::gio::NetworkMonitor::default();
        monitor.connect_network_changed(move |_, available| {
            let action = state_path
                .portal
                .lock()
                .unwrap()
                .path_changed(available);
            if let search_core::captive::PathAction::ProbeAfter(ms) = action {
                captive_probe_after(&state_path, ms, true);
            }
            sync_portal_bar(&state_path);
        });
    }
    // Wi-Fi sign-in noticed from the first path answer, when
    // Settings has it on.
    if state.prefs.lock().unwrap().captive_portals {
        captive_set_enabled(&state, true);
    }

    // The sleeping sweep, once a minute: tabs left alone past
    // the chosen wait are put to sleep (see sweep_sleep).
    {
        let state_timer = state.clone();
        gtk4::glib::timeout_add_seconds_local(60, move || {
            sweep_sleep(&state_timer);
            gtk4::glib::ControlFlow::Continue
        });
    }

    {
        let state = state.clone();
        window.connect_close_request(move |_| {
            save_session(&state);
            Propagation::Proceed
        });
    }

    // Follow the system scheme live, unless this run forced one.
    if let Some(settings) = gtk4::Settings::default() {
        let provider = css_provider.clone();
        let state_notify = state.clone();
        let current = Arc::new(Mutex::new(initial_dark));
        settings.connect_notify_local(
            Some("gtk-application-prefer-dark-theme"),
            move |settings, _| {
                if forced_dark().is_some() {
                    return;
                }
                let look = state_notify.prefs.lock().unwrap().look;
                let dark = look.resolve(settings.is_gtk_application_prefer_dark_theme());
                let mut cur = current.lock().unwrap();
                if *cur != dark {
                    *cur = dark;
                    provider.load_from_string(&current_stylesheet(&state_notify, dark));
                    *state_notify.dark_frame.lock().unwrap() = dark;
                    refresh_all_dusk(&state_notify);
                }
            },
        );
    }

    refresh_completion(&state);
    refresh_bookmarks_bar(&state);
    // Downloads still arriving when the app last quit are held
    // where they were (Paused), resumable where they were ours.
    {
        let mut store = state.downloads.lock().unwrap();
        let mut changed = false;
        for record in &mut store.records {
            if record.state == search_core::downloads::DownloadState::InProgress {
                record.state = search_core::downloads::DownloadState::Paused;
                changed = true;
            }
        }
        if changed {
            store.save(&state.downloads_path);
        }
    }
    compile_filter(&state);
    // Subscriptions that are due refresh in the background;
    // the cached rules above already cover the first loads.
    if state.prefs.lock().unwrap().custom_filters_enabled {
        custom_update(&state, false);
    }

    // Restore last time's tabs dormant, as the Mac app does: only the
    // page in front loads now, the rest load when first shown.
    // Spaces come back too, each with its own store; the first
    // space keeps the default one, as it always has.
    let saved = search_core::session::read(&state.session_path);
    *state.recent_closed.lock().unwrap() = saved.recently_closed.clone();
    {
        let defs = saved.spaces_or_default();
        let mut spaces = Vec::new();
        for def in &defs {
            let session = if def.id == search_core::session::FIRST_SPACE_ID {
                None
            } else {
                Some(make_space_session(&def.id))
            };
            spaces.push(SpaceState {
                id: def.id.clone(),
                name: def.name.clone(),
                colour: def.colour,
                strength: def.strength.clone(),
                gradient: def.gradient.clone(),
                downloads: def.downloads.clone(),
                session,
            });
        }
        *state.spaces.lock().unwrap() = spaces;
        // Sweep folders of spaces closed last time: WebKit
        // writes a closed space's cache back on its way out,
        // after the erase there, so what is left can only go
        // now that its process is gone.
        {
            let known: Vec<String> = defs.iter().map(|def| def.id.clone()).collect();
            let base = search_core::paths::data_dir().join("spaces");
            if let Ok(entries) = std::fs::read_dir(&base) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !known.contains(&name) {
                        let _ = std::fs::remove_dir_all(entry.path());
                    }
                }
            }
        }
        let first_id = defs[0].id.clone();
        let wanted = if saved.active_space.is_empty() {
            first_id.clone()
        } else {
            saved.active_space.clone()
        };
        *state.current_space.lock().unwrap() = if defs.iter().any(|def| def.id == wanted) {
            wanted
        } else {
            first_id
        };
    }
    if let Some(active) = saved.restored_active() {
        // Flattened the way restore adds them: per space, pins
        // first; entries naming a space that no longer exists
        // join the first space at the end.
        let defs = saved.spaces_or_default();
        let mut flat: Vec<search_core::session::Entry> = Vec::new();
        for def in &defs {
            flat.extend(saved.ordered_in(&def.id));
        }
        let first_id = defs[0].id.clone();
        let orphans: Vec<search_core::session::Entry> = saved
            .tabs
            .iter()
            .filter(|entry| {
                !defs.iter().any(|def| def.id == search_core::session::space_of(entry))
            })
            .cloned()
            .collect();
        flat.extend(orphans);
        // Where the saved front tab lands in that order: the
        // same entry, counting identical twins in file order.
        let raw = &saved.tabs[active];
        let occurrence = saved.tabs[..active].iter().filter(|entry| *entry == raw).count();
        let target_pos = flat
            .iter()
            .enumerate()
            .filter(|(_, entry)| *entry == raw)
            .nth(occurrence)
            .map(|(pos, _)| pos);
        let mut ids: Vec<String> = Vec::new();
        for entry in &flat {
            let space = search_core::session::space_of(entry);
            let space = if defs.iter().any(|def| def.id == space) {
                space
            } else {
                first_id.clone()
            };
            let now_secs = now_ms() / 1000;
            let id = add_tab_pinned(
                &state,
                &entry.url,
                &entry.title,
                false,
                false,
                entry.pinned,
                &entry.name,
                &entry.split_url,
                &space,
                entry.touched.min(now_secs),
                entry.let_go.min(now_secs),
            );
            ids.push(id);
        }
        match target_pos {
            Some(pos) => {
                let space = {
                    let tabs = state.tabs.lock().unwrap();
                    tabs[pos].space.clone()
                };
                *state.current_space.lock().unwrap() = space;
                sync_sidebar_order(&state);
                select_tab(&state, &ids[pos]);
            }
            None => {
                sync_sidebar_order(&state);
                add_tab(&state, &home_url(), "", false, true);
            }
        }
    } else {
        add_tab(&state, &home_url(), "", false, true);
    }
    refresh_space_buttons(&state);
    apply_space_wash(&state);
    // Tabs left alone past their time close at launch too:
    // the clock counts across quits, from the session file.
    close_left_alone(&state);
    window.present();
    // Screenshot runs open Settings on the front window.
    if std::env::var_os("SEARCH_LINUX_OPEN_SETTINGS").is_some() {
        open_settings(&state);
    }
    if std::env::var_os("SEARCH_LINUX_SHOW_PASSWORDS").is_some() {
        open_passwords(&state);
    }
    if std::env::var_os("SEARCH_LINUX_SHOW_IMPORT").is_some() {
        open_import(&state);
    }
    if std::env::var_os("SEARCH_LINUX_IMPORT_TEST").is_some() {
        let mut all = search_core::import::chromium_sources();
        all.extend(search_core::import::mozilla_sources());
        let selections: Vec<ImportSelection> = all
            .into_iter()
            .filter(|source| !search_core::import::profiles_of(source).is_empty())
            .map(|source| ImportSelection {
                source,
                profile: None,
                bookmarks: true,
                history: true,
                passwords: true,
            })
            .collect();
        run_import(&state, selections, None, None);
    }
    if std::env::var_os("SEARCH_LINUX_SHOW_ADDRESS").is_some() {
        state.pill.set_visible(true);
        state.entry.grab_focus();
    }
    match std::env::var("SEARCH_LINUX_OPEN_PANEL").as_deref() {
        Ok("history") => toggle_panel(&state, PanelKind::History, &menu_button),
        Ok("bookmarks") => toggle_panel(&state, PanelKind::Bookmarks, &menu_button),
        Ok("downloads") => toggle_panel(&state, PanelKind::Downloads, &menu_button),
        _ => {}
    }
}

thread_local! {
    /// The running app's state, for the open-files handler: the
    /// window is built once, on this thread, and kept here.
    static SHARED: std::cell::RefCell<Option<Shared>> = const { std::cell::RefCell::new(None) };
}

fn shared_state() -> Option<Shared> {
    SHARED.with(|state| state.borrow().clone())
}

fn main() {
    let app = Application::new(
        Some(APP_ID),
        gtk4::gio::ApplicationFlags::HANDLES_OPEN,
    );
    app.connect_activate(|app| {
        if app.windows().is_empty() {
            build_ui(app);
        }
    });
    app.connect_open(|app, files, _hint| {
        if app.windows().is_empty() {
            build_ui(app);
        }
        if let Some(state) = shared_state() {
            for file in files {
                let uri = file.uri();
                if !uri.is_empty() {
                    add_tab(&state, &uri, "", false, true);
                }
            }
        }
    });
    app.run();
}

