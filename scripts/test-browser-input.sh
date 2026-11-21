#!/usr/bin/env bash
# Exercise a library fixture or the actual staged web application in Chromium.
set -euo pipefail
workspace_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$workspace_root"
suite="${1:-input}"
case "$suite" in
  input) package="neocogi-ui-platform-tests"; fixture="tests/platform/browser-input.html" ;;
  full) package="neocogi-demo-full"; fixture="examples/full/tests/browser-full.html" ;;
  site)
    if [[ $# != 2 ]]; then echo "usage: $0 site <staged-site>" >&2; exit 2; fi
    staged_site="$(cd -- "$2" && pwd)"
    ;;
  *) echo "usage: $0 [input|full|site <staged-site>]" >&2; exit 2 ;;
esac
# Build diagnostics and the readiness signal belong to this invocation, even when
# another suite uses the same target directory or port.
session_dir="$(mktemp -d)"
build_log="$session_dir/build.json"
ready_file="$session_dir/server-ready"
server_pid=""
# Reap our child before removing its private publication directory. A failed bind
# must never cause cleanup to signal the unrelated process that owns the port.
cleanup() {
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$session_dir"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
port="${NEOCOGI_BROWSER_TEST_PORT:-8118}"
browser="${CHROME_BIN:-}"
if [[ -z "$browser" ]]; then
  for candidate in google-chrome chromium chromium-browser; do
    if command -v "$candidate" >/dev/null; then browser="$candidate"; break; fi
  done
fi
if [[ -z "$browser" ]]; then echo "Set CHROME_BIN to a Chromium-compatible browser." >&2; exit 1; fi

if [[ "$suite" == site ]]; then
  # A caller can stage under any name, including the old report basename.
  # A private sibling keeps diagnostics out of the tested subtree.
  report_dir="$(mktemp -d -- "$(dirname -- "$staged_site")/browser-site-tests.XXXXXX")"
  site_dir="$session_dir/site"
  mkdir -p -- "$site_dir"
  # Serve the published subtree unchanged. Faults remove assets only from private copies.
  ln -s -- "$staged_site" "$site_dir/app"
  for fault in missing-js missing-wasm; do
    mkdir -- "$site_dir/$fault"
    cp -R -- "$staged_site/." "$site_dir/$fault/"
  done
  rm -- "$site_dir/missing-js/neocogi-demo-full.js" "$site_dir/missing-wasm/neocogi-demo-full_bg.wasm"
  cp -- examples/full/tests/browser-site.html "$site_dir/index.html"
else
  resolution="$(python3 scripts/browser_cargo.py resolve "$package")"
  {
    IFS= read -r target_dir
    IFS= read -r package_id
    IFS= read -r wasm_bindgen
  } <<< "$resolution"
  if [[ ! -x "$wasm_bindgen" ]]; then
    echo "Matching wasm-bindgen CLI not found at $wasm_bindgen. Run ./scripts/web-demo.sh build first to install it." >&2
    exit 1
  fi
  site_dir="$target_dir/browser-$suite-tests"
  report_dir="$site_dir"
  # Keep artifact selection machine-readable while rendering errors to stderr.
  cargo test --locked -p "$package" --lib --no-run --no-default-features --features webgl \
    --target wasm32-unknown-unknown --message-format=json-render-diagnostics > "$build_log"
  artifact="$(python3 scripts/browser_cargo.py artifact "$build_log" "$package_id" lib)"
  mkdir -p -- "$site_dir"
  "$wasm_bindgen" --target web --out-dir "$site_dir" --out-name input-test "$artifact"
  cp -- "$fixture" "$site_dir/index.html"
fi
python3 - "$site_dir" "$port" "$ready_file" > "$report_dir/server.log" 2>&1 <<'PY' &
import http.server
from pathlib import Path
import sys
import threading

site, port, ready = sys.argv[1:]
# Hold window.load until the asynchronous fixture reports a terminal result. Dumping
# the DOM with virtual time can exhaust its budget before real RAF/GPU work retires.
# A pending image delays load without blocking modules, timers or animation callbacks.
index = Path(site) / 'index.html'
with index.open('a') as page:
    page.write('''
<img hidden src="/__neocogi_wait" alt="">
<script>
(() => {
  const result = document.getElementById('result');
  const observer = new MutationObserver(complete);
  function complete() {
    if (!/^(PASS|FAIL)/.test(result.textContent)) return;
    observer.disconnect();
    fetch('/__neocogi_done', {method: 'POST'});
  }
  observer.observe(result, {childList: true, characterData: true, subtree: true});
  complete();
})();
</script>
''')
completed = threading.Event()

class Handler(http.server.SimpleHTTPRequestHandler):
    """Serve the selected fixture and own its bounded asynchronous load barrier."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=site, **kwargs)

    def do_GET(self):
        if self.path != '/__neocogi_wait':
            return super().do_GET()
        # Timeout releases load too: an unfinished fixture then dumps RUNNING and fails.
        completed.wait(timeout=30)
        self.send_response(204)
        self.end_headers()

    def do_POST(self):
        if self.path != '/__neocogi_done':
            return self.send_error(404)
        completed.set()
        self.send_response(204)
        self.end_headers()

# Construction owns bind/listen. Only this child can publish readiness, after it
# has acquired the selected endpoint; another server's response is not evidence.
with http.server.ThreadingHTTPServer(('127.0.0.1', int(port)), Handler) as server:
    Path(ready).write_text('ready\n')
    server.serve_forever()
PY
server_pid=$!
# Bound startup to ten seconds and retain the child's diagnostics on failure.
for ((attempt = 0; attempt < 100; attempt++)); do
  if [[ -f "$ready_file" ]] || ! kill -0 "$server_pid" 2>/dev/null; then break; fi
  sleep 0.1
done
if [[ ! -f "$ready_file" ]] || ! kill -0 "$server_pid" 2>/dev/null; then
  echo "Browser $suite server did not become ready on 127.0.0.1:$port." >&2
  cat "$report_dir/server.log" >&2
  exit 1
fi
# This isolated fixture serves only repository tests. Disabling the browser sandbox supports
# container CI runners; the browser process exits after dumping the completed DOM. Piping stdout
# also supports Snap Chromium, whose launcher does not preserve a regular-file output descriptor.
"$browser" --headless --no-sandbox --enable-unsafe-swiftshader --use-gl=angle --use-angle=swiftshader --timeout=35000 \
  --force-device-scale-factor="${NEOCOGI_BROWSER_SCALE:-1}" --dump-dom "http://127.0.0.1:$port" | cat > "$report_dir/result.html"
# Like the package builder, the browser runner depends only on standard shell text utilities.
if ! grep -Fq '<pre id="result">PASS</pre>' "$report_dir/result.html"; then
  cat "$report_dir/result.html" >&2
  exit 1
fi
echo "Browser $suite regression passed. Reports: $report_dir"
