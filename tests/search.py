"""End-to-end search on a private Xvfb with synthetic records only."""

import os
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

from Xlib import XK, X, display
from Xlib.ext import xtest

if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
    sys.exit("Requires a private Xvfb display")

d = display.Display()


def key(*names):
    codes = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in names]
    for c in codes:
        xtest.fake_input(d, X.KeyPress, c)
    for c in reversed(codes):
        xtest.fake_input(d, X.KeyRelease, c)
    d.sync()


def expect_clip(text):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        data = subprocess.run(
            ["xclip", "-selection", "clipboard", "-out"],
            capture_output=True,
            timeout=2,
            check=False,
        )
        if data.returncode == 0 and data.stdout == text.encode():
            return
        time.sleep(0.08)
    raise AssertionError("clipboard did not match the complete expected result")


def png(rgb):
    def chunk(name, data):
        return (
            struct.pack(">I", len(data))
            + name
            + data
            + struct.pack(">I", zlib.crc32(name + data))
        )

    header = struct.pack(">IIBBBBB", 1024, 512, 8, 2, 0, 0, 0)
    data = zlib.compress((bytes(1) + rgb * 1024) * 512)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", data)
        + chunk(b"IEND", b"")
    )


def expect_color(panel, rgb):
    geom = panel.get_geometry()
    deadline = time.monotonic() + 6
    while time.monotonic() < deadline:
        pixels = panel.get_image(
            0, 0, geom.width, geom.height, X.ZPixmap, 0xFFFFFFFF
        ).data
        if pixels.count(rgb[::-1]) > 3000:
            return
        time.sleep(0.12)
    raise AssertionError("missing expected thumbnail color")


def check_location(path, previous_clip):
    # Locate a non-first match by ID, inspect its unfiltered neighbor, then
    # return after both the result index and the history index have changed.
    key("slash")
    time.sleep(0.2)
    key("Control_L", "a")
    for c in "marker":
        key(c)
    time.sleep(0.6)
    key("Escape")
    time.sleep(0.2)
    key("Right")
    time.sleep(0.2)
    key("space")
    time.sleep(0.2)
    key("l")
    time.sleep(0.6)
    expect_clip(previous_clip)
    key("Right")
    key("Return")
    expect_clip("record 49999")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body,created) VALUES('marker newest',110000)")
    time.sleep(1.5)
    key("Escape")
    time.sleep(0.65)
    key("Return")
    expect_clip("marker middle")
    key("Right")
    key("Return")
    expect_clip("marker oldest")
    key("l")
    time.sleep(0.6)
    key("Left")
    key("Return")
    expect_clip("record 40001")
    # A missing anchor must never cause Enter to copy a replacement.
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE id=40000")
    key("Escape")
    time.sleep(0.7)
    key("Return")
    time.sleep(0.25)
    expect_clip("record 40001")
    key("Home")
    key("Return")
    expect_clip("marker newest")
    print("Locate from preview and list, adjacent rows, return after insertion and deletion OK")


def check_images(panel, path):
    red, blue = bytes([220, 45, 20]), bytes([40, 40, 225])
    with sqlite3.connect(path) as db:
        for n in range(40):
            color = red if n == 39 else blue if n == 0 else bytes([70, 150, n])
            row = db.execute(
                "INSERT INTO clips(body,created) VALUES('picture',?)", [200000 + n]
            )
            db.execute(
                "INSERT INTO images(id,png) VALUES(?,?)", [row.lastrowid, png(color)]
            )
    time.sleep(0.8)
    key("slash")
    time.sleep(0.2)
    key("Control_L", "a")
    for c in "picture":
        key(c)
    expect_color(panel, red)
    key("Escape")
    time.sleep(0.2)
    key("End")
    expect_color(panel, blue)
    key("space")
    expect_color(panel, blue)
    time.sleep(0.25)
    key("Escape")
    time.sleep(0.25)
    key("Home")
    expect_color(panel, red)
    key("Return")
    time.sleep(0.3)
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=4
    ) == png(red)
    print("PNG thumbnail eviction, preview and byte-exact full-size copy OK")


