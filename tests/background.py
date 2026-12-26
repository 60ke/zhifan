"""Measure only the app process on a private 1920x1080 Xvfb desktop."""
import asyncio
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from dbus_next import RequestNameReply
from dbus_next.aio import MessageBus
from Xlib import X, XK, display
from Xlib.ext import xtest
from tray import WATCHER, Watcher
from wayland import clipboard_helpers
from x11_capture import png


def sample(pid):
    proc = Path(f"/proc/{pid}")
    ticks = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    cpu = (int(ticks[11]) + int(ticks[12])) / os.sysconf("SC_CLK_TCK")
    memory = {}
    for line in (proc / "smaps_rollup").read_text().splitlines():
        key, _, rest = line.partition(":")
        if key in ("Rss", "Pss"):
            memory[key] = int(rest.split()[0]) / 1024
    return time.monotonic(), cpu, memory


async def exercise(bus, watcher, app, path):
    choose, _, _ = await clipboard_helpers(bus, watcher, path)
    d = display.Display()
    await asyncio.sleep(1.5)
    panel = next(w for w in d.screen().root.query_tree().children
                 if w.get_geometry().width > 600)

    def key(name):
        code = d.keysym_to_keycode(XK.string_to_keysym(name))
        for event in (X.KeyPress, X.KeyRelease):
            xtest.fake_input(d, event, code)
        d.sync()

    def focus():
        panel.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()

    async def measure(label, payloads=()):
        start, cpu, _ = sample(app.pid)
        for mime, data in payloads:
            subprocess.run(["xclip", "-selection", "clipboard", "-t", mime, "-in"],
                           input=data, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           timeout=3, check=True)
            await asyncio.sleep(0.32)
        await asyncio.sleep(max(0.7, 5 - (time.monotonic() - start)))
        end, used, mem = sample(app.pid)
        print(f"{label:20} {end-start:.2f}s  CPU {(used-cpu)*100/(end-start):5.1f}%  "
              f"RSS {mem['Rss']:.1f} MiB  PSS {mem['Pss']:.1f} MiB")

    focus()
    # GPUI presents for one second after input. Exclude that warm-up.
    await asyncio.sleep(2)
    await measure("visible paused")
    await measure("visible settled")
    key("Escape")
    await asyncio.sleep(0.6)
    assert panel.get_attributes().map_state == X.IsUnmapped
    await measure("hidden paused")
    await choose("开启记录")
    await measure("hidden recording")
    text = [("UTF8_STRING", f"synthetic {n}".encode()) for n in range(12)]
    images = [("image/png", png(768, n)) for n in range(4)]
    await measure("hidden 12 texts", text)
    await measure("hidden 4 PNG", images)
    await measure("hidden after PNG")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM clips").fetchone() == (100016,)
        assert db.execute("SELECT count(*) FROM images").fetchone() == (4,)
    await choose("暂停记录")
    # Overwrite the X selection before waking: otherwise an ignored Enter
    # could falsely pass because the newest PNG is already on the clipboard.
    subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"sentinel",
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    await choose("打开知返")
    assert panel.get_attributes().map_state == X.IsViewable
    focus()
    await asyncio.sleep(0.8)
    key("Return")
    await asyncio.sleep(0.35)
    result = subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=4
    )
    assert result == images[-1][1]
    key("slash")
    await asyncio.sleep(0.2)
    for char in "synthetic":
        key(char)
    await asyncio.sleep(0.6)
    key("Escape")
    await asyncio.sleep(0.2)
    key("Right")
    await asyncio.sleep(0.3)
    key("Escape")
    await asyncio.sleep(0.4)
    assert panel.get_attributes().map_state == X.IsUnmapped
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('synthetic newest')")
    await asyncio.sleep(1.4)
    await choose("打开知返")
    focus()
    await asyncio.sleep(0.45)
    key("Return")
    await asyncio.sleep(0.35)
    assert subprocess.check_output(["xclip", "-selection", "clipboard", "-out"],
                                   timeout=4) == b"synthetic 10"
    print("Filtered selection retained across hide, insert and wake")
    await choose("退出知返")
    assert await asyncio.wait_for(app.wait(), 5) == 0
    d.close()
    print("16/16 background clips recorded, latest PNG selected on wake")


async def main(scenario=exercise):
    if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
        sys.exit("Requires a private Xvfb display")
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    assert await bus.request_name(WATCHER) == RequestNameReply.PRIMARY_OWNER
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "zhifan/history.db"
        path.parent.mkdir()
        with sqlite3.connect(path) as db:
            db.executescript("""
            CREATE TABLE clips(id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT,
              tags TEXT DEFAULT '', favorite INTEGER DEFAULT 0,
              shared INTEGER DEFAULT 0, created INTEGER DEFAULT (unixepoch()));
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
            INSERT INTO clips(body,created) SELECT 'record '||i,i FROM n;
            """)
        env = dict(os.environ, XDG_DATA_HOME=tmp)
        env.pop("WAYLAND_DISPLAY", None)
        app = await asyncio.create_subprocess_exec(sys.argv[1], env=env)
        try:
            await asyncio.wait_for(scenario(bus, watcher, app, path), 65)
        finally:
            if app.returncode is None:
                app.terminate()
                await app.wait()
            bus.disconnect()


if __name__ == "__main__":
    asyncio.run(main())
