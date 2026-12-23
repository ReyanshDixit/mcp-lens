#!/usr/bin/env python3
"""Exercise real stateful MCP sessions against an isolated gateway process."""
import argparse
import asyncio
from contextlib import contextmanager
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import math
import os
from pathlib import Path
import platform
import re
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

import httpx

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py"
MIB = 1024 * 1024


def positive(value):
    parsed = int(value)
    if parsed < 1:
        raise argparse.ArgumentTypeError("must be positive")
    return parsed


def duration(value):
    match = re.fullmatch(r"([0-9]+(?:\.[0-9]+)?)(ms|s|m)?", value)
    if not match:
        raise argparse.ArgumentTypeError("use a positive duration, such as 30s")
    seconds = float(match[1]) * {None: 1, "s": 1, "m": 60, "ms": 0.001}[match[2]]
    if not math.isfinite(seconds) or seconds <= 0:
        raise argparse.ArgumentTypeError("must be positive and finite")
    return seconds


def timestamp():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def read_optional(path):
    try:
        return Path(path).read_text()
    except OSError:
        return ""


def command_output(*args):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=5,
                              check=True).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return "unavailable"


def hardware(path):
    cpuinfo = read_optional("/proc/cpuinfo")
    model = next((line.split(":", 1)[1].strip() for line in cpuinfo.splitlines()
                  if line.startswith(("model name", "Hardware")) and ":" in line), "unknown")
    meminfo = read_optional("/proc/meminfo")
    memory = next((line for line in meminfo.splitlines() if line.startswith("MemTotal:")), "unknown")
    return {
        "uname": " ".join(platform.uname()),
        "cpu_model": model, "logical_cpus": os.cpu_count(),
        "process_cpu_affinity": len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None,
        "memory_total": memory,
        "cgroup_memory_max": read_optional("/sys/fs/cgroup/memory.max").strip() or "unavailable",
        "cgroup_cpu_max": read_optional("/sys/fs/cgroup/cpu.max").strip() or "unavailable",
        "cgroup_pids_max": read_optional("/sys/fs/cgroup/pids.max").strip() or "unavailable",
        "filesystem": command_output("findmnt", "-T", str(path), "-no", "SOURCE,FSTYPE"),
        "disk_devices": command_output("lsblk", "-o", "NAME,TYPE,ROTA,SIZE,MOUNTPOINT"),
    }


def reserve_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def collector():
    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path != "/v1/traces" or not body:
                self.send_error(400)
                return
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
            yield f"http://127.0.0.1:{server.server_port}/v1/traces"
        finally:
            server.shutdown()
            worker.join(timeout=5)


def file_size(path):
    try:
        return path.stat().st_size
    except FileNotFoundError:
        return 0


def footprint(db):
    return sum(file_size(Path(str(db) + suffix)) for suffix in ("", "-wal", "-shm"))


class Sampler:
    def __init__(self, process, db, base):
        self.process = process
        self.base = base
        self.gateway_inflight = []
        self.rejected = None
        self.metric_samples = 0
        self.db = db
        self.rss = []
        self.bytes = []
        self.stop = threading.Event()
        self.worker = threading.Thread(target=self.run, daemon=True)

    def sample(self):
        status = read_optional(f"/proc/{self.process.pid}/status")
        match = re.search(r"^VmRSS:\s+(\d+) kB$", status, re.MULTILINE)
        if match:
            self.rss.append(int(match[1]) * 1024)
        self.bytes.append(footprint(self.db))

    def sample_metrics(self, client):
        try:
            response = client.get(self.base + "/metrics")
            response.raise_for_status()
            inflight = re.search(r"^mcp_lens_inflight_requests (\d+)$", response.text, re.MULTILINE)
            rejected = re.findall(
                r"^mcp_lens_admission_rejected_total(?:\{[^\n]*\})? (\d+)$",
                response.text, re.MULTILINE,
            )
            if inflight:
                self.gateway_inflight.append(int(inflight[1]))
                self.rejected = sum(map(int, rejected))
                self.metric_samples += 1
        except httpx.HTTPError:
            pass

    def run(self):
        with httpx.Client(trust_env=False, timeout=0.5) as client:
            counter = 0
            while not self.stop.wait(0.05):
                self.sample()
                if counter % 2 == 0:
                    self.sample_metrics(client)
                counter += 1

    def start(self):
        self.sample()
        self.worker.start()

    def finish(self):
        self.stop.set()
        self.worker.join()
        self.sample()


