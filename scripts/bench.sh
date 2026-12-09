#!/usr/bin/env bash
set -euo pipefail

BIN=${BIN:-target/release/nonote}
V=${1:-/tmp/nonote-bench}
N=${2:-10000}
PORT=${PORT:-3034}
B=http://127.0.0.1:$PORT

rm -rf "$V"
mkdir -p "$V"
"$BIN" init "$V" --auth none --passphrase dev-only-pass >/dev/null

python3 - "$V" "$N" <<'PY'
import os, sys
root, n = sys.argv[1], int(sys.argv[2])
per = 100
for i in range(n):
    d = os.path.join(root, f"d{i // per:03d}")
    os.makedirs(d, exist_ok=True)
    body = (
        f"# Note {i}\n\n"
        f"speed test note {i}. common words: alpha beta gamma delta.\n\n"
        f"中文内容用于搜索测试，编号 {i}。\n"
    )
    if i == n - 1:
        body += "\nzebra-unique-token\n"
    with open(os.path.join(d, f"note-{i}.md"), "w", encoding="utf-8") as f:
        f.write(body)
print(f"generated {n} notes in {root}")
PY

start=$(date +%s%3N)
"$BIN" serve "$V" --port "$PORT" --host 127.0.0.1 >/tmp/nonote-bench.log 2>&1 &
pid=$!
ok=0
for _ in $(seq 1 600); do
  s=$(curl -s --max-time 1 "$B/api/status" || true)
  c=$(printf '%s' "$s" | python3 -c 'import sys,json;print(json.load(sys.stdin).get("notes",0))' 2>/dev/null || echo 0)
  if [ "${c:-0}" -ge "$N" ]; then ok=1; break; fi
  sleep 0.1
done
ready=$(date +%s%3N)
echo "startup_ready_ms=$((ready - start)) ready=$ok notes=$c"
echo "rss_kb=$(ps -o rss= -p "$pid" | tr -d ' ')"

python3 - "$PORT" "$N" <<'PY'
import http.client, statistics, sys, time

port, n = int(sys.argv[1]), int(sys.argv[2])

def bench(label, path, runs=40):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    vals = []
    for _ in range(runs):
        t = time.perf_counter()
        c.request("GET", path)
        r = c.getresponse()
        r.read()
        if r.status != 200:
            raise SystemExit(f"{label} HTTP {r.status}")
        vals.append((time.perf_counter() - t) * 1000)
    c.close()
    vals.sort()
    p95 = vals[min(len(vals) - 1, int(len(vals) * 0.95))]
    print(f"{label}: avg={statistics.mean(vals):.2f}ms p50={vals[len(vals)//2]:.2f}ms p95={p95:.2f}ms max={vals[-1]:.2f}ms")

bench("page_shell", "/")
bench("note_fetch", "/api/note?path=d000/note-0.md")
bench("search_unique", "/api/search?q=zebra-unique-token")
bench("search_common", "/api/search?q=speed")
bench("search_cjk", "/api/search?q=" + "%E4%B8%AD%E6%96%87%E5%86%85%E5%AE%B9")
PY

kill "$pid" 2>/dev/null || true
