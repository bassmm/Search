//! Search on Linux, first milestone: one window, tabs down the left,
//! an address field, and WebKitGTK pages. Session restore, history,
//! bookmarks, blocking, and settings arrive module by module in
//! `search-core` and on top of this shell.

use std::sync::{Arc, Mutex};

use gtk4::gdk::{Key, ModifierType};
use gtk4::glib::Propagation;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, EventControllerKey, HeaderBar,
    Label, ListBox, ListBoxRow, Orientation, ScrolledWindow, Stack,
};
use webkit6::prelude::*;
use webkit6::WebView;

const APP_ID: &str = "app.search.Linux";

fn home_url() -> String {
    // Lets the screenshot script and headless runs pick the first page.
    std::env::var("SEARCH_LINUX_HOME_URL").unwrap_or_else(|_| "about:blank".to_string())
}

struct TabState {
    id: String,
    web: WebView,
    row: ListBoxRow,
    // Keeps the title label reachable for later tab work (favicon,
    // unread dot); the row hierarchy owns the widget itself.
    #[allow(dead_code)]
    label: Label,
}

struct State {
    stack: Stack,
    list: ListBox,
    entry: Entry,
    tabs: Mutex<Vec<TabState>>,
}

type Shared = Arc<State>;

fn current_web(state: &Shared) -> Option<WebView> {
    let visible = state.stack.visible_child_name()?.to_string();
    state
        .tabs
        .lock()
        .unwrap()
        .iter()
        .find(|tab| tab.id == visible)
        .map(|tab| tab.web.clone())
}

fn select_tab(state: &Shared, id: &str) {
    state.stack.set_visible_child_name(id);
    let row = state
        .tabs
        .lock()
        .unwrap()
        .iter()
        .find(|tab| tab.id == id)
        .map(|tab| tab.row.clone());
    if let Some(row) = row {
        state.list.select_row(Some(&row));
    }
    if let Some(web) = current_web(state) {
        if let Some(uri) = web.uri() {
            state.entry.set_text(uri.as_str());
        }
    }
}

fn add_tab(state: &Shared) {
    let id = format!("tab-{}", next_id());
    let web = WebView::new();

    let row = ListBoxRow::new();
    let row_box = GtkBox::new(Orientation::Horizontal, 6);
    let label = Label::new(Some("New Tab"));
    label.set_hexpand(true);
    label.set_xalign(0.0);
    let close = Button::from_icon_name("window-close-symbolic");
    row_box.append(&label);
    row_box.append(&close);
    row.set_child(Some(&row_box));

    {
        let state = state.clone();
        let id_for_close = id.clone();
        close.connect_clicked(move |_| close_tab(&state, &id_for_close));
    }
    {
        let id_title = id.clone();
        let label_title = label.clone();
        web.connect_notify_local(Some("title"), move |web, _| {
            let title = web.title().unwrap_or_default();
            let text = if title.is_empty() {
                let _ = &id_title;
                "New Tab".to_string()
            } else {
                title.to_string()
            };
            label_title.set_text(&text);
        });
    }
    {
        let state = state.clone();
        let id_load = id.clone();
        let entry = state.entry.clone();
        let stack = state.stack.clone();
        web.connect_load_changed(move |web, event| {
            if event == webkit6::LoadEvent::Finished {
                let _ = &state;
                let visible = stack.visible_child_name().map(|n| n.to_string());
                if visible.as_deref() == Some(id_load.as_str()) {
                    if let Some(uri) = web.uri() {
                        entry.set_text(uri.as_str());
                    }
                }
            }
        });
    }

    state.stack.add_named(&web, Some(&id));
    state.list.append(&row);
    state.tabs.lock().unwrap().push(TabState {
        id: id.clone(),
        web: web.clone(),
        row,
        label,
    });
    select_tab(state, &id);
    web.load_uri(&home_url());
}

fn next_id() -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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
        add_tab(state);
    } else if state.stack.visible_child_name().is_none() {
        let first = state.tabs.lock().unwrap()[0].id.clone();
        select_tab(state, &first);
    }
}

fn build_ui(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Search")
        .default_width(1180)
        .default_height(780)
        .build();

    let header = HeaderBar::new();
    let back = Button::from_icon_name("go-previous-symbolic");
    let forward = Button::from_icon_name("go-next-symbolic");
    let reload = Button::from_icon_name("view-refresh-symbolic");
    let entry = Entry::new();
    entry.set_hexpand(true);
    entry.set_placeholder_text(Some("Search or enter address"));
    let new_tab_button = Button::from_icon_name("tab-new-symbolic");
    new_tab_button.set_tooltip_text(Some("New Tab"));
    header.pack_start(&back);
    header.pack_start(&forward);
    header.pack_start(&reload);
    header.set_title_widget(Some(&entry));
    header.pack_end(&new_tab_button);
    window.set_titlebar(Some(&header));

    let body = GtkBox::new(Orientation::Horizontal, 0);
    let sidebar = GtkBox::new(Orientation::Vertical, 0);
    let list = ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::Single);
    let scroller = ScrolledWindow::new();
    scroller.set_child(Some(&list));
    scroller.set_min_content_width(180);
    scroller.set_min_content_height(200);
    sidebar.append(&scroller);
    let sidebar_new = Button::from_icon_name("tab-new-symbolic");
    sidebar_new.set_tooltip_text(Some("New Tab"));
    sidebar.append(&sidebar_new);
    let stack = Stack::new();
    stack.set_hexpand(true);
    body.append(&sidebar);
    body.append(&stack);
    window.set_child(Some(&body));

    let state: Shared = Arc::new(State {
        stack,
        list: list.clone(),
        entry: entry.clone(),
        tabs: Mutex::new(Vec::new()),
    });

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
            let target = search_core::address::normalize(&entry.text());
            if let Some(web) = current_web(&state) {
                web.load_uri(&target);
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
        new_tab_button.connect_clicked(move |_| add_tab(&state));
    }
    {
        let state = state.clone();
        sidebar_new.connect_clicked(move |_| add_tab(&state));
    }

    // Keyboard: focus the field, new tab, close tab. The full shortcut
    // table from the Mac app arrives with the settings port.
    let keys = EventControllerKey::new();
    {
        let state = state.clone();
        let entry = entry.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let control = modifiers.contains(ModifierType::CONTROL_MASK);
            if !control {
                return Propagation::Proceed;
            }
            match key {
                Key::L => {
                    entry.grab_focus();
                    entry.select_region(0, -1);
                    Propagation::Stop
                }
                Key::T => {
                    add_tab(&state);
                    Propagation::Stop
                }
                Key::W => {
                    if let Some(name) = state.stack.visible_child_name() {
                        close_tab(&state, &name);
                    }
                    Propagation::Stop
                }
                _ => Propagation::Proceed,
            }
        });
    }
    window.add_controller(keys);

    add_tab(&state);
    window.present();
}

fn main() {
    let app = Application::new(Some(APP_ID), gtk4::gio::ApplicationFlags::default());
    app.connect_activate(build_ui);
    app.run();
}
