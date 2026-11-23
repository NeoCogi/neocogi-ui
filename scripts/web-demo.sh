#!/usr/bin/env bash
set -euo pipefail

workspace_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
target="wasm32-unknown-unknown"
artifact_name="neocogi-demo-full"
template="examples/full/web/index.html"
site_name="web-demo"
profile="${NEOCOGI_WEB_PROFILE:-release}"
wasm_bindgen_version="0.2.127"
command="${1:-serve}"
port="${2:-8000}"

build() {
  cd "$workspace_root"
  if [[ "$profile" != release && "$profile" != debug ]]; then
    echo "NEOCOGI_WEB_PROFILE must be release or debug" >&2; exit 2
  fi
  local resolution target_dir package_id wasm_bindgen profile_args actual_version artifact
  resolution="$(python3 scripts/browser_cargo.py resolve "$artifact_name")"
  {
    IFS= read -r target_dir
    IFS= read -r package_id
    IFS= read -r wasm_bindgen
  } <<< "$resolution"
  site_dir="$target_dir/$site_name"
  # Build tooling must not require a developer's optional ripgrep installation. Match a whole
  # literal target line so an installed sibling target cannot suppress the required installation.
  if ! rustup target list --installed | grep -Fxq "$target"; then rustup target add "$target"; fi
  profile_args=()
  if [[ "$profile" == release ]]; then profile_args+=(--release); fi
  if [[ ! -x "$wasm_bindgen" ]] || ! actual_version="$("$wasm_bindgen" --version)" || [[ "$actual_version" != "wasm-bindgen $wasm_bindgen_version" ]]; then
    if [[ -n "${NEOCOGI_WASM_BINDGEN:-}" ]]; then
      echo "NEOCOGI_WASM_BINDGEN selects $wasm_bindgen; expected an installed wasm-bindgen $wasm_bindgen_version executable." >&2
      exit 1
    fi
    cargo install \
      --root "$target_dir/web-tools" \
      --version "$wasm_bindgen_version" \
      --locked \
      wasm-bindgen-cli
  fi
  mkdir -p -- "$target_dir"
  session_dir="$(mktemp -d -- "$target_dir/.$site_name-staging.XXXXXX")"
  trap 'rm -rf -- "$session_dir"' EXIT
  cargo build --locked \
    --manifest-path "$workspace_root/Cargo.toml" \
    -p "$artifact_name" \
    --bin "$artifact_name" \
    --target "$target" \
    "${profile_args[@]}" \
    --no-default-features \
    --features webgl \
    --message-format=json-render-diagnostics \
    -Zunstable-options --artifact-dir "$session_dir/export" > "$session_dir/build.json"

  # Cargo exported this invocation's final bytes before unlocking its shared cache.
  artifact="$(python3 scripts/browser_cargo.py artifact "$session_dir/build.json" "$package_id" bin --binary "$artifact_name")"
  mkdir -- "$session_dir/site"
  "$wasm_bindgen" \
    --target web \
    --no-typescript \
    --out-dir "$session_dir/site" \
    --out-name "$artifact_name" \
    "$session_dir/export/${artifact##*/}"
  install -m 0644 "$workspace_root/$template" "$session_dir/site/index.html"
  install -m 0644 "$workspace_root/crates/ui/LICENSE" "$session_dir/site/LICENSE"
  touch "$session_dir/site/.nojekyll"
  rm -rf -- "$site_dir"
  mv -- "$session_dir/site" "$site_dir"
  rm -rf -- "$session_dir"
  trap - EXIT

  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
    printf 'site_dir=%s\n' "$site_dir" >> "$GITHUB_OUTPUT"
  fi
  echo "$artifact_name web application built in $site_dir"
}

case "$command" in
  build)
    build
    ;;
  serve)
    build
    echo "Serving http://127.0.0.1:$port"
    python3 -m http.server "$port" --bind 127.0.0.1 --directory "$site_dir"
    ;;
  *)
    echo "usage: $0 [build|serve] [port]" >&2
    exit 2
    ;;
esac