def percentile(values, q):
    if not values:
        return None
    ordered = sorted(values)
    return round(ordered[max(0, math.ceil(q * len(ordered)) - 1)], 3)


def summary_error(exc):
    return f"{type(exc).__name__}: {exc}"[:400]


class Results:
    def __init__(self, sessions, calls):
        self.sessions = sessions
        self.calls = calls
        self.initialized = 0
        self.attempted = 0
        self.succeeded = 0
        self.active = 0
        self.peak = 0
        self.latencies = []
        self.samples = {}
        self.client_failures = 0
        self.init_failures = 0

    def error(self, label, exc):
        detail = f"{label}: {summary_error(exc)}"
        self.samples[detail] = self.samples.get(detail, 0) + 1

    def record(self):
        return {
            "concurrent_sessions": self.sessions,
            "calls_per_session": self.calls,
            "concurrent_calls": self.peak,
            "initialized_sessions": self.initialized,
            "initialization_errors": self.init_failures,
            "planned_calls": self.sessions * self.calls,
            "attempted_calls": self.attempted,
            "successful_calls": self.succeeded,
            "client_call_errors": self.client_failures,
            "attempted_without_completion": self.attempted - self.succeeded - self.client_failures,
            "not_attempted_calls": self.sessions * self.calls - self.attempted,
            "errors": self.sessions * self.calls - self.succeeded,
            "p50_ms": percentile(self.latencies, 0.5),
            "p95_ms": percentile(self.latencies, 0.95),
            "p99_ms": percentile(self.latencies, 0.99),
            "error_details": dict(sorted(self.samples.items())[:30]),
        }


async def rpc(client, path, method, call_id=None, params=None, session=None):
    headers = {"Accept": "application/json, text/event-stream"}
    if session:
        headers["Mcp-Session-Id"] = session
        headers["MCP-Protocol-Version"] = "2025-11-25"
    payload = {"jsonrpc": "2.0", "method": method}
    if call_id is not None:
        payload["id"] = call_id
    if params is not None:
        payload["params"] = params
    async with client.stream("POST", path, json=payload, headers=headers) as response:
        response.raise_for_status()
        returned_session = response.headers.get("Mcp-Session-Id")
        if call_id is None:
            if response.status_code != 202:
                raise ValueError(f"notification returned HTTP {response.status_code}")
            return returned_session, None
        content_type = response.headers.get("Content-Type", "")
        message = None
        if "text/event-stream" in content_type:
            async for line in response.aiter_lines():
                if line.startswith("data:") and line[5:].strip():
                    candidate = json.loads(line[5:].strip())
                    if candidate.get("id") == call_id:
                        message = candidate
                        break
        else:
            message = json.loads(await response.aread())
        if not isinstance(message, dict) or message.get("id") != call_id:
            raise ValueError("missing or mismatched JSON-RPC response id")
        if "error" in message:
            raise ValueError(f"JSON-RPC error {message['error']}")
        if "result" not in message:
            raise ValueError("missing JSON-RPC result")
        return returned_session, message["result"]


async def initialize(client, path):
    sid, result = await rpc(client, path, "initialize", 1, {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "mcp-lens-load-test", "version": "1"},
    })
    if not sid or result.get("protocolVersion") != "2025-11-25":
        raise ValueError("missing session or unexpected negotiated MCP version")
    await rpc(client, path, "notifications/initialized", session=sid)
    return sid


