import json
import os
from pathlib import Path
import sys
import time

for line in sys.stdin:
    request = json.loads(line)
    if "id" not in request:
        continue
    method = request["method"]
    params = request.get("params", {})
    if method == "initialize":
        result = {"protocolVersion": params["protocolVersion"], "capabilities": {"tools": {}},
                  "serverInfo": {"name": "fault-fixture", "version": "1"}}
    elif method == "tools/call":
        tool = params["name"]
        if tool == "crash":
            marker = Path(sys.argv[1])
            pending = marker.with_suffix(".pending")
            pending.write_text(str(os.getpid()), encoding="utf-8")
            pending.replace(marker)
            time.sleep(5)
        text = "x" * (11 * 1024 * 1024) if tool == "oversized" else tool
        result = {"content": [{"type": "text", "text": text}]}
    elif method == "tools/list":
        result = {"tools": []}
    else:
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"],
                          "error": {"code": -32601, "message": "Method not found"}}), flush=True)
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
