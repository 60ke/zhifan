"""Clipboard output must follow the visible preview on a private Xvfb."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import d, key, run
from edit import focus
from reader import expect
from fast_search import burst


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    design = Path(__file__).resolve().parents[1] / "design"
    first = (design / "B0.png").read_bytes()
    second = (design / "runtime-preview-navigation.png").read_bytes()

    def set_image(data):
        with sqlite3.connect(path) as db:
            db.execute("INSERT OR REPLACE INTO images(id,png) VALUES(3,?)", (data,))
        time.sleep(1.5)

    def expect_png(data):
        result = subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=3
        )
        assert result == data, (len(result), len(data))

    for width in (1200, 1920):
        focus(windows[width])
        key("End")
        key("Control_L", "c")
        expect("one")
        set_image(first)
        key("Home")
        key("space")
        time.sleep(0.8)
        set_image(second)
        key("Control_L", "c")
        expect_png(first)
        subprocess.run(["xclip", "-selection", "clipboard", "-in"], input=b"marker", check=True)
        expect("marker")
        key("Return")
        expect_png(first)
        key("space")
        time.sleep(0.8)
        key("Control_L", "c")
        expect_png(second)
        key("Escape")
        key("End")
        key("Control_L", "c")
        expect("one")
        key("Home")
        burst("space", "Return", "Escape")
        time.sleep(0.8)
        expect("one")
        burst("space", "Return")
        time.sleep(0.8)
        expect_png(second)
        key("End")
        key("Control_L", "c")
        expect("one")
        # Keep the complete pixel data in the second sample, corrupt only IEND.
        for broken in (first[:33], first[:-1] + bytes([first[-1] ^ 1])):
            set_image(broken)
            key("Home")
            key("space")
            time.sleep(0.7)
            key("Control_L", "c")
            expect("one")
            key("Return")
            expect("one")
            key("Escape")
        with sqlite3.connect(path) as db:
            db.execute("UPDATE images SET png=zeroblob(8388609) WHERE id=3")
        time.sleep(1.5)
        key("Home")
        burst("space", "Return")
        time.sleep(0.7)
        expect("one")
        key("F5")
        time.sleep(0.5)
        expect("one")
        set_image(first)
        key("Control_L", "c")  # cached failure until explicitly reloaded
        expect("one")
        key("F5")
        time.sleep(0.8)
        expect("one")  # retry never replays the earlier copy
        key("Control_L", "c")
        expect_png(first)
        key("Escape")
        print(f"{width}px: oversized image, safe retry and exact subsequent copy OK")
        print(f"{width}px: PNG snapshot, reopen and broken-image copy guard OK")


if __name__ == "__main__":
    run(check)
