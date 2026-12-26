"""Dock type chooser and list shortcuts on batch.py's private Xvfb."""
import sqlite3
import subprocess
import time
from pathlib import Path

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    png = (Path(__file__).resolve().parents[1] / "design/runtime-preview-navigation.png").read_bytes()
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body) VALUES('photo')")
        db.execute("INSERT INTO images(id,png) VALUES(4,?)", (png,))
    time.sleep(1.6)
    dock = windows[1920]
    focus(dock)
    click(dock, 820, 24)
    click(dock, 1100, 64)  # Untagged image
    key("Control_L", "c")
    time.sleep(0.45)
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-out", "-t", "image/png"], timeout=3
    ) == png
    click(dock, 820, 24)
    click(dock, 885, 64)  # Text
    key("Control_L", "c")
    expect("three")
    click(dock, 825, 24)
    key("Right")
    key("Escape")
    key("End")
    key("Control_L", "c")
    expect("one")
    click(dock, 825, 24)
    click(dock, 110, 160)  # Outside must not activate a card
    expect("one")
    print("Select text with mouse, Esc and outside cancel OK")
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO settings VALUES('edge','右侧')")
        db.execute("INSERT INTO settings VALUES('ratio','0.22')")
    time.sleep(1.6)
    assert dock.get_geometry().width == 422
    click(dock, 38, 24)
    key("Right")
    key("Right")
    key("Return")
    expect("one")
    key("Control_L", "c")
    expect("three")
    click(dock, 38, 24)
    key("4")
    key("Control_L", "c")
    expect("two")
    click(dock, 38, 24)
    key("5")
    key("Control_L", "c")
    time.sleep(0.45)
    assert subprocess.check_output(
        ["xclip", "-selection", "clipboard", "-out", "-t", "image/png"], timeout=3
    ) == png
    print("Side dock: change filter with arrows or numbers without implicit copy")

    for width in (1920, 1200):
        focus(windows[width])
        key("Control_L", "2")
        key("Control_L", "c")
        time.sleep(0.45)
        assert subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-out", "-t", "image/png"], timeout=3
        ) == png
        key("Control_L", "4")
        key("Control_L", "c")
        expect("two")
        key("Control_L", "3")
        key("Control_L", "c")
        expect("three")
        key("slash")
        replace("tw")
        key("Escape")
        time.sleep(0.4)
        key("Control_L", "2")
        key("Return")
        time.sleep(0.4)
        expect("three")
        key("Control_L", "0")
        key("Return")
        expect("two")
        print(f"{width}px: images, shared, tagged, empty results and clear type keep the query")

    with sqlite3.connect(path) as db:
        db.executescript("""
        INSERT INTO clips(body,tags) VALUES('two archived','keep');
        INSERT INTO clips(body) VALUES('two alpha'),('two beta'),('other');
        """)
    time.sleep(1.5)
    for width in (1920, 1200):
        focus(windows[width])
        key("Control_L", "5")
        key("Home")
        key("Return")
        expect("two beta")
        key("End")
        key("Return")
        expect("two alpha")
    key("Control_L", "a")
    key("t")
    key("u")
    key("x")
    key("Return")
    time.sleep(1.1)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,tags FROM clips WHERE id>=5 ORDER BY id").fetchall() == [
            ("two archived", "keep"), ("two alpha", "ux"), ("two beta", "ux"), ("other", "")]
    key("Return")
    expect("two alpha")
    key("Control_L", "3")
    key("Home")
    key("Return")
    expect("two beta")
    print("Untagged filter respects search and removes newly tagged records")


if __name__ == "__main__":
    run(check)
