"""Dock to history, with a new and a reused history window on private Xvfb."""
import sqlite3
import time
from Xlib.protocol import event
from batch import X, click, d, key, run
from edit import focus, replace
from reader import expect


def window(width):
    return next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == width and w.get_attributes().map_state == X.IsViewable)


def check(path):
    time.sleep(1.8)
    history, dock = window(1200), window(1920)
    history.send_event(event.ClientMessage(
        window=history, client_type=d.intern_atom("WM_PROTOCOLS"),
        data=(32, [d.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
    ))
    d.sync()
    with sqlite3.connect(path) as db:
        db.executescript("""
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
        INSERT INTO clips(body,favorite) SELECT 'item '||i, i%2 FROM n;
        """)
    time.sleep(1.6)
    focus(dock)
    key("Return")
    expect("item 200")
    click(dock, 1450, 24)  # favorites
    key("slash")
    replace("item")
    key("Escape")
    key("Control_L", "j")
    key("5")
    key("1")
    key("Return")
    key("Control_L", "h")
    time.sleep(1)
    history = window(1200)
    focus(history)
    expect("item 200")
    key("Return")
    expect("item 99")
    key("Down")
    key("Return")
    expect("item 97")
    print("New history keeps record identity, phrase and favorites")
    focus(dock)
    click(dock, 1400, 24)
    key("slash")
    key("Control_L", "a")
    key("BackSpace")
    key("Escape")
    key("End")
    click(dock, 1500, 24)
    focus(history)
    key("Return")
    expect("one")
    print("Empty query clears stale history filters and selects last row")
    key("e")
    replace("draft")
    focus(dock)
    key("Home")
    key("Control_L", "h")
    focus(history)
    key("Control_L", "s")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=1").fetchone() == ("draft",)
    print("An unsaved editor survives a handoff")
    focus(dock)
    key("slash")
    replace("item")
    key("Escape")
    key("End")
    key("l")
    time.sleep(0.35)
    key("Control_L", "h")
    focus(history)
    key("Return")
    expect("item 1")
    key("Escape")
    time.sleep(0.45)
    key("Down")
    key("Return")
    expect("item 1")
    print("Locate and return to filtered results across windows OK")
    key("Control_L", "a")
    focus(dock)
    key("Control_L", "h")
    focus(history)
    key("f")
    time.sleep(0.65)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT count(*) FROM clips WHERE favorite=1").fetchone() == (200,)
    print("Filtered bulk selection survives a second request")


if __name__ == "__main__":
    run(check)
