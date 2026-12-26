"""Exercise tiled PNGs on the private Xvfb used by batch.py."""
from array import array
import sqlite3
import struct
import subprocess
import time
import zlib

from batch import X, d, key, run, xtest


def screenshot(wide=False):
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))

    width, height = (10000, 512) if wide else (512, 10000)
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    bands = [(b"\xf1\0\0", 1000), (b"\0\xf2\0", 8000), (b"\0\0\xf3", 1000)]
    if wide:
        rows = (b"\0" + b"".join(pixel * count for pixel, count in bands)) * height
    else:
        rows = b"".join((b"\0" + pixel * width) * count for pixel, count in bands)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def check(path):
    time.sleep(1.8)
    window = next(w for w in d.screen().root.query_tree().children
                  if w.get_geometry().width == 1200)
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    png = screenshot()
    wide = screenshot(True)
    with sqlite3.connect(path) as db:
        row = db.execute("INSERT INTO clips(body,created) VALUES('scroll',4000000000)")
        db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, png))
        row = db.execute("INSERT INTO clips(body,created) VALUES('wide',3999999999)")
        db.execute("INSERT INTO images(id,png) VALUES(?,?)", (row.lastrowid, wide))
    time.sleep(1.6)
    key("Home")
    key("space")
    g = window.get_geometry()

    def colors():
        data = window.get_image(0, 80, 1200, 750, X.ZPixmap, 0xFFFFFFFF).data
        pixels = array("I", data)
        return tuple(pixels.count(value) for value in (0xFFF10000, 0xFF00F200, 0xFF0000F3))

    def expect(index, low, high=900001):
        for _ in range(40):
            counts = colors()
            if low <= counts[index] < high:
                return
            time.sleep(0.1)
        raise AssertionError((index, low, high, counts))

    expect(1, 20000, 30000)
    key("Control_L", "c")
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=4
    ) == png
    key("w")
    expect(0, 850000)
    key("End")
    expect(2, 850000)
    key("Home")
    expect(0, 850000)
    key("1")
    expect(0, 512 * 750, 512 * 750 + 1)
    xtest.fake_input(d, X.MotionNotify, x=g.x + 600, y=g.y + 650)
    xtest.fake_input(d, X.ButtonPress, 1)
    xtest.fake_input(d, X.MotionNotify, x=g.x + 600, y=g.y + 130)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    expect(1, 140000, 210000)
    for _ in range(8):
        xtest.fake_input(d, X.ButtonPress, 5)
        xtest.fake_input(d, X.ButtonRelease, 5)
    d.sync()
    expect(1, 230000)
    key("Next")
    key("plus")
    expect(1, 470000, 490000)
    key("0")
    expect(1, 20000, 30000)
    key("Alt_L", "Right")
    key("h")
    expect(0, 850000)
    key("End")
    expect(2, 850000)
    key("Prior")
    expect(1, 320000)
    key("Home")
    expect(0, 850000)
    for _ in range(8):
        xtest.fake_input(d, X.ButtonPress, 5)
        xtest.fake_input(d, X.ButtonRelease, 5)
    d.sync()
    expect(1, 320000)
    key("Control_L", "c")
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=4
    ) == wide
    print("10,000px wide PNG fit height, edges, page, wheel and lossless copy OK")
    key("Alt_L", "Left")
    expect(1, 20000, 30000)
    key("Return")
    time.sleep(0.4)
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=4
    ) == png
    print("10,000px PNG fit, width, edges, 1:1, drag, wheel, zoom and lossless copy OK")


if __name__ == "__main__":
    run(check)
