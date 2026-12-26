"""Check the headless Linux CLI without touching the user's clipboard history."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

binary = Path(sys.argv[1]).resolve()
manifest = Path(__file__).resolve().parents[1] / "Cargo.toml"
version = tomllib.loads(manifest.read_text())["package"]["version"]

with tempfile.TemporaryDirectory() as root:
    env = dict(os.environ, HOME=root, XDG_DATA_HOME=root, TMPDIR=root)
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "LD_LIBRARY_PATH"):
        env.pop(key, None)

    def run(*args, error=False):
        result = subprocess.run(
            [binary, *args], cwd=root, env=env, timeout=8,
            stdin=subprocess.DEVNULL, capture_output=True, text=True,
        )
        assert result.returncode == int(error), result
        assert not (result.stdout if error else result.stderr), result
        assert not list(Path(root).iterdir()), args
        return result.stderr if error else result.stdout

    assert run("-V") == run("--version") == f"zhifan {version}\n"
    assert run("--self-test") == "zhifan self-test OK\n"
    env["TMPDIR"] = str(Path(root) / "missing")
    assert "无法创建自检临时目录" in run("--self-test", error=True)
    env["TMPDIR"] = root
    build = run("--build-info")
    assert build == run("-V") or build.startswith(f"zhifan {version} (deb {version}")
    help_text = run("--help")
    assert run("-h") == help_text
    for mode in ("--verify", "--import", "--export", "--export-recoverable"):
        assert mode in help_text
        for args in ((), ("",), ("--help",), ("-V",), ("a", "b")):
            assert "路径" in run(mode, *args, error=True)
    for mode in ("--version", "--self-test", "--build-info", "--help", "--mcp", "--history", "--summon"):
        assert mode in help_text
        assert "参数过多" in run(mode, "--history", error=True)
    assert "未知选项" in run("--histroy", error=True)
    assert "编码无效" in run(b"\xff", error=True)
print("Headless CLI checks passed")
