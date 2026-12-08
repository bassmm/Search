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
    Label, ListBox, ListBoxRow, Orientation, ScrolledWindow, Stack,
};
use search_core::bookmarks::Bookmarks;
use search_core::design::Look;
use search_core::history::History;
use search_core::prefs::Prefs;
use webkit6::prelude::*;
use webkit6::{FindOptions, NetworkSession, UserContentFilter, WebView};

const APP_ID: &str = "app.search.Linux";
const FILTER_ID: &str = "search-starter-v1";

fn home_url() -> String {
    // Lets the screenshot script and headless runs pick the first page.
    std::env::var("SEARCH_LINUX_HOME_URL").unwrap_or_else(|_| "about:blank".to_string())
}

struct TabState {
    id: String,
    web: WebView,
    row: ListBoxRow,
    // Keeps the title label reachable for later tab work (unread dot);
    // the row hierarchy owns the widget itself.
    #[allow(dead_code)]
    label: Label,
    mark: Label,
    private: bool,
    loaded: bool,
    url: String,
    title: String,
    // Keeps a private tab's ephemeral session alive for the tab's life.
    #[allow(dead_code)]
    session: Option<NetworkSession>,
}

struct State {
    window: ApplicationWindow,
    stack: Stack,
    list: ListBox,
    entry: Entry,
    find_bar: GtkBox,
    pill: GtkBox,
    find_entry: Entry,
    find_label: Label,
    bookmark_button: Button,
    completion_model: gtk4::ListStore,
    // Keeps the design stylesheet provider alive and reloadable when
    // the system scheme changes.
    #[allow(dead_code)]
    css: gtk4::CssProvider,
    tabs: Mutex<Vec<TabState>>,
    history: Mutex<History>,
    bookmarks: Mutex<Bookmarks>,
    filter: Mutex<Option<UserContentFilter>>,
    download_sessions: Mutex<Vec<NetworkSession>>,
    prefs: Mutex<Prefs>,
    prefs_path: PathBuf,
    settings_window: Mutex<Option<gtk4::Window>>,
    session_path: PathBuf,
    history_path: PathBuf,
    bookmarks_path: PathBuf,
}

type Shared = Arc<State>;

fn current_tab_id(state: &Shared) -> Option<String> {
    state.stack.visible_child_name().map(|name| name.to_string())
}

fn current_web(state: &Shared) -> Option<WebView> {
    let visible = current_tab_id(state)?;
    state
        .tabs
        .lock()
        .unwrap()
        .iter()
        .find(|tab| tab.id == visible)
        .map(|tab| tab.web.clone())
}

