"""List image copies on batch.py's isolated Xvfb, without opening a preview."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import d, key, run
from edit import focus
from fast_search import burst
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO images(id,png) VALUES(?,?)",
                       [(3, png[:33]), (2, png)])
    time.sleep(1.5)

    def expect_png():
        for _ in range(30):
            result = subprocess.run(
                ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"],
                capture_output=True, timeout=3,
            )
            if result.returncode == 0:
                assert result.stdout == png
                return
            time.sleep(0.1)
        raise AssertionError("PNG missing")

    for width in (1200, 1920):
        focus(windows[width])
        key("End")
        key("Control_L", "c")
        expect("one")
        key("Home")
        key("Control_L", "c")
        time.sleep(0.6)
        expect("one")
        key("Return")
        time.sleep(0.6)
        expect("one")
        key("Down")
        burst("Return", "Down")
        time.sleep(1)
        expect("one")
        key("Up")
        burst("Return")
        focus(windows[1920 if width == 1200 else 1200])
        time.sleep(0.6)
        expect("one")
        focus(windows[width])
        key("Control_L", "c")
        expect_png()
        key("End")
        key("Control_L", "c")
        expect("one")
        key("Up")
        key("Return")
        expect_png()
        key("End")
        key("Control_L", "c")
        expect("one")
        key("slash")
        burst("t", "w", "o", "Return")
        expect_png()
        key("slash")
        key("Control_L", "a")
        burst("o", "n", "e", "Return")
        time.sleep(0.6)
        expect("one")
        key("slash")
        key("Control_L", "a")
        burst("t", "w", "o")
        time.sleep(0.6)
        burst("Return", "slash")
        time.sleep(0.8)
        expect("one")
        key("Return")
        expect_png()
        print(f"{width}px: immediate and refocused search image copy, search takeover OK")
        print(f"{width}px: rejected truncated PNG, canceled navigation, exact Ctrl+C and Enter OK")


if __name__ == "__main__":
    run(check)
