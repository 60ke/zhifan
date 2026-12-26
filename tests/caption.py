"""Image caption reading and copy on batch.py's isolated Xvfb display."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import d, key, run
from edit import focus, replace
from fast_search import burst
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    caption = "客户🌙 Marker\r\n" + ("说明内容\r\n" * 80) + "第二处 MARKER"
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET body=? WHERE id=3", (caption,))
        db.execute("INSERT INTO images VALUES(3,?)", (png,))
        db.execute("UPDATE clips SET body='marker broken' WHERE id=2")
        db.execute("INSERT INTO images VALUES(2,?)", (png[:33],))
    time.sleep(1.5)
    for width in (1200, 1920):
        focus(windows[width])
        key("End")
        key("Control_L", "c")
        expect("one")
        key("slash")
        replace("marker")
        key("Escape")
        time.sleep(0.5)
        burst("space", "i")
        time.sleep(0.6)
        expect("one")
        key("Control_L", "c")
        expect("Marker")
        key("F3")
        key("Control_L", "c")
        expect("MARKER")
        key("Control_L", "Shift_L", "c")
        expect(caption)
        key("i")
        key("Control_L", "c")
        time.sleep(0.45)
        assert subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=3
        ) == png
        key("i")
        key("Control_L", "c")
        expect("MARKER")
        key("Return")
        expect(caption)
        key("Alt_L", "Right")
        time.sleep(0.5)
        key("Control_L", "c")
        expect(caption)  # a broken image never falls back to copying text
        key("i")
        key("Control_L", "a")
        key("Control_L", "c")
        expect("marker broken")
        key("Escape")
        print(f"{width}px: image/description toggle, hits, retained selection and damaged PNG OK")


if __name__ == "__main__":
    run(check)
