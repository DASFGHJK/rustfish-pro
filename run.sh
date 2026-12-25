#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

export PATH="$HOME/.cargo/bin:$PATH"

if [[ -f ".env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source ".env"
  set +a
fi

# 解析目标监听端口并提前检测端口占用
TARGET_PORT="${XIANYU_PORT:-8765}"
ARGS=("$@")
for ((i = 0; i < ${#ARGS[@]}; i++)); do
  arg="${ARGS[$i]}"
  if [[ "$arg" == "--port" && $((i + 1)) -lt ${#ARGS[@]} ]]; then
    TARGET_PORT="${ARGS[$((i + 1))]}"
  elif [[ "$arg" == --port=* ]]; then
    TARGET_PORT="${arg#--port=}"
  fi
done

if command -v lsof >/dev/null 2>&1; then
  OCCUPIED="$(lsof -nP -iTCP:"$TARGET_PORT" -sTCP:LISTEN 2>/dev/null | tail -n +2 || true)"
  if [[ -n "$OCCUPIED" ]]; then
    echo "[RustFish Pro] 端口 $TARGET_PORT 已被占用，请先关闭占用进程或使用 --port 指定其他端口："
    echo "$OCCUPIED"
    echo "[RustFish Pro] 示例：./run.sh --port 8766"
    exit 1
  fi
fi

BIN="./target/release/rustfish_pro"
NEEDS_BUILD=0

if [[ ! -x "$BIN" ]]; then
  NEEDS_BUILD=1
elif [[ "Cargo.toml" -nt "$BIN" ]]; then
  NEEDS_BUILD=1
elif [[ -n "$(find src -type f \( -name '*.rs' -o -name '*.js' \) -newer "$BIN" 2>/dev/null | head -n 1)" ]]; then
  NEEDS_BUILD=1
fi

if [[ "$NEEDS_BUILD" -eq 1 ]]; then
  echo "[RustFish Pro] 正在编译 Release 原生二进制..."
  cargo build --release
fi

exec "$BIN" "$@"