fn save_session(state: &Shared) {
    let visible = current_tab_id(state);
    let tabs = state.tabs.lock().unwrap();
    let mut entries = Vec::new();
    let mut active = 0usize;
    for tab in tabs.iter() {
        if tab.private || tab.url.is_empty() || tab.url == "about:blank" {
            continue;
        }
        if visible.as_deref() == Some(tab.id.as_str()) {
            active = entries.len();
        }
        entries.push(search_core::session::Entry {
            url: tab.url.clone(),
            title: tab.title.clone(),
        });
    }
    let shape = search_core::session::Shape {
        tabs: entries,
        active,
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
            Some(tab) => state.bookmarks.lock().unwrap().contains(&tab.url),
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
}

fn compile_filter(state: &Shared) {
    if !state.prefs.lock().unwrap().blocker_enabled {
        return;
    }
    let dir = search_core::paths::filters_dir();
    let _ = std::fs::create_dir_all(&dir);
    let store = webkit6::UserContentFilterStore::new(&dir.to_string_lossy());
    let json = search_core::shield::default_rules_json();
    let source = gtk4::glib::Bytes::from(json.as_bytes());
    let state_for_save = state.clone();
    let store_for_save = store.clone();
    store.remove(FILTER_ID, None::<&gtk4::gio::Cancellable>, move |_| {
        let state_cb = state_for_save.clone();
        store_for_save.save(FILTER_ID, &source, None::<&gtk4::gio::Cancellable>, move |result| {
            match result {
                Ok(filter) => {
                    *state_cb.filter.lock().unwrap() = Some(filter.clone());
                    let tabs = state_cb.tabs.lock().unwrap();
                    for tab in tabs.iter() {
                        if let Some(manager) = tab.web.user_content_manager() {
                            manager.add_filter(&filter);
                        }
                    }
                }
                Err(error) => eprintln!("content filter failed to compile: {error}"),
            }
        });
    });
}

fn wire_downloads(state: &Shared, session: &NetworkSession) {
    {
        let wired = state.download_sessions.lock().unwrap();
        if wired.iter().any(|wired| wired == session) {
            return;
        }
    }
    let state_dl = state.clone();
    session.connect_download_started(move |_, download| {
        let state_cb = state_dl.clone();
        let window = state_dl.window.clone();
        download.connect_decide_destination(move |download, suggested| {
            let dialog = gtk4::FileDialog::builder()
                .title("Save download")
                .initial_name(suggested)
                .build();
            let dl = download.clone();
            dialog.save(
                Some(&window),
                None::<&gtk4::gio::Cancellable>,
                move |result| match result {
                    Ok(file) => dl.set_destination(&file.uri()),
                    Err(_) => dl.cancel(),
                },
            );
            let _ = &state_cb;
            true
        });
        download.connect_finished(|_| eprintln!("download finished"));
        download.connect_failed(|_, error| eprintln!("download failed: {error}"));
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

fn tab_display(title: &str, url: &str, private: bool) -> String {
    let base = if !title.is_empty() {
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

fn select_tab(state: &Shared, id: &str) {
    state.stack.set_visible_child_name(id);
    let (row, url, needs_load) = {
        let tabs = state.tabs.lock().unwrap();
        let Some(tab) = tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        (tab.row.clone(), tab.url.clone(), !tab.loaded)
    };
    state.list.select_row(Some(&row));
    if needs_load && !url.is_empty() && url != "about:blank" {
        {
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                tab.loaded = true;
            }
        }
        if let Some(web) = current_web(state) {
            web.load_uri(&url);
        }
    }
    if !url.is_empty() {
        state.entry.set_text(&url);
    }
    update_bookmark_icon(state);
    if state.find_bar.is_visible() {
        run_find(state);
    }
    save_session(state);
}

fn add_tab(
    state: &Shared,
    url: &str,
    title: &str,
    private: bool,
    load_now: bool,
) -> String {
    let id = format!("tab-{}", next_id());
    let (web, session) = if private {
        let session = NetworkSession::new_ephemeral();
        (
            WebView::builder().network_session(&session).build(),
            Some(session),
        )
    } else {
        (WebView::new(), None)
    };
    if let Some(filter) = state.filter.lock().unwrap().clone() {
        if let Some(manager) = web.user_content_manager() {
            manager.add_filter(&filter);
        }
    }
    if let Some(tab_session) = &session {
        wire_downloads(state, tab_session);
    } else if let Some(default_session) = web.network_session() {
        wire_downloads(state, &default_session);
    }

    let row = ListBoxRow::new();
    let row_box = GtkBox::new(Orientation::Horizontal, 6);
    let mark = Label::new(Some(&mark_text(title, url)));
    mark.add_css_class("search-tab-mark");
    mark.set_valign(gtk4::Align::Center);
    row_box.append(&mark);
    let label = Label::new(Some(&tab_display(title, url, private)));
    label.add_css_class("search-tab-title");
    label.set_hexpand(true);
    label.set_xalign(0.0);
    label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let close = Button::from_icon_name("window-close-symbolic");
    close.add_css_class("search-tab-close");
    row_box.append(&label);
    row_box.append(&close);
    row.set_child(Some(&row_box));
    {
        let state = state.clone();
        let id_for_close = id.clone();
        close.connect_clicked(move |_| close_tab(&state, &id_for_close));
    }
    {
        let state = state.clone();
        let id_title = id.clone();
        let label_title = label.clone();
        web.connect_notify_local(Some("title"), move |web, _| {
            let title = web.title().unwrap_or_default().to_string();
            let (url, private_tab) = {
                let tabs = state.tabs.lock().unwrap();
                tabs.iter()
                    .find(|tab| tab.id == id_title)
                    .map(|tab| (tab.url.clone(), tab.private))
                    .unwrap_or_default()
            };
            label_title.set_text(&tab_display(&title, &url, private_tab));
            {
                let mut tabs = state.tabs.lock().unwrap();
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_title) {
                    tab.mark.set_text(&mark_text(&title, &tab.url));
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
            if event == webkit6::LoadEvent::Finished {
                let page_url = web.uri().map(|uri| uri.to_string()).unwrap_or_default();
                let page_title = web.title().unwrap_or_default().to_string();
                {
                    let mut tabs = state.tabs.lock().unwrap();
                    if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id_load) {
                        tab.url = page_url.clone();
                        if !page_title.is_empty() {
                            tab.title = page_title.clone();
                        }
                        tab.loaded = true;
                        tab.mark.set_text(&mark_text(&tab.title, &tab.url));
                        tab.label
                            .set_text(&tab_display(&tab.title, &tab.url, tab.private));
                    }
                }
                let visible = stack.visible_child_name().map(|n| n.to_string());
                if visible.as_deref() == Some(id_load.as_str()) {
                    entry.set_text(&page_url);
                    update_bookmark_icon(&state);
                }
                record_history(&state, &id_load);
                save_session(&state);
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

    state.stack.add_named(&web, Some(&id));
    state.list.append(&row);
    state.tabs.lock().unwrap().push(TabState {
        id: id.clone(),
        web: web.clone(),
        row,
        label,
        mark: mark.clone(),
        private,
        loaded: false,
        url: url.to_string(),
        title: title.to_string(),
        session,
    });
    if load_now {
        select_tab(state, &id);
        {
            let mut tabs = state.tabs.lock().unwrap();
            if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                tab.loaded = true;
            }
        }
        web.load_uri(url);
    }
    save_session(state);
    id
}

fn close_tab(state: &Shared, id: &str) {
    let removed = {
        let mut tabs = state.tabs.lock().unwrap();
        let pos = tabs.iter().position(|tab| tab.id == id);
        pos.map(|pos| tabs.remove(pos))
    };
    let Some(tab) = removed else { return };
    state.stack.remove(&tab.web);
    state.list.remove(&tab.row);
    if state.tabs.lock().unwrap().is_empty() {
        add_tab(state, "about:blank", "", false, true);
    } else if state.stack.visible_child_name().is_none() {
        let first = state.tabs.lock().unwrap()[0].id.clone();
        select_tab(state, &first);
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
    state
        .css
        .load_from_string(&search_core::design::stylesheet(dark));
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
        *state.filter.lock().unwrap() = None;
        let tabs = state.tabs.lock().unwrap();
        for tab in tabs.iter() {
            if let Some(manager) = tab.web.user_content_manager() {
                manager.remove_all_filters();
            }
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
    appearance.append(&card);
    stack.add_named(&appearance, Some("appearance"));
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
    general.append(&card);
    stack.add_named(&general, Some("general"));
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
    let note = Label::new(Some(
        "Starter list today. Full lists and per-site pauses come later.",
    ));
    note.add_css_class("search-settings-caption");
    note.set_xalign(0.0);
    note.set_wrap(true);
    card.append(&note);
    privacy.append(&card);
    stack.add_named(&privacy, Some("privacy"));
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

    // The titlebar strip holds the traffic lights and the helm doors
    // over the sidebar's width, as on the Mac, and drags the window
    // everywhere else. There is no header bar across the page, and
    // the address field floats over the page when summoned.
    let titlebar = GtkBox::new(Orientation::Horizontal, 0);
    let helm = GtkBox::new(Orientation::Horizontal, 6);
    helm.set_size_request(
        search_core::design::metrics::SIDE as i32,
        search_core::design::metrics::STRIP as i32,
    );
    helm.set_margin_start(search_core::design::metrics::TRAFFIC_LEAD as i32);
    let close_light = Button::with_label("\u{d7}");
    let min_light = Button::with_label("\u{2013}");
    let max_light = Button::with_label("+");
    for (light, class) in [
        (&close_light, "search-light-close"),
        (&min_light, "search-light-min"),
        (&max_light, "search-light-max"),
    ] {
        light.add_css_class("search-traffic");
        light.add_css_class(class);
        light.set_valign(gtk4::Align::Center);
        helm.append(light);
    }
    let back = Button::from_icon_name("go-previous-symbolic");
    let forward = Button::from_icon_name("go-next-symbolic");
    let reload = Button::from_icon_name("view-refresh-symbolic");
    for door in [&back, &forward, &reload] {
        door.add_css_class("search-door");
        door.set_valign(gtk4::Align::Center);
    }
    helm.append(&back);
    helm.append(&forward);
    helm.append(&reload);
    titlebar.append(&helm);
    let drag = GtkBox::new(Orientation::Horizontal, 0);
    drag.set_hexpand(true);
    titlebar.append(&drag);
    window.set_titlebar(Some(&titlebar));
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

    let body = GtkBox::new(Orientation::Horizontal, 0);
    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    sidebar.add_css_class("search-sidebar");
    sidebar.set_size_request(search_core::design::metrics::SIDE as i32, -1);
    let list = ListBox::new();
    list.add_css_class("search-tabs");
    list.set_selection_mode(gtk4::SelectionMode::Single);
    let scroller = ScrolledWindow::new();
    scroller.add_css_class("search-sidebar-scroll");
    scroller.add_css_class("search-tabs-scroll");
    scroller.set_child(Some(&list));
    scroller.set_min_content_width(search_core::design::metrics::SIDE_MIN as i32);
    scroller.set_vexpand(true);
    scroller.set_min_content_height(200);
    sidebar.append(&scroller);
    let sidebar_new = Button::new();
    sidebar_new.add_css_class("search-door");
    sidebar_new.set_tooltip_text(Some("New Tab"));
    {
        let row = GtkBox::new(Orientation::Horizontal, 6);
        let plus = gtk4::Image::from_icon_name("tab-new-symbolic");
        let new_label = Label::new(Some("New tab"));
        new_label.add_css_class("search-newtab-label");
        new_label.set_xalign(0.0);
        row.append(&plus);
        row.append(&new_label);
        sidebar_new.set_child(Some(&row));
    }
    sidebar.append(&sidebar_new);
    let bottom_row = GtkBox::new(Orientation::Horizontal, 4);
    bottom_row.set_margin_start(8);
    bottom_row.set_margin_end(8);
    bottom_row.set_margin_top(4);
    bottom_row.set_margin_bottom(6);
    let settings_button = Button::from_icon_name("preferences-system-symbolic");
    settings_button.add_css_class("search-door");
    settings_button.set_tooltip_text(Some("Settings"));
    bottom_row.append(&settings_button);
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
    let entry = Entry::new();
    entry.add_css_class("search-entry-plain");
    entry.set_size_request(search_core::design::metrics::FIELD_WIDTH as i32, -1);
    entry.set_placeholder_text(Some("Search or enter address"));
    let bookmark_button = Button::from_icon_name("non-starred-symbolic");
    bookmark_button.add_css_class("search-door");
    bookmark_button.set_tooltip_text(Some("Bookmark this page"));
    pill.append(&entry);
    pill.append(&bookmark_button);
    pill.set_visible(false);
    overlay.add_overlay(&pill);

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

    body.append(&sidebar);
    body.append(&overlay);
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
        pill,
        find_entry: find_entry.clone(),
        find_label,
        bookmark_button: bookmark_button.clone(),
        completion_model,
        css: css_provider.clone(),
        tabs: Mutex::new(Vec::new()),
        history: Mutex::new(History::load(&search_core::paths::history_file())),
        bookmarks: Mutex::new(Bookmarks::load(&search_core::paths::bookmarks_file())),
        filter: Mutex::new(None),
        download_sessions: Mutex::new(Vec::new()),
        prefs: Mutex::new(initial_prefs),
        prefs_path: search_core::paths::prefs_file(),
        settings_window: Mutex::new(None),
        session_path: search_core::paths::session_file(),
        history_path: search_core::paths::history_file(),
        bookmarks_path: search_core::paths::bookmarks_file(),
    });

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
            let template = state.prefs.lock().unwrap().search_template();
            let target = search_core::address::normalize_with_engine(&entry.text(), &template);
            if let Some(web) = current_web(&state) {
                web.load_uri(&target);
            }
            state.pill.set_visible(false);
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
        settings_button.connect_clicked(move |_| open_settings(&state));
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
            match key {
                Key::L => {
                    state.pill.set_visible(true);
                    entry.grab_focus();
                    entry.select_region(0, -1);
                    Propagation::Stop
                }
                Key::T => {
                    add_tab(&state, "about:blank", "", false, true);
                    Propagation::Stop
                }
                Key::W => {
                    if let Some(name) = current_tab_id(&state) {
                        close_tab(&state, &name);
                    }
                    Propagation::Stop
                }
                Key::D => {
                    toggle_bookmark(&state);
                    Propagation::Stop
                }
                Key::F => {
                    show_find(&state);
                    Propagation::Stop
                }
                Key::comma => {
                    open_settings(&state);
                    Propagation::Stop
                }
                _ => Propagation::Proceed,
            }
        });
    }
    window.add_controller(keys);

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
                    provider.load_from_string(&search_core::design::stylesheet(dark));
                }
            },
        );
    }

    refresh_completion(&state);
    compile_filter(&state);

    // Restore last time's tabs dormant, as the Mac app does: only the
    // page in front loads now, the rest load when first shown.
    let saved = search_core::session::read(&state.session_path);
    if let Some(active) = saved.restored_active() {
        for entry in &saved.tabs {
            add_tab(&state, &entry.url, &entry.title, false, false);
        }
        let active_id = state.tabs.lock().unwrap()[active].id.clone();
        select_tab(&state, &active_id);
    } else {
        add_tab(&state, &home_url(), "", false, true);
    }
    window.present();
    // Screenshot runs open Settings on the front window.
    if std::env::var_os("SEARCH_LINUX_OPEN_SETTINGS").is_some() {
        open_settings(&state);
    }
    if std::env::var_os("SEARCH_LINUX_SHOW_ADDRESS").is_some() {
        state.pill.set_visible(true);
        state.entry.grab_focus();
    }
}

fn main() {
    let app = Application::new(Some(APP_ID), gtk4::gio::ApplicationFlags::default());
    app.connect_activate(build_ui);
    app.run();
}

