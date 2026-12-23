"""Run the release gateway in a fresh environment with a real stdio MCP child."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from urllib.request import Request, ProxyHandler, build_opener

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py"
OPENER = build_opener(ProxyHandler({}))


def until(check, description, seconds=10):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            result = check()
            if result:
                return result
        except (OSError, sqlite3.OperationalError):
            pass
        time.sleep(0.05)
    raise AssertionError(f"timed out waiting for {description}")


def response(base, path, payload=None, session=None):
    headers = {"Accept": "application/json, text/event-stream"}
    if session:
        headers["Mcp-Session-Id"] = session
    data = None
    if payload is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(payload).encode()
    with OPENER.open(Request(base + path, data=data, headers=headers), timeout=5) as reply:
        assert 200 <= reply.status < 300, reply.status
        return reply.headers, reply.read().decode()


def rpc(base, method, call_id=None, params=None, session=None):
    payload = {"jsonrpc": "2.0", "method": method}
    if call_id is not None:
        payload["id"] = call_id
    if params is not None:
        payload["params"] = params
    headers, body = response(base, "/mcp", payload, session)
    if call_id is None:
        return headers, None
    try:
        result = json.loads(body)
    except json.JSONDecodeError:
        result = next(json.loads(line[5:].strip()) for line in body.splitlines()
                      if line.startswith("data:") and line[5:].strip())
    assert result["id"] == call_id and "result" in result, result
    return headers, result["result"]


@contextmanager
def collector():
    exports = []

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path != "/v1/traces" or not body:
                self.send_error(400)
                return
            exports.append(body)
            self.send_response(200)
            self.send_header("Content-Type", "application/x-protobuf")
            self.send_header("Content-Length", "0")
            self.end_headers()

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/v1/traces", exports
        finally:
            server.shutdown()
            worker.join(timeout=5)


def run(binary):
    with tempfile.TemporaryDirectory(prefix="mcp-lens-smoke-") as directory, collector() as (endpoint, exports):
        work = Path(directory)
        db = work / "gateway.db"
        logs = work / "gateway.log"
        with socket.socket() as reserved:
            reserved.bind(("127.0.0.1", 0))
            port = reserved.getsockname()[1]
        base = f"http://127.0.0.1:{port}"
        env = {
            "PATH": os.environ["PATH"],
            "MCP_LENS_PORT": str(port),
            "MCP_LENS_DB_PATH": str(db),
            "MCP_LENS_DOWNSTREAM_COMMAND": "python3",
            "MCP_LENS_DOWNSTREAM_ARGS": json.dumps(
                [str(FIXTURE), "fixture", "echo", str(work / "hang")]
            ),
            "MCP_LENS_SERVER_NAME": "fixture",
            "MCP_LENS_LOG_FORMAT": "json",
            "MCP_LENS_RETENTION_DAYS": "0",
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT": endpoint,
        }
        with logs.open("wb") as output:
            child = subprocess.Popen([str(binary)], cwd=work, env=env,
                                     stdout=output, stderr=subprocess.STDOUT)
            try:
                ready = until(lambda: response(base, "/readyz")[1], "readiness")
                assert json.loads(ready)["status"] == "ready", ready
                assert any(server["name"] == "fixture" and server["status"] == "up"
                           for server in json.loads(ready)["servers"]), ready
                response(base, "/healthz")
                _, metrics = response(base, "/metrics")
                assert "mcp_lens_inflight_requests 0" in metrics, metrics
                for name in ("mcp_lens_tool_calls_total", "mcp_lens_cost_micro_cents_total",
                             "mcp_lens_request_duration_seconds"):
                    assert name in metrics, metrics
                headers, result = rpc(base, "initialize", 1, {
                    "protocolVersion": "2025-11-25", "capabilities": {},
                    "clientInfo": {"name": "smoke", "version": "1"},
                })
                session = headers["Mcp-Session-Id"]
                assert session and result["serverInfo"]["name"] == "fixture"
                rpc(base, "notifications/initialized", session=session)
                _, result = rpc(base, "tools/list", 2, session=session)
                assert {tool["name"] for tool in result["tools"]} == {"echo", "hang"}
                _, result = rpc(base, "tools/call", 3, {"name": "echo"}, session=session)
                assert result["content"][0]["text"] == "fixture:echo", result

                def persisted():
                    with sqlite3.connect(db, timeout=1) as conn:
                        return conn.execute(
                            "SELECT server_name, tool_name, status, cost_micro_cents,"
                            " trace_id, span_id FROM cost_events"
                        ).fetchall()
                rows = until(persisted, "persisted cost event")
                assert len(rows) == 1 and rows[0][:4] == ("fixture", "echo", "ok", 0), rows
                for path, expected in (("/", "Total calls"), ("/calls", "echo"),
                                       ("/servers", "fixture"), ("/cost", "fixture")):
                    _, page = response(base, path)
                    assert expected in page, (path, expected)
                metric = 'mcp_lens_tool_calls_total{server="fixture",tool="echo",status="ok"} 1'
                until(lambda: metric in response(base, "/metrics")[1], "call metric")
                child.send_signal(signal.SIGTERM)
                assert child.wait(timeout=10) == 0, "unclean shutdown"
                with sqlite3.connect(db) as conn:
                    spans = conn.execute("SELECT trace_id, span_id FROM spans").fetchall()
                assert rows[0][4:] in spans, (rows, spans)
                assert exports, "no OTLP payload was exported on shutdown"
                startup = [json.loads(line) for line in logs.read_text().splitlines()
                           if "gateway listening" in line]
                assert len(startup) == 1 and "fixture" in startup[0]["fields"]["enabled_servers"], startup
                print("Env-only smoke: health/readiness/metrics, initialize/list/call, "
                      "dashboard, correlated SQLite cost/span, SIGTERM exit 0: PASS")
            except BaseException:
                print(logs.read_text(), file=sys.stderr)
                raise
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(strict=True))
