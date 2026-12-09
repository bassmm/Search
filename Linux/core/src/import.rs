//! Reading what another browser already holds: a port of the
//! Linux-shaped half of the Mac app's `Import.swift` — Chromium
//! family's Bookmarks JSON, History and Login Data, Firefox's
//! places.sqlite tree and its NSS-wrapped logins, the Netscape
//! bookmarks file (in `bookmarks`), and the passwords CSV the
//! Mac's vault takes. SQLite files are read from a copy: the
//! browser they belong to is usually running.

use crate::bookmarks::{Bookmark, Bookmarks};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One kept password from another browser, plaintext in hand on
/// its way to the Secret Service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub host: String,
    pub user: String,
    pub password: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Chromium,
    Mozilla,
}

#[derive(Clone, Debug)]
pub struct Source {
    pub name: &'static str,
    pub kind: Kind,
    /// The browser's data root (its User Data folder).
    pub root: PathBuf,
    /// Secret Service application names its Safe Storage password
    /// may be kept under (Chromium-like browsers on Linux).
    pub app_names: &'static [&'static str],
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The Chromium-family browsers with a Linux data folder.
pub fn chromium_sources() -> Vec<Source> {
    let base = home().join(".config");
    [
        ("Chromium", "chromium", &["chromium"][..]),
        ("Google Chrome", "google-chrome", &["google-chrome", "chrome"][..]),
        ("Brave", "BraveSoftware/Brave-Browser", &["brave"][..]),
        ("Microsoft Edge", "microsoft-edge", &["microsoft-edge", "edge"][..]),
        ("Vivaldi", "vivaldi", &["vivaldi"][..]),
        ("Opera", "opera", &["opera"][..]),
    ]
    .iter()
    .map(|(name, folder, apps)| Source {
        name,
        kind: Kind::Chromium,
        root: base.join(folder),
        app_names: apps,
    })
    .collect()
}

/// Firefox and its Gecko kin. Current Firefox keeps its
/// profiles under the XDG config directory; older builds used
/// ~/.mozilla/firefox. Both are offered.
pub fn mozilla_sources() -> Vec<Source> {
    let source = |root: PathBuf| Source {
        name: "Firefox",
        kind: Kind::Mozilla,
        root,
        app_names: &["firefox"],
    };
    vec![
        source(home().join(".mozilla").join("firefox")),
        source(home().join(".config").join("mozilla").join("firefox")),
    ]
}

/// Every profile folder of a source: a folder holding any of the
/// files an import reads. The root itself counts (Opera keeps its
/// only profile there), as on the Mac.
pub fn profiles_of(source: &Source) -> Vec<PathBuf> {
    let markers: &[&str] = match source.kind {
        Kind::Chromium => &["Login Data", "Bookmarks", "History"],
        Kind::Mozilla => &["places.sqlite"],
    };
    let has_markers = |dir: &Path| markers.iter().any(|name| dir.join(name).exists());
    let mut out = Vec::new();
    if has_markers(&source.root) {
        out.push(source.root.clone());
    }
    if source.kind == Kind::Mozilla {
        // profiles.ini names them; a scan finds the rest.
        let named = mozilla_ini_profiles(&source.root);
        for dir in named {
            if has_markers(&dir) && !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(&source.root) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            if has_markers(&dir) && !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

fn mozilla_ini_profiles(root: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(root.join("profiles.ini")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("Path=") else {
            continue;
        };
        let path = PathBuf::from(rest);
        out.push(if path.is_absolute() { path } else { root.join(path) });
    }
    out
}

/// Copy a database (with its -wal and -shm beside it) to a
/// temporary file the import can read while the other browser is
/// running. `None` when the file cannot be found or copied.
pub fn snapshot(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("search-import-{stamp}"));
    std::fs::create_dir_all(&dir).ok()?;
    let copy = dir.join(path.file_name()?);
    std::fs::copy(path, &copy).ok()?;
    for suffix in ["-wal", "-shm"] {
        let side = with_suffix(path, suffix);
        if side.exists() {
            let _ = std::fs::copy(&side, with_suffix(&copy, suffix));
        }
    }
    Some(copy)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut text = path.as_os_str().to_os_string();
    text.push(suffix);
    PathBuf::from(text)
}

fn open_readonly(copy: &Path) -> Option<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        copy,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .ok()
}

/// Merge imported bookmarks into the store: sites by address (an
/// import never duplicates or moves what is kept), folders merged
/// by title with their children merged the same way. Returns how
/// many sites were added.
pub fn merge_bookmarks(store: &mut Bookmarks, imported: Vec<Bookmark>) -> usize {
    fn merge_into(nodes: &mut Vec<Bookmark>, incoming: Vec<Bookmark>, added: &mut usize) {
        for node in incoming {
            match node {
                Bookmark::Site { title, url } => {
                    if crate::history::is_web(&url) {
                        fn has(nodes: &[Bookmark], url: &str) -> bool {
                            nodes.iter().any(|node| match node {
                                Bookmark::Site { url: u, .. } => u == url,
                                Bookmark::Folder { children, .. } => has(children, url),
                            })
                        }
                        if !has(nodes, &url) {
                            nodes.push(Bookmark::Site { title, url });
                            *added += 1;
                        }
                    }
                }
                Bookmark::Folder { title, children } => {
                    let existing = nodes.iter_mut().find_map(|node| match node {
                        Bookmark::Folder { title: t, children: c } if *t == title => Some(c),
                        _ => None,
                    });
                    match existing {
                        Some(children_in_place) => merge_into(children_in_place, children, added),
                        None => {
                            let mut fresh = Vec::new();
                            merge_into(&mut fresh, children, added);
                            if !fresh.is_empty() {
                                nodes.push(Bookmark::Folder { title, children: fresh });
                            }
                        }
                    }
                }
            }
        }
    }
    let mut added = 0;
    merge_into(&mut store.roots, imported, &mut added);
    added
}

// MARK: - Chromium

/// The bookmark tree in a Chromium "Bookmarks" file: the bar's
/// pages at the top level, Other and Mobile as folders, as the
/// Mac's `bookmarkRead` lays them out.
pub fn chromium_bookmarks(text: &str) -> Vec<Bookmark> {
    let Ok(top) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(roots) = top.get("roots") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(children) = roots.pointer("/bookmark_bar/children").and_then(|v| v.as_array()) {
        out.extend(chromium_nodes(children));
    }
    for (key, title) in [("other", "Other"), ("synced", "Mobile")] {
        if let Some(children) = roots.pointer(&format!("/{key}/children")).and_then(|v| v.as_array()) {
            let kids = chromium_nodes(children);
            if !kids.is_empty() {
                out.push(Bookmark::Folder {
                    title: title.to_string(),
                    children: kids,
                });
            }
        }
    }
    out
}

fn chromium_nodes(raw: &[serde_json::Value]) -> Vec<Bookmark> {
    raw.iter()
        .filter_map(|entry| {
            let name = entry.get("name").and_then(|v| v.as_str()).unwrap_or("");
            match entry.get("type").and_then(|v| v.as_str()) {
                Some("folder") => {
                    let kids = entry
                        .get("children")
                        .and_then(|v| v.as_array())
                        .map(|kids| chromium_nodes(kids))
                        .unwrap_or_default();
                    Some(Bookmark::Folder {
                        title: name.to_string(),
                        children: kids,
                    })
                }
                Some("url") => {
                    let url = entry.get("url").and_then(|v| v.as_str()).unwrap_or("");
                    if crate::history::is_web(url) {
                        Some(Bookmark::Site {
                            title: name.to_string(),
                            url: url.to_string(),
                        })
                    } else {
                        None
                    }
                }
                _ => None,
            }
        })
        .collect()
}

/// (url, title, last visit unix seconds) from a Chromium History
/// copy, newest first, at most `limit`.
pub fn chromium_history(copy: &Path, limit: usize) -> Vec<(String, String, u64)> {
    let Some(db) = open_readonly(copy) else {
        return Vec::new();
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT url, title, last_visit_time FROM urls WHERE title != '' ORDER BY last_visit_time DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([limit as i64], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            chromium_time(row.get::<_, i64>(2).unwrap_or(0)),
        ))
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

/// Chromium stores microseconds since 1601.
fn chromium_time(micros_1601: i64) -> u64 {
    if micros_1601 <= 0 {
        return 0;
    }
    ((micros_1601 / 1_000_000) - 11_644_473_600).max(0) as u64
}

/// The saved logins in a Chromium Login Data copy, unwrapped with
/// the browser's sixteen-byte key (see `chromium_key`). Sites the
/// browser was told never to ask about come back too, as hosts.
pub fn chromium_logins(copy: &Path, key: &[u8]) -> Vec<Login> {
    let Some(db) = open_readonly(copy) else {
        return Vec::new();
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT origin_url, username_value, password_value FROM logins WHERE blacklisted_by_user = 0",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, Vec<u8>>(2).unwrap_or_default(),
        ))
    });
    let Ok(rows) = rows else { return Vec::new() };
    let mut out = Vec::new();
    for (origin, user, blob) in rows.flatten() {
        let Some(password) = chromium_unwrap(&blob, key) else {
            continue;
        };
        if password.is_empty() {
            continue;
        }
        let Some(host) = crate::prefs::host_of(&origin) else {
            continue;
        };
        out.push(Login {
            host: bare(host),
            user,
            password,
        });
    }
    out
}

