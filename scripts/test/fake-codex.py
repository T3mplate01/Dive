#!/usr/bin/env python3
"""Offline exec fixture. Only writes synthetic effects in the rehearsal directory."""
import json
import os
from pathlib import Path
import sys
import time

root = Path(os.environ["DIVE_DIR"])
args = sys.argv[1:]
assert os.environ["DIVE_DRY_RUN"] == "1"
assert {"--json", "--ignore-user-config", "--ephemeral", "read-only"} <= set(args)
assert "features.shell_tool=false" in args and "features.apps=false" in args
assert "features.plugins=false" in args and "features.unified_exec=false" in args
assert "service_tier=\"fast\"" in args and "gpt-6-luna" in args
assert 'model_reasoning_effort="low"' in args
prompt = sys.stdin.read()
current = prompt.rsplit("User: ", 1)[-1].split("\nDive:")[0]
current = current.rsplit("] ", 1)[-1]
with (root / "calls").open("a") as log:
    print(len(prompt.encode()), prompt.count("Project Atlas tab in Comet"), file=log)

def event(kind, **fields):
    print(json.dumps({"type": kind, **fields}), flush=True)

def tool(name, result, failed=False):
    item = dict(type="mcp_tool_call", server="dive", id="call-" + name, tool=name, arguments={})
    event("item.started", item=item)
    time.sleep(0.003)
    if not failed and name != "screenshot":
        with (root / "effects").open("a") as log:
            print(name, time.monotonic_ns(), file=log)
    item.update(status="failed" if failed else "completed", result={"content": [{"text": result}]})
    event("item.completed", item=item)

event("thread.started")
time.sleep(0.025)
reply = "[[QUIET]]"
if 'mcp_servers.dive.enabled_tools=["look_up"]' in args:
    assert 'mcp_servers.dive.args=["mcp","mind"]' in args
    reply = "Lookup only."
elif "Project Atlas tab in Comet" in current:
    tool("click", "Not clicked: something else lies over the target", True)
    tool("tabs", "In front now: Project Atlas")
elif "covered button" in current:
    tool("click", "Not clicked: something else lies over the target", True)
elif "crash fixture" in current:
    event("item.started", item=dict(type="mcp_tool_call", server="dive", id="write", tool="type_text", arguments={}))
    with (root / "effects").open("a") as log:
        print("type_text", time.monotonic_ns(), file=log)
    sys.exit(1)
elif "delayed fixture" in current:
    tool("open", "Opened Notes")
    time.sleep(0.075)
elif "stop fixture" in current:
    time.sleep(2)
    tool("open", "Opened Notes")
else:
    reply = "Which one?"
event("turn.completed")
Path(args[args.index("-o") + 1]).write_text(reply)
