"""Live X11 shortcut replacement in both settings surfaces on batch.py's Xvfb."""
import sqlite3
import time

from Xlib import error
from batch import X, click, d, key, run, wait_for, wait_selected
from edit import focus


def check(path):
    time.sleep(1.8)
    root = d.screen().root
    windows = {w.get_geometry().width: w for w in root.query_tree().children}
    panel, history = windows[1920], windows[1200]
    mask = X.ControlMask | X.Mod1Mask

    def binding():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT value FROM settings WHERE key='x11_shortcut'").fetchone()

    def reserve(letter):
        code = d.keysym_to_keycode(ord(letter))
        failure = error.CatchError()
        root.grab_key(code, mask, False, X.GrabModeAsync, X.GrabModeAsync, onerror=failure)
        d.sync()
        assert failure.get_error() is None
        return code

    def summon(letter):
        focus(history)
        key("Control_L", "Alt_L", letter)
        time.sleep(0.4)
        assert d.get_input_focus().focus == panel
        key("Escape")
        time.sleep(0.3)
        assert d.get_input_focus().focus == history

    blocked = reserve("z")
    focus(history)
    key("Control_L", "comma")
    wait_selected(history, 727, 267)
    click(history, 837, 267)
    wait_for(binding, ("Ctrl+Alt+B",))
    wait_selected(history, 807, 267)
    old = reserve("v")
    click(history, 917, 267)
    assert binding() == ("Ctrl+Alt+B",)
    key("Escape")
    summon("b")
    print("History switched to B, released V, and retained B after conflicting Z")
    root.ungrab_key(blocked, mask)
    root.ungrab_key(old, mask)
    d.sync()
    focus(panel)
    key("Control_L", "comma")
    key("Control_L", "Tab")
    wait_selected(panel, 624, 153)
    click(panel, 738, 153)
    wait_for(binding, ("Ctrl+Alt+Z",))
    key("Escape")
    summon("z")
    # A failed settings write must release the candidate and keep the old grab.
    with sqlite3.connect(path) as db:
        db.execute("""CREATE TRIGGER deny BEFORE INSERT ON settings
                    WHEN new.key='x11_shortcut' BEGIN SELECT RAISE(ABORT,'test'); END""")
    focus(history)
    key("Control_L", "comma")
    wait_selected(history, 888, 267)
    click(history, 758, 267)
    key("Escape")
    assert binding() == ("Ctrl+Alt+Z",)
    reserve("v")
    summon("z")
    print("Dock switched to Z and retained it after a failed database write")


if __name__ == "__main__":
    run(check)
