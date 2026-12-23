"""Reproduce the synthetic $41 MCP observability demo with the real gateway."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time
from urllib.error import HTTPError
from urllib.request import Request, ProxyHandler, build_opener

ROOT = Path(__file__).resolve().parents[2]
OPENER = build_opener(ProxyHandler({}))
TRACE = "4bf92f3577b34da6a3ce929d0e0e4736"
PARENT = "00f067aa0ba902b7"
WORKLOAD = (("lookup", 5, 20_000_000), ("extract", 8, 125_000_000),
            ("summarize", 1, 3_000_000_000))


def until(check, label, seconds=15):
    deadline = time.monotonic() + seconds
    last = None
    while time.monotonic() < deadline:
        try:
            result = check()
            if result:
                return result
        except (OSError, sqlite3.OperationalError) as error:
            last = error
        time.sleep(0.05)
    raise AssertionError(f"timed out waiting for {label}; last error: {last}")


def request(base, path, payload=None, session=None):
    headers = {"Accept": "application/json, text/event-stream"}
    if session:
        headers["Mcp-Session-Id"] = session
        headers["Mcp-Protocol-Version"] = "2025-11-25"
    data = None
    if payload is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(payload).encode()
    with OPENER.open(Request(base + path, data=data, headers=headers), timeout=8) as reply:
        return reply.status, reply.headers, reply.read().decode()


def rpc(base, path, method, call_id=None, params=None, session=None):
    payload = {"jsonrpc": "2.0", "method": method}
    if call_id is not None:
        payload["id"] = call_id
    if params is not None:
        payload["params"] = params
    status, headers, body = request(base, path, payload, session)
    assert 200 <= status < 300, (path, status, body)
    if call_id is None:
        return headers, None
    try:
        reply = json.loads(body)
    except json.JSONDecodeError:
        reply = next(json.loads(line[5:].strip()) for line in body.splitlines()
                     if line.startswith("data:") and line[5:].strip())
    assert reply["id"] == call_id and "result" in reply, reply
    return headers, reply["result"]


@contextmanager
def collector():
    exports = []

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path != "/v1/traces" or not body:
                self.send_error(400)
                return
            exports.append(len(body))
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


@contextmanager
def gateway(binary, config, work, collector_endpoint):
    database = work / "database.db"
    log = work / "gateway.log"
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        port = reserved.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    environment = {
        "PATH": os.environ["PATH"],
        "MCP_LENS_PORT": str(port),
        "MCP_LENS_DB_PATH": str(database),
        "MCP_LENS_RETENTION_DAYS": "0",
        "MCP_LENS_LOG_FORMAT": "json",
        "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT": collector_endpoint,
    }
    with log.open("wb") as output:
        child = subprocess.Popen([str(binary), "--config", str(config)],
                                 cwd=ROOT, env=environment,
                                 stdout=output, stderr=subprocess.STDOUT)
        try:
            ready = until(lambda: json.loads(request(base, "/readyz")[2]), "gateway readiness")
            assert ready["status"] == "ready", ready
            yield child, database, base, ready
            child.send_signal(signal.SIGTERM)
            assert child.wait(timeout=15) == 0, "gateway did not terminate cleanly"
        except BaseException:
            print(log.read_text())
            raise
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)


def init(base, path):
    headers, result = rpc(base, path, "initialize", 1, {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "synthetic-demo", "version": "1"},
    })
    session = headers["Mcp-Session-Id"]
    rpc(base, path, "notifications/initialized", session=session)
    return session, result


def rows(db, sql):
    with sqlite3.connect(db, timeout=1) as connection:
        connection.row_factory = sqlite3.Row
        return [dict(row) for row in connection.execute(sql)]


def capture(directory, name, text):
    if directory is not None:
        (directory / name).write_text(text, encoding="utf-8")


def stock_example(binary):
    with tempfile.TemporaryDirectory(prefix="mcp-lens-stock-example-") as directory, collector() as (endpoint, _):
        with gateway(binary, ROOT / "mcp-lens.example.toml", Path(directory), endpoint) as (
                child, db, base, ready):
            assert child.poll() is None
            session, result = init(base, "/mcp/local-tools")
            assert result["serverInfo"]["name"] == "cost-stdio-fixture"
            outcome = "tools/list was not advertised as a normal list by this cost fixture"
            try:
                _, listing = rpc(base, "/mcp/local-tools", "tools/list", 2, session=session)
                assert isinstance(listing.get("tools"), list), listing
                outcome = "tools/list returned an array"
            except (AssertionError, StopIteration, HTTPError) as error:
                outcome += f" ({type(error).__name__})"
            _, reply = rpc(base, "/mcp/local-tools", "tools/call", 3,
                           {"name": "echo"}, session)
            assert reply["content"][0]["text"] == "echo"
            events = until(lambda: rows(db, "SELECT cost_micro_cents,status FROM cost_events"),
                           "stock example cost")
            assert events == [{"cost_micro_cents": 100_000, "status": "ok"}], events
        return {"initialize": "ok", "echo": "ok", "cost_micro_cents": 100_000,
                "tools_list": outcome, "exit": 0, "ready": ready["status"]}


def demo(binary, directory, hold):
    with tempfile.TemporaryDirectory(prefix="mcp-lens-synthetic-demo-") as work, collector() as (endpoint, exports):
        with gateway(binary, ROOT / "docs/launch/demo-fixture.toml", Path(work), endpoint) as (
                child, db, base, ready):
            assert child.poll() is None
            assert request(base, "/healthz")[0] == 200
            assert {server["name"] for server in ready["servers"] if server["status"] == "up"} == {
                name for name, _, _ in WORKLOAD
            }, ready
            sessions = set()
            for name, count, _ in WORKLOAD:
                path = f"/mcp/{name}"
                session, result = init(base, path)
                assert result["serverInfo"]["name"] == name
                sessions.add(session)
                _, listing = rpc(base, path, "tools/list", 2, session=session)
                assert name in {tool["name"] for tool in listing["tools"]}
                for index in range(count):
                    _, result = rpc(base, path, "tools/call", index + 3, {
                        "name": name,
                        "_meta": {
                            "traceparent": f"00-{TRACE}-{PARENT}-01",
                            "identity": {"subject": "synthetic-agent", "role": "demo"},
                        },
                    }, session)
                    assert result["content"][0]["text"] == f"{name}:{name}", result
            assert len(sessions) == 3

            sql_events = ("SELECT tool_call_id, trace_id, span_id, server_name, tool_name, "
                          "caller_subject, caller_role, cost_source, cost_micro_cents, status, "
                          "timestamp, latency_ms FROM cost_events ORDER BY timestamp,tool_call_id")
            events = until(lambda: (result if len(result := rows(db, sql_events)) == 14 else None),
                           "fourteen cost records")
            assert len({event["tool_call_id"] for event in events}) == 14
            assert all(event["trace_id"] == TRACE and event["status"] == "ok"
                       and event["caller_subject"] == "synthetic-agent"
                       and event["caller_role"] == "demo"
                       and event["cost_source"] == "pricing_model" for event in events)
            totals = []
            for name, count, cost in WORKLOAD:
                group = [event for event in events if event["server_name"] == name]
                assert len(group) == count
                assert all(event["cost_micro_cents"] == cost and event["tool_name"] == name
                           for event in group)
                totals.append({"server": name, "calls": count, "per_call_micro_cents": cost,
                               "total_micro_cents": sum(event["cost_micro_cents"] for event in group)})
            total = sum(event["cost_micro_cents"] for event in events)
            assert total == 4_100_000_000
            sql_spans = ("SELECT trace_id,span_id,parent_span_id,name,status,attributes_json "
                         "FROM spans ORDER BY start_timestamp,span_id")
            spans = until(lambda: (result if len(result := rows(db, sql_spans)) == 14 else None),
                          "fourteen locally retained spans")
            by_id = {(span["trace_id"], span["span_id"]): span for span in spans}
            assert len(by_id) == 14
            for event in events:
                span = by_id[(event["trace_id"], event["span_id"])]
                assert span["parent_span_id"] == PARENT, span
                attributes = json.loads(span["attributes_json"])
                assert attributes["mcp.tool.call.id"] == event["tool_call_id"]
                assert attributes["server.name"] == event["server_name"]
                assert attributes["mcp.tool.name"] == event["tool_name"]
            assert all(span["span_id"] != PARENT for span in spans)
            metrics = request(base, "/metrics")[2]
            metric_lines = ["mcp_lens_inflight_requests 0"]
            for group in totals:
                name = group["server"]
                labels = f'server="{name}",tool="{name}"'
                metric_lines.append(f'mcp_lens_tool_calls_total{{{labels},status="ok"}} {group["calls"]}')
                metric_lines.append(f'mcp_lens_cost_micro_cents_total{{{labels}}} {group["total_micro_cents"]}')
            assert all(line in metrics.splitlines() for line in metric_lines), metrics
            summarize = next(event for event in events if event["server_name"] == "summarize")
            detail_path = "/calls/" + summarize["tool_call_id"]
            checked = {}
            for name, path, expected in [
                ("summary", "/", ["Total calls", "$41.00"]),
                ("calls", f"/calls?trace={TRACE}", ["Showing 1-14 of 14 calls", "summarize"]),
                ("cost", "/cost", ["$41.00", "lookup", "extract", "summarize"]),
                ("servers", "/servers", ["lookup", "extract", "summarize"]),
                ("detail", detail_path, [TRACE, PARENT, "parent span from external system", "$30.00"]),
            ]:
                status, _, html = request(base, path)
                assert status == 200
                assert all(text in html for text in expected), (path, expected)
                capture(directory, name + ".html", html)
                checked[path] = status
            capture(directory, "metrics.txt", metrics)
            if hold:
                print(f"Live Summary: {base}/", flush=True)
                print(f"Live trace detail: {base}{detail_path}", flush=True)
                input("Press Enter after recording to stop the gateway cleanly: ")
            output = {"synthetic": True, "protocol_sessions": len(sessions), "total_calls": len(events),
                      "total_micro_cents": total, "trace_id": TRACE, "external_parent_span_id": PARENT,
                      "stored_external_parent_spans": 0, "stored_tool_spans": len(spans),
                      "correlated_cost_events": len(events), "groups": totals, "events": events,
                      "span_statuses": sorted({span["status"] for span in spans}),
                      "dashboard_http_statuses": checked, "detail_path": detail_path,
                      "metrics": metric_lines}
        assert exports, "no trace payload reached the local OTLP receiver"
        output["otlp_payload_bytes"] = exports
        output["gateway_exit_code"] = 0
        return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default=str(ROOT / "target/debug/mcp-lens-gateway"))
    parser.add_argument("--capture-dir", type=Path, help="new directory outside the repo for actual HTML/metrics/JSON responses")
    parser.add_argument("--hold", action="store_true", help="keep the dashboard live until Enter (for recording)")
    args = parser.parse_args()
    binary = Path(args.binary).resolve(strict=True)
    if args.capture_dir is not None:
        args.capture_dir.mkdir(parents=True, exist_ok=False)
    result = demo(binary, args.capture_dir, args.hold)
    result["stock_example_smoke"] = stock_example(binary)
    result["gateway_version"] = subprocess.check_output([str(binary), "--version"], text=True).strip()
    text = json.dumps(result, indent=2, sort_keys=True) + "\n"
    capture(args.capture_dir, "evidence.json", text)
    print(text, end="")


if __name__ == "__main__":
    main()
