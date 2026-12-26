"""Run against an isolated display. Use the real one-minute recording period."""
import asyncio
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from dbus_next import RequestNameReply
from dbus_next.aio import MessageBus
from tray import WATCHER, Watcher
from wayland import clipboard_helpers


async def exercise(bus, watcher, path, wayland):
    choose, wl_copy, clips = await clipboard_helpers(bus, watcher, path)
    name = await watcher.service
    node = await bus.introspect(name, "/StatusNotifierItem")
    item = bus.get_proxy_object(name, "/StatusNotifierItem", node).get_interface(
        "org.kde.StatusNotifierItem"
    )

    async def copy(text):
        if wayland:
            return await wl_copy(text.encode())
        await asyncio.to_thread(
            subprocess.run, ["xclip", "-selection", "clipboard", "-in"],
            input=text.encode(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            check=True, timeout=3,
        )
        await asyncio.sleep(0.4)

    await asyncio.sleep(1)
    assert "已暂停" in await item.get_title()
    await copy("before session")
    await choose("只记录 15 分钟")
    assert "记录至" in await item.get_title()
    await choose("暂停记录")
    await copy("between sessions")
    assert not clips()
    loop = asyncio.get_running_loop()
    start = loop.time()
    await choose("只记录 1 分钟")
    assert "记录至" in await item.get_title()
    await copy("inside")
    assert clips() == [("inside",)], clips()
    print("Timed start, early pause, resume without backfill OK", flush=True)
    await asyncio.sleep(max(0, start + 58 - loop.time()))
    await copy("near deadline")
    assert clips() == [("inside",), ("near deadline",)], clips()
    await asyncio.sleep(max(0, start + 60.25 - loop.time()))
    await copy("after deadline")
    await asyncio.sleep(1.2)
    assert "已暂停" in await item.get_title(), await item.get_title()
    assert len(clips()) == 2, clips()
    await choose("开启记录")
    await asyncio.sleep(1.2)
    assert len(clips()) == 2, clips()
    await copy("manually resumed")
    assert clips() == [("inside",), ("near deadline",), ("manually resumed",)], clips()
    await choose("退出知返")
    print("One-minute expiry, ignored late content and manual restart OK")


async def main():
    wayland = sys.argv[2] == "wayland"
    if wayland:
        if not os.getenv("WAYLAND_DISPLAY") or os.getenv("ZHIFAN_TEST_WAYLAND") != os.getenv("WAYLAND_DISPLAY"):
            sys.exit("Requires private headless Wayland")
    elif sys.argv[2] != "x11" or not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
        sys.exit("Requires private Xvfb")
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    assert await bus.request_name(WATCHER) == RequestNameReply.PRIMARY_OWNER
    try:
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, XDG_DATA_HOME=tmp)
            env.pop("DISPLAY" if wayland else "WAYLAND_DISPLAY", None)
            app = await asyncio.create_subprocess_exec(sys.argv[1], env=env)
            try:
                await asyncio.wait_for(exercise(bus, watcher, Path(tmp) / "zhifan/history.db", wayland), 90)
                assert await asyncio.wait_for(app.wait(), 5) == 0
            finally:
                if app.returncode is None:
                    app.terminate()
                    await app.wait()
    finally:
        bus.disconnect()


if __name__ == "__main__":
    asyncio.run(main())
