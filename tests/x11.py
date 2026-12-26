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
    keys("Control_L", "Alt_L", "v")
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
        summon()
        assert panel.get_geometry().width < d.screen().width_in_pixels / 2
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
