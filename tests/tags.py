"""Tag picker on an isolated 1920x1080 Xvfb. All records are synthetic."""
import sqlite3
import subprocess
import time

from batch import X, XK, click, d, key, run, xtest


def choose(name):
    key("Control_L", "g")
    time.sleep(0.35)
    # Commit immediately, before the debounced lookup has completed.
    for char in [*name, "Return"]:
        code = d.keysym_to_keycode(XK.string_to_keysym(char))
        xtest.fake_input(d, X.KeyPress, code)
        xtest.fake_input(d, X.KeyRelease, code)
    d.sync()
    time.sleep(0.45)


def check(path):
    def rows():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT tags, shared FROM clips ORDER BY id").fetchall()

    def clip():
        return subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=3)

    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    history.configure(stack_mode=X.Above)
    history.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET tags='ux' WHERE id=1")
        assert db.execute("SELECT shared FROM clips WHERE id=1").fetchone() == (0,)
        db.execute("UPDATE clips SET shared=1 WHERE id=1")
    time.sleep(1.4)
    key("Return")
    assert clip() == b"three"
    click(history, 376, 60)
    time.sleep(0.35)
    click(history, 135, 170)
    assert clip() == b"three"
    key("slash")
    key("o")
    key("Escape")
    choose("ux")
    assert clip() == b"three"
    key("Return")
    assert clip() == b"one", clip()
    print("Click outside cancels, pre-existing phrase and selected tag filter together")
    key("slash")
    key("Control_L", "a")
    key("BackSpace")
    key("Escape")
    time.sleep(0.6)
    key("t")
    choose("ux")
    assert rows()[-1] == ("test", 0)
    key("Control_L", "s")
    time.sleep(0.55)
    assert rows()[-1] == ("test ux", 0), rows()
    print("Editor reuses existing tag only on explicit save")
    assert rows() == [("ux", 1), ("test", 1), ("test ux", 0)]
    key("Control_L", "a")
    key("t")
    choose("ux")
    assert rows()[1] == ("test", 1), rows()
    key("Return")
    time.sleep(0.75)
    assert rows() == [("ux", 1), ("test ux", 0), ("test ux", 0)], rows()
    print("Batch tag picker fills only, unchanged shares preserved")
    dock = next(w for w in d.screen().root.query_tree().children
                if w.get_geometry().width == 1920)
    dock.configure(stack_mode=X.Above)
    dock.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    time.sleep(0.4)
    key("slash")
    for char in "one":
        key(char)
    key("Escape")
    choose("ux")
    key("Return")
    assert clip() == b"one", clip()
    print("Dock applies tags without dropping the phrase")


run(check)
