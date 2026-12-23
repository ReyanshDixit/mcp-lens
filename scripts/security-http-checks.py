#!/usr/bin/env python3
"""Security regressions and passive ZAP baseline against a disposable loopback gateway."""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import Request, ProxyHandler, build_opener

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py"
OPENER = build_opener(ProxyHandler({}))
ZAP_IMAGE = "ghcr.io/zaproxy/zaproxy:stable"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def listener_confirmed(log_path, port):
    # Never send probes just because the selected port responds: confirm
    # our subprocess's own successful bind log to rule out a port race.
    for line in log_path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            fields = json.loads(line).get("fields", {})
        except ValueError:
            continue
        if (fields.get("message") == "gateway listening (per-server paths under base path)"
                and fields.get("address") == f"127.0.0.1:{port}"):
            return True
    return False


def health(port):
    url = f"http://127.0.0.1:{port}/healthz"
    try:
        with OPENER.open(Request(url), timeout=1) as response:
            return response.status == 200
    except OSError:
        return False


@contextmanager
def gateway(binary, work):
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    marker = work / "hang"
    logs = work / "gateway.log"
    # Do not inherit credentials, proxies, service overrides, or operator config.
    env = {
        "PATH": os.environ["PATH"],
        "MCP_LENS_HOST": "127.0.0.1",
        "MCP_LENS_PORT": str(port),
        "MCP_LENS_ALLOWED_HOSTS": "host.docker.internal",
        "MCP_LENS_DB_PATH": str(work / "gateway.db"),
        "MCP_LENS_DOWNSTREAM_COMMAND": sys.executable,
        "MCP_LENS_DOWNSTREAM_ARGS": json.dumps(
            [str(FIXTURE), "security-fixture", "echo", str(marker)]
        ),
        "MCP_LENS_SERVER_NAME": "security-fixture",
        "MCP_LENS_RETENTION_DAYS": "0",
        "MCP_LENS_LOG_FORMAT": "json",
        "MCP_LENS_SAMPLING_RATIO": "0",
        "MCP_LENS_SHUTDOWN_GRACE_MS": "100",
        "MCP_LENS_HTTP_HEADER_TIMEOUT_MS": "1000",
        # No exporter traffic goes to a third party.
        "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT": "http://127.0.0.1:1/v1/traces",
    }
    with logs.open("wb") as output:
        child = subprocess.Popen(
            [str(binary)], cwd=work, env=env, stdout=output,
            stderr=subprocess.STDOUT, start_new_session=True
        )
        try:
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                require(child.poll() is None, f"fixture gateway exited early: {child.returncode}")
                if listener_confirmed(logs, port) and health(port):
                    break
                time.sleep(0.05)
            else:
                raise RuntimeError("fixture gateway did not start in 15 seconds")
            require(child.poll() is None, "fixture gateway exited before probes")
            yield port
        finally:
            if child.poll() is None:
                child.send_signal(signal.SIGTERM)
                try:
                    child.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    # Kill only the process group created by this fixture.
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait(timeout=5)
                    raise RuntimeError("fixture gateway cleanup exceeded 15 seconds")
            if child.returncode != 0:
                raise RuntimeError(f"fixture gateway exited with {child.returncode}")


def raw(port, request):
    with socket.create_connection(("127.0.0.1", port), timeout=4) as connection:
        connection.settimeout(4)
        try:
            connection.sendall(request)
        except (BrokenPipeError, ConnectionResetError):
            # A server may reject oversized data while sendall is still
            # transmitting. The response still must contain a real 4xx.
            pass
        response = bytearray()
        while b"\r\n" not in response and len(response) < 8192:
            try:
                data = connection.recv(4096)
            except ConnectionResetError:
                break
            if not data:
                break
            response.extend(data)
        match = re.match(rb"HTTP/1\.[01] (\d{3})\b", response)
        require(match, "no valid HTTP response status (disconnect is not a passing 4xx)")
        return int(match.group(1))


def run_raw_checks(port):
    host = f"127.0.0.1:{port}".encode()
    cases = [
        (
            "literal path traversal",
            b"GET /calls/../../../etc/passwd HTTP/1.1\r\nHost: " + host
            + b"\r\nConnection: close\r\n\r\n",
            lambda status: status == 404,
        ),
        (
            "malformed CRLF Host (obsolete folded continuation)",
            b"GET /healthz HTTP/1.1\r\nHost: " + host
            + b"\r\n\tattacker.invalid\r\nConnection: close\r\n\r\n",
            lambda status: status in (400, 403),
        ),
        (
            "oversized synthetic Authorization header (1 MiB)",
            b"GET /healthz HTTP/1.1\r\nHost: " + host
            + b"\r\nAuthorization: Bearer " + b"a" * (1024 * 1024)
            + b"\r\nConnection: close\r\n\r\n",
            lambda status: 400 <= status < 500,
        ),
    ]
    success = True
    for label, request, accepted in cases:
        try:
            status = raw(port, request)
            require(accepted(status), f"unexpected HTTP {status}")
            print(f"PASS: {label}: HTTP {status}", flush=True)
        except (RuntimeError, OSError) as error:
            print(f"FAIL: {label}: {error}", file=sys.stderr, flush=True)
            success = False
    require(health(port), "fixture health failed after malformed requests")
    require(success, "at least one raw HTTP regression failed")


