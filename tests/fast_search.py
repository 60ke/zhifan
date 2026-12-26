"""Rapid tag application and search submits on an isolated 1920x1080 Xvfb."""
import sqlite3
import subprocess
import time

from batch import X, XK, d, key, run, xtest


def burst(*keys):
    # Do not sleep between events. Enter must arrive before the text debounce ends.
    for name in keys:
        code = d.keysym_to_keycode(XK.string_to_keysym(name))
        assert code, name
        xtest.fake_input(d, X.KeyPress, code)
        xtest.fake_input(d, X.KeyRelease, code)
    d.sync()


def expect(value):
    time.sleep(0.75)
    actual = subprocess.check_output(["xclip", "-selection", "clipboard", "-out"], timeout=3)
    assert actual == value, (actual, value)


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.execute("UPDATE clips SET tags='ux' WHERE id=1")
    time.sleep(1.4)
    for width in (1200, 1920):
        window = windows[width]
        window.configure(stack_mode=X.Above)
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.4)
        key("Return")
        expect(b"three")
        key("Control_L", "g")
        time.sleep(0.4)
        burst("u", "x")
        time.sleep(0.55)
        burst("Return")
        if width == 1200:
            # First Enter applies the tag. A second press requests a copy.
            time.sleep(0.015)
        else:
            expect(b"three")
        burst("Return")
        expect(b"one")
        key("slash")
        key("Control_L", "a")
        burst("t", "w", "o", "Escape", "Return")
        expect(b"two")
        key("slash")
        key("Control_L", "a")
        burst("o", "n", "e", "Escape", "Return", "Down")
        expect(b"two")  # navigation cancels the pending submission
        key("Return")
        expect(b"one")
        key("slash")
        key("Control_L", "a")
        burst("t", "w", "Return", "x")
        expect(b"one")  # replacement query has no results
        key("Control_L", "a")
        burst("t", "w", "o", "Return", "Escape")
        expect(b"one")  # leaving the search field cancels submission
        key("Return")
        expect(b"two")
        key("slash")
        key("Control_L", "a")
        burst("o", "n", "e", "Escape", "Return")
        time.sleep(0.01)
        other = windows[1920 if width == 1200 else 1200]
        other.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        expect(b"two")
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.35)
        key("slash")
        key("Control_L", "a")
        burst("e", "Escape", "End", "Return")
        expect(b"one")  # the last row matches in its body
        key("slash")
        key("Control_L", "a")
        burst("o", "Escape", "End", "l")
        time.sleep(0.65)
        key("Home")
        key("Return")
        expect(b"three")  # Locate moved into full history
        key("Escape")
        time.sleep(0.4)
        key("Return")
        expect(b"one")  # return to the last match, not the first
        print(f"{width}px: rapid End, Enter and locate OK")
        print(f"{width}px: tag apply, rapid list Enter, navigation, replacement, blur and switch OK")


if __name__ == "__main__":
    run(check)
