#!/usr/bin/python3
"""Minimal StatusNotifierWatcher for verify-desktop.py's private session bus."""
import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

WATCHER = "org.kde.StatusNotifierWatcher"


class Watcher(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(dbus.service.BusName(WATCHER, bus, do_not_queue=True), "/StatusNotifierWatcher")
        self.items = set()
        bus.add_signal_receiver(self.owner_changed, signal_name="NameOwnerChanged",
                                dbus_interface=dbus.BUS_DAEMON_IFACE, bus_name=dbus.BUS_DAEMON_NAME)

    def owner_changed(self, name, previous, owner):
        if previous and not owner:
            self.items = {item for item in self.items if item.partition("/")[0] != name}

    @dbus.service.method(WATCHER, in_signature="s", out_signature="", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, service, sender):
        address = sender + service if service.startswith("/") else service + "/StatusNotifierItem"
        self.items.add(address)

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        assert interface == WATCHER
        return {"ProtocolVersion": dbus.Int32(0), "IsStatusNotifierHostRegistered": dbus.Boolean(True),
                "RegisteredStatusNotifierItems": dbus.Array(sorted(self.items), signature="s")}[name]


DBusGMainLoop(set_as_default=True)
watcher = Watcher(dbus.SessionBus())
GLib.MainLoop().run()
