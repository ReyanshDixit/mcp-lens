import json
import sys

initialized = False
client_name = None

for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if method == "notifications/initialized":
        initialized = True
        continue
    if "id" not in message:
        continue
    response = {"jsonrpc": "2.0", "id": message["id"]}
    params = message.get("params", {})
    if method == "initialize":
        client_name = params["clientInfo"]["name"]
        response["result"] = {
            "protocolVersion": params["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "stdio-fixture", "version": "1"},
        }
    elif method == "tools/list":
        assert params.get("cursor") == "opaque"
        response["result"] = {"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call":
        assert initialized
        name = params["name"]
        if name == "hang":
            continue
        if name == "identity":
            response["result"] = {"content": [{"type": "text", "text": client_name}]}
        elif name == "error":
            response["error"] = {"code": -32123, "message": "fixture failure", "data": {"detail": "unchanged"}}
        else:
            response["result"] = {"content": [{"type": "text", "text": json.dumps(params, sort_keys=True)}]}
    else:
        response["result"] = {"forwarded": method}
    print(json.dumps(response), flush=True)
