"""Run with dbus-run-session inside an isolated headless Sway session."""

import asyncio
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

from dbus_next import RequestNameReply, Variant
from dbus_next.aio import MessageBus
from tray import WATCHER, Watcher


async def clipboard_helpers(bus, watcher, path):
    name = await asyncio.wait_for(watcher.service, 10)
    node = await bus.introspect(name, "/MenuBar")
    menu = bus.get_proxy_object(name, "/MenuBar", node).get_interface(
        "com.canonical.dbusmenu"
    )

    async def choose(label):
        _, layout = await menu.call_get_layout(0, 1, ["label"])
        entries = {
            child.value[1]["label"].value: child.value[0]
            for child in layout[2]
            if "label" in child.value[1]
        }
        assert label in entries, entries
        await menu.call_event(entries[label], "clicked", Variant("s", ""), 0)
        await asyncio.sleep(0.45)

    async def copy(data, *args):
        await asyncio.to_thread(
            subprocess.run,
            ["wl-copy", *args],
            input=data,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=True,
            timeout=3,
        )
        await asyncio.sleep(0.35)

    def clips():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT body FROM clips ORDER BY id").fetchall()

    return choose, copy, clips


async def exercise(bus, watcher, path):
    choose, copy, clips = await clipboard_helpers(bus, watcher, path)

    def panel():
        tree = json.loads(subprocess.check_output(["swaymsg", "-r", "-t", "get_tree"]))

        def windows(node):
            if node.get("app_id") == "zhifan":
                yield node
            for child in node["nodes"] + node["floating_nodes"]:
                yield from windows(child)

        return next(windows(tree))

    await asyncio.sleep(0.75)
    rect = panel()["rect"]
    outputs = json.loads(
        await asyncio.to_thread(
            subprocess.check_output, ["swaymsg", "-r", "-t", "get_outputs"]
        )
    )
    output = next(item["rect"] for item in outputs if item["focused"])
    assert rect["height"] == round(max(215, output["height"] * 0.29)), rect
    assert rect["width"] == output["width"], rect
    assert rect["y"] + rect["height"] == output["y"] + output["height"], rect
    await copy(b"existing")
    await choose("开启记录")
    await asyncio.to_thread(
        subprocess.run,
        ["swaymsg", "workspace", "9"],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    await copy(b"primary", "--primary")
    assert not clips(), clips()
    await copy("知返 Wayland".encode())
    assert clips() == [("知返 Wayland",)], clips()
    image = (Path(__file__).resolve().parents[1] / "design" / "B0.png").read_bytes()
    await copy(image[:-10], "--type", "image/png")
    assert clips() == [("知返 Wayland",)], "truncated PNG created a record"
    await copy(image, "--type", "image/png")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT png FROM images").fetchone()[0] == image
    await choose("暂停记录")
    await copy(b"private")
    await choose("开启记录")
    assert len(clips()) == 2, clips()
    await copy(b"resumed")
    assert clips()[-1] == ("resumed",)
    await asyncio.to_thread(
        subprocess.run,
        ["swaymsg", "workspace", "1"],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    await asyncio.sleep(0.45)

    async def key(name):
        await asyncio.to_thread(
            subprocess.run, ["wtype", "-k", name], check=True, timeout=3
        )
        await asyncio.sleep(0.4)

    def read(mime):
        return subprocess.check_output(["wl-paste", "-n", "-t", mime], timeout=3)

    await key("Home")
    await key("Right")
    await key("Return")
    assert read("image/png") == image
    await key("Right")
    await key("Return")
    assert read("text/plain;charset=utf-8") == "知返 Wayland".encode()
    assert len(clips()) == 3
    await key("Escape")
    assert not panel()["visible"]
    await choose("打开知返")
    assert panel()["visible"] and panel()["rect"] == rect, panel()["rect"]
    await key("Escape")
    assert not panel()["visible"]
    with sqlite3.connect(path) as db:
        db.executemany("INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)",
                       [("edge", "右侧"), ("length", "0.6")])
    await asyncio.sleep(1.2)
    assert not panel()["visible"]
    await choose("打开知返")
    docked = panel()["rect"]
    assert panel()["visible"]
    assert docked["width"] == round(max(360, output["width"] * 0.29)), docked
    assert docked["height"] == round(max(300, (output["height"] - 40) * 0.6)), docked
    assert docked["x"] + docked["width"] == output["x"] + output["width"], docked
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO settings VALUES('repeat','recent')")
    await copy(image, "--type", "image/png")
    await copy("知返 Wayland".encode())
    with sqlite3.connect(path) as db:
        assert db.execute(
            "SELECT id FROM clips ORDER BY created DESC,ordinal DESC,id DESC"
        ).fetchall() == [(1,), (2,), (3,)]
    await choose("退出知返")
    print(
        "Wayland background text, PNG, primary exclusion, pause, resume, copy-back and duplicate promotion OK"
    )


async def main():
    if not os.environ.get("WAYLAND_DISPLAY") or os.getenv(
        "ZHIFAN_TEST_WAYLAND"
    ) != os.getenv("WAYLAND_DISPLAY"):
        sys.exit("Set ZHIFAN_TEST_WAYLAND to the private headless Sway session")
    await asyncio.to_thread(
        subprocess.run,
        ["swaymsg", "workspace", "1"],
        check=True,
        stdout=subprocess.DEVNULL,
    )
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
                exercise(bus, watcher, Path(tmp) / "zhifan/history.db"), 30
            )
            assert await asyncio.wait_for(app.wait(), 5) == 0
        finally:
            if app.returncode is None:
                app.terminate()
                await app.wait()
            bus.disconnect()


if __name__ == "__main__":
    if os.getenv("ZHIFAN_TEST_WAYLAND") != os.environ["WAYLAND_DISPLAY"]:
        sys.exit("Requires an isolated Wayland session")
    # Create a virtual keyboard before GPUI binds to the seat.
    with subprocess.Popen(["wtype", "-s", "60000"]) as keyboard:
        try:
            asyncio.run(main())
        finally:
            keyboard.terminate()
