"""A jump entered before search completes must never submit a copy."""
import sqlite3
import time

from batch import X, XK, d, key, run, xtest
from edit import focus
from fast_search import burst, expect
from wheel import clipboard


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executemany("INSERT INTO clips(body) VALUES(?)",
                       [(f"row {i:02}",) for i in reversed(range(40))])
    time.sleep(1.5)

    def jump(query, *keys):
        key("slash")
        key("Control_L", "a")
        burst(*query, "Escape")
        ctrl = d.keysym_to_keycode(XK.string_to_keysym("Control_L"))
        xtest.fake_input(d, X.KeyPress, ctrl)
        burst("j")
        xtest.fake_input(d, X.KeyRelease, ctrl)
        burst(*keys)

    for width in (1920, 1200):
        focus(windows[width])
        key("End")
        key("Control_L", "c")
        expect(b"one")
        jump("row", "4", "0", "Return")
        expect(b"one")
        key("Control_L", "c")
        expect(b"row 39")
        key("Alt_L", "1")
        time.sleep(0.5)
        visible = clipboard()
        assert visible.startswith("row ") and int(visible[4:]) > 20, visible
        jump("ow", "i", "4", "Return")
        expect(visible.encode())
        key("Control_L", "c")
        expect(b"row 39")
        jump("row", "9", "Return", "Escape")
        expect(b"row 39")
        key("Control_L", "c")
        expect(b"row 00")
        jump("ow", "9", "9", "Return")
        expect(b"row 00")
        burst("BackSpace", "Return")
        expect(b"row 00")
        key("Control_L", "c")
        expect(b"row 08")
        jump("row", "2", "Return", "BackSpace", "3")
        expect(b"row 08")
        key("Return")
        expect(b"row 08")
        key("Control_L", "c")
        expect(b"row 02")
        jump("zzz", "1", "Return")
        expect(b"row 02")
        key("Escape")
        print(f"{width}px: early number, ID, cancellation, correction and empty results OK")


if __name__ == "__main__":
    run(check)
