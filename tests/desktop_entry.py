"""Launch the Debian desktop file via GIO on a private 1920x1080 Xvfb."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

from batch import X, d


def wait_for(predicate):
    for _ in range(100):
        result = predicate()
        if result:
            return result
        time.sleep(0.08)
    raise AssertionError(predicate)


def check(root, package):
    binary = package / "usr/bin/zhifan"
    share = package / "usr/share"
    desktop = share / "applications/zhifan.desktop"
    assert binary.is_file() and desktop.is_file()
    assert (share / "icons/hicolor/scalable/apps/zhifan.svg").is_file()
    # Capture each child PID even when GIO re-parents the launcher.
    wrapper = root / "zhifan"
    wrapper.write_text('#!/bin/sh\necho "$$" >> "$HOME/launches"\nexec "$APP" "$@"\n')
    wrapper.chmod(0o700)
    env = dict(os.environ, HOME=str(root), XDG_DATA_HOME=str(root / "data"),
               XDG_CONFIG_HOME=str(root / "config"), XDG_CACHE_HOME=str(root / "cache"),
               XDG_DATA_DIRS=f"{share}:/usr/share", APP=str(binary),
               PATH=f"{root}:/usr/bin:/bin")
    env.pop("WAYLAND_DISPLAY", None)
    launches = root / "launches"

    def launch(action, count):
        subprocess.run(["/usr/bin/python3", "-c", """
from gi.repository import Gio
import sys
entry = Gio.DesktopAppInfo.new('zhifan.desktop')
assert entry.get_filename() == sys.argv[1]
assert entry.get_string('StartupWMClass') == 'zhifan'
assert entry.get_icon().to_string() == 'zhifan'
assert 'History' in entry.list_actions()
if sys.argv[2]:
    entry.launch_action(sys.argv[2], None)
else:
    assert entry.launch([], None)
""", desktop, action], env=env, check=True, timeout=8)
        wait_for(lambda: launches.exists() and len(launches.read_text().splitlines()) == count)

    def windows():
        return [w for w in d.screen().root.query_tree().children
                if w.get_attributes().map_state == X.IsViewable and w.get_geometry().width >= 1200]

    try:
        launch("", 1)
        wait_for(lambda: len(windows()) == 1)
        panel = windows()[0]
        assert panel.get_geometry().width == 1920
        launch("History", 2)
        wait_for(lambda: len(windows()) == 2)
        history = next(w for w in windows() if w.id != panel.id)
        assert history.get_geometry().width == 1200
        for number, (action, target) in enumerate([("", panel), ("History", history)], 3):
            d.screen().root.set_input_focus(X.RevertToParent, X.CurrentTime)
            d.sync()
            launch(action, number)
            wait_for(lambda: d.get_input_focus().focus == target)
            assert {w.id for w in windows()} == {panel.id, history.id}
        print("GIO panel and History action reuse both windows and restore focus")
        for window in (panel, history):
            assert window.get_wm_class() == ("zhifan", "zhifan"), window.get_wm_class()
            prop = window.get_full_property(d.intern_atom("_NET_WM_ICON"), X.AnyPropertyType)
            assert prop and prop.format == 32, window.get_geometry().width
            pixels = prop.value
            assert list(pixels[:2]) == [112, 112] and len(pixels) == 2 + 112**2
            assert 0xFFE60012 in pixels and 0xFFFFFFFF in pixels and any(p >> 24 == 0 for p in pixels[2:])
        print("Both windows match the desktop class and expose the B0 icon")
    finally:
        if launches.exists():
            for pid in launches.read_text().splitlines():
                try:
                    if Path(f"/proc/{pid}/exe").resolve() == binary:
                        os.kill(int(pid), signal.SIGTERM)
                except (ProcessLookupError, FileNotFoundError):
                    pass


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp), Path(sys.argv[1]).resolve())
