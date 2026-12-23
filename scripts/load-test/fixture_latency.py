#!/usr/bin/env python3
"""Measure warm direct stdio fixture round trips without the gateway."""
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py"


def main():
    with tempfile.TemporaryDirectory() as work:
        with subprocess.Popen([sys.executable, str(FIXTURE), "fixture", "echo",
                               str(Path(work) / "hang")], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as child:
            def send(payload):
                child.stdin.write(json.dumps(payload) + "\n")
                child.stdin.flush()

            def call(method, id_, params):
                start = time.perf_counter_ns()
                send({"jsonrpc": "2.0", "method": method, "id": id_, "params": params})
                reply = json.loads(child.stdout.readline())
                elapsed = (time.perf_counter_ns() - start) / 1_000_000
                if reply.get("id") != id_ or "result" not in reply:
                    raise ValueError(f"invalid fixture response: {reply}")
                if method == "tools/call" and reply["result"]["content"] != [
                    {"type": "text", "text": "fixture:echo"}
                ]:
                    raise ValueError(f"unexpected fixture reply: {reply}")
                return elapsed

            try:
                call("initialize", 1, {"protocolVersion": "2025-11-25"})
                send({"jsonrpc": "2.0", "method": "notifications/initialized"})
                samples = [
                    call("tools/call", i, {"name": "echo", "arguments": {}})
                    for i in range(2, 112)
                ][10:]
            finally:
                child.stdin.close()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
            if child.returncode != 0:
                raise RuntimeError(f"fixture exited with code {child.returncode}")
    ordered = sorted(samples)
    print(json.dumps({
        "samples": len(samples), "warmup_calls": 10,
        "p50_ms": round(ordered[math.ceil(len(samples) * 0.50) - 1], 3),
        "p95_ms": round(ordered[math.ceil(len(samples) * 0.95) - 1], 3),
        "max_ms": round(max(samples), 3),
    }, indent=2))


if __name__ == "__main__":
    main()