def zap_risks(path, expected_url):
    require(path.is_file(), "ZAP did not create its JSON report")
    document = json.loads(path.read_text(encoding="utf-8"))
    sites = document.get("site")
    require(isinstance(sites, list) and sites, "ZAP report contains no scanned site")
    counts = {"high": 0, "medium": 0, "low": 0, "informational": 0}
    codes = {"3": "high", "2": "medium", "1": "low", "0": "informational"}
    for site in sites:
        require(site.get("@name", "").rstrip("/") == expected_url,
                "ZAP report included a site other than the isolated target")
        alerts = site.get("alerts")
        require(isinstance(alerts, list), "Invalid ZAP alerts array")
        for alert in alerts:
            risk = str(alert.get("riskcode"))
            require(risk in codes, f"Unrecognized ZAP risk code: {risk}")
            counts[codes[risk]] += 1
    return counts


def zap(port, work, report_dir):
    target_host = "127.0.0.1" if sys.platform.startswith("linux") else "host.docker.internal"
    target = f"http://{target_host}:{port}"
    network = ["--network", "host"] if target_host == "127.0.0.1" else []
    exchange = work / "zap"
    exchange.mkdir(mode=0o777)
    exchange.chmod(0o777)
    name = f"mcp-lens-security-zap-{os.getpid()}"
    command = [
        "docker", "run", "--rm", "--name", name, *network,
        "-v", f"{exchange}:/zap/wrk:rw", ZAP_IMAGE,
        "zap-baseline.py", "-t", target, "-m", "1", "-T", "3",
        "-J", "zap-report.json",
    ]
    print(f"Running official ZAP passive baseline against {target} only", flush=True)
    try:
        result = subprocess.run(command, timeout=300, check=False)
    except subprocess.TimeoutExpired:
        subprocess.run(["docker", "rm", "-f", name], timeout=15, check=False)
        raise RuntimeError("ZAP baseline exceeded 300 seconds")
    source = exchange / "zap-report.json"
    if source.is_file():
        report_dir.mkdir(parents=True, exist_ok=True)
        destination = report_dir / "zap-report.json"
        shutil.copyfile(source, destination)
        print(f"ZAP report: {destination}", flush=True)
    print(f"ZAP exit {result.returncode}", flush=True)
    counts = zap_risks(source, target)
    print(f"ZAP alert counts: {json.dumps(counts, sort_keys=True)}", flush=True)
    require(result.returncode in (0, 2), f"ZAP baseline failed (exit {result.returncode})")
    require(counts["high"] == 0, "ZAP baseline reported high-risk findings")
    if result.returncode == 2 or counts["medium"] or counts["low"]:
        print("WARN: ZAP baseline reported non-high findings; review retained JSON report", flush=True)
    else:
        print("PASS: ZAP baseline completed with no non-informational alerts", flush=True)


def main():
    if len(sys.argv) != 4 or sys.argv[3] not in ("true", "false"):
        print("usage: security-http-checks.py BINARY REPORT_DIRECTORY true|false", file=sys.stderr)
        return 2
    binary = Path(sys.argv[1]).resolve()
    report_dir = Path(sys.argv[2]).resolve()
    report_dir.mkdir(parents=True, exist_ok=True)
    # Remove stale reports so a skipped or failed run cannot inherit a prior result.
    (report_dir / "zap-report.json").unlink(missing_ok=True)
    (report_dir / "gateway.log").unlink(missing_ok=True)
    run_zap = sys.argv[3] == "true"
    with tempfile.TemporaryDirectory(prefix="mcp-lens-security-") as directory:
        work = Path(directory)
        try:
            with gateway(binary, work) as port:
                raw_error = None
                try:
                    run_raw_checks(port)
                except (OSError, RuntimeError) as error:
                    raw_error = error
                if run_zap and health(port):
                    zap(port, work, report_dir)
                elif run_zap:
                    print("SKIP: OWASP ZAP baseline (fixture failed health after raw probes)", flush=True)
                else:
                    print("SKIP: OWASP ZAP baseline (Docker unavailable)", flush=True)
                if raw_error:
                    raise raw_error
        except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
            print(f"FAIL: local fixture security checks: {error}", file=sys.stderr)
            logs = work / "gateway.log"
            if logs.is_file():
                shutil.copyfile(logs, report_dir / "gateway.log")
                print(f"Fixture log: {report_dir / 'gateway.log'}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
