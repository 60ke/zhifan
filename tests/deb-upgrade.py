"""Install two trusted local Zhifan builds under a disposable dpkg root, without sudo."""
import base64
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


def output(*args):
    return subprocess.check_output(args, text=True, timeout=60).strip()


def check(root, old, new, legacy):
    admin = root / "var/lib/dpkg"
    info = admin / "info"
    info.mkdir(parents=True)
    home = root / "home/test"
    data = home / ".local/share"
    home.mkdir(parents=True)
    app = root / "usr/bin/zhifan"
    desktop = root / "usr/share/applications/zhifan.desktop"
    icon = root / "usr/share/icons/hicolor/scalable/apps/zhifan.svg"
    env = dict(HOME=str(home), XDG_DATA_HOME=str(data), PATH="/usr/sbin:/usr/bin:/sbin:/bin", LANG="C.UTF-8")

    def run(*args):
        return subprocess.check_output([app, *args], env=env, text=True, timeout=20).strip()

    def dpkg(*args):
        subprocess.run(["dpkg", f"--root={root}", f"--admindir={admin}",
                        f"--log={root}/dpkg.log", "--force-not-root", *args],
                       check=True, timeout=60, env=env)

    def install(package, version):
        dpkg("--install", package)
        state = output("dpkg-query", f"--admindir={admin}", "-W",
                       "-f=${Status} ${Version}", "zhifan")
        assert state == f"install ok installed {version}", state
        assert icon.is_file() and os.access(app, os.X_OK)
        output("desktop-file-validate", desktop)
        if package == new:
            assert run("--version") == "zhifan " + version.split("~")[0]

    # The executable runs against host libraries. Mirror their installed versions
    # in the private package database so dpkg enforces the real Depends fields.
    libraries = set()
    versions = []
    for package in (old, new):
        assert output("dpkg-deb", "-f", package, "Package") == "zhifan"
        versions.append(output("dpkg-deb", "-f", package, "Version"))
        deps = output("dpkg-deb", "-f", package, "Depends")
        libraries.update(dep.split()[0] for dep in deps.split(","))
    output("dpkg", "--compare-versions", versions[0], "lt", versions[1])
    with (admin / "status").open("w") as status:
        for lib in sorted(libraries):
            status.write(output("dpkg-query", "-s", lib) + "\n\n")
            name = output("dpkg-query", "-W", "-f=${binary:Package}", lib)
            (info / f"{name}.list").touch()

    install(old, versions[0])
    png = (Path(__file__).resolve().parents[1] / "design/B0.png").read_bytes()
    database = data / "zhifan/history.db"
    if legacy:
        # The initial GPUI build (f6b8680) had no import or version CLI.
        database.parent.mkdir(parents=True)
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE clips(
                  id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL,
                  tags TEXT DEFAULT '' NOT NULL, favorite INTEGER DEFAULT 0 NOT NULL,
                  shared INTEGER DEFAULT 0 NOT NULL, created INTEGER DEFAULT(unixepoch()) NOT NULL);
                CREATE TABLE images(id INTEGER PRIMARY KEY, png BLOB NOT NULL);
                CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            """)
            db.execute("INSERT INTO clips(body,tags,favorite,created) VALUES(?,?,1,978307700)",
                       ("知返🌙\n升级", "收藏_标签"))
            db.execute("INSERT INTO clips(body,created) VALUES('图片 PNG',978307800)")
            db.execute("INSERT INTO images VALUES(2,?)", (png,))
    else:
        fixture = home / "pasto.json"
        fixture.write_text(json.dumps({
            "format": "pasto-linux-1",
            "pinboards": [{"id": "b", "name": "收藏 标签"}],
            "items": [
                {"id": "a", "createdAt": 500, "plainText": "知返🌙\n升级", "pinboardIDs": ["b"]},
                {"id": "c", "createdAt": 600, "payloads": {"image/png": base64.b64encode(png).decode()}},
            ],
        }))
        run("--import", fixture)
    with sqlite3.connect(database) as db:
        db.execute("INSERT OR REPLACE INTO settings VALUES('theme','夜航')")

    def verify_data():
        with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as db:
            assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
            assert db.execute("SELECT count(*) FROM clips").fetchone() == (2,)
            assert db.execute("SELECT body,tags,favorite,created FROM clips WHERE favorite=1").fetchone() == (
                "知返🌙\n升级", "收藏_标签", 1, 978307700)
            assert db.execute("SELECT png FROM images").fetchall() == [(png,)]
            assert db.execute("SELECT value FROM settings WHERE key='theme'").fetchone() == ("夜航",)

    verify_data()
    install(new, versions[1])
    assert run("--build-info") == f"{run('--version')} (deb {versions[1]})"
    for phase in ("upgrade", "reinstall"):
        if phase == "reinstall":
            dpkg("--purge", "zhifan")
            assert not any(path.exists() for path in (app, desktop, icon))
            verify_data()
            install(new, versions[1])
        backup = home / f"{phase}.json"
        run("--export", backup)
        assert "文本 1 条，图片 1 张" in run("--verify", backup)
        verify_data()
    print(f"{versions[0]} -> {versions[1]}: upgrade, purge, reinstall and data checks passed")


if __name__ == "__main__":
    legacy = sys.argv[1:2] == ["--legacy-schema"]
    if len(sys.argv) != 3 + int(legacy) or os.geteuid() == 0 or not __debug__:
        sys.exit("Run without sudo or -O: python3 tests/deb-upgrade.py [--legacy-schema] old.deb new.deb")
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp).resolve(), Path(sys.argv[-2]).resolve(), Path(sys.argv[-1]).resolve(), legacy)