fn bare(host: String) -> String {
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

/// The sixteen-byte key from a Chromium "Local State": the
/// os_crypt key, base64 past a "v11" prefix, CBC-wrapped with the
/// keyring passphrase stretched the way Chromium stretches it.
/// `None` when the file or the shape is not what Linux writes.
pub fn chromium_key(local_state_text: &str, passphrase: &str) -> Option<[u8; 16]> {
    let top: serde_json::Value = serde_json::from_str(local_state_text).ok()?;
    let encoded = top.pointer("/os_crypt/encrypted_key")?.as_str()?;
    let blob = base64_decode(encoded)?;
    let body = blob.strip_prefix(b"v11")?;
    let stretched = stretch(passphrase);
    let plain = aes_cbc_decrypt(body, &stretched, &[0x20u8; 16])?;
    plain.as_slice().try_into().ok()
}

/// Chromium's recipe, unchanged for a decade: PBKDF2-HMAC-SHA1,
/// salt "saltysalt", 1003 rounds, sixteen bytes out. An empty
/// passphrase leaves zeroes (the Mac does the same).
pub fn stretch(passphrase: &str) -> [u8; 16] {
    use hmac::Hmac;
    use sha1::Sha1;
    if passphrase.is_empty() {
        return [0u8; 16];
    }
    let mut out = [0u8; 16];
    let _ = pbkdf2::pbkdf2::<Hmac<Sha1>>(passphrase.as_bytes(), b"saltysalt", 1003, &mut out);
    out
}

/// Linux Chromium's basic password store: the same stretching
/// with a single round, under the keyring passphrase, or
/// Chromium's own fallback when the keyring has none. Linux
/// builds write no Local State key beside it, so this is the
/// key their password blobs unwrap with. Verified against a
/// profile a current Chrome wrote.
pub fn linux_basic_key(passphrase: &str) -> [u8; 16] {
    use hmac::Hmac;
    use sha1::Sha1;
    let passphrase = if passphrase.is_empty() {
        "peanuts"
    } else {
        passphrase
    };
    let mut out = [0u8; 16];
    let _ = pbkdf2::pbkdf2::<Hmac<Sha1>>(passphrase.as_bytes(), b"saltysalt", 1, &mut out);
    out
}

/// One Chromium password blob: "v10" AES-128-GCM under the Local
/// State key on Linux today; older CBC under the stretched
/// passphrase still unwraps.
fn chromium_unwrap(blob: &[u8], key: &[u8]) -> Option<String> {
    use aes_gcm::aead::{Aead, KeyInit};
    if blob.len() > 3 && &blob[..3] == b"v10" {
        let body = &blob[3..];
        if body.len() > 12 {
            let (nonce, ciphertext) = body.split_at(12);
            if let Ok(cipher) = aes_gcm::Aes128Gcm::new_from_slice(key) {
                if let Ok(plain) = cipher.decrypt(aes_gcm::Nonce::from_slice(nonce), ciphertext) {
                    if let Ok(text) = String::from_utf8(plain) {
                        return Some(text);
                    }
                }
            }
        }
        // Fall through to CBC: some builds wrote v10 that way.
    }
    if blob.len() > 3 && (&blob[..3] == b"v10" || &blob[..3] == b"v11") {
        let plain = aes_cbc_decrypt(&blob[3..], key, &[0x20u8; 16])?;
        if let Ok(text) = String::from_utf8(plain.clone()) {
            return Some(text);
        }
        if plain.len() > 32 {
            if let Ok(text) = String::from_utf8(plain[32..].to_vec()) {
                return Some(text);
            }
        }
    }
    None
}

// MARK: - Mozilla

/// The bookmark tree in a places.sqlite copy, rebuilt from the
/// flat rows as the Mac does: toolbar and menu pages at the top,
/// Other and Mobile as folders, the tags folder left out.
pub fn mozilla_bookmarks(copy: &Path) -> Vec<Bookmark> {
    let Some(db) = open_readonly(copy) else {
        return Vec::new();
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT b.id, b.type, b.parent, b.title, p.url, b.guid \
         FROM moz_bookmarks b LEFT JOIN moz_places p ON b.fk = p.id \
         WHERE b.type IN (1, 2) ORDER BY b.position ASC",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0).unwrap_or_default(),
            row.get::<_, i64>(1).unwrap_or_default(),
            row.get::<_, i64>(2).unwrap_or_default(),
            row.get::<_, String>(3).unwrap_or_default(),
            row.get::<_, Option<String>>(4).unwrap_or_default(),
            row.get::<_, String>(5).unwrap_or_default(),
        ))
    });
    let Ok(rows) = rows else { return Vec::new() };
    let items: Vec<(i64, i64, i64, String, Option<String>, String)> = rows.flatten().collect();

    let mut by_parent: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut by_guid: HashMap<&str, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        by_parent.entry(item.2).or_default().push(index);
        if !item.5.is_empty() {
            by_guid.insert(item.5.as_str(), index);
        }
    }
    let mut taken = std::collections::HashSet::new();
    fn children(
        items: &[(i64, i64, i64, String, Option<String>, String)],
        by_parent: &HashMap<i64, Vec<usize>>,
        taken: &mut std::collections::HashSet<i64>,
        parent: i64,
        depth: usize,
    ) -> Vec<Bookmark> {
        if depth >= 64 {
            return Vec::new();
        }
        by_parent
            .get(&parent)
            .map(|indexes| {
                indexes
                    .iter()
                    .filter_map(|&index| {
                        let item = &items[index];
                        if item.1 == 1 {
                            let url = item.4.as_deref()?;
                            if crate::history::is_web(url) {
                                Some(Bookmark::Site {
                                    title: item.3.clone(),
                                    url: url.to_string(),
                                })
                            } else {
                                None
                            }
                        } else if item.1 == 2 && item.5 != "tags________" && taken.insert(item.0) {
                            Some(Bookmark::Folder {
                                title: if item.3.is_empty() {
                                    "Folder".to_string()
                                } else {
                                    item.3.clone()
                                },
                                children: children(items, by_parent, taken, item.0, depth + 1),
                            })
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    let mut out = Vec::new();
    if let Some(&index) = by_guid.get("toolbar_____") {
        out.extend(children(&items, &by_parent, &mut taken, items[index].0, 0));
    }
    if let Some(&index) = by_guid.get("menu________") {
        out.extend(children(&items, &by_parent, &mut taken, items[index].0, 0));
    }
    for (guid, title) in [("unfiled_____", "Other"), ("mobile______", "Mobile")] {
        if let Some(&index) = by_guid.get(guid) {
            let kids = children(&items, &by_parent, &mut taken, items[index].0, 0);
            if !kids.is_empty() {
                out.push(Bookmark::Folder {
                    title: title.to_string(),
                    children: kids,
                });
            }
        }
    }
    out
}

/// (url, title, last visit unix seconds) from a places.sqlite
/// copy, newest first, at most `limit`.
pub fn mozilla_history(copy: &Path, limit: usize) -> Vec<(String, String, u64)> {
    let Some(db) = open_readonly(copy) else {
        return Vec::new();
    };
    let Ok(mut stmt) = db.prepare(
        "SELECT url, title, last_visit_date FROM moz_places \
         WHERE hidden = 0 AND visit_count > 0 AND last_visit_date IS NOT NULL \
         AND (url LIKE 'http:%' OR url LIKE 'https:%') \
         ORDER BY last_visit_date DESC LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([limit as i64], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            (row.get::<_, i64>(2).unwrap_or(0) / 1_000_000).max(0) as u64,
        ))
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

#[derive(Debug, PartialEq, Eq)]
pub enum MozillaTrouble {
    /// A primary password stands in the way; export CSV instead.
    PrimaryPassword,
    Unreadable,
}

/// Firefox's saved logins from a profile folder: the empty
/// primary password checked against key4.db, the master key
/// unwrapped, each login field decrypted. Hosts the browser was
/// told never to ask about come back in the second element.
pub fn mozilla_logins(profile: &Path) -> Result<(Vec<Login>, Vec<String>), MozillaTrouble> {
    // Newer Firefox keeps logins in logins.db (loginsL), each
    // row's secrets JWE-wrapped under the same key4 key. A
    // profile with no saved logins may have no SDR key yet;
    // that is an empty result, not a failure.
    if profile.join("logins.db").exists() {
        if mozilla_logins_db_rows(profile) == Some(0) {
            return Ok((Vec::new(), Vec::new()));
        }
        let key4_copy = snapshot(&profile.join("key4.db")).ok_or(MozillaTrouble::Unreadable)?;
        let master = mozilla_master_key(&key4_copy)?;
        return mozilla_logins_db(profile, &master);
    }
    let key4_copy = snapshot(&profile.join("key4.db")).ok_or(MozillaTrouble::Unreadable)?;
    let master = mozilla_master_key(&key4_copy)?;
    let text = std::fs::read_to_string(profile.join("logins.json"))
        .map_err(|_| MozillaTrouble::Unreadable)?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| MozillaTrouble::Unreadable)?;
    let mut never = Vec::new();
    if let Some(hosts) = doc.get("disabledHosts").and_then(|v| v.as_array()) {
        for host in hosts.iter().filter_map(|v| v.as_str()) {
            if let Some(clean) = crate::prefs::host_of(host) {
                never.push(bare(clean));
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(entries) = doc.get("logins").and_then(|v| v.as_array()) {
        for entry in entries {
            let origin = entry.get("hostname").and_then(|v| v.as_str()).unwrap_or("");
            let Some(host) = crate::prefs::host_of(origin) else {
                continue;
            };
            let (Some(user_b64), Some(pass_b64)) = (
                entry.get("encryptedUsername").and_then(|v| v.as_str()),
                entry.get("encryptedPassword").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let (Some(user), Some(password)) = (
                mozilla_decrypt_login(user_b64, &master),
                mozilla_decrypt_login(pass_b64, &master),
            ) else {
                continue;
            };
            if password.is_empty() {
                continue;
            }
            let login = Login {
                host: bare(host),
                user,
                password,
            };
            if seen.insert(format!("{}\n{}", login.host, login.user)) {
                out.push(login);
            }
        }
    }
    Ok((out, never))
}

fn mozilla_master_key(key4_copy: &Path) -> Result<Vec<u8>, MozillaTrouble> {
    let db = open_readonly(key4_copy).ok_or(MozillaTrouble::Unreadable)?;
    let Ok(mut stmt) = db.prepare("SELECT item1, item2 FROM metaData WHERE id = 'password'") else {
        return Err(MozillaTrouble::Unreadable);
    };
    let row = stmt.query_row([], |row| {
        Ok((
            row.get::<_, Vec<u8>>(0).unwrap_or_default(),
            row.get::<_, Vec<u8>>(1).unwrap_or_default(),
        ))
    });
    let (global_salt, item2) = row.map_err(|_| MozillaTrouble::Unreadable)?;
    if global_salt.is_empty() || item2.is_empty() {
        return Err(MozillaTrouble::Unreadable);
    }
    let check = nss_unwrap(&item2, &global_salt, b"")
        .ok_or(MozillaTrouble::PrimaryPassword)?;
    if !check.starts_with(b"password-check") {
        return Err(MozillaTrouble::PrimaryPassword);
    }
    let wanted = {
        let mut id = vec![0xf8u8];
        id.resize(15, 0);
        id.push(0x01);
        id
    };
    let Ok(mut stmt) = db.prepare("SELECT a11, a102 FROM nssPrivate") else {
        return Err(MozillaTrouble::Unreadable);
    };
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, Vec<u8>>(0).unwrap_or_default(),
            row.get::<_, Vec<u8>>(1).unwrap_or_default(),
        ))
    });
    let Ok(rows) = rows else {
        return Err(MozillaTrouble::Unreadable);
    };
    // The classic SDR row is found by its key id; current NSS
    // builds store it under another id, so any row whose value
    // unwraps to a 32-byte key will do.
    let mut fallback: Option<Vec<u8>> = None;
    for (a11, a102) in rows.flatten() {
        if a11.is_empty() {
            continue;
        }
        if a102 == wanted {
            return nss_unwrap(&a11, &global_salt, b"").ok_or(MozillaTrouble::Unreadable);
        }
        if fallback.is_none() {
            if let Some(key) = nss_unwrap(&a11, &global_salt, b"") {
                if key.len() == 32 {
                    fallback = Some(key);
                }
            }
        }
    }
    fallback.ok_or(MozillaTrouble::Unreadable)
}

fn mozilla_decrypt_login(b64: &str, master: &[u8]) -> Option<String> {
    let blob = base64_decode(b64)?;
    let outer = tlv(&blob, 0)?;
    let parts = items(&outer.1);
    if parts.len() != 3 {
        return None;
    }
    let cipher = items(&parts[1].1);
    if cipher.len() != 2 {
        return None;
    }
    let iv = &cipher[1].1;
    let ct = &parts[2].1;
    let plain = if oid(&cipher[0].1) == "2.16.840.1.101.3.4.1.42" {
        let real_iv: Vec<u8> = if iv.len() == 14 {
            let mut v = vec![0x04, 0x0e];
            v.extend_from_slice(iv);
            v
        } else {
            iv.clone()
        };
        aes_cbc_decrypt(ct, master, &real_iv)
    } else {
        des_cbc_decrypt(ct, &master[..24.min(master.len())], iv)
    }?;
    String::from_utf8(plain).ok()
}

fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    let translated: String = text
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();
    base64_decode(&translated)
}

/// One JWE compact blob (alg "dir", enc A256GCM) opened with the
/// direct key: header.encrypted-key.iv.ciphertext.tag. The
/// header segment is the additional authenticated data, as JOSE
/// prescribes; a blob that refuses it is tried without.
fn jwe_a256gcm_decrypt(compact: &str, key: &[u8]) -> Option<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    let parts: Vec<&str> = compact.split('.').collect();
    if parts.len() != 5 || key.len() != 32 {
        return None;
    }
    let header = b64url_decode(parts[0])?;
    let header: serde_json::Value = serde_json::from_slice(&header).ok()?;
    if header.get("enc").and_then(|v| v.as_str()) != Some("A256GCM") {
        return None;
    }
    let iv = b64url_decode(parts[2])?;
    let mut payload = b64url_decode(parts[3])?;
    payload.extend_from_slice(&b64url_decode(parts[4])?);
    let Ok(cipher) = aes_gcm::Aes256Gcm::new_from_slice(key) else {
        return None;
    };
    if let Ok(plain) = cipher.decrypt(
        aes_gcm::Nonce::from_slice(&iv),
        Payload {
            msg: &payload,
            aad: parts[0].as_bytes(),
        },
    ) {
        return Some(plain);
    }
    cipher
        .decrypt(aes_gcm::Nonce::from_slice(&iv), payload.as_slice())
        .ok()
}

/// How many live rows a logins.db holds, when it can be read.
fn mozilla_logins_db_rows(profile: &Path) -> Option<usize> {
    let copy = snapshot(&profile.join("logins.db"))?;
    let db = open_readonly(&copy)?;
    let count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM loginsL WHERE is_deleted = 0",
            [],
            |row| row.get(0),
        )
        .ok()?;
    usize::try_from(count).ok()
}

/// Logins from a logins.db copy: each row's secFields JWE opened
/// with the key4 master key, its JSON carrying the credentials.
fn mozilla_logins_db(
    profile: &Path,
    master: &[u8],
) -> Result<(Vec<Login>, Vec<String>), MozillaTrouble> {
    let Some(copy) = snapshot(&profile.join("logins.db")) else {
        return Err(MozillaTrouble::Unreadable);
    };
    let Some(db) = open_readonly(&copy) else {
        return Err(MozillaTrouble::Unreadable);
    };
    let query = "SELECT origin, secFields FROM loginsL WHERE is_deleted = 0";
    let Ok(mut stmt) = db.prepare(query) else {
        return Err(MozillaTrouble::Unreadable);
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
        ))
    }) else {
        return Err(MozillaTrouble::Unreadable);
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (origin, sec_fields) in rows.flatten() {
        let Some(host) = crate::prefs::host_of(&origin) else {
            continue;
        };
        let Some(plain) = jwe_a256gcm_decrypt(&sec_fields, master) else {
            continue;
        };
        let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&plain) else {
            continue;
        };
        let user = doc
            .get("u")
            .or_else(|| doc.get("username"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let password = doc
            .get("p")
            .or_else(|| doc.get("password"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if password.is_empty() {
            continue;
        }
        let login = Login {
            host: bare(host),
            user,
            password,
        };
        if seen.insert(format!("{}\n{}", login.host, login.user)) {
            out.push(login);
        }
    }
    Ok((out, Vec::new()))
}

/// One key4.db entry unwrapped with the (empty) primary password:
/// PBES2 (PBKDF2-HMAC-SHA256, AES-256-CBC) or the older
/// PBE-SHA1-3DES chain, as the DER around the ciphertext says.
fn nss_unwrap(blob: &[u8], global_salt: &[u8], password: &[u8]) -> Option<Vec<u8>> {
    use hmac::Hmac;
    use sha1::{Digest, Sha1};
    use sha2::Sha256;
    let outer = tlv(blob, 0)?;
    let top = items(&outer.1);
    if top.len() != 2 {
        return None;
    }
    let algo = items(&top[0].1);
    if algo.len() != 2 {
        return None;
    }
    let algo_oid = oid(&algo[0].1);
    let ciphertext = &top[1].1;
    if algo_oid == "1.2.840.113549.1.5.13" {
        let params = items(&algo[1].1);
        if params.len() != 2 {
            return None;
        }
        let kdf = items(&params[0].1);
        if kdf.len() != 2 {
            return None;
        }
        let kp = items(&kdf[1].1);
        if kp.len() < 2 || kp[1].1.len() > 4 {
            return None;
        }
        let entry_salt = &kp[0].1;
        let rounds = integer(&kp[1].1);
        if !(1..=10_000_000).contains(&rounds) || entry_salt.is_empty() {
            return None;
        }
        let enc = items(&params[1].1);
        if enc.len() != 2 {
            return None;
        }
        // NSS's passwordToKey hashes salt+password with SHA1
        // (SHA384 when the salt is that long) before PBKDF2;
        // older derivations used SHA256. Try the current one
        // first, then the older.
        let mut joined = global_salt.to_vec();
        joined.extend_from_slice(password);
        let mut candidates: Vec<Vec<u8>> = Vec::new();
        if global_salt.len() == 48 {
            candidates.push(sha2::Sha384::digest(&joined).to_vec());
        } else {
            candidates.push(Sha1::digest(&joined).to_vec());
        }
        candidates.push(Sha256::digest(&joined).to_vec());
        let mut iv = vec![0x04, 0x0e];
        iv.extend_from_slice(&enc[1].1);
        for ck in &candidates {
            let mut key = vec![0u8; 32];
            let _ = pbkdf2::pbkdf2::<Hmac<Sha256>>(ck, entry_salt, rounds as u32, &mut key);
            if let Some(plain) = aes_cbc_decrypt(ciphertext, &key, &iv) {
                return Some(plain);
            }
        }
        None
    } else if algo_oid == "1.2.840.113549.1.12.5.1.3" {
        let params = items(&algo[1].1);
        let entry_salt = params.first().map(|p| p.1.clone())?;
        let mut hp_input = global_salt.to_vec();
        hp_input.extend_from_slice(password);
        let hp = Sha1::digest(&hp_input);
        let mut chp_input = hp.to_vec();
        chp_input.extend_from_slice(&entry_salt);
        let chp = Sha1::digest(&chp_input);
        let mut pes = entry_salt.clone();
        pes.resize(20, 0);
        pes.truncate(20);
        let hmac_sha1 = |key: &[u8], msg: &[u8]| -> Vec<u8> {
            use hmac::Mac;
            let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("hmac key");
            mac.update(msg);
            mac.finalize().into_bytes().to_vec()
        };
        let mut k1_input = pes.clone();
        k1_input.extend_from_slice(&entry_salt);
        let k1 = hmac_sha1(&chp, &k1_input);
        let tk = hmac_sha1(&chp, &pes);
        let mut k2_input = tk.clone();
        k2_input.extend_from_slice(&entry_salt);
        let k2 = hmac_sha1(&chp, &k2_input);
        let mut k = k1;
        k.extend_from_slice(&k2);
        des_cbc_decrypt(ciphertext, &k[..24], &k[k.len() - 8..])
    } else {
        None
    }
}

// MARK: - passwords CSV

/// A passwords CSV as Google/Chrome/Firefox export it:
/// name,url,username,password,note (or login_uri headers).
pub fn parse_passwords_csv(text: &str) -> Vec<Login> {
    let rows = csv_rows(text);
    if rows.is_empty() {
        return Vec::new();
    }
    let header: Vec<String> = rows[0].iter().map(|c| c.to_lowercase()).collect();
    let column = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let (Some(_name_at), Some(url_at), Some(user_at), Some(pass_at)) = (
        column(&["name"]),
        column(&["url", "login_uri", "website", "site"]),
        column(&["username", "login_username"]),
        column(&["password", "login_password"]),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in &rows[1..] {
        let get = |index: usize| row.get(index).cloned().unwrap_or_default();
        let url = get(url_at);
        let password = get(pass_at);
        if password.is_empty() {
            continue;
        }
        let Some(host) = crate::prefs::host_of(&url)
            .or_else(|| crate::prefs::host_of(&format!("https://{url}")))
        else {
            continue;
        };
        out.push(Login {
            host: bare(host),
            user: get(user_at),
            password,
        });
    }
    out
}

fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => quoted = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {}
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

// MARK: - small crypto and encoding helpers

/// Decode standard base64 (the forgiving kind: padding optional,
/// stray whitespace ignored). For data URLs and otherwise.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    base64_decode(text)
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (index, ch) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        table[*ch as usize] = index as u8;
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for &byte in text.as_bytes() {
        if byte == b'=' {
            break;
        }
        let value = table[byte as usize];
        if value == 255 {
            continue;
        }
        acc = (acc << 6) | value as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}

/// AES-CBC decryption with PKCS#7 unpadding, for a 16-, 24-, or
/// 32-byte key. A hand-rolled CBC over the block cipher keeps the
/// dependency surface to `aes` itself.
fn aes_cbc_decrypt(data: &[u8], key: &[u8], iv: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 || iv.len() != 16 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    let mut prev = iv.to_vec();
    match key.len() {
        16 => cbc_blocks::<aes::Aes128>(data, key, &mut prev, &mut out),
        24 => cbc_blocks::<aes::Aes192>(data, key, &mut prev, &mut out),
        32 => cbc_blocks::<aes::Aes256>(data, key, &mut prev, &mut out),
        _ => return None,
    }
    unpad7(out)
}

fn cbc_blocks<B>(data: &[u8], key: &[u8], prev: &mut [u8], out: &mut Vec<u8>)
where
    B: cipher::BlockDecrypt + cipher::KeyInit,
{
    let cipher = B::new_from_slice(key).expect("key length checked by caller");
    for chunk in data.chunks_exact(16) {
        let mut block = cipher::generic_array::GenericArray::clone_from_slice(chunk);
        cipher.decrypt_block(&mut block);
        for (byte, p) in block.iter_mut().zip(prev.iter()) {
            *byte ^= *p;
        }
        out.extend_from_slice(&block);
        prev.copy_from_slice(chunk);
    }
}

/// 3DES-EDE CBC decryption (encrypt with K1, decrypt with K2,
/// encrypt with K3 reversed for decryption), PKCS#7 unpadded.
/// `des` gives the single-DES blocks; the EDE walk is by hand.
fn des_cbc_decrypt(data: &[u8], key: &[u8], iv: &[u8]) -> Option<Vec<u8>> {
    use cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    if data.is_empty() || data.len() % 8 != 0 || iv.len() != 8 || key.len() < 24 {
        return None;
    }
    let k1 = des::Des::new_from_slice(&key[0..8]).ok()?;
    let k2 = des::Des::new_from_slice(&key[8..16]).ok()?;
    let k3 = des::Des::new_from_slice(&key[16..24]).ok()?;
    let mut out = Vec::with_capacity(data.len());
    let mut prev = iv.to_vec();
    for chunk in data.chunks_exact(8) {
        let mut block = cipher::generic_array::GenericArray::clone_from_slice(chunk);
        k3.decrypt_block(&mut block);
        k2.encrypt_block(&mut block);
        k1.decrypt_block(&mut block);
        for (byte, p) in block.iter_mut().zip(prev.iter()) {
            *byte ^= *p;
        }
        out.extend_from_slice(&block);
        prev.copy_from_slice(chunk);
    }
    unpad7(out)
}

fn unpad7(mut data: Vec<u8>) -> Option<Vec<u8>> {
    let pad = *data.last()? as usize;
    if pad == 0 || pad > 16 || pad > data.len() {
        return None;
    }
    if data[data.len() - pad..].iter().any(|byte| *byte as usize != pad) {
        return None;
    }
    data.truncate(data.len() - pad);
    Some(data)
}

/// One DER element at an offset: tag, content bytes, next offset.
/// The same small walk the Mac's `tlv` makes.
fn tlv(data: &[u8], start: usize) -> Option<(u8, Vec<u8>, usize)> {
    let tag = *data.get(start)?;
    let mut index = start + 1;
    let mut len = *data.get(index)? as usize;
    index += 1;
    if len & 0x80 != 0 {
        let count = len & 0x7f;
        if count == 0 || count > 4 || index + count > data.len() {
            return None;
        }
        len = 0;
        for _ in 0..count {
            len = (len << 8) | *data.get(index)? as usize;
            index += 1;
        }
    }
    if index + len > data.len() {
        return None;
    }
    Some((tag, data[index..index + len].to_vec(), index + len))
}

fn items(body: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut index = 0;
    while let Some((tag, content, next)) = tlv(body, index) {
        out.push((tag, content));
        index = next;
    }
    out
}

fn oid(body: &[u8]) -> String {
    let Some(&first) = body.first() else {
        return String::new();
    };
    let mut parts = vec![(first / 40) as u64, (first % 40) as u64];
    let mut value: u64 = 0;
    for &byte in &body[1..] {
        value = (value << 7) | (byte & 0x7f) as u64;
        if byte & 0x80 == 0 {
            parts.push(value);
            value = 0;
        }
    }
    parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".")
}

fn integer(body: &[u8]) -> u64 {
    body.iter().fold(0u64, |acc, byte| (acc << 8) | *byte as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_bookmarks_flatten_the_bar_and_folder_the_rest() {
        let text = r#"{"roots":{
            "bookmark_bar":{"children":[
                {"type":"url","name":"One","url":"https://one.example/"},
                {"type":"folder","name":"Dev","children":[
                    {"type":"url","name":"Docs","url":"https://docs.example/"}]},
                {"type":"url","name":"Skip","url":"chrome://extensions/"}]},
            "other":{"children":[
                {"type":"url","name":"Two","url":"https://two.example/"}]},
            "synced":{"children":[]}}}"#;
        let nodes = chromium_bookmarks(text);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0], Bookmark::Site { title: "One".into(), url: "https://one.example/".into() });
        assert_eq!(
            nodes[2],
            Bookmark::Folder {
                title: "Other".into(),
                children: vec![Bookmark::Site { title: "Two".into(), url: "https://two.example/".into() }],
            }
        );
    }

    #[test]
    fn merge_never_duplicates_a_site() {
        let mut store = Bookmarks::default();
        store.add("One", "https://one.example/");
        let added = merge_bookmarks(
            &mut store,
            vec![
                Bookmark::site("One again", "https://one.example/"),
                Bookmark::site("Two", "https://two.example/"),
            ],
        );
        assert_eq!(added, 1);
        assert_eq!(store.sites().len(), 2);
    }

    #[test]
    fn passwords_csv_takes_both_header_spellings() {
        let text = "name,url,username,password,note\r\nExample,https://example.com/,alice,\"p,ass\",x\r\n";
        let logins = parse_passwords_csv(text);
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].host, "example.com");
        assert_eq!(logins[0].password, "p,ass");
        let text = "name,login_uri,login_username,login_password\nSite,https://site.example/,bob,hunter2\n";
        let logins = parse_passwords_csv(text);
        assert_eq!(logins[0].user, "bob");
    }

    #[test]
    fn linux_basic_store_unwraps_its_cbc_blobs() {
        // A blob a current Linux Chrome wrote for "wonderland42"
        // under its basic store (the peanuts fallback, one round).
        let blob: [u8; 19] = [
            b'v', b'1', b'0', 0xc1, 0x60, 0x0c, 0xbf, 0x9a, 0xe4, 0xea, 0x1b, 0x68, 0x65, 0xcd,
            0x34, 0xbe, 0x83, 0xbf, 0x7f,
        ];
        assert_eq!(
            chromium_unwrap(&blob, &linux_basic_key("peanuts")).as_deref(),
            Some("wonderland42")
        );
        assert_eq!(
            chromium_unwrap(&blob, &linux_basic_key("")).as_deref(),
            Some("wonderland42")
        );
        assert_ne!(
            chromium_unwrap(&blob, &linux_basic_key("wrong")).as_deref(),
            Some("wonderland42")
        );
    }

    #[test]
    fn nss_current_derivation_unwraps_a_real_password_check() {
        // Bytes a current Firefox wrote: global salt, then the
        // PBES2 password-check entry under the empty password.
        fn unhex(text: &str) -> Vec<u8> {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect()
        }
        let gs = unhex("ce61bcd823dc21807e35ee86e025be8525359bee");
        let item2 = unhex(concat!(
            "308181306d06092a864886f70d01050d3060304106092a864886f70d01050c30340420",
            "38a0792f313fc07e54beae94b3abd2718df40d9915ee36d71bc6ad2375cb2d49020101",
            "020120300a06082a864886f70d0209301b060960864801650304012a040e0d6d58a744e3",
            "1dbb290e3619b0f604100fadae0924d51701fb19f91a89b80ae8"
        ));
        let plain = nss_unwrap(&item2, &gs, b"").expect("current NSS derivation unwraps");
        assert!(plain.starts_with(b"password-check"));
    }

    #[test]
    fn jwe_secfields_open_with_the_sdr_key() {
        // A logins.db secFields and its key, from the same real
        // profile: header is the AAD, payload keys are u and p.
        fn unhex(text: &str) -> Vec<u8> {
            (0..text.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect()
        }
        let key = unhex("0f5de14b0f9fdce3c87f4c98f21e2fef04948b7e8f8cc65b87434b5090916019");
        let plain = jwe_a256gcm_decrypt(
            "eyJhbGciOiJkaXIiLCJlbmMiOiJBMjU2R0NNIn0..qJxsriHjZ_zOHGWa.\
             NCbZ531cmHgTSiTUBdklv2na6ObLWh9sKlxH8uWSdV0.AHA6c5BC_yUze7u54-lnfA",
            &key,
        )
        .expect("JWE opens");
        assert_eq!(plain, br#"{"u":"alice","p":"wonderland42"}"#.to_vec());
    }

    #[test]
    fn base64_round_trips() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("").unwrap().len(), 0);
    }

    // Fixtures built the way the other browsers build them, from
    // the same recipes the Mac port reads.

    fn b64_encode(data: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let n = chunk.len();
            let bytes = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let triple = ((bytes[0] as u32) << 16) | ((bytes[1] as u32) << 8) | bytes[2] as u32;
            out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
            out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
            out.push(if n > 1 { ALPHABET[(triple >> 6) as usize & 63] as char } else { '=' });
            out.push(if n > 2 { ALPHABET[triple as usize & 63] as char } else { '=' });
        }
        out
    }

    fn pad7(data: &[u8], block: usize) -> Vec<u8> {
        let pad = block - data.len() % block;
        let mut out = data.to_vec();
        out.extend(std::iter::repeat(pad as u8).take(pad));
        out
    }

    fn aes_cbc_encrypt(data: &[u8], key: &[u8], iv: &[u8]) -> Vec<u8> {
        use cipher::{BlockEncrypt, KeyInit};
        let padded = pad7(data, 16);
        let cipher = aes::Aes128::new_from_slice(key).unwrap();
        let mut out = Vec::new();
        let mut prev = iv.to_vec();
        for chunk in padded.chunks_exact(16) {
            let mut block = cipher::generic_array::GenericArray::clone_from_slice(chunk);
            for (byte, p) in block.iter_mut().zip(prev.iter()) {
                *byte ^= *p;
            }
            cipher.encrypt_block(&mut block);
            out.extend_from_slice(&block);
            prev = block.to_vec();
        }
        out
    }

    fn des_cbc_encrypt(data: &[u8], key: &[u8], iv: &[u8]) -> Vec<u8> {
        use cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
        let padded = pad7(data, 8);
        let k1 = des::Des::new_from_slice(&key[0..8]).unwrap();
        let k2 = des::Des::new_from_slice(&key[8..16]).unwrap();
        let k3 = des::Des::new_from_slice(&key[16..24]).unwrap();
        let mut out = Vec::new();
        let mut prev = iv.to_vec();
        for chunk in padded.chunks_exact(8) {
            let mut block = cipher::generic_array::GenericArray::clone_from_slice(chunk);
            for (byte, p) in block.iter_mut().zip(prev.iter()) {
                *byte ^= *p;
            }
            k1.encrypt_block(&mut block);
            k2.decrypt_block(&mut block);
            k3.encrypt_block(&mut block);
            out.extend_from_slice(&block);
            prev = block.to_vec();
        }
        out
    }

    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if content.len() < 128 {
            out.push(content.len() as u8);
        } else {
            let bytes = content.len().to_be_bytes();
            let significant = bytes.iter().skip_while(|b| **b == 0).count();
            out.push(0x80 | significant as u8);
            out.extend_from_slice(&bytes[8 - significant..]);
        }
        out.extend_from_slice(content);
        out
    }

    fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut content = Vec::new();
        for part in parts {
            content.extend_from_slice(part);
        }
        der(0x30, &content)
    }

    const OID_PBE_SHA1_3DES: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x0c, 0x05, 0x01, 0x03];

    #[test]
    fn chromium_local_state_key_and_gcm_login_round_trip() {
        use aes_gcm::aead::{Aead, Payload};
        use aes_gcm::KeyInit;
        let raw_key = [7u8; 16];
        let passphrase = "test-passphrase";
        let wrapped = aes_cbc_encrypt(&raw_key, &stretch(passphrase), &[0x20u8; 16]);
        let mut blob = b"v11".to_vec();
        blob.extend_from_slice(&wrapped);
        let local_state = format!(
            "{{\"os_crypt\":{{\"encrypted_key\":\"{}\"}}}}",
            b64_encode(&blob)
        );
        let key = chromium_key(&local_state, passphrase).expect("key unwraps");
        assert_eq!(key, raw_key);

        let cipher = aes_gcm::Aes128Gcm::new_from_slice(&raw_key).unwrap();
        let nonce = [3u8; 12];
        let ciphertext = cipher
            .encrypt(
                aes_gcm::Nonce::from_slice(&nonce),
                Payload::from("hunter2".as_bytes()),
            )
            .unwrap();
        let mut login_blob = b"v10".to_vec();
        login_blob.extend_from_slice(&nonce);
        login_blob.extend_from_slice(&ciphertext);
        assert_eq!(chromium_unwrap(&login_blob, &key).as_deref(), Some("hunter2"));
    }

    #[test]
    fn mozilla_pbe_sha1_3des_and_login_round_trip() {
        use hmac::Mac;
        use sha1::{Digest, Sha1};
        let global_salt = [9u8; 16];
        let entry_salt = [5u8; 16];
        let password: &[u8] = b"";
        // The NSS chain the Mac port walks, rebuilt to wrap a key.
        let hp = Sha1::digest([&global_salt[..], password].concat());
        let chp = Sha1::digest([&hp[..], &entry_salt[..]].concat());
        let mut pes = entry_salt.to_vec();
        pes.resize(20, 0);
        let hmac_sha1 = |key: &[u8], msg: &[u8]| -> Vec<u8> {
            let mut mac = hmac::Hmac::<Sha1>::new_from_slice(key).unwrap();
            mac.update(msg);
            mac.finalize().into_bytes().to_vec()
        };
        let mut k_input = pes.clone();
        k_input.extend_from_slice(&entry_salt);
        let k1 = hmac_sha1(&chp, &k_input);
        let tk = hmac_sha1(&chp, &pes);
        let mut k2_input = tk.clone();
        k2_input.extend_from_slice(&entry_salt);
        let k2 = hmac_sha1(&chp, &k2_input);
        let mut k = k1;
        k.extend_from_slice(&k2);
        let wrapped_key = des_cbc_encrypt(b"password-check", &k[..24], &k[k.len() - 8..]);
        let blob = seq(&[
            seq(&[
                der(0x06, OID_PBE_SHA1_3DES),
                seq(&[der(0x04, &entry_salt)]),
            ]),
            der(0x04, &wrapped_key),
        ]);
        let unwrapped = nss_unwrap(&blob, &global_salt, password).expect("unwraps");
        assert!(unwrapped.starts_with(b"password-check"));

        // A login field under a 24-byte master key, 3DES-CBC.
        let master = [11u8; 24];
        let ct = des_cbc_encrypt(b"alice", &master, &[8u8; 8]);
        let login_der = seq(&[
            der(0x04, b"key-id"),
            seq(&[
                der(0x06, &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x03, 0x07]),
                der(0x04, &[8u8; 8]),
            ]),
            der(0x04, &ct),
        ]);
        assert_eq!(
            mozilla_decrypt_login(&b64_encode(&login_der), &master).as_deref(),
            Some("alice")
        );
    }
}
