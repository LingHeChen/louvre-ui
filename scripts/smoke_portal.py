#!/usr/bin/env python3
"""Round-trip a packaged Linux app through an isolated session bus and X11.

Only the system-side peers are fixtures. GPUI, portals, notify-rust, tray-icon
and their D-Bus connections run in the unmodified application. Use a private
dbus-run-session and Xvfb, never an existing user's desktop.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

from smoke_cli import call, isolated, require

PORTAL = "org.freedesktop.portal.Desktop"
CHOOSER = "org.freedesktop.portal.FileChooser"
NOTIFY = "org.freedesktop.Notifications"
WATCHER = "org.kde.StatusNotifierWatcher"
PROPS = "org.freedesktop.DBus.Properties"
URI = "org.freedesktop.portal.OpenURI"

MAIN = r'''
local ui, env, app = require("ui"), require("env"), require("app")
local dialog, fs, path = require("dialog"), require("fs"), require("path")
local log, task = require("log"), require("task")
local tray, shell = require("tray"), require("shell")
local function verify()
    local file = assert(await(dialog.open({label="Select one"})))
    assert(await(fs.read(file))=="山间小记")
    local adjacent = path.join(path.dirname(file), "next.txt")
    assert(not pcall(function() await(fs.read(adjacent)) end))
    assert(not pcall(function() await(fs.write(file, "denied")) end))
    local many = await(dialog.openMany())
    assert(#many==2 and many[1]==file and await(fs.read(many[2]))=="second")
    local dir = assert(await(dialog.directory()))
    local nested = path.join(dir,"entry.txt")
    assert(await(fs.read(nested))=="entry")
    assert(not pcall(function() await(fs.write(nested, "denied")) end))
    local save = assert(await(dialog.save({name="draft.txt"})))
    await(fs.write(save, "保存成功"))
    assert(await(dialog.open())==nil)
    assert(#await(dialog.openMany())==0)
    assert(await(dialog.save({name="cancel.txt"}))==nil)
    log.info("PORTAL_READ_WRITE_OK")
    assert(await(shell.open(file)))
    assert(await(shell.reveal(file)))
    assert(await(shell.openUrl("https://example.invalid/louvre")))
    assert(await(require("notification").show("Louvre Portal", "保存成功")))
    local clicks = 0
    local remove = await(tray.create({tooltip="Louvre test", items={{id="open",label="Open"}}},
        function(action)
            if action=="click" then clicks+=1 end
        end))
    for _=1,200 do
        if clicks>0 then break end
        await(task.sleep(40))
    end
    assert(clicks==1,"expected one activation from the tray host")
    remove()
    log.info("TRAY_CLICK_OK")
    await(task.sleep(350))
end
if not env.isPreview then
    async(function()
        local ok, err = pcall(verify)
        if ok then log.info("PORTAL_OK") else log.error("PORTAL_ERROR", tostring(err)) end
        app.quit()
    end)
end
return ui.app{title="Louvre Portal",root=ui.Text{"文件与系统服务"}}
'''


class Reply(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, status, values):
        pass


class Portal(dbus.service.Object):
    def __init__(self, bus, folder):
        super().__init__(bus, "/org/freedesktop/portal/desktop")
        self.folder = folder
        self.bus = bus
        self.picks = []
        self.urls = []
        self.directories = 0

    @dbus.service.method(PROPS, in_signature="ss", out_signature="v")
    def Get(self, interface, key):
        if key == "version":
            return dbus.UInt32(4)
        raise dbus.exceptions.DBusException("Missing portal property")

    def reply(self, sender, options, values, cancelled=False):
        # ashpd subscribes to this handle before submitting the request.
        owner = sender.lstrip(":").replace(".", "_")
        handle = f"/org/freedesktop/portal/desktop/request/{owner}/{options['handle_token']}"
        request = Reply(self.bus, handle)

        def respond():
            request.Response(1 if cancelled else 0, values)
            request.remove_from_connection()
            return False

        GLib.timeout_add(40, respond)
        return dbus.ObjectPath(handle)

    @dbus.service.method(CHOOSER, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        mode = "directory" if options.get("directory") else ("many" if options.get("multiple") else "single")
        self.picks.append(mode)
        files = {"single": ["first.txt"], "many": ["first.txt", "next.txt"], "directory": ["folder"]}
        values = {"uris": dbus.Array([(self.folder / f).as_uri() for f in files[mode]], signature="s")}
        return self.reply(sender, options, values, len(self.picks) > 4)

    @dbus.service.method(CHOOSER, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def SaveFile(self, parent, title, options, sender=None):
        self.picks.append(str(options["current_name"]))
        selected = dbus.Array([(self.folder / "saved.txt").as_uri()], signature="s")
        return self.reply(sender, options, {"uris": selected}, len(self.picks) > 4)

    @dbus.service.method(URI, in_signature="ssa{sv}", out_signature="o", sender_keyword="sender")
    def OpenURI(self, parent, url, options, sender=None):
        self.urls.append(str(url))
        return self.reply(sender, options, {})

    @dbus.service.method(URI, in_signature="sha{sv}", out_signature="o", sender_keyword="sender")
    def OpenDirectory(self, parent, fd, options, sender=None):
        self.directories += 1
        return self.reply(sender, options, {})


class Notifications(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/org/freedesktop/Notifications")
        self.received = []

    @dbus.service.method(NOTIFY, in_signature="", out_signature="as")
    def GetCapabilities(self):
        return ["body"]

    @dbus.service.method(NOTIFY, in_signature="", out_signature="ssss")
    def GetServerInformation(self):
        return "Louvre test", "Louvre", "1.0", "1.2"

    @dbus.service.method(NOTIFY, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replace, icon, title, body, actions, hints, expires):
        self.received.append((str(title), str(body)))
        return len(self.received)


class Watcher(dbus.service.Object):
    def __init__(self, bus):
        super().__init__(bus, "/StatusNotifierWatcher")
        self.bus = bus
        self.activated = []
        self.errors = []

    @dbus.service.method(PROPS, in_signature="ss", out_signature="v")
    def Get(self, interface, key):
        return self.GetAll(interface)[key]

    @dbus.service.method(PROPS, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return {"IsStatusNotifierHostRegistered": dbus.Boolean(True), "ProtocolVersion": dbus.Int32(0),
                "RegisteredStatusNotifierItems": dbus.Array([], signature="s")}

    @dbus.service.method(WATCHER, in_signature="s", out_signature="", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, service, sender=None):
        endpoint = service if service.startswith("/") else "/StatusNotifierItem"
        owner = sender if service.startswith("/") else service

        def activate():
            self.bus.call_async(owner, endpoint, "org.kde.StatusNotifierItem", "Activate", "ii", (4, 8),
                                lambda: self.activated.append(str(owner)), lambda e: self.errors.append(str(e)))
            return False

        GLib.timeout_add(200, activate)


def test(cli, folder):
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    for name in (PORTAL, NOTIFY, WATCHER):
        require(bus.request_name(name, dbus.bus.NAME_FLAG_DO_NOT_QUEUE) == dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER,
                f"test service already owned: {name}")
    external = folder / "外部 文件"
    (external / "folder").mkdir(parents=True)
    (external / "first.txt").write_text("山间小记", encoding="utf-8")
    (external / "next.txt").write_text("second", encoding="utf-8")
    (external / "folder/entry.txt").write_text("entry", encoding="utf-8")
    portal = Portal(bus, external)
    notices = Notifications(bus)
    watcher = Watcher(bus)
    env = isolated(folder)
    env["LOUVRE_HOME"] = str(folder / "data")
    tools = folder / "tools"
    tools.mkdir()
    opener = tools / "xdg-open"
    opener.write_text('#!/bin/sh\nprintf "%s\\n" "$1" >> "$OPEN_LOG"\n', encoding="utf-8")
    opener.chmod(0o755)
    opened = folder / "open.log"
    env.update(OPEN_LOG=str(opened), PATH=str(tools) + os.pathsep + env["PATH"])
    project = folder / "development"
    (project / "src").mkdir(parents=True)
    (project / "louvre.toml").write_text(
        "[permissions]\ntray=true\nnotification=true\ndialog=true\nshell=true\n", encoding="utf-8")
    (project / "src/main.luau").write_text(MAIN, encoding="utf-8")
    exe = folder / "application"
    call([cli, "add", "tray", "--native", "--offline"], project, env)
    call([cli, "build", ".", "-o", exe], project, env)
    shutil.rmtree(project)
    ctx = GLib.MainContext.default()
    path = folder / "output"
    with path.open("w") as log, subprocess.Popen([exe], cwd=folder, env=env, stdout=log, stderr=log) as proc:
        try:
            deadline = time.monotonic() + 45
            while proc.poll() is None and time.monotonic() < deadline:
                while ctx.pending():
                    ctx.iteration(False)
                time.sleep(0.01)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
    data = path.read_text(encoding="utf-8", errors="replace")
    print(data[-2400:], portal.picks, portal.urls, notices.received, watcher.activated, watcher.errors)
    require(proc.returncode == 0 and "PORTAL_OK" in data and "PORTAL_ERROR" not in data, "app assertion failed")
    require(portal.picks == ["single", "many", "directory", "draft.txt", "single", "many", "cancel.txt"],
            "file selection, cancellation or suggested names failed")
    require((external / "saved.txt").read_text(encoding="utf-8") == "保存成功", "save failed")
    require((external / "first.txt").read_text(encoding="utf-8") == "山间小记", "input changed")
    require(notices.received == [("Louvre Portal", "保存成功")], "notification payload changed")
    require(not watcher.errors and len(watcher.activated) == 1, "tray activation failed")
    require(portal.urls == ["https://example.invalid/louvre"] and portal.directories == 1, "shell portal requests")
    require(opened.read_text(encoding="utf-8").splitlines() == [str(external / "first.txt")], "document open")
    print("Verified private Linux file portal, directed grants, shell requests, notification and tray activation")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] != "--private-bus":
        subprocess.run(["dbus-run-session", "--", "xvfb-run", "-a", "-s", "-screen 0 1440x900x24",
                        sys.executable, "-B", __file__, "--private-bus", sys.argv[1]], check=True, timeout=120)
    else:
        with tempfile.TemporaryDirectory(prefix="louvre-portal-") as tmp:
            test(Path(sys.argv[2]).resolve(strict=True), Path(tmp).resolve())
