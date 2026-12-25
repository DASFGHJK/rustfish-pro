#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "=========================================="
echo "  锈鱼引擎 · RustFish Pro (macOS 启动器)"
echo "=========================================="

if ! ./run.sh "$@"; then
  echo ""
  echo "[RustFish Pro] 启动失败，请查看上方日志。按任意键关闭窗口..."
  read -r -n 1 _ || true
  exit 1
fi
