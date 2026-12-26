"""Run only inside a dedicated Xvfb display with python-xlib and Tk installed."""
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import tkinter as tk
from pathlib import Path
from Xlib import display, X, XK
from Xlib.ext import xtest

if sys.platform != "linux" or os.environ.get("ZHIFAN_TEST_DISPLAY") != os.environ["DISPLAY"]:
    sys.exit("Set ZHIFAN_TEST_DISPLAY to your isolated Xvfb DISPLAY")
binding = sys.argv[2] if len(sys.argv) > 2 else "v"
assert binding in ("v", "b", "z")
d = display.Display()
root = tk.Tk()
entry = tk.Entry(root)
entry.pack()
root.update()


def pump(seconds=0.25):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        root.update()
        time.sleep(0.01)


def keys(*names):
    codes = [d.keysym_to_keycode(XK.string_to_keysym(name)) for name in names]
    for code in codes:
        xtest.fake_input(d, X.KeyPress, code)
    for code in reversed(codes):
        xtest.fake_input(d, X.KeyRelease, code)
    d.sync()
    pump(0.4)


def focus():
    return getattr(d.get_input_focus().focus, "id", None)


def summon():
    keys("Control_L", "Alt_L", binding)
    assert focus() == panel.id, (focus(), panel.id)


with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    path = Path(tmp) / "zhifan" / "history.db"
    path.parent.mkdir()
    with sqlite3.connect(path) as db:
        db.executescript("""
        CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);

        CREATE TABLE clips(id INTEGER PRIMARY KEY,body,tags,favorite,shared,created);
        INSERT INTO clips VALUES(1,'Zhifan 知返','',0,0,unixepoch());
        """)
        if binding != "v":
            db.execute("INSERT INTO settings VALUES('x11_shortcut', ?)", (f"Ctrl+Alt+{binding.upper()}",))
    app = subprocess.Popen([sys.argv[1]], env=env)
    try:
        pump(1.5)
        panel = next(w for w in d.screen().root.query_tree().children if w.get_geometry().width > 600)
        entry.focus_force()
        pump()
        target = focus()
        summon()
        keys("Escape")
        assert focus() == target and not entry.get(), (focus(), target, entry.get())
        summon()
        keys("space")
        keys("Escape")
        assert focus() == panel.id, "Esc should only dismiss preview"
        keys("Return")
        assert focus() == target and not entry.get(), "default mode must not paste"
        assert root.clipboard_get() == "Zhifan 知返"
        with sqlite3.connect(path) as db:
            db.execute("INSERT INTO settings VALUES('paste','on')")
            db.execute("INSERT INTO settings VALUES('edge','右侧')")
        # A keyboard remap after startup must not turn Ctrl+V into Ctrl+X.
        # Observe raw target events on this disposable Xvfb, then restore V.
        observer = d.create_resource_object("window", target)
        v = d.keysym_to_keycode(ord("v"))
        ctrl = d.keysym_to_keycode(XK.XK_Control_L)
        for kind in ("V", "Control"):
            summon()
            observer.change_attributes(event_mask=X.KeyPressMask)
            original = d.get_keyboard_mapping(v, 1)
            modifiers = d.get_modifier_mapping()
            try:
                if kind == "V":
                    d.change_keyboard_mapping(v, [[ord("x"), ord("X")]])
                else:
                    changed = [list(row) for row in modifiers]
                    changed[X.ControlMapIndex].remove(ctrl)
                    status = d.set_modifier_mapping(changed)
                    assert status == X.MappingSuccess
                d.sync()
                keys("Return")
                assert focus() == target and not entry.get()
                assert root.clipboard_get() == "Zhifan 知返"
                received = []
                while d.pending_events():
                    event = d.next_event()
                    if event.type == X.KeyPress:
                        received.append(event.detail)
                assert not received, received
            finally:
                if kind == "V":
                    d.change_keyboard_mapping(v, original)
                else:
                    status = d.set_modifier_mapping(modifiers)
                    assert status == X.MappingSuccess
                observer.change_attributes(event_mask=0)
                d.sync()
                pump()
            print(f"Changed {kind} mapping cancels injection and restores focus")
        # A modifier-only check misses a held wake letter. Do not inject
        # Ctrl+V over it or synthesize a release for the user's physical V.
        for letter in dict.fromkeys((binding, "v")):
            summon()
            root.clipboard_clear()
            root.clipboard_append("sentinel")
            pump(0.15)
            held = d.keysym_to_keycode(ord(letter))
            enter = d.keysym_to_keycode(XK.XK_Return)
            xtest.fake_input(d, X.KeyPress, held)
            xtest.fake_input(d, X.KeyPress, enter)
            xtest.fake_input(d, X.KeyRelease, enter)
            d.sync()
            try:
                pump(0.3)
                assert focus() == target, (focus(), target)
                assert not entry.get(), (letter, entry.get())
                assert root.clipboard_get() == "Zhifan 知返"
                assert d.query_keymap()[held // 8] & (1 << (held % 8))
            finally:
                xtest.fake_input(d, X.KeyRelease, held)
                d.sync()
            pump(0.2)
            assert not entry.get(), "release must not replay a cancelled paste"
        print(f"Held {binding.upper()} or V cancels injection and preserves the copied text")
        summon()
        assert panel.get_geometry().width < d.screen().width_in_pixels / 2
        def mark_clipboard():
            root.clipboard_clear()
            root.clipboard_append("unchanged")
            pump()

        def check_copy():
            assert focus() == panel.id and not entry.get(), "copy must keep the panel active"
            assert root.clipboard_get() == "Zhifan 知返"

        mark_clipboard()
        keys("Control_L", "Return")
        keys("Control_L", "Alt_L", "1")
        assert focus() == panel.id and root.clipboard_get() == "unchanged"
        keys("Control_L", "c")
        check_copy()
        keys("space")
        mark_clipboard()
        keys("Control_L", "c")
        assert root.clipboard_get() == "unchanged", "empty text selection"
        keys("Control_L", "Shift_L", "c")
        check_copy()
        mark_clipboard()
        g = panel.get_geometry()
        xtest.fake_input(d, X.MotionNotify, x=g.x+227, y=g.y+20)  # Copy full text after Tags and Favorite
        xtest.fake_input(d, X.ButtonPress, 1)
        xtest.fake_input(d, X.ButtonRelease, 1)
        d.sync()
        pump(0.45)
        check_copy()
        keys("Escape")
        assert focus() == panel.id, "copy button must keep preview open"
        print("X11 list and preview copy without paste, selection and modifier guards OK")
        keys("Return")
        assert focus() == target and entry.get() == "Zhifan 知返", (focus(), target, entry.get())
        summon()
        keys("Control_L", "comma")
        keys("Escape")
        keys("Return")
        assert focus() == panel.id and entry.get() == "Zhifan 知返", "settings must disarm paste"
        keys("Control_L", "comma")
        entry.focus_force()
        pump()
        summon()
        keys("Escape")
        keys("Return")
        assert focus() == panel.id and entry.get() == "Zhifan 知返", "summoning settings must not arm paste"
        print("X11 settings cancel direct paste, including resummon OK")
        second = tk.Toplevel(root)
        temp = tk.Entry(second)
        temp.pack()
        pump()
        temp.focus_force()
        pump()
        summon()
        second.destroy()
        pump()
        keys("Return")
        assert entry.get() == "Zhifan 知返" and app.poll() is None
        print("X11 summon, cancel, paste and closed-target checks OK")
    finally:
        app.terminate()
        app.wait(timeout=5)
