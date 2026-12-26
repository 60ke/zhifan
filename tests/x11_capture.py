"""Instrument a synthetic X11 selection owner on a dedicated Xvfb display."""
import asyncio
import os
import random
import sqlite3
import struct
import sys
import tempfile
import zlib
from pathlib import Path

from dbus_next import RequestNameReply
from dbus_next.aio import MessageBus
from tray import WATCHER, Watcher
from wayland import clipboard_helpers
from Xlib import X, Xatom, display
from Xlib.protocol.event import SelectionNotify


def png(side=512, seed=5):
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))
    header = struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)
    rng = random.Random(seed)
    data = zlib.compress(b"".join(b"\0" + rng.randbytes(3*side) for _ in range(side)))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", data) + chunk(b"IEND", b"")


class Owner:
    def __init__(self):
        self.d = display.Display()
        self.window = self.d.screen().root.create_window(
            0, 0, 1, 1, 0, X.CopyFromParent, X.InputOutput, X.CopyFromParent)
        self.clip, self.targets, self.image, self.text = map(
            self.d.intern_atom, ["CLIPBOARD", "TARGETS", "image/png", "UTF8_STRING"])
        self.payload = png(128)
        assert len(self.payload) < 240000
        self.kind = self.image
        self.private = False
        self.hint = self.d.intern_atom("x-kde-passwordManagerHint")
        self.requests = 0
        self.reads = 0
        self.stall = False

    def claim(self):
        self.window.set_selection_owner(self.clip, X.CurrentTime)
        self.d.sync()
        self.process()

    def process(self):
        while self.d.pending_events():
            e = self.d.next_event()
            if e.type != X.SelectionRequest:
                continue
            self.requests += 1
            prop = e.property
            if e.target == self.targets:
                targets = [self.targets, self.kind]
                if self.private:
                    targets.append(self.hint)
                e.requestor.change_property(prop, Xatom.ATOM, 32, targets)
            elif e.target == self.kind:
                self.reads += 1
                if self.stall:
                    continue
                e.requestor.change_property(prop, self.kind, 8, self.payload)
            else:
                prop = X.NONE
            e.requestor.send_event(SelectionNotify(
                time=e.time, requestor=e.requestor, selection=e.selection,
                target=e.target, property=prop))
            self.d.flush()


