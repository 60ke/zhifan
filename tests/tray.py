"""Run with dbus-run-session on a dedicated Xvfb server. Requires dbus-next and python-xlib."""

import asyncio
import os
import sqlite3
import sys
import tempfile
import tkinter as tk
from pathlib import Path

from dbus_next import PropertyAccess, RequestNameReply, Variant
from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, dbus_property, method
from Xlib import X, display
from Xlib.ext import xtest

WATCHER = "org.kde.StatusNotifierWatcher"


class Watcher(ServiceInterface):
    def __init__(self):
        super().__init__(WATCHER)
        self.service = asyncio.get_running_loop().create_future()

    @method()
    def RegisterStatusNotifierItem(self, service: "s"):  # noqa: F821 (D-Bus signature)
        if not self.service.done():
            self.service.set_result(service)

    @dbus_property(access=PropertyAccess.READ)
    def IsStatusNotifierHostRegistered(self) -> "b":  # noqa: F821 (D-Bus signature)
        return True


async def exercise(bus, app, watcher, path):
    name = await asyncio.wait_for(watcher.service, 8)

    async def interface(path, iface):
        node = await bus.introspect(name, path)
        return bus.get_proxy_object(name, path, node).get_interface(iface)

    item = await interface("/StatusNotifierItem", "org.kde.StatusNotifierItem")
    menu = await interface("/MenuBar", "com.canonical.dbusmenu")
    assert await item.get_id() == "zhifan"
    assert (await item.get_icon_pixmap())[0][:2] == [112, 112]
    root = tk.Tk()
    root.withdraw()
    d = display.Display()

    async def pump(delay=0.35):
        for _ in range(round(delay * 100)):
            root.update()
            await asyncio.sleep(0.01)

    async def choose(label):
        _, layout = await menu.call_get_layout(0, 1, ["label"])
        entries = {
            child.value[1]["label"].value: child.value[0]
            for child in layout[2]
            if "label" in child.value[1]
        }
        assert label in entries, entries
        await menu.call_event(entries[label], "clicked", Variant("s", ""), 0)
        await pump()

    def count():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT count(*) FROM clips").fetchone()[0]

    await pump(0.65)
    panel = next(
        w for w in d.screen().root.query_tree().children if w.get_geometry().width > 600
    )
    panel.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
    d.sync()
    await pump()
    assert count() == 0
    await choose("开启记录")
    assert "记录中" in await item.get_title()
    xtest.fake_input(d, X.KeyPress, d.keysym_to_keycode(0xFF1B))
    xtest.fake_input(d, X.KeyRelease, d.keysym_to_keycode(0xFF1B))
    d.sync()
    await pump()
    assert panel.get_attributes().map_state == X.IsUnmapped
    secret = tk.Toplevel(root)
    secret.withdraw()
    reads = []
    secret.selection_handle(lambda *_: reads.append(1) or "private sample",
                            selection="CLIPBOARD", type="UTF8_STRING")
    secret.selection_handle(lambda *_: "secret", selection="CLIPBOARD",
                            type="application/x-kde-passwordManagerHint")
    secret.selection_own(selection="CLIPBOARD")
    await pump(1.2)
    assert count() == 0 and not reads, reads
    secret.destroy()
    root.clipboard_clear()
    root.clipboard_append("background sample")
    await pump(1)
    assert count() == 1
    # Tk keeps ownership on a normal update. The periodic check must catch it.
    root.clipboard_clear()
    root.clipboard_append("silent update")
    await pump(1.25)
    assert count() == 2
    # Xclip takes ownership on each copy and sends XFixes notifications.
    for i in range(4):
        proc = await asyncio.create_subprocess_exec(
            "xclip", "-selection", "clipboard", "-in", stdin=asyncio.subprocess.PIPE
        )
        await proc.communicate(f"fast {i}".encode())
        assert proc.returncode == 0
        await pump(0.12)
    await pump(0.25)
    assert count() == 6, count()
    await choose("暂停记录")
    root.clipboard_clear()
    root.clipboard_append("should be ignored")
    await pump(0.8)
    assert count() == 6

    async def launch(*args):
        proc = await asyncio.create_subprocess_exec(
            sys.argv[1],
            *args,
            env=dict(os.environ, XDG_DATA_HOME=str(path.parent.parent)),
        )
        try:
            assert await asyncio.wait_for(proc.wait(), 2) == 0
            await pump()
        finally:
            if proc.returncode is None:
                proc.terminate()
                await proc.wait()

    await launch()
    assert panel.get_attributes().map_state == X.IsViewable

    async def hide():
        panel.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
        d.sync()
        await pump()
        for event in (X.KeyPress, X.KeyRelease):
            xtest.fake_input(d, event, d.keysym_to_keycode(0xFF1B))
        d.sync()
        await pump()
        assert panel.get_attributes().map_state == X.IsUnmapped

    # Repeating the global shortcut on a focused panel uses the same tray
    # suspension path as Escape, even with no window manager on this Xvfb.
    panel.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
    d.sync()
    await pump()
    shortcut = [d.keysym_to_keycode(sym) for sym in (0xFFE3, 0xFFE9, ord("v"))]
    for code in shortcut:
        xtest.fake_input(d, X.KeyPress, code)
    for code in reversed(shortcut):
        xtest.fake_input(d, X.KeyRelease, code)
    d.sync()
    await pump(0.5)
    assert panel.get_attributes().map_state == X.IsUnmapped
    await bus.release_name(WATCHER)
    await pump(0.6)
    assert panel.get_attributes().map_state == X.IsViewable
    assert await bus.request_name(WATCHER) == RequestNameReply.PRIMARY_OWNER
    await pump()
    await hide()
    await item.call_activate(0, 0)
    await pump()
    assert panel.get_attributes().map_state == X.IsViewable
    await choose("全部历史")
    await pump()
    await launch("--history")
    await choose("全部历史")
    assert (
        len(
            [
                w
                for w in d.screen().root.query_tree().children
                if w.get_geometry().width > 600
            ]
        )
        == 2
    )
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    history.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
    d.sync()
    await pump()
    for symbol in (ord("e"), ord("a")):
        xtest.fake_input(d, X.KeyPress, d.keysym_to_keycode(symbol))
        xtest.fake_input(d, X.KeyRelease, d.keysym_to_keycode(symbol))
        d.sync()
        await pump()
    await choose("退出知返")
    assert app.returncode is None
    for action, symbol in [(X.KeyPress, 0xFFE3), (X.KeyPress, ord("s")),
                           (X.KeyRelease, ord("s")), (X.KeyRelease, 0xFFE3)]:
        xtest.fake_input(d, action, d.keysym_to_keycode(symbol))
    d.sync()
    await pump()
    await choose("退出知返")
    assert await asyncio.wait_for(app.wait(), 5) == 0
    print(
        "Tray, background capture, pause, watcher recovery, single instance, history reuse and exit OK"
    )


async def main():
    if (
        sys.platform != "linux"
        or os.environ.get("ZHIFAN_TEST_DISPLAY") != os.environ["DISPLAY"]
    ):
        sys.exit("Set ZHIFAN_TEST_DISPLAY to your isolated Xvfb display")
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    assert await bus.request_name(WATCHER) == RequestNameReply.PRIMARY_OWNER
    with tempfile.TemporaryDirectory() as tmp:
        app = await asyncio.create_subprocess_exec(
            sys.argv[1], env=dict(os.environ, XDG_DATA_HOME=tmp)
        )
        try:
            await asyncio.wait_for(
                exercise(bus, app, watcher, Path(tmp) / "zhifan/history.db"), 35
            )
        finally:
            if app.returncode is None:
                app.terminate()
                await app.wait()
            bus.disconnect()


if __name__ == "__main__":
    asyncio.run(main())
