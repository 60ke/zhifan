"""Review restored records without silently granting MCP access on private Xvfb."""
import sqlite3
import time

from batch import click, d, key, run
from edit import focus, replace
from reader import expect


def check(path):
    time.sleep(1.7)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)
    key("Return")
    expect("three")
    click(history, 310, 61)  # shared
    key("Delete")
    click(history, 124, 22)
    time.sleep(0.55)
    key("Control_L", "z")
    time.sleep(0.65)
    key("Return")
    expect("three")
    key("l")
    time.sleep(0.45)
    key("Return")
    expect("two")
    key("Escape")
    time.sleep(0.45)
    key("Home")
    key("Return")
    expect("one")
    print("Single restore locates an unshared record, Esc returns to shared results")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT shared FROM clips WHERE id=2").fetchone() == (0,)
        db.execute("UPDATE clips SET shared=1 WHERE id=2")
    time.sleep(1.45)
    key("Control_L", "a")
    key("Delete")
    time.sleep(0.5)
    click(history, 443, 466)
    time.sleep(0.6)
    key("Control_L", "z")
    time.sleep(0.6)
    click(history, 350, 24)
    time.sleep(0.4)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT sum(shared) FROM clips").fetchone() == (0,)
        db.execute("INSERT INTO clips(body) VALUES('new two')")
    time.sleep(1.5)
    key("Home")
    key("Return")
    expect("two")
    key("End")
    key("Return")
    expect("one")
    key("slash")
    replace("two")
    key("Escape")
    time.sleep(0.45)
    key("Home")
    key("Return")
    expect("two")
    key("Control_L", "a")
    key("f")
    time.sleep(0.65)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT id FROM clips WHERE favorite").fetchall() == [(2,)]
    key("Escape")
    time.sleep(0.45)
    key("Home")
    key("Return")
    expect("two")
    print("Batch review isolates search and bulk actions from unrelated new rows")


if __name__ == "__main__":
    run(check)
