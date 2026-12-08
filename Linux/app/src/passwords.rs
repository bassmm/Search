//! Passwords in the desktop's Secret Service, over D-Bus.
//!
//! The Mac app keeps passwords in the login keychain
//! (`Vault.swift`); on Linux the same role belongs to whatever
//! answers `org.freedesktop.secrets` — GNOME Keyring, KWallet, or
//! a headless equivalent. Items carry attributes
//! `{application, server, username, created}` so the browser's own
//! passwords are found apart from other apps'. The session is the
//! spec's "plain" one: transport inside the user's own session
//! bus, secrets never written to a file by this code. When no
//! service answers, the store is simply unavailable and password
//! features stay quiet.

use gtk4::gio;
use gtk4::glib::variant::{ObjectPath, ToVariant};
use gtk4::glib::Variant;

fn objpath(text: &str) -> ObjectPath {
    ObjectPath::try_from(text).expect("object path")
}
use search_core::passwords::{Kept, APPLICATION};
use std::collections::HashMap;
use std::time::Duration;

const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const BUS_IFACE: &str = "org.freedesktop.DBus";

pub struct SecretStore {
    conn: gio::DBusConnection,
    session: String,
}

/// One kept password as the service lists it: its item path with
/// the attributes that came back.
pub type Stored = (String, Kept);

fn session_address() -> Result<String, String> {
    if let Ok(address) = std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        if !address.is_empty() {
            return Ok(address);
        }
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR")
        .map_err(|_| "no session bus address".to_string())?;
    Ok(format!("unix:path={runtime}/bus"))
}

async fn call(
    conn: &gio::DBusConnection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    params: Option<&Variant>,
) -> Result<Variant, String> {
    conn.call_future(
        Some(dest),
        path,
        iface,
        method,
        params,
        None,
        gio::DBusCallFlags::NONE,
        30_000,
    )
    .await
    .map_err(|error| error.to_string())
}