with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "zhifan" / "history.db"
    path.parent.mkdir()
    mixed = "片段" * 400 + "\r\n" * 8 + "Résumé [A.*] 🏔️"
    oldest = "原始记录" * 200 + "needle"
    with sqlite3.connect(path) as db:
        db.executescript("""
        CREATE TABLE clips(id INTEGER PRIMARY KEY,body TEXT,tags TEXT DEFAULT '',favorite INTEGER DEFAULT 0,shared INTEGER DEFAULT 0,created INTEGER);
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
        INSERT INTO clips(body,created) SELECT 'record '||i,i FROM n;
        """)
        db.execute("UPDATE clips SET body=?,tags='UX client' WHERE id=1", [oldest])
        db.execute("UPDATE clips SET body='need',tags='UX' WHERE id=2")
        db.execute("UPDATE clips SET body=?,tags='收藏 重要 灵感 项目 调研 原型 调整 客户 Été' WHERE id=3", [mixed])
        db.execute("UPDATE clips SET body=?,tags='客户 Été稿' WHERE id=4", [mixed+" partial"])
        db.executemany("UPDATE clips SET body=? WHERE id=?",
                       [("marker first", 60000), ("marker middle", 50000),
                        ("marker oldest", 40000)])
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    app = subprocess.Popen([sys.argv[1]], env=env)
    try:
        time.sleep(2)
        panel = next(
            w
            for w in d.screen().root.query_tree().children
            if w.get_geometry().width > 600
        )
        panel.set_input_focus(X.RevertToPointerRoot, X.CurrentTime)
        d.sync()
        time.sleep(0.3)
        key("End")
        time.sleep(0.25)
        key("Return")
        expect_clip(oldest)
        key("Home")
        time.sleep(0.25)
        key("Return")
        expect_clip("record 100000")
        key("Next")
        time.sleep(0.25)
        key("Return")
        width, height = panel.get_geometry().width, panel.get_geometry().height
        page = int((width - 16) / (max(186, (height - 60) * 1.05) + 10))
        expect_clip(f"record {100000 - page}")
        key("Prior")
        time.sleep(0.25)
        key("Return")
        expect_clip("record 100000")
        print("PageDown/PageUp round trip OK")
        key("slash")
        time.sleep(0.2)
        for c in "needle":
            key(c)
        key("Return")
        expect_clip(oldest)
        key("slash")
        time.sleep(0.2)
        key("Control_L", "a")
        for c in "need":
            key(c)
        time.sleep(0.6)
        key("Return")
        expect_clip("need")
        key("slash")
        time.sleep(0.2)
        key("Control_L", "a")
        subprocess.run(["xclip", "-selection", "clipboard", "-in"],
                       input="#ÉTÉ #客户 RÉSUMÉ [a.*]".encode(), check=True)
        key("Control_L", "v")
        # On the default light panel the first line and the start of the tag
        # strip should both show accent highlights, even after eight CRLFs.
        deadline = time.monotonic() + 5
        def highlights(y):
            pixels = panel.get_image(26, y, 140, 42, X.ZPixmap, 0xFFFFFFFF).data
            return sum(pixels.count(bytes.fromhex(c)) for c in ("f6dac3", "f6d9c2"))

        while time.monotonic() < deadline:
            if highlights(90) > 250 and highlights(228) > 200:
                break
            time.sleep(0.08)
        else:
            raise AssertionError("body or tag highlight outside the visible card")
        key("Return")
        expect_clip(mixed)
        print("Unicode mixed tag/phrase search and full original text OK")
        check_location(path, mixed)
        check_images(panel, path)
        assert app.poll() is None
        print(
            "100k rows: End/Home, rapid typing + Enter, full content and replacement query OK"
        )
    finally:
        app.terminate()
        app.wait(timeout=4)
        d.close()
