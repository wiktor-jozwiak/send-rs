#!/usr/bin/env bash
# Run from the repository root. Requires Linux cgroup v2, Docker, Node, Playwright, Python + psutil.
set -euo pipefail
out=$(realpath -m "${1:-perf-results}")
mkdir -p "$out"
export OUT="$out" RUN="sendperf-$$" PORT="${BENCH_PORT:-18458}"
image=${SEND_IMAGE:-send-rs-send}
docker network create "$RUN" >/dev/null
cleanup() {
  docker rm -f "$RUN-app" "$RUN-db" >/dev/null 2>&1 || true
  docker network rm "$RUN" >/dev/null
}
trap cleanup EXIT
docker run -d --rm --network "$RUN" --name "$RUN-db" valkey/valkey:8-alpine valkey-server --appendonly yes --maxmemory-policy noeviction >/dev/null
until docker exec "$RUN-db" valkey-cli ping | grep -q PONG; do sleep .1; done
start=$(date +%s%N)
docker run -d --rm --network "$RUN" --name "$RUN-app" -p "127.0.0.1:$PORT:1443" \
  -e BASE_URL="http://127.0.0.1:$PORT" -e VALKEY_URL="redis://$RUN-db:6379/" -e FILE_DIR=/app/data \
  --mount type=volume,destination=/app/data "$image" >/dev/null
for i in {1..100}; do curl -fs "http://127.0.0.1:$PORT/__heartbeat__" >/dev/null && break; sleep .05; done
curl -fs "http://127.0.0.1:$PORT/config" >"$out/config.json"
echo $((($(date +%s%N)-start)/1000000)) > "$out/start-ms"
docker inspect --format '{{.Name}} {{.State.Pid}} {{.Image}}' "$RUN-app" "$RUN-db" >"$out/pids"
docker image inspect "$image" valkey/valkey:8-alpine --format '{{.Id}} {{.Size}}' >"$out/images"
docker exec "$RUN-app" sh -c 'wc -c /usr/local/bin/send-server static/pkg/*; du -sb static public assets' >"$out/files"
node tests/perf/run.mjs
docker exec "$RUN-app" du -sb /app/data >"$out/end-state"
docker exec "$RUN-db" valkey-cli info memory |grep -E '^used_memory(_peak)?:' >>"$out/end-state"
docker exec "$RUN-db" du -sk /data >>"$out/end-state"
