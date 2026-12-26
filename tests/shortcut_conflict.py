"""Reserve one lock variant on batch.py's isolated Xvfb before starting Zhifan."""
import asyncio
import os
import sys

from Xlib import error
import background
from batch import X, d, key


root = d.screen().root
v = d.keysym_to_keycode(ord("v"))
normal = X.ControlMask | X.Mod1Mask
conflict = normal | X.LockMask | X.Mod2Mask


def reserve(mask):
    failure = error.CatchError()
    root.grab_key(v, mask, False, X.GrabModeAsync, X.GrabModeAsync, onerror=failure)
    d.sync()
    assert failure.get_error() is None, failure.get_error()


async def exercise(bus, watcher, app, path):
    service = await asyncio.wait_for(watcher.service, 8)
    node = await bus.introspect(service, "/StatusNotifierItem")
    item = bus.get_proxy_object(service, "/StatusNotifierItem", node).get_interface(
        "org.kde.StatusNotifierItem")
    await asyncio.sleep(1.2)
    panel = next(w for w in root.query_tree().children if w.get_geometry().width == 1920)

    async def hide():
        panel.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()
        await asyncio.sleep(0.25)
        key("Escape")
        await asyncio.sleep(0.4)
        assert panel.get_attributes().map_state == X.IsUnmapped

    # A failed fourth grab should roll back the other three.
    for mask in (normal, normal | X.LockMask, normal | X.Mod2Mask):
        reserve(mask)
        root.ungrab_key(v, mask)
    d.sync()
    await hide()
    await item.call_activate(0, 0)
    await asyncio.sleep(0.5)
    assert panel.get_attributes().map_state == X.IsViewable
    await hide()
    print("Partial shortcut grabs released; tray hide and show work during conflict")

    root.ungrab_key(v, conflict)
    d.sync()
    proc = await asyncio.create_subprocess_exec(
        sys.argv[1], env=dict(os.environ, XDG_DATA_HOME=str(path.parent.parent)))
    assert await asyncio.wait_for(proc.wait(), 4) == 0
    await asyncio.sleep(0.5)
    assert panel.get_attributes().map_state == X.IsViewable
    await hide()
    target = root.create_window(10, 10, 200, 100, 0, X.CopyFromParent)
    target.map()
    target.set_input_focus(X.RevertToParent, X.CurrentTime)
    d.sync()
    key("Control_L", "Alt_L", "v")
    await asyncio.sleep(0.5)
    assert d.get_input_focus().focus == panel
    key("Control_L", "Alt_L", "v")
    await asyncio.sleep(0.5)
    assert panel.get_attributes().map_state == X.IsUnmapped
    assert d.get_input_focus().focus == target and app.returncode is None
    print("Reopening re-registered Ctrl+Alt+V; summon and focus return work without restart")


if __name__ == "__main__":
    reserve(conflict)
    asyncio.run(background.main(exercise))
