"""Isolated 1680x793 Xvfb stand-in for Plasma's XWayland geometry path."""
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

from Xlib import X, Xatom, display

if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
    sys.exit("Run in a dedicated 1680x793 Xvfb server")

d = display.Display()
root = d.screen().root
assert (d.screen().width_in_pixels, d.screen().height_in_pixels) == (1680, 793)
assert not root.query_tree().children
root.change_property(d.intern_atom("_NET_WORKAREA"), Xatom.CARDINAL, 32, [0, 0, 1680, 757])
d.sync()

with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, XDG_CURRENT_DESKTOP="KDE", XDG_RUNTIME_DIR=tmp,
               WAYLAND_DISPLAY="unused-test-socket", XDG_DATA_HOME=tmp)
    for key in ("SWAYSOCK", "WAYLAND_SOCKET", "ZHIFAN_BACKEND"):
        env.pop(key, None)
    app = subprocess.Popen([sys.argv[1]], env=env)
    try:
        for _ in range(100):
            assert app.poll() is None
            windows = [w for w in root.query_tree().children
                       if w.get_attributes().map_state == X.IsViewable
                       and w.get_geometry().width > 300]
            if windows:
                break
            time.sleep(.05)
        panel, = windows
        panel.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        time.sleep(.7)
        g = panel.get_geometry()
        assert (g.x, g.y, g.width, g.height) == (0, 537, 1680, 220), g
        hints = panel.get_full_property(d.intern_atom("_MOTIF_WM_HINTS"), X.AnyPropertyType)
        assert hints.value[0] & 2 and hints.value[2] == 0
        with sqlite3.connect(Path(tmp) / "zhifan/history.db") as db:
            assert not db.execute("SELECT 1 FROM clips").fetchall()
        print("Borderless dock above taskbar and fresh history OK")
    finally:
        app.terminate()
        app.wait(timeout=5)
