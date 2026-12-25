#!/usr/bin/env bash
set -euo pipefail

IDX="${1:-1}"
if ! [[ "$IDX" =~ ^[1-8]$ ]]; then
  echo "用法: ./publish_kit/copy_next.sh <1-8>"
  exit 1
fi

KIT_DIR="$(cd "$(dirname "$0")" && pwd)"
PADDED=$(printf "%02d" "$IDX")
TXT_FILE="$KIT_DIR/post_${PADDED}.txt"
IMG_FILE=$(ls "$KIT_DIR/images/${PADDED}_"*.png | head -n 1)

pbcopy < "$TXT_FILE"
open -R "$IMG_FILE"

echo "=========================================="
echo "[已复制第 ${IDX}/8 套商品完整标题+详情文案到剪贴板]"
echo "对应高清主图已在访达选中: $IMG_FILE"
echo "下一步: 切到闲鱼发布页 Cmd+V 粘贴文案，拖入访达选中的图片即可发布！"
echo "=========================================="