async def drive(base, servers, args, results):
    opened = []
    limits = httpx.Limits(max_connections=args.sessions * 2, max_keepalive_connections=args.sessions)
    async with httpx.AsyncClient(base_url=base, trust_env=False, limits=limits,
                                 timeout=httpx.Timeout(min(args.duration, 15))) as client:
        async def init(index):
            server = servers[index % len(servers)]
            path = f"/mcp/{server}"
            try:
                sid = await initialize(client, path)
                opened.append((path, sid, server))
                results.initialized += 1
            except Exception as exc:
                results.init_failures += 1
                results.error("initialize", exc)

        async def call(session):
            path, sid, server = session
            for call_id in range(2, args.calls + 2):
                results.attempted += 1
                results.active += 1
                results.peak = max(results.peak, results.active)
                start = time.perf_counter()
                try:
                    _, result = await rpc(client, path, "tools/call", call_id,
                                          {"name": "echo", "arguments": {}}, sid)
                    if result.get("isError") or result.get("content") != [
                        {"type": "text", "text": f"{server}:echo"}
                    ]:
                        raise ValueError(f"unexpected tool response: {result}")
                    results.succeeded += 1
                    results.latencies.append((time.perf_counter() - start) * 1000)
                except Exception as exc:
                    results.client_failures += 1
                    results.error("tool call", exc)
                finally:
                    results.active -= 1

        async def workload():
            # Keep every initialized session alive until the complete run ends.
            await asyncio.gather(*(init(i) for i in range(args.sessions)))
            if len({sid for _, sid, _ in opened}) != len(opened):
                raise ValueError("duplicate session identifiers")
            await asyncio.gather(*(call(session) for session in opened))

        try:
            await asyncio.wait_for(workload(), timeout=args.duration)
        except TimeoutError as exc:
            results.error("workload duration exceeded", exc)
        except Exception as exc:
            results.error("workload", exc)

        close_slots = asyncio.Semaphore(64)

        async def close(session):
            path, sid, _ = session
            try:
                async with close_slots:
                    response = await client.delete(path, headers={
                        "Mcp-Session-Id": sid, "MCP-Protocol-Version": "2025-11-25"
                    }, timeout=10)
                    response.raise_for_status()
            except Exception as exc:
                results.error("session cleanup", exc)

        start_cleanup = time.monotonic()
        try:
            await asyncio.wait_for(asyncio.gather(*(close(session) for session in opened)), timeout=20)
        except TimeoutError as exc:
            results.error("session cleanup timeout", exc)
        return start_cleanup


def wait_ready(base, process, seconds=30):
    deadline = time.monotonic() + seconds
    with httpx.Client(trust_env=False, timeout=1) as client:
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"gateway exited at startup with code {process.returncode}")
            try:
                response = client.get(f"{base}/readyz")
                if response.is_success:
                    data = response.json()
                    if data["status"] == "ready" and data["servers"] and all(
                        item["status"] == "up" for item in data["servers"]
                    ):
                        return
            except (httpx.HTTPError, ValueError, KeyError):
                pass
            time.sleep(0.05)
    raise TimeoutError("gateway did not become ready")


def write_config(path, servers, port, db, endpoint, work):
    lines = [
        "[listener]", 'host = "127.0.0.1"', f"port = {port}",
        "[storage]", f"db_path = {json.dumps(str(db))}", "retention_days = 0",
        "[observability]", f"otlp_endpoint = {json.dumps(endpoint)}",
        'log_format = "json"', "sampling_ratio = 1.0",
        "[timeout]", "downstream_ms = 10000",
    ]
    for server in servers:
        lines.extend([
            "[[servers]]", f"name = {json.dumps(server)}", 'transport = "stdio"',
            f"command = {json.dumps(sys.executable)}",
            f"args = {json.dumps([str(FIXTURE), server, 'echo', str(work / ('hang-' + server))])}",
            "[[pricing]]", f"server = {json.dumps(server)}", 'model = "fixed"',
            "cost_micro_cents = 1",
        ])
    path.write_text("\n".join(lines) + "\n")


def database_summary(db):
    with sqlite3.connect(db) as conn:
        costs = conn.execute("SELECT COUNT(*), COALESCE(SUM(status='ok'),0), "
                             "COALESCE(SUM(cost_micro_cents),0) FROM cost_events").fetchone()
        spans = conn.execute("SELECT COUNT(*) FROM spans").fetchone()[0]
    return {"persisted_cost_events": costs[0], "persisted_ok_cost_events": costs[1],
            "persisted_cost_micro_cents": costs[2], "persisted_spans": spans}


