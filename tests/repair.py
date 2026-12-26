"""Private Xvfb and mock file portal. Only the temporary database is modified."""
import asyncio
import base64
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

from dbus_next import Message, Variant
from dbus_next.aio import MessageBus

from batch import click, d, key
from edit import focus, replace


async def check(root):
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    backup = root / "source.json"
    backup.write_text(json.dumps({"format": "zhifan-1", "items": [{
        "id": "photo", "createdAt": 1000, "plainText": "old",
        "payloads": {"image/png": base64.b64encode(png).decode()},
    }]}))
    env = dict(os.environ, XDG_DATA_HOME=str(root))
    env.pop("WAYLAND_DISPLAY", None)
    subprocess.run([sys.argv[1], "--import", backup], env=env, check=True)
    path = root / "zhifan/history.db"
    with sqlite3.connect(path) as db:
        db.execute("UPDATE images SET png=?", (png[:33],))
        db.execute("UPDATE clips SET body='edited',tags='new',favorite=1")

    def row():
        with sqlite3.connect(path) as db:
            return db.execute("SELECT body,tags,favorite,png FROM clips JOIN images USING(id)").fetchone()

    bus = await MessageBus().connect()
    await bus.request_name("org.freedesktop.portal.Desktop")

    def handle(message):
        if message.member == "GetAll":
            return Message.new_method_return(message, "a{sv}", [{"version": Variant("u", 4)}])
        if message.member == "Get" and message.body[-1] == "version":
            return Message.new_method_return(message, "v", [Variant("u", 4)])
        if message.member != "OpenFile":
            return
        token = message.body[-1]["handle_token"].value
        sender = message.sender[1:].replace(".", "_")
        name = f"/org/freedesktop/portal/desktop/request/{sender}/{token}"
        signal = Message.new_signal(name, "org.freedesktop.portal.Request", "Response",
                                    "ua{sv}", [0, {"uris": Variant("as", [backup.as_uri()])}])
        asyncio.get_running_loop().call_later(0.2, bus.send, signal)
        return Message.new_method_return(message, "o", [name])

    bus.add_message_handler(handle)
    app = subprocess.Popen([sys.argv[1], "--history"], env=env)
    try:
        await asyncio.sleep(2)
        history = next(w for w in d.screen().root.query_tree().children
                       if w.get_geometry().width == 1200)
        focus(history)
        key("space")
        await asyncio.sleep(0.45)
        click(history, 482, 22)
        await asyncio.sleep(1.3)
        key("Return")
        key("Escape")
        assert row() == ("edited", "new", 1, png[:33])
        click(history, 482, 22)
        await asyncio.sleep(1.3)
        click(history, 102, 22)
        await asyncio.sleep(0.9)
        assert row() == ("edited", "new", 1, png)
        key("Control_L", "c")
        assert subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-t", "image/png", "-out"], timeout=3
        ) == png
        print("PNG preview, no implicit confirmation, cancel, restore and exact copy OK")
        click(history, 180, 22)  # Favorite in image preview
        assert row() == ("edited", "new", 0, png)
        click(history, 180, 22)
        assert row() == ("edited", "new", 1, png)
        click(history, 142, 22)  # Tags in image preview
        replace("photo")
        key("Control_L", "s")
        await asyncio.sleep(0.45)
        assert row() == ("edited", "photo", 1, png)
        print("Preview tag button preserves image bytes, description and favorite OK")
    finally:
        app.terminate()
        app.wait(timeout=5)
        bus.disconnect()
        d.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        asyncio.run(check(Path(tmp)))
