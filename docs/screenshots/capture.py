#!/usr/bin/env python3
"""Capture real dashboard pages using deterministic synthetic SQLite observations."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode, urlparse
from uuid import UUID

import httpx
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
START = int(datetime(2026, 12, 20, tzinfo=timezone.utc).timestamp() * 1000)
END = START + 86_400_000
DETAIL_ID = str(UUID(int=1050))
RANGE = urlencode({"from": START, "to": END})
SERVERS = {
    "knowledge": ("search_documents", "fetch_document"),
    "analytics": ("query_metrics", "summarize_report"),
    "support": ("lookup_ticket", "classify_issue"),
    "archive": ("search_archive",),
}
PAGES = {
    "summary": f"/?{RANGE}",
    "calls": f"/calls?{RANGE}&per_page=20",
    "call-detail": f"/calls/{DETAIL_ID}",
    "servers": "/servers",
    "cost": f"/cost?{RANGE}",
}
EXPECTED = {
    "summary": "Summary",
    "calls": "Calls",
    "call-detail": "Call detail",
    "servers": "Servers",
    "cost": "Cost",
}


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def configure(work, db, listen_port):
    shutil.copyfile(ROOT / "crates/mcp-lens-gateway/tests/fixtures/multi_server_stdio.py",
                    work / "fixture.py")
    lines = [
        "[listener]", 'host = "127.0.0.1"', f"port = {listen_port}",
        "[storage]", f"db_path = {json.dumps(str(db))}", "retention_days = 0",
        "[observability]", 'log_format = "json"', "sampling_ratio = 1.0",
    ]
    for server in SERVERS:
        lines += ["[[servers]]", f"name = {json.dumps(server)}"]
        if server == "archive":
            lines += ['transport = "http"', 'url = "https://example.test/mcp"', "enabled = false"]
        else:
            lines += ['transport = "stdio"', 'command = "python3"',
                      f"args = {json.dumps(['fixture.py', server, SERVERS[server][0], 'hang'])}"]
    config = work / "mcp-lens.toml"
    config.write_text("\n".join(lines) + "\n")
    return config


def wait_ready(base, child):
    deadline = time.monotonic() + 30
    with httpx.Client(trust_env=False, timeout=1) as client:
        while time.monotonic() < deadline:
            if child.poll() is not None:
                raise RuntimeError(f"gateway exited: {child.returncode}")
            try:
                response = client.get(base + "/readyz")
                if response.is_success:
                    return
            except httpx.HTTPError:
                pass
            time.sleep(0.05)
    raise TimeoutError("gateway readiness deadline exceeded")


def seed(db):
    """Use migrated schema and synthetic, non-sensitive fixed fixture rows only."""
    with sqlite3.connect(db, timeout=10) as conn:
        conn.execute("PRAGMA foreign_keys=ON")
        for index, server in enumerate(SERVERS):
            price_id = str(UUID(int=2001 + index))
            model = json.dumps({"Fixed": {"cost_micro_cents": 150_000 + index * 100_000}})
            conn.execute("""INSERT INTO pricing_models
                (id, server_name, tool_name, model_json, created_at, updated_at)
                VALUES (?, ?, NULL, ?, ?, ?)""", (price_id, server, model, START, START))
            conn.execute("UPDATE server_config SET pricing_model_id=? WHERE name=?",
                         (price_id, server))
        for index in range(50):
            server = list(SERVERS)[index % len(SERVERS)]
            tool = SERVERS[server][(index // len(SERVERS)) % len(SERVERS[server])]
            # Archived historical calls remain visible despite the server being disabled now.
            caller = ("research-agent", "support-agent", "batch-worker",
                      "analytics-agent", "operator")[index % 5]
            status = "timeout" if index % 13 == 0 else "error" if index % 7 == 0 else "ok"
            measured = 30_000 if status == "timeout" else 40 + (index * 157 % 2400)
            cost = 150_000 + (index * 193_000 % 12_000_000)
            when = START + index * (END - START) // 49
            trace_id = f"{index + 1:032x}"
            span_id = f"{index + 101:016x}"
            call_id = str(UUID(int=1001 + index))
            pricing = index % 4 != 0
            pricing_json = json.dumps({"Fixed": {"cost_micro_cents": cost}}) if pricing else None
            conn.execute("""INSERT INTO cost_events
                (id, tenant_id, tool_call_id, trace_id, span_id, server_name, tool_name,
                 caller_subject, caller_email, caller_role, pricing_model_json,
                 cost_source, cost_micro_cents, latency_ms, status, timestamp)
                VALUES (?, 'default', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                (str(UUID(int=index + 1)), call_id, trace_id, span_id, server, tool, caller,
                 caller + "@example.test", "automation", pricing_json,
                 "pricing_model" if pricing else "annotation", cost, measured, status, when))
            parent = "0000000000000000"
            if call_id == DETAIL_ID:
                parent = f"{901:016x}"
                conn.execute("""INSERT INTO spans
                    (tenant_id,trace_id,span_id,parent_span_id,name,start_timestamp,
                     end_timestamp,status,attributes_json)
                    VALUES ('default',?,?,?,?,?,?,?,?)""",
                    (trace_id, parent, "0000000000000000", "agent.workflow",
                     when - measured - 75, when + 20, "ok",
                     json.dumps({"source": "synthetic fixture", "operation": "agent request"})))
            conn.execute("""INSERT INTO spans
                (tenant_id,trace_id,span_id,parent_span_id,name,start_timestamp,
                 end_timestamp,status,attributes_json)
                VALUES ('default',?,?,?,?,?,?,?,?)""",
                (trace_id, span_id, parent, "mcp.tools.call", when - measured, when,
                 status, json.dumps({"mcp.method.name": "tools/call", "mcp.tool.name": tool,
                                    "mcp.session.id": f"synthetic-{index + 1}",
                                    "mcp.protocol.version": "2025-11-25"})))
            if call_id == DETAIL_ID:
                conn.execute("""INSERT INTO spans
                    (tenant_id,trace_id,span_id,parent_span_id,name,start_timestamp,
                     end_timestamp,status,attributes_json)
                    VALUES ('default',?,?,?,?,?,?,?,?)""",
                    (trace_id, f"{902:016x}", span_id, "fixture.lookup",
                     when - measured + 5, when - 5, status,
                     json.dumps({"source": "synthetic fixture", "operation": "lookup"})))
        count = conn.execute("SELECT COUNT(*) FROM cost_events").fetchone()[0]
        spans = conn.execute("SELECT COUNT(*) FROM spans").fetchone()[0]
        bounds = conn.execute("SELECT MIN(timestamp),MAX(timestamp) FROM cost_events").fetchone()
        statuses = dict(conn.execute("SELECT status, COUNT(*) FROM cost_events GROUP BY status"))
        servers = conn.execute("SELECT COUNT(*) FROM server_config").fetchone()[0]
        if count != 50 or spans != 52 or bounds != (START, END) or servers != 4:
            raise AssertionError((count, spans, bounds, servers))
        # Hash logical data, not SQLite file header/timing or random physical pages.
        rows = [conn.execute(f"SELECT * FROM {table} ORDER BY 1").fetchall()
                for table in ("cost_events", "spans", "pricing_models", "server_config")]
        fixture_hash = hashlib.sha256(json.dumps(rows, separators=(",", ":")).encode()).hexdigest()
    return {"cost_events": count, "spans": spans, "servers": servers,
            "status_counts": statuses, "from": START, "to": END,
            "detail_id": DETAIL_ID, "fixture_sha256": fixture_hash}


