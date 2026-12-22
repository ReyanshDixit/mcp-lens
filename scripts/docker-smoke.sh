#!/usr/bin/env bash
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo 'usage: docker-smoke.sh IMAGE [PLATFORM]' >&2
    exit 2
fi
image=$1
platform_args=()
if [[ $# == 2 ]]; then
    platform_args=(--platform "$2")
fi
suffix="$$-$RANDOM"
network="mcp-lens-smoke-$suffix"
mock="mcp-fixture-$suffix"
gateway="mcp-lens-gateway-$suffix"
cleanup() {
    docker logs "$gateway" 2>/dev/null || true
    docker rm -f "$gateway" "$mock" >/dev/null 2>&1 || true
    docker network rm "$network" >/dev/null 2>&1 || true
}
trap cleanup EXIT
size=$(docker image inspect "${platform_args[@]}" --format '{{.Size}}' "$image")
[[ "$size" =~ ^[0-9]+$ && "$size" -lt 100000000 ]]
echo "Image size: $size bytes (<100 MB)"
[[ "$(docker image inspect "${platform_args[@]}" --format '{{.Config.User}}' "$image")" == '65532:65532' ]]
docker network create "$network" >/dev/null
docker run -d --name "$mock" --network "$network" \
    -v "$(cd "$(dirname "$0")" && pwd)/mock-mcp-http.py:/fixture.py:ro" \
    python:3.13-slim python /fixture.py >/dev/null
for attempt in $(seq 1 30); do
    if docker exec "$mock" python -c 'import socket; socket.create_connection(("127.0.0.1", 9000), timeout=1).close()'; then
        break
    fi
    sleep 1
done
docker exec "$mock" python -c 'import socket; socket.create_connection(("127.0.0.1", 9000), timeout=1).close()'
docker run -d --pull=never "${platform_args[@]}" --name "$gateway" --network "$network" -p 127.0.0.1::8080 \
    -e "MCP_LENS_DOWNSTREAM_HTTP=http://$mock:9000/mcp" \
    "$image" >/dev/null
port=$(docker port "$gateway" 8080/tcp | sed -n 's/^127\.0\.0\.1://p')
[[ "$port" =~ ^[0-9]+$ ]]
url=http://127.0.0.1:$port
for attempt in $(seq 1 90); do
    if curl --max-time 2 -fsS -H 'Host: localhost:8080' "$url/healthz" >/dev/null &&
       curl --max-time 2 -fsS -H 'Host: localhost:8080' "$url/readyz" |
       python3 -c 'import sys,json; d=json.load(sys.stdin); assert d["status"] == "ready" and any(s["status"]=="up" and s["enabled"] for s in d["servers"])'; then
        docker exec "$gateway" /usr/local/bin/mcp-lens-gateway healthcheck
        echo '/healthz, /readyz (downstream up), and binary healthcheck: PASS'
        exit 0
    fi
    [[ "$(docker inspect --format '{{.State.Running}}' "$gateway")" == true ]]
    sleep 1
done
echo 'Container did not become ready' >&2
exit 1
