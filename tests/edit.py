"""Check draft lifetime and concurrent edits on the same private Xvfb as batch.py."""

import sqlite3
import time
from Xlib.protocol import event
from batch import X, d, key, run


def focus(window):
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.35)


def replace(text):
    key("Control_L", "a")
    for c in text:
        key("space" if c == " " else c)


def check(path):
    def latest():
        with sqlite3.connect(path) as db:
            return db.execute(
                "SELECT id,body,tags,shared FROM clips ORDER BY id DESC LIMIT 1"
            ).fetchone()

    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    history, dock = windows[1200], windows[1920]
    focus(history)
    key("e")
    replace("alpha")
    history.send_event(event.ClientMessage(
        window=history, client_type=d.intern_atom("WM_PROTOCOLS"),
        data=(32, [d.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0]),
    ))
    d.sync()
    time.sleep(0.4)
    assert history.get_attributes().map_state == X.IsViewable
    key("Escape")
    key("Escape")
    key("Escape")
    assert latest()[1] == "three"
    focus(dock)
    key("t")
    replace("blue")
    key("Control_L", "s")
    assert latest() == (3, "three", "blue", 0), latest()
    focus(history)
    key("Control_L", "s")
    assert latest() == (3, "alpha", "blue", 0), latest()
    print("Esc confirmation and disjoint edits OK")
    key("t")
    replace("blue red")
    focus(dock)
    key("t")
    replace("blue green")
    focus(history)
    key("Control_L", "s")
    assert latest() == (3, "alpha", "blue red", 0), latest()
    focus(dock)
    key("Control_L", "s")
    assert latest() == (3, "alpha", "blue red green", 0), latest()
    print("Two live editors appended different tags to the same record")
    focus(history)
    key("e")
    replace("beta")
    focus(dock)
    key("e")
    replace("local")
    focus(history)
    key("Control_L", "s")
    focus(dock)
    key("Control_L", "s")
    assert latest() == (3, "beta", "blue red green", 0), latest()
    key("Control_L", "Shift_L", "s")
    assert latest() == (4, "local", "blue red green", 0), latest()
    focus(history)
    key("End")
    key("e")
    key("Control_L", "z")
    key("Control_L", "s")
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body,shared FROM clips WHERE id=1").fetchone() == ("one", 1)
    print("Conflict recovery, separate undo history and unchanged sharing OK")


if __name__ == "__main__":
    run(check)
