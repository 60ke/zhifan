"""Exercise --summon on two private Sway outputs with different scales."""
import json
import os
import subprocess
import sys
import tempfile
import time

if not os.getenv("WAYLAND_DISPLAY") or os.getenv("ZHIFAN_TEST_WAYLAND") != os.getenv("WAYLAND_DISPLAY"):
    sys.exit("Requires an isolated Wayland session")


def sway(*args):
    return json.loads(subprocess.check_output(["swaymsg", "-r", *args], timeout=3))


def panel(node):
    if node.get("app_id") == "zhifan" and node.get("pid") == app.pid:
        return node
    for child in node["nodes"] + node["floating_nodes"]:
        if found := panel(child):
            return found
    return None


outputs = [o for o in sway("-t", "get_outputs") if o["active"]]
assert len(outputs) == 2 and all(o["name"].startswith("HEADLESS-") for o in outputs)
assert outputs[0]["scale"] != outputs[1]["scale"]
with tempfile.TemporaryDirectory() as tmp:
    env = dict(os.environ, XDG_DATA_HOME=tmp)
    app = None
    try:
        for output in [outputs[0], outputs[1], outputs[0]]:
            sway("focus", "output", output["name"])
            if app is None:
                app = subprocess.Popen([sys.argv[1]], env=env)
            else:
                subprocess.run([sys.argv[1], "--summon"], check=True, env=env, timeout=5)
            r = output["rect"]
            height = max(215, round(r["height"] * 0.29))
            expected = dict(r, y=r["y"] + r["height"] - height, height=height)
            for _ in range(60):
                time.sleep(0.08)
                p = panel(sway("-t", "get_tree"))
                if p and p["focused"] and p["rect"] == expected:
                    break
            else:
                raise AssertionError((output["name"], expected, p and p["rect"]))
            print(output["scale"], p["rect"])
    finally:
        if app:
            app.terminate()
            app.wait(timeout=5)