impl SecretStore {
    /// Connect and open a session, or `None` when this desktop has
    /// no Secret Service to keep passwords in.
    pub async fn open() -> Option<SecretStore> {
        let address = match session_address() {
            Ok(address) => address,
            Err(error) => {
                eprintln!("passwords: {error}");
                return None;
            }
        };
        let conn = match gio::DBusConnection::for_address_future(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await
        {
            Ok(conn) => conn,
            Err(error) => {
                eprintln!("passwords: cannot reach the session bus: {error}");
                return None;
            }
        };
        let has_owner: bool = call(
            &conn,
            BUS_IFACE,
            "/org/freedesktop/DBus",
            BUS_IFACE,
            "NameHasOwner",
            Some(&(SERVICE,).to_variant()),
        )
        .await
        .ok()?
        .child_value(0)
        .get::<bool>()
        .unwrap_or(false);
        if !has_owner {
            eprintln!("passwords: no Secret Service on the session bus");
            return None;
        }
        let params = ("plain".to_string(), Variant::from("")).to_variant();
        let reply = call(&conn, SERVICE, SERVICE_PATH, SERVICE_IFACE, "OpenSession", Some(&params))
            .await
            .ok()?;
        let (_, session_path): (Variant, ObjectPath) =
            reply.get().unwrap_or((Variant::from(""), objpath("/")));
        let session = session_path.as_str().to_string();
        if session.is_empty() || session == "/" {
            eprintln!("passwords: OpenSession reply did not carry a session: {reply:?}");
            return None;
        }
        Some(SecretStore { conn, session })
    }

    async fn collection(&self) -> Result<String, String> {
        let params = (SERVICE_IFACE.to_string(), "Collections".to_string());
        let reply = call(
            &self.conn,
            SERVICE,
            SERVICE_PATH,
            PROPS_IFACE,
            "Get",
            Some(&params.to_variant()),
        )
        .await?;
        let inner: Variant = reply.child_value(0).get().unwrap_or_else(|| Variant::from(""));
        let paths: Vec<ObjectPath> = inner.get().unwrap_or_default();
        paths
            .into_iter()
            .next()
            .map(|path| path.as_str().to_string())
            .ok_or_else(|| format!("no keyring collection in {inner:?}"))
    }

    async fn attributes(&self, item: &str) -> HashMap<String, String> {
        let params = (ITEM_IFACE.to_string(), "Attributes".to_string());
        let Ok(reply) = call(
            &self.conn,
            SERVICE,
            item,
            PROPS_IFACE,
            "Get",
            Some(&params.to_variant()),
        )
        .await
        else {
            return HashMap::new();
        };
        let inner: Variant = reply.child_value(0).get().unwrap_or_else(|| Variant::from(""));
        inner.get().unwrap_or_default()
    }

    /// Everything this browser keeps: item paths with their
    /// server, account, and when they were kept.
    pub async fn list(&self) -> Vec<Stored> {
        let mut attrs = HashMap::new();
        attrs.insert("application".to_string(), APPLICATION.to_string());
        let params = (attrs,).to_variant();
        let Ok(reply) = call(
            &self.conn,
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "SearchItems",
            Some(&params),
        )
        .await
        else {
            return Vec::new();
        };
        let (unlocked, locked): (Vec<ObjectPath>, Vec<ObjectPath>) =
            reply.get().unwrap_or((Vec::new(), Vec::new()));
        let mut out = Vec::new();
        for path in unlocked
            .into_iter()
            .chain(locked)
            .map(|path| path.as_str().to_string())
        {
            let attrs = self.attributes(&path).await;
            let (Some(server), Some(user)) = (attrs.get("server"), attrs.get("username")) else {
                continue;
            };
            out.push((
                path,
                Kept {
                    server: server.clone(),
                    user: user.clone(),
                    created: attrs
                        .get("created")
                        .and_then(|text| text.parse().ok())
                        .unwrap_or(0),
                },
            ));
        }
        out
    }

    /// Unlock items the keyring holds locked, waiting out its
    /// prompt by looking again until they come back unlocked.
    async fn unlock(&self, items: &[String]) -> Result<(), String> {
        let objects: Vec<ObjectPath> = items.iter().map(|item| objpath(item)).collect();
        let params = (objects,).to_variant();
        let reply = call(
            &self.conn,
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "Unlock",
            Some(&params),
        )
        .await?;
        let (_, prompt): (Vec<ObjectPath>, ObjectPath) =
            reply.get().unwrap_or((Vec::new(), objpath("/")));
        if prompt.as_str() == "/" {
            return Ok(());
        }
        for _ in 0..360 {
            gtk4::glib::timeout_future(Duration::from_millis(250)).await;
            let mut attrs = HashMap::new();
            attrs.insert("application".to_string(), APPLICATION.to_string());
            let params = (attrs,).to_variant();
            let Ok(reply) = call(
                &self.conn,
                SERVICE,
            SERVICE_PATH,
                SERVICE_IFACE,
                "SearchItems",
                Some(&params),
            )
            .await
            else {
                continue;
            };
            let (_, locked): (Vec<ObjectPath>, Vec<ObjectPath>) =
                reply.get().unwrap_or((Vec::new(), Vec::new()));
            let locked: Vec<String> = locked.into_iter().map(|path| path.as_str().to_string()).collect();
            if items.iter().all(|item| !locked.contains(item)) {
                return Ok(());
            }
        }
        Err("the keyring stayed locked".to_string())
    }

    async fn read_secret(&self, item: &str) -> Result<String, String> {
        let params = (objpath(&self.session),).to_variant();
        let reply = call(&self.conn, SERVICE, item, ITEM_IFACE, "GetSecret", Some(&params)).await?;
        // The reply wraps the one struct: "((oayays))".
        let (_, _, value, _): (ObjectPath, Vec<u8>, Vec<u8>, String) = reply
            .child_value(0)
            .get()
            .ok_or_else(|| format!("unreadable secret in {reply:?}"))?;
        String::from_utf8(value).map_err(|error| error.to_string())
    }

    /// The password itself, unlocking the keyring first when it
    /// asks. The keyring's own prompt is the proving, as the
    /// Mac's Touch ID prompt is.
    pub async fn secret(&self, item: &str) -> Result<String, String> {
        match self.read_secret(item).await {
            Ok(secret) => Ok(secret),
            Err(_) => {
                self.unlock(&[item.to_string()]).await?;
                self.read_secret(item).await
            }
        }
    }

    /// Whether this exact password is already kept for the server
    /// and account, so it is not offered again.
    pub async fn same_password(&self, server: &str, user: &str, password: &str) -> bool {
        let mut attrs = HashMap::new();
        attrs.insert("application".to_string(), APPLICATION.to_string());
        attrs.insert("server".to_string(), server.to_string());
        attrs.insert("username".to_string(), user.to_string());
        let params = (attrs,).to_variant();
        let Ok(reply) = call(
            &self.conn,
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "SearchItems",
            Some(&params),
        )
        .await
        else {
            return false;
        };
        let (unlocked, _locked): (Vec<ObjectPath>, Vec<ObjectPath>) =
            reply.get().unwrap_or((Vec::new(), Vec::new()));
        let Some(item) = unlocked.into_iter().next().map(|path| path.as_str().to_string()) else {
            return false;
        };
        self.secret(&item).await.map(|secret| secret == password).unwrap_or(false)
    }

    /// Keep a password, replacing the one kept for this server
    /// and account when there is one.
    pub async fn save(&self, server: &str, user: &str, password: &str) -> Result<(), String> {
        let collection = self.collection().await?;
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|age| age.as_secs() as i64)
            .unwrap_or(0);
        let mut attrs = HashMap::new();
        attrs.insert("application".to_string(), APPLICATION.to_string());
        attrs.insert("server".to_string(), server.to_string());
        attrs.insert("username".to_string(), user.to_string());
        attrs.insert("created".to_string(), created.to_string());
        let mut properties: HashMap<String, Variant> = HashMap::new();
        let label = if user.is_empty() {
            server.to_string()
        } else {
            format!("{user}@{server}")
        };
        properties.insert("label".to_string(), Variant::from(label.as_str()));
        properties.insert("attributes".to_string(), attrs.to_variant());
        // The secret rides inline, not as a ready-made Variant: a
        // Variant inside a tuple serializes as a bare `v`, and the
        // service expects the struct `(oayays)` itself.
        let params = (
            objpath(&collection),
            properties,
            (
                objpath(&self.session),
                Vec::<u8>::new(),
                password.as_bytes().to_vec(),
                "text/plain".to_string(),
            ),
            true,
        )
            .to_variant();
        call(&self.conn, SERVICE, SERVICE_PATH, SERVICE_IFACE, "CreateItem", Some(&params)).await?;
        Ok(())
    }

    /// The first secret kept under these attributes, whatever app
    /// keeps it — used to ask another browser's keyring entry for
    /// its Safe Storage password during an import.
    pub async fn find_secret(&self, wanted: &[(&str, &str)]) -> Option<String> {
        let attrs: HashMap<String, String> = wanted
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let params = (attrs,).to_variant();
        let reply = call(
            &self.conn,
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "SearchItems",
            Some(&params),
        )
        .await
        .ok()?;
        let (unlocked, locked): (Vec<ObjectPath>, Vec<ObjectPath>) =
            reply.get().unwrap_or((Vec::new(), Vec::new()));
        let first = unlocked
            .into_iter()
            .chain(locked)
            .next()
            .map(|path| path.as_str().to_string())?;
        self.secret(&first).await.ok()
    }

    /// Take one kept password out of the keyring for good.
    pub async fn forget(&self, item: &str) -> Result<(), String> {
        call(&self.conn, SERVICE, item, ITEM_IFACE, "Delete", None).await?;
        Ok(())
    }
}
