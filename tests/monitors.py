"""Run on a private 3200x1080 Xvfb with xrandr and python-xlib."""
import os
import subprocess
import sys
import tempfile
import time

from Xlib import X, XK, Xatom, display
from Xlib.ext import xtest

if not os.getenv("DISPLAY") or os.getenv("ZHIFAN_TEST_DISPLAY") != os.getenv("DISPLAY"):
    sys.exit("Requires a private Xvfb display")
d = display.Display()
root = d.screen().root
assert (d.screen().width_in_pixels, d.screen().height_in_pixels) == (3200, 1080)


def move(x, y):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y)
    d.sync()


def expect(expected):
    for _ in range(100):
        frames = []
        for window in root.query_tree().children:
            g = window.get_geometry()
            if window.get_attributes().map_state == X.IsViewable and g.width >= 360:
                frames.append((g.x, g.y, g.width, g.height))
        if frames == [expected]:
            return
        time.sleep(0.05)
    raise AssertionError((expected, frames))


with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    env.pop("WAYLAND_DISPLAY", None)
    subprocess.run(["xrandr", "--setmonitor", "LEFT", "1920/500x1080/300+0+0", "screen"], check=True)
    subprocess.run(["xrandr", "--setmonitor", "RIGHT", "1280/340x1024/270+1920+56", "none"], check=True)
    move(800, 450)
    app = subprocess.Popen([sys.argv[1]], env=env)
    try:
        left = (0, 767, 1920, 313)
        right = (1920, 783, 1280, 297)
        expect(left)
        time.sleep(0.5)
        for x, args, rect in [(2400, ["--summon"], right), (800, [], left)]:
            move(x, 450)
            subprocess.run([sys.argv[1], *args], env=env, timeout=5, check=True)
            expect(rect)
        # A point in the gap above the offset right output.
        move(2500, 20)
        root.set_input_focus(X.RevertToParent, X.CurrentTime)
        keys = [d.keysym_to_keycode(XK.string_to_keysym(k)) for k in ("Control_L", "Alt_L", "v")]
        for code in keys:
            xtest.fake_input(d, X.KeyPress, code)
        for code in reversed(keys):
            xtest.fake_input(d, X.KeyRelease, code)
        d.sync()
        expect(right)

        def property32(name, values):
            root.change_property(d.intern_atom(name), Xatom.CARDINAL, 32, values)
            d.sync()

        def summon_at(x, rect):
            move(x, 450)
            subprocess.run([sys.argv[1], "--summon"], env=env, timeout=5, check=True)
            expect(rect)

        # The current desktop has a 40px panel on the left and 48px below.
        property32("_NET_CURRENT_DESKTOP", [1])
        property32("_NET_WORKAREA", [0, 0, 3200, 1080, 40, 0, 3160, 1032])
        summon_at(800, (40, 733, 1880, 299))
        summon_at(2400, (1920, 749, 1280, 283))
        # Per-monitor reservations override a desktop-wide work area.
        property32("_GTK_WORKAREAS_D1", [0, 32, 1920, 1000, 1920, 56, 1230, 1024])
        summon_at(800, (0, 742, 1920, 290))
        summon_at(2400, (1920, 783, 1230, 297))
        property32("_NET_CURRENT_DESKTOP", [0])
        summon_at(800, left)
        # A stale or malformed work area must never pull the dock off-screen.
        property32("_NET_WORKAREA", [0, 0, 1000, 700])
        summon_at(2400, right)
        property32("_NET_WORKAREA", [1, 2, 3])
        summon_at(800, left)
        print("Desktop and monitor work areas, workspace changes and fallback OK")
    finally:
        app.terminate()
        app.wait(timeout=5)
        d.close()
print("Dual monitor startup, --summon, relaunch and global hotkey OK")
