#!/usr/bin/env python3
"""A stand-in Secret Service for testing the password store.

Implements the slice of org.freedesktop.secrets the browser uses,
in memory, over Gio D-Bus, and logs every call. Test harness
only: never pointed at a real session bus with real secrets.
"""
import sys

from gi.repository import Gio, GLib

SERVICE = "org.freedesktop.secrets"
SERVICE_PATH = "/org/freedesktop/secrets"
COLLECTION_PATH = "/org/freedesktop/secrets/collection/login"
SESSION_PATH = "/org/freedesktop/secrets/session/s1"

ITEMS = {}
SEQ = [0]

XML = """
<node>
  <interface name="org.freedesktop.Secret.Service">
    <method name="OpenSession">
      <arg type="s" name="algorithm" direction="in"/>
      <arg type="v" name="input" direction="in"/>
      <arg type="v" name="output" direction="out"/>
      <arg type="o" name="session" direction="out"/>
    </method>
    <method name="SearchItems">
      <arg type="a{ss}" name="attributes" direction="in"/>
      <arg type="ao" name="unlocked" direction="out"/>
      <arg type="ao" name="locked" direction="out"/>
    </method>
    <method name="CreateItem">
      <arg type="o" name="collection" direction="in"/>
      <arg type="a{sv}" name="properties" direction="in"/>
      <arg type="(oayays)" name="secret" direction="in"/>
      <arg type="b" name="replace" direction="in"/>
      <arg type="o" name="item" direction="out"/>
      <arg type="b" name="created" direction="out"/>
    </method>
    <method name="Unlock">
      <arg type="ao" name="objects" direction="in"/>
      <arg type="ao" name="unlocked" direction="out"/>
      <arg type="o" name="prompt" direction="out"/>
    </method>
    <method name="Lock">
      <arg type="ao" name="objects" direction="in"/>
      <arg type="ao" name="locked" direction="out"/>
      <arg type="o" name="prompt" direction="out"/>
    </method>
    <property name="Collections" type="ao" access="read"/>
  </interface>
  <interface name="org.freedesktop.Secret.Item">
    <method name="GetSecret">
      <arg type="o" name="session" direction="in"/>
      <arg type="(oayays)" name="secret" direction="out"/>
    </method>
    <method name="Delete"/>
    <property name="Attributes" type="a{ss}" access="read"/>
    <property name="Label" type="s" access="read"/>
    <property name="Locked" type="b" access="read"/>
  </interface>
  <interface name="org.freedesktop.Secret.Session">
    <method name="Close"/>
  </interface>
</node>
"""


def log(*args):
    print("[fake-secrets]", *args, flush=True)


def unknown(invocation, what):
    invocation.return_error_literal(
        Gio.dbus_error_quark(), Gio.DBusError.UNKNOWN_METHOD, f"No such {what}"
    )


def on_service_call(_conn, _sender, _path, _iface, method, params, invocation):
    log("call", _iface, method, params.get_type_string())
    args = params.unpack()
    if method == "OpenSession":
        log("OpenSession", args[0], repr(args[1]))
        out = GLib.Variant.new_variant(GLib.Variant("s", ""))
        invocation.return_value(GLib.Variant("(vo)", (out, SESSION_PATH)))
    elif method == "SearchItems":
        attrs = args[0]
        log("SearchItems", attrs)
        unlocked = [
            path
            for path, item in ITEMS.items()
            if all(item["attrs"].get(k) == v for k, v in attrs.items())
        ]
        invocation.return_value(GLib.Variant("(aoao)", (unlocked, [])))
    elif method == "CreateItem":
        _collection, props, secret, replace = args
        attrs = {str(k): str(v) for k, v in props["attributes"].items()}
        label = str(props.get("label", ""))
        value = bytes(secret[2])
        log("CreateItem attrs=", attrs, "label=", label, "replace=", replace)
        if replace:
            for path, item in list(ITEMS.items()):
                if item["attrs"] == attrs:
                    log("CreateItem replacing", path)
                    del ITEMS[path]
        SEQ[0] += 1
        path = f"{COLLECTION_PATH}/{SEQ[0]}"
        ITEMS[path] = {"attrs": attrs, "secret": value, "label": label}
        register_item(path, _conn)
        invocation.return_value(GLib.Variant("(ob)", (path, True)))
    elif method in ("Unlock", "Lock"):
        log(method, args[0])
        invocation.return_value(GLib.Variant("(aoo)", (args[0], "/")))
    else:
        unknown(invocation, f"method {method}")


def on_service_get_prop(_conn, _sender, _path, _iface, prop):
    log("Service.Get", prop)
    if prop == "Collections":
        return GLib.Variant("ao", [COLLECTION_PATH])
    return None


def on_item_call(_conn, _sender, path, _iface, method, params, invocation):
    args = params.unpack()
    if method == "GetSecret":
        item = ITEMS[path]
        session = args[0]
        log("Item.GetSecret", path, "session=", session)
        secret = (
            session,
            GLib.Variant("ay", []),
            GLib.Variant("ay", list(item["secret"])),
            "text/plain",
        )
        invocation.return_value(GLib.Variant("((oayays))", (secret,)))
    elif method == "Delete":
        log("Item.Delete", path)
        ITEMS.pop(path, None)
        invocation.return_value(GLib.Variant("()", ()))
    else:
        unknown(invocation, f"method {method}")


def on_item_get_prop(_conn, _sender, path, _iface, prop):
    item = ITEMS.get(path, {"attrs": {}, "label": ""})
    log("Item.Get", prop, "on", path)
    if prop == "Attributes":
        return GLib.Variant("a{ss}", item["attrs"])
    if prop == "Label":
        return GLib.Variant("s", item["label"])
    if prop == "Locked":
        return GLib.Variant("b", False)
    return None


def on_session_call(_conn, _sender, _path, _iface, method, _params, invocation):
    log("Session." + method)
    invocation.return_value(GLib.Variant("()", ()))


def register_item(path, conn):
    info = IFACES["org.freedesktop.Secret.Item"]
    conn.register_object(path, info, on_item_call, on_item_get_prop, None)


def main():
    global NODE, IFACES
    NODE = Gio.DBusNodeInfo.new_for_xml(XML)
    IFACES = {info.name: info for info in NODE.interfaces}
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    reply = conn.call_sync(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        GLib.Variant("(su)", (SERVICE, 0)),
        None,
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    log("RequestName ->", reply.unpack())
    service_info = IFACES["org.freedesktop.Secret.Service"]
    conn.register_object(
        SERVICE_PATH, service_info, on_service_call, on_service_get_prop, None
    )
    session_info = IFACES["org.freedesktop.Secret.Session"]
    conn.register_object(SESSION_PATH, session_info, on_session_call, None, None)
    log("serving on", SERVICE)
    GLib.MainLoop().run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
