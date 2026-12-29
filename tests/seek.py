"""Scrubbing and one-based positioning on an isolated 1920x1080 Xvfb."""
import sqlite3
import time
from batch import X, XK, click, d, key, run, xtest
from reader import expect


def check(path):
    time.sleep(1.8)
    windows = {w.get_geometry().width: w for w in d.screen().root.query_tree().children}
    with sqlite3.connect(path) as db:
        db.executescript("""
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<99997)
        INSERT INTO clips(body,created) SELECT 'card '||i,3000000000-i FROM n;
        UPDATE clips SET body='marker '||body WHERE body IN ('card 17','card 80000');
        """)
    time.sleep(1.6)
    dock = windows[1920]

    def focus(w):
        w.configure(stack_mode=X.Above)
        w.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(0.4)

    def move(x, y=24):
        g = dock.get_geometry()
        xtest.fake_input(d, X.MotionNotify, x=g.x+x, y=g.y+y)
        d.sync()
        time.sleep(0.16)

    def button(down):
        xtest.fake_input(d, X.ButtonPress if down else X.ButtonRelease, 1)
        d.sync()
        time.sleep(0.18)

    def jump(value):
        key("Control_L", "j")
        for digit in value:
            key(digit)
        key("Return")
        time.sleep(0.35)

    focus(dock)
    key("Return")
    expect("card 1")
    jump("50001")
    expect("card 1")
    key("Return")
    expect("card 50001")
    # Move off center without scrolling. Escape should restore both the
    # selected record and the previous Alt numbering, not recenter the row.
    key("Right")
    key("Right")
    move(300)
    button(True)
    move(30, 130)
    key("Escape")
    button(False)
    key("Return")
    expect("card 50003")
    key("Alt_L", "1")
    expect("card 49998")
    print("Cancelled scrub preserved the off-center selection and Alt slots")
    move(300)
    button(True)
    move(30, 130)
    move(720, 170)
    button(False)
    expect("card 49998")
    key("Return")
    expect("one")
    move(318)
    button(True)
    move(130, 160)
    key("Escape")
    button(False)
    key("Return")
    expect("one")
    move(318)
    button(True)
    move(30, 145)
    button(False)
    expect("one")
    key("Return")
    expect("card 1")
    print("100k: numeric jump, drag beyond both ends, Esc and clipboard safety OK")
    # Shift-click the date to open numeric positioning.
    shift = d.keysym_to_keycode(XK.string_to_keysym("Shift_L"))
    xtest.fake_input(d, X.KeyPress, shift)
    click(dock, 498, 24)
    xtest.fake_input(d, X.KeyRelease, shift)
    d.sync()
    key("9")
    key("Return")
    expect("card 1")
    key("Return")
    expect("card 9")
    move(318)
    button(True)
    move(720, 170)
    with sqlite3.connect(path) as db:
        db.executescript("""
        DELETE FROM clips WHERE id=12;
        INSERT INTO clips(id,body,created) VALUES(12,'replacement',2999999991);
        """)
    time.sleep(1.8)
    key("Escape")
    button(False)
    key("Return")
    key("Control_L", "c")
    expect("card 9")
    print("Replacement at the same position cannot inherit a cancelled scrub")
    jump("9")
    move(318)
    button(True)
    move(720, 170)
    with sqlite3.connect(path) as db:
        db.execute("DELETE FROM clips WHERE id=12")
    time.sleep(1.8)
    key("Escape")
    button(False)
    key("Return")
    key("Control_L", "c")
    expect("card 9")
    # Real scrolling must not turn an absent selection into a clipboard write.
    for _ in range(8):
        xtest.fake_input(d, X.ButtonPress, 4)
        xtest.fake_input(d, X.ButtonRelease, 4)
    d.sync()
    time.sleep(0.7)
    key("Return")
    expect("card 9")
    print("Deleting the original during a scrub leaves copy disabled after Escape and scrolling")
    focus(windows[1200])
    key("slash")
    for c in "marker":
        key(c)
    key("Escape")
    time.sleep(0.8)
    jump("3")
    expect("card 9")
    key("BackSpace")
    key("2")
    key("Return")
    expect("card 9")
    key("Return")
    expect("marker card 80000")
    jump("1")
    key("Return")
    expect("marker card 17")
    print("Shift-click date, filtered bounds and correction OK")
    jump("i1")  # ID 1 exists but is outside the current search
    key("Return")
    expect("marker card 17")
    key("Escape")
    jump("i80003")
    expect("marker card 17")
    key("Return")
    expect("marker card 80000")
    print("Local ID jump respects current scope and does not copy OK")


if __name__ == "__main__":
    run(check)
