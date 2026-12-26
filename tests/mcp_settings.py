"""Use the settings clipboard output to start a private MCP session on Linux."""
import json
import os
import sqlite3
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from batch import click, d, run
from edit import focus


def check(path):
    def copied(x):
        click(history, x, 565)
        return subprocess.check_output(
            ["xclip", "-selection", "clipboard", "-out"], timeout=3
        ).decode()

    time.sleep(1.8)
    history = next(w for w in d.screen().root.query_tree().children
                   if w.get_geometry().width == 1200)
    focus(history)
    click(history, 1138, 24)
    click(history, 740, 470)
    config = json.loads(copied(762))["mcpServers"]["zhifan"]
    assert tomllib.loads(copied(845))["mcp_servers"]["zhifan"] == config
    command = Path(config["command"])
    assert command.is_absolute() and command.samefile(sys.argv[1])
    assert config["args"] == ["--mcp"]

    with subprocess.Popen(
        [command, *config["args"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        text=True, env=dict(os.environ, XDG_DATA_HOME=str(path.parent.parent))
    ) as proc:
        def request(method, params, number=None):
            payload = dict(jsonrpc="2.0", method=method, params=params)
            if number is not None:
                payload["id"] = number
            print(json.dumps(payload), file=proc.stdin, flush=True)
            if number is not None:
                return json.loads(proc.stdout.readline())["result"]

        def search(number):
            result = request("tools/call", dict(name="search_history",
                                                arguments={"query": ""}), number)
            return sorted(item["body"] for item in json.loads(result["content"][0]["text"]))

        request("initialize", dict(protocolVersion="2025-06-18", capabilities={},
                                   clientInfo=dict(name="test", version="1")), 1)
        request("notifications/initialized", {})
        assert search(2) == []
        click(history, 790, 470)
        assert search(3) == ["one", "two"]
        click(history, 740, 470)
        assert search(4) == []
    with sqlite3.connect(path) as db:
        assert db.execute("SELECT shared FROM clips ORDER BY id").fetchall() == [(1,), (1,), (0,)]
    print("JSON and TOML agree, copied launch command works, live MCP access follows settings")


run(check)