def run(args):
    results = Results(args.sessions, args.calls)
    servers = [f"load-{index + 1}" for index in range(args.servers)]
    record = {"timestamp": timestamp(), "duration_limit_seconds": args.duration,
              "server_count": args.servers, "binary": str(args.binary)}
    with tempfile.TemporaryDirectory(prefix=".mcp-lens-load-", dir=args.work_dir) as directory, collector() as endpoint:
        work = Path(directory)
        record["hardware"] = hardware(work)
        db, config, log = work / "gateway.db", work / "mcp-lens.toml", work / "gateway.log"
        port = reserve_port()
        base = f"http://127.0.0.1:{port}"
        write_config(config, servers, port, db, endpoint, work)
        # Use an isolated environment; inherited pricing or limits would bias the baseline.
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(("MCP_LENS_", "OTEL_", "RUST_LOG"))}
        process = None
        shutdown_exit = None
        elapsed = 0.0
        sampler = None
        with log.open("wb") as handle:
            try:
                process = subprocess.Popen([str(args.binary), "--config", str(config)], cwd=work,
                                           env=env, stdout=handle, stderr=subprocess.STDOUT,
                                           start_new_session=True)
                sampler = Sampler(process, db, base)
                sampler.start()
                wait_ready(base, process)
                started = time.monotonic()
                cleanup_started = asyncio.run(drive(base, servers, args, results))
                elapsed = cleanup_started - started
                with httpx.Client(trust_env=False, timeout=2) as client:
                    sampler.sample_metrics(client)
            except Exception as exc:
                results.error("gateway or harness", exc)
            finally:
                if process is not None:
                    if process.poll() is None:
                        process.send_signal(signal.SIGTERM)
                    try:
                        shutdown_exit = process.wait(timeout=45)
                    except subprocess.TimeoutExpired:
                        results.error("gateway shutdown", TimeoutError("exceeded 45 seconds"))
                        os.killpg(process.pid, signal.SIGKILL)
                        shutdown_exit = process.wait()
                    if sampler is not None:
                        sampler.finish()
                    # A surviving downstream is not allowed to escape the isolated run.
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
        record.update(results.record())
        record.update({
            "elapsed_seconds": round(elapsed, 3),
            "gateway_exit_code": shutdown_exit,
            "rss_mb": round(max(sampler.rss) / MIB, 3) if sampler and sampler.rss else None,
            "db_size_mb": round(file_size(db) / MIB, 3),
            "db_peak_footprint_mb": round(max(sampler.bytes) / MIB, 3) if sampler and sampler.bytes else None,
            "sampled_gateway_peak_inflight": max(sampler.gateway_inflight) if sampler and sampler.gateway_inflight else None,
            "gateway_metric_samples": sampler.metric_samples if sampler else 0,
            "gateway_admission_rejections": sampler.rejected if sampler else None,
        })
        try:
            record.update(database_summary(db))
        except (OSError, sqlite3.Error) as exc:
            results.error("SQLite validation", exc)
            record.update(results.record())
        record["pass"] = (
            record["errors"] == 0 and not results.samples and shutdown_exit == 0
            and record.get("persisted_cost_events") == args.sessions * args.calls
            and record.get("persisted_ok_cost_events") == args.sessions * args.calls
            and record.get("persisted_cost_micro_cents") == args.sessions * args.calls
            and record.get("persisted_spans") == args.sessions * args.calls
            and record.get("gateway_admission_rejections") == 0
        )
        if not record["pass"]:
            with log.open("rb") as handle:
                handle.seek(max(0, log.stat().st_size - 6000))
                record["gateway_log_tail"] = handle.read().decode("utf-8", errors="replace")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(record, indent=2) + "\n")
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sessions", type=positive, required=True)
    parser.add_argument("--calls", type=positive, required=True, help="sequential calls per session")
    parser.add_argument("--duration", type=duration, default=30.0, help="workload deadline (e.g. 30s)")
    parser.add_argument("--servers", type=positive, default=1, help="split sessions across servers (default: 1)")
    target_dir = Path(os.environ["CARGO_TARGET_DIR"]) if os.environ.get("CARGO_TARGET_DIR") else ROOT / "target"
    parser.add_argument("--binary", type=Path, default=target_dir / "release/mcp-lens-gateway")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--work-dir", type=Path, default=ROOT,
                        help="existing parent directory for isolated SQLite and log files")
    args = parser.parse_args()
    args.binary = args.binary.resolve()
    args.output = args.output.resolve()
    args.work_dir = args.work_dir.resolve()
    if not args.work_dir.is_dir():
        parser.error(f"working directory must exist: {args.work_dir}")
    if not args.binary.is_file() or not os.access(args.binary, os.X_OK):
        parser.error(f"gateway binary is not executable: {args.binary}")
    record = run(args)
    print(json.dumps({key: value for key, value in record.items()
                      if key not in {"hardware", "gateway_log_tail"}}, indent=2))
    print(f"Results: {args.output}")
    print("PASS" if record["pass"] else "FAIL")
    return 0 if record["pass"] else 1


if __name__ == "__main__":
    sys.exit(main())
