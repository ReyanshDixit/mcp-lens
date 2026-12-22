import json
import pathlib
import sys

name, tool, marker = sys.argv[1:4]
initialized = False
for line in sys.stdin:
    message = json.loads(line)
    method = message["method"]
    if method == "notifications/initialized":
        initialized = True
    if "id" not in message:
        continue
    params = message.get("params", {})
    response = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "initialize":
        response["result"] = {
            "protocolVersion": params["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": name, "version": "1"},
        }
    elif method == "tools/list":
        assert initialized
        response["result"] = {"tools": [
            {"name": tool, "inputSchema": {"type": "object"}},
            {"name": "hang", "inputSchema": {"type": "object"}},
        ]}
    elif method == "tools/call":
        assert initialized
        requested = params["name"]
        if requested == "hang":
            pathlib.Path(marker).write_text("call entered", encoding="utf-8")
            continue
        assert requested == tool
        response["result"] = {"content": [{"type": "text", "text": f"{name}:{tool}"}]}
    else:
        response["result"] = {}
    print(json.dumps(response), flush=True)
