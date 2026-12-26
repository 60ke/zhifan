"""Private Xvfb running one nested KWin 6.3 or Mutter 48 Wayland compositor."""

import asyncio
import os
import sqlite3
import sys
import tempfile
from pathlib import Path

from dbus_next import RequestNameReply
from dbus_next.aio import MessageBus
from tray import WATCHER, Watcher
from wayland import clipboard_helpers
from Xlib import XK, X, display
from Xlib.ext import xtest


def focus_nested():
    for name in ("DISPLAY", "WAYLAND_DISPLAY"):
        if not os.getenv(name) or os.getenv(
            "ZHIFAN_TEST_" + ("WAYLAND" if name.startswith("WAYLAND") else name)
        ) != os.getenv(name):
            sys.exit("Requires an isolated nested compositor")
    d = display.Display()
    (window,) = [
        w
        for w in d.screen().root.query_tree().children
        if w.get_geometry().width == 800 and w.get_geometry().height == 600
    ]
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    return d


async def exercise(bus, watcher, path, d):
    choose, copy, clips = await clipboard_helpers(bus, watcher, path)

    async def save():
        keys = [
            d.keysym_to_keycode(XK.string_to_keysym(k))
            for k in ("Control_L", "Shift_L", "v")
        ]
        for key in keys:
            xtest.fake_input(d, X.KeyPress, key)
        for key in reversed(keys):
            xtest.fake_input(d, X.KeyRelease, key)
        d.sync()
        await asyncio.sleep(0.6)

    await asyncio.sleep(0.8)
    await copy(b"before")
    await choose("开启记录")
    await copy("后台采集".encode())
    if sys.argv[2] == "kwin":
        assert clips() == [("后台采集",)], clips()
        await choose("暂停记录")
    else:
        assert not clips()
    await copy("手动保存".encode())
    count = len(clips())
    await save()
    assert len(clips()) == count + 1 and clips()[-1] == ("手动保存",), clips()
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    await copy(png, "--type", "image/png")
    assert len(clips()) == count + 1
    await save()
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT png FROM images").fetchone() == (png,)
    await copy(b"ignored")
    assert len(clips()) == count + 2
    await choose("退出知返")
    print(
        sys.argv[2], "recording availability, manual text and PNG capture, and pause OK"
    )


async def main():
    assert sys.argv[2] in ("mutter", "kwin")
    d = focus_nested()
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
                exercise(bus, watcher, Path(tmp) / "zhifan/history.db", d), 25
            )
            assert await asyncio.wait_for(app.wait(), 5) == 0
        finally:
            if app.returncode is None:
                app.terminate()
                await app.wait()
            d.close()
            bus.disconnect()


if __name__ == "__main__":
    asyncio.run(main())
