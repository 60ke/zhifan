"""Exercise focused clipboard reads and launcher tokens on a private Sway desktop."""

import os
import re
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run(*args, **kwargs):
    subprocess.run(
        args,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
        timeout=4,
        **kwargs,
    )
    time.sleep(0.45)


def check(app, tmp, trace):
    def rows():
        with sqlite3.connect(tmp / "zhifan/history.db") as db:
            return db.execute(
                "SELECT clips.body, clips.shared, images.png FROM clips LEFT JOIN images ON clips.id=images.id ORDER BY clips.id"
            ).fetchall()

    def save():
        run(
            "wtype", "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"
        )

    time.sleep(1.6)
    assert app.poll() is None
    run("wl-copy", input="手动保存".encode())
    assert rows() == []
    save()
    assert rows() == [("手动保存", 0, None)]
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    run("wl-copy", "--type", "image/png", input=png[:-10])
    save()
    assert len(rows()) == 1, "manual save accepted a truncated PNG"
    run("wl-copy", "--type", "image/png", input=png)
    assert len(rows()) == 1
    save()
    assert len(rows()) == 2 and rows()[-1] == ("图片 PNG", 0, png)
    run("wl-copy", input=b"do not record")
    run("wtype", "-k", "slash")
    save()
    assert len(rows()) == 2
    run("wtype", "-k", "Escape")
    for arg, token in [("--history", "test-history"), ("--summon", "test-panel")]:
        run(
            sys.argv[1],
            arg,
            env=dict(os.environ, XDG_DATA_HOME=str(tmp), XDG_ACTIVATION_TOKEN=token),
        )
        assert app.poll() is None
    log = trace.read_text(errors="replace")
    tokens = re.findall(
        r'xdg_activation_v1[@#]\d+\.activate\("(test-[a-z]+)", wl_surface[@#](\d+)', log
    )
    assert [t[0] for t in tokens] == ["test-start", "test-history", "test-panel"], (
        tokens
    )
    assert tokens[0][1] == tokens[2][1] != tokens[1][1]
    print("Manual text, PNG, pause, input focus and launcher token routing OK")


if __name__ == "__main__":
    if not os.getenv("WAYLAND_DISPLAY") or os.getenv("WAYLAND_DISPLAY") != os.getenv(
        "ZHIFAN_TEST_WAYLAND"
    ):
        sys.exit("Requires an isolated headless Sway session")
    run("swaymsg", "workspace", "1")
    with (
        tempfile.TemporaryDirectory() as root,
        subprocess.Popen(["wtype", "-s", "30000"]) as keyboard,
    ):
        tmp = Path(root)
        trace = tmp / "log"
        try:
            with trace.open("wb") as log:
                app = subprocess.Popen(
                    [sys.argv[1]],
                    env=dict(
                        os.environ,
                        XDG_DATA_HOME=root,
                        WAYLAND_DEBUG="client",
                        XDG_ACTIVATION_TOKEN="test-start",
                    ),
                    stderr=log,
                )
                try:
                    check(app, tmp, trace)
                except Exception:
                    for line in trace.read_text(errors="replace").splitlines():
                        if (
                            "activate(" in line
                            or "panic" in line
                            or "error" in line
                            or "激活" in line
                        ):
                            print(line[:160])
                    raise
                finally:
                    app.terminate()
                    app.wait(timeout=5)
        finally:
            keyboard.terminate()
