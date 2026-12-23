import json
import sys

for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    response = {"jsonrpc": "2.0", "id": message["id"]}
    method = message["method"]
    params = message.get("params", {})
    if method == "initialize":
        response["result"] = {
            "protocolVersion": params["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "cost-stdio-fixture", "version": "1"},
        }
    elif method == "tools/call":
        tool = params["name"]
        if tool == "hang":
            continue
        if tool == "error":
            response["error"] = {"code": -32123, "message": "original error", "data": {"detail": "unchanged"}}
        else:
            result = {"content": [{"type": "text", "text": tool}]}
            if tool == "oversized":
                result["content"][0]["text"] = "x" * 1024
            costs = {
                "annotated": {"total_micro_cents": 30},
                "malformed": {"total_micro_cents": "wrong"},
                "currency": {"total_micro_cents": 100, "currency": "EUR"},
                "negative": {"total_micro_cents": -1},
            }
            if tool in costs:
                result["_meta"] = {"cost": costs[tool]}
            response["result"] = result
    else:
        response["result"] = {}
    print(json.dumps(response), flush=True)