async def test(bus, watcher, path, app):
    choose, _, clips = await clipboard_helpers(bus, watcher, path)
    def workers():
        names = []
        for task in Path(f"/proc/{app.pid}/task").glob("*/comm"):
            try:
                names.append(task.read_text().strip())
            except FileNotFoundError:
                pass
        return names.count("clipboard-x11")

    owner = Owner()
    loop = asyncio.get_running_loop()
    loop.add_reader(owner.d.fileno(), owner.process)
    try:
        await asyncio.sleep(0.8)
        assert workers() == 0
        owner.claim()
        await choose("开启记录")
        assert workers() == 1
        await asyncio.sleep(0.5)
        initial = owner.reads
        assert not clips()
        owner.payload = png(128, 6)
        owner.claim()
        await asyncio.sleep(0.65)
        assert len(clips()) == 1, clips()
        after = owner.reads
        await asyncio.sleep(6.1)
        print(f"PNG requests: at startup {initial}, on change {after-initial}, "
              f"during 6.1s idle {owner.reads-after}", flush=True)
        assert initial == 0 and after == 1 and owner.reads == after
        original = owner.payload
        for damaged in (original[:33], original[:-10]):
            owner.payload = damaged
            before = owner.reads
            owner.claim()
            await asyncio.sleep(0.35)
            assert owner.reads > before and len(clips()) == 1 and workers() == 1
        print("Truncated PNGs skipped without pausing X11 recording")
        owner.payload = original
        # A valid PNG signature with an oversized canvas must not turn off recording.
        owner.payload = owner.payload[:16] + struct.pack(">I", 200000) + owner.payload[20:]
        owner.claim()
        await asyncio.sleep(0.25)
        assert len(clips()) == 1 and owner.reads > after
        owner.kind = owner.text
        owner.stall = True
        after = owner.reads
        owner.claim()
        await asyncio.sleep(0.15)
        assert owner.reads > after
        # Reclaim the selection on the same window during a stalled conversion.
        # A newer request must not wait for the previous two-second timeout.
        owner.stall = False
        owner.payload = b"replacement"
        owner.claim()
        await asyncio.sleep(0.5)
        assert clips()[-1] == ("replacement",), clips()
        owner.stall = True
        after = owner.reads
        owner.claim()
        await asyncio.sleep(0.2)
        assert owner.reads > after
        await asyncio.wait_for(choose("暂停记录"), 1.3)
        assert workers() == 0
        previous = owner.requests
        owner.claim()
        await asyncio.sleep(1.1)
        assert owner.requests == previous and len(clips()) == 2
        owner.stall = False
        owner.payload = b"while paused"
        owner.private = True
        reads = owner.reads
        await choose("开启记录")
        assert owner.requests > previous and owner.reads == reads
        owner.private = False  # same selection, privacy hint vanishes on retry
        await asyncio.sleep(1.4)
        assert len(clips()) == 2 and workers() == 1 and owner.reads == reads
        owner.payload = b"new public selection"
        owner.claim()
        await asyncio.sleep(0.65)
        assert clips()[-1] == ("new public selection",), clips()
        print("Existing private selection never read after hint removal, new claim OK")
        await choose("暂停记录")
        reads = owner.reads
        owner.payload = "暂停期间".encode()
        owner.claim()
        await asyncio.sleep(0.3)
        assert owner.reads == reads
        await choose("开启记录")
        await asyncio.sleep(1.3)
        assert owner.reads >= reads + 2 and len(clips()) == 3, clips()
        # Some owners update text silently, without a new XFixes event.
        owner.payload = "恢复后".encode()
        await asyncio.sleep(1.4)
        assert clips()[3:] == [("恢复后",)], clips()
        owner.payload = "暂停期间".encode()
        owner.claim()
        await asyncio.sleep(0.6)
        assert clips()[3:] == [("恢复后",), ("暂停期间",)], clips()
        print("Resume ignored unchanged text, detected silent update and allowed later recopy")
        data = png()
        for mime, payload in [("UTF8_STRING", b"x"*300000), ("image/png", data)]:
            proc = await asyncio.create_subprocess_exec(
                "xclip", "-selection", "clipboard", "-t", mime, "-in",
                stdin=asyncio.subprocess.PIPE)
            await proc.communicate(payload)
            assert proc.returncode == 0
            await asyncio.sleep(0.8)
        with sqlite3.connect(path) as db:
            assert len(clips()) == 6, clips()
            assert db.execute("SELECT png FROM images ORDER BY id DESC LIMIT 1").fetchone() == (data,)
        await choose("退出知返")
        assert await asyncio.wait_for(app.wait(), 4) == 0
        print("X11 cancellation, pause, oversized text and byte-exact incremental PNG OK")
    finally:
        loop.remove_reader(owner.d.fileno())
        owner.d.close()


async def main():
    if not os.getenv("DISPLAY") or os.getenv("DISPLAY") != os.getenv("ZHIFAN_TEST_DISPLAY"):
        sys.exit("Requires a private Xvfb display")
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    assert await bus.request_name(WATCHER) == RequestNameReply.PRIMARY_OWNER
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, XDG_DATA_HOME=tmp)
        env.pop("WAYLAND_DISPLAY", None)
        app = await asyncio.create_subprocess_exec(sys.argv[1], env=env)
        try:
            await asyncio.wait_for(test(bus, watcher, Path(tmp)/"zhifan/history.db", app), 40)
        finally:
            if app.returncode is None:
                app.terminate()
                await app.wait()
            bus.disconnect()


if __name__ == "__main__":
    asyncio.run(main())