def capture_pages(base, label, output):
    evidence = {}
    with sync_playwright() as playwright:
        launch = {"headless": True, "args": ["--no-sandbox", "--disable-dev-shm-usage"]}
        if os.environ.get("CHROMIUM_EXECUTABLE"):
            launch["executable_path"] = os.environ["CHROMIUM_EXECUTABLE"]
        browser = playwright.chromium.launch(**launch)
        context = browser.new_context(viewport={"width": 1440, "height": 900},
                                      device_scale_factor=1, color_scheme="dark",
                                      timezone_id="UTC", locale="en-US")
        try:
            for name, path in PAGES.items():
                page = context.new_page()
                errors, external = [], []
                page.on("pageerror", lambda error: errors.append(str(error)))
                page.on("console", lambda message: errors.append(message.text)
                        if message.type == "error" else None)
                origin = urlparse(base).netloc

                def route_request(route):
                    parsed = urlparse(route.request.url)
                    if parsed.netloc == origin or parsed.scheme in {"data", "about"}:
                        route.continue_()
                    else:
                        external.append(route.request.url)
                        route.abort()

                page.route("**/*", route_request)
                response = page.goto(base + path, wait_until="networkidle", timeout=30_000)
                if response is None or response.status != 200:
                    raise AssertionError(f"{name}: HTTP {response.status if response else 'missing'}")
                csp = response.headers.get("content-security-policy", "")
                if "default-src 'none'" not in csp or "frame-ancestors 'none'" not in csp:
                    raise AssertionError(f"{name}: missing restrictive CSP: {csp}")
                page.evaluate("document.fonts.ready")
                heading = page.locator("h1").first.inner_text()
                if EXPECTED[name].lower() not in heading.lower():
                    raise AssertionError(f"{name}: unexpected h1 {heading}")
                if name == "call-detail" and DETAIL_ID not in page.locator("body").inner_text():
                    raise AssertionError("missing selected fixture detail ID")
                if page.locator("script").count():
                    raise AssertionError(f"{name}: unexpected script elements")
                if external or errors:
                    raise AssertionError(f"{name}: external requests={external}; console errors={errors}")
                filename = f"{label}-{name}.png"
                page.screenshot(path=output / filename, full_page=False, animations="disabled")
                charts = page.locator("svg.chart").evaluate_all("""elements => elements.map(svg => {
                    const directRects = Array.from(svg.querySelectorAll(":scope > rect"));
                    const visibleRects = directRects.filter(rect => {
                        const geometry = rect.getBoundingClientRect();
                        const style = getComputedStyle(rect);
                        return geometry.width > 0 && geometry.height > 0 &&
                            style.display !== "none" && style.visibility === "visible" &&
                            style.fill !== "none" && Number(style.fillOpacity) > 0;
                    });
                    const geometry = visibleRects.map(rect => rect.getBoundingClientRect());
                    const svgBox = svg.getBoundingClientRect();
                    return {
                        role: svg.getAttribute("role"),
                        title: svg.querySelector("title")?.textContent ?? null,
                        description: svg.querySelector("desc")?.textContent ?? null,
                        aria_label: svg.getAttribute("aria-label"),
                        aria_labelledby: svg.getAttribute("aria-labelledby"),
                        aria_describedby: svg.getAttribute("aria-describedby"),
                        rect_count: svg.querySelectorAll("rect").length,
                        direct_rect_count: directRects.length,
                        visible_rect_count: visibleRects.length,
                        min_rect_height: geometry.length ? Math.min(...geometry.map(box => box.height)) : null,
                        max_rect_height: geometry.length ? Math.max(...geometry.map(box => box.height)) : null,
                        bottom: svgBox.bottom,
                        path_count: svg.querySelectorAll("path").length,
                        view_box: svg.getAttribute("viewBox"),
                    };
                })""")
                if label == "after" and name == "summary":
                    if len(charts) != 2 or any(
                        chart["role"] != "img" or not chart["title"] or not chart["description"]
                        or chart["direct_rect_count"] != 50 or chart["visible_rect_count"] != 50
                        or chart["min_rect_height"] <= 0 for chart in charts
                    ):
                        raise AssertionError(f"summary chart visibility or structure failed: {charts}")
                mobile = None
                if label == "after":
                    page.set_viewport_size({"width": 390, "height": 844})
                    page.evaluate("document.fonts.ready")
                    mobile = page.evaluate("""() => ({
                        viewport_width: innerWidth,
                        document_width: document.documentElement.scrollWidth,
                        charts: Array.from(document.querySelectorAll("svg.chart"), svg => ({
                            width: Math.round(svg.getBoundingClientRect().width),
                            parent_width: Math.round(svg.parentElement.getBoundingClientRect().width),
                        })),
                    })""")
                    if mobile["document_width"] > mobile["viewport_width"]:
                        print(f"WARNING: {name}: mobile document overflow: {mobile}")
                if external or errors:
                    raise AssertionError(f"{name}: external requests={external}; console errors={errors}")
                evidence[name] = {"path": path, "http_status": response.status, "heading": heading,
                                  "content_security_policy": csp, "console_errors": errors,
                                  "external_requests": external, "filename": filename,
                                  "charts": charts, "mobile": mobile}
                print(f"{label}/{name}: HTTP 200, CSP intact, no console errors/external requests")
                page.close()
        finally:
            context.close()
            browser.close()
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--label", choices=["before", "after"], required=True)
    parser.add_argument("--output-dir", type=Path, default=Path(__file__).resolve().parent)
    args = parser.parse_args()
    args.binary = args.binary.resolve()
    args.output_dir = args.output_dir.resolve()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="mcp-lens-screenshots-") as directory:
        work = Path(directory)
        db = work / "fixture.db"
        listen_port = port()
        config = configure(work, db, listen_port)
        base = f"http://127.0.0.1:{listen_port}"
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(("MCP_LENS_", "OTEL_", "RUST_LOG"))}
        with (work / "gateway.log").open("wb") as handle:
            child = subprocess.Popen([str(args.binary), "--config", str(config)],
                                     cwd=work, env=env, stdout=handle, stderr=subprocess.STDOUT)
            try:
                wait_ready(base, child)
                fixture = seed(db)
                pages = capture_pages(base, args.label, args.output_dir)
            finally:
                if child.poll() is None:
                    child.send_signal(signal.SIGTERM)
                try:
                    child.wait(timeout=40)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                if child.returncode != 0:
                    raise RuntimeError(f"gateway shutdown code {child.returncode}")
        evidence = {"label": args.label, "fixture": fixture, "pages": pages,
                    "viewport": [1440, 900],
                    "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                    "gateway_exit": child.returncode}
        (args.output_dir / f"{args.label}-evidence.json").write_text(
            json.dumps(evidence, indent=2) + "\n")
        print(json.dumps(evidence["fixture"], indent=2))


if __name__ == "__main__":
    sys.exit(main())
