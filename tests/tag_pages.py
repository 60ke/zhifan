"""Number keys and pagination in the selected card's tag menu."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        UPDATE clips SET tags='a b c d e f g h i j k blue' WHERE id=3;
        UPDATE clips SET tags='b j blueprint' WHERE id=2;
        UPDATE clips SET tags='k blue' WHERE id=1;
        """)
    time.sleep(1.5)
    for width in (1920, 1200):
        focus(windows[width])
        key("Home")
        key("Control_L", "c")
        expect("three")
        key("g")
        key("Next")
        key("9")  # No ninth slot on the last page.
        key("2")  # k
        time.sleep(0.45)
        expect("three")
        key("Down")
        key("Control_L", "c")
        expect("one")
        key("Escape")
        time.sleep(0.4)
        key("g")
        key("End")
        key("Prior")
        key("2")  # b
        time.sleep(0.45)
        expect("one")
        key("Down")
        key("Control_L", "c")
        expect("two")
        key("Escape")
        time.sleep(0.45)
        key("slash")
        replace("blu")
        key("Escape")
        time.sleep(0.5)
        key("Home")
        key("g")
        key("1")  # blue moves to the first slot, excludes blueprint.
        time.sleep(0.45)
        expect("two")
        key("Down")
        key("Control_L", "c")
        expect("one")
        print(f"{width}px: numbered pages, invalid key and first match OK")

    history = windows[1200]
    history.configure(width=330, height=320)
    focus(history)
    key("slash")
    replace("thr")
    key("Escape")
    time.sleep(0.5)
    key("Home")
    key("g")
    key("Next")
    key("2")  # Only one slot at this width.
    click(history, 140, 65)  # b on page two
    time.sleep(0.45)
    expect("one")
    key("Down")
    key("Control_L", "c")
    expect("two")
    print("330px: single-slot page and mouse selection OK")

    key("Escape")
    time.sleep(0.45)
    prefix = "知返桌面客户端快捷面板交互设计"
    draft, final = prefix + "评审稿", prefix + "发布稿"
    with sqlite3.connect(path) as db:
        db.executemany("UPDATE clips SET tags=? WHERE id=?", [
            (draft + " " + final, 3), (draft, 2), (final, 1),
        ])
    time.sleep(1.5)
    for target in ("one", "two"):
        key("Home")
        key("g")
        if target == "one":
            key("Next")
            click(history, 140, 65)
        else:
            key("1")
        time.sleep(0.45)
        key("Down")
        key("Control_L", "c")
        expect(target)
        key("Escape")
        time.sleep(0.45)
    print("330px: shortened captions still select the exact full tag")


if __name__ == "__main__":
    run(check)
