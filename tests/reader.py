"""Read-only search results and fragment copies on batch.py's private Xvfb."""
import sqlite3
import subprocess
import time

from batch import X, d, key, run, xtest


def expect(text):
    for _ in range(20):
        copied = subprocess.run(
            ["xclip", "-selection", "clipboard", "-out"],
            capture_output=True, timeout=2,
        )
        if copied.returncode == 0 and copied.stdout == text.encode():
            return
        time.sleep(0.1)
    raise AssertionError((text[:64], copied.stdout[:64]))


def check(path):
    time.sleep(1.8)
    window = next(w for w in d.screen().root.query_tree().children
                  if w.get_geometry().width == 1200)
    window.configure(stack_mode=X.Above)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    g = window.get_geometry()
    first = "知返 📝 第一行"
    middle = "上下文\r\n" * 120
    body = first + "\r\n" + middle + "一处 Marker\r\n" + middle + "二处 MARKER\r\n" + middle
    with sqlite3.connect(path) as db:
        db.execute("INSERT INTO clips(body,created) VALUES(?,4000000000)", (body,))
    time.sleep(1.4)
    key("slash")
    for c in "marker":
        key(c)
    time.sleep(0.4)
    key("Escape")
    key("space")
    time.sleep(0.45)

    def highlighted():
        # Selection is centered vertically with context on both sides.
        rgb = window.get_image(10, 220, 220, 200, X.ZPixmap, 0xFFFFFFFF).data
        assert rgb.count(bytes.fromhex("f2c5a2")) > 100, "match not in view"

    highlighted()
    key("Control_L", "c")
    expect("Marker")
    key("Control_L", "Shift_L", "c")
    expect(body)
    key("Control_L", "c")
    expect("Marker")
    key("F3")
    key("Control_L", "c")
    expect("MARKER")
    highlighted()
    key("F3")
    key("Control_L", "c")
    expect("Marker")
    key("Shift_L", "F3")
    key("Control_L", "c")
    expect("MARKER")
    key("Home")
    time.sleep(0.25)

    def drag(x0, y0, x1, y1):
        xtest.fake_input(d, X.MotionNotify, x=g.x+x0, y=g.y+y0)
        xtest.fake_input(d, X.ButtonPress, 1)
        d.sync()
        time.sleep(0.14)
        xtest.fake_input(d, X.MotionNotify, x=g.x+x1, y=g.y+y1)
        d.sync()
        time.sleep(0.14)
        xtest.fake_input(d, X.ButtonRelease, 1)
        d.sync()
        time.sleep(0.14)
        key("Control_L", "c")

    drag(300, 63, 16, 63)
    expect(first)
    drag(16, 63, 300, 86)
    expect(first + "\r\n上下文")
    key("Control_L", "a")
    key("Control_L", "c")
    expect(body)
    key("F3")
    key("Control_L", "c")
    expect("Marker")
    revised = "marker revised in another window"
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=4").fetchone() == (body,)
        db.execute("UPDATE clips SET body=? WHERE id=4", (revised,))
    time.sleep(1.4)
    key("Return")
    expect(body)
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT body FROM clips WHERE id=4").fetchone() == (revised,)
    print("Preview scroll to hit, wraparound, Unicode drag, CRLF, select all and snapshot copy OK")


if __name__ == "__main__":
    run(check)
