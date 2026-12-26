"""Return to the quick panel with the history window's context on private Xvfb."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from fast_search import burst
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    dock, history = windows[1920], windows[1200]
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body,tags) VALUES(?,?)",
                       [(f"row {i}", "ux" if i % 2 else "") for i in reversed(range(40))])
    time.sleep(1.6)
    focus(history)
    key("End")
    key("Control_L", "c")
    expect("one")
    key("slash")
    burst("r", "o", "w", "Escape", "Next", "Down")
    key("Control_L", "h")
    time.sleep(0.6)
    focus(dock)
    expect("one")
    key("Control_L", "c")
    expect("row 13")
    key("End")
    key("Control_L", "c")
    expect("row 39")
    print("History page size, search and selected ID transferred without copying")

    focus(history)
    click(history, 249, 60)  # Tagged
    time.sleep(0.6)
    key("Home")
    key("space")
    key("Alt_L", "Right")
    click(history, 720, 24)  # Quick panel in preview
    focus(dock)
    expect("row 39")
    key("Control_L", "c")
    expect("row 3")
    key("Right")
    key("Control_L", "c")
    expect("row 5")
    print("Preview transfers the tag filter and row")

    click(dock, 877, 25)  # Clear only the active type in the search field
    time.sleep(0.5)
    key("End")
    key("Control_L", "c")
    expect("row 39")
    key("Home")
    key("Control_L", "c")
    expect("row 0")
    print("Clearing the type leaves the phrase active")
    focus(history)
    key("Escape")
    key("Home")
    click(history, 498, 54)  # Quick panel in the history list
    focus(dock)
    key("Control_L", "c")
    expect("row 1")
    key("e")
    replace("draft")
    focus(history)
    key("End")
    key("Control_L", "h")
    focus(dock)
    key("Control_L", "s")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM clips WHERE body='draft'").fetchone() == (1,)
    print("An active dock editor survives a history request")


if __name__ == "__main__":
    run(check)
