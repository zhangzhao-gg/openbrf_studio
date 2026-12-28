#!/usr/bin/env bash
# [INPUT]: scripts/models.txt 中的固定提交和文件摘要，可选的文件名
# [OUTPUT]: .local/models/ 下带骨骼动画的公开模型
# [POS]: 外来骨架导入测试的数据来源
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
#
# 用法 scripts/models.sh [文件名…]，不带参数时下载全部（约 53 MB）。
set -euo pipefail
cd "$(dirname "$0")/.."
root=${MODELS_DIR:-.local/models}
mkdir -p "$root"
while IFS=$'\t' read -r name repo commit path digest license; do
  [[ -z "$name" || "$name" == \#* ]] && continue
  if (($#)) && [[ " $* " != *" $name "* ]]; then continue; fi
  if [[ -f "$root/$name" && "$(git hash-object "$root/$name")" == "$digest" ]]; then
    echo "${name} 已下载"
    continue
  fi
  curl -fsSL --retry 3 --connect-timeout 20 --max-time 300 \
    "https://raw.githubusercontent.com/$repo/$commit/$path" -o "$root/$name.part"
  if [[ "$(git hash-object "$root/$name.part")" != "$digest" ]]; then
    echo "$name 的内容和清单不一致" >&2
    exit 1
  fi
  mv "$root/$name.part" "$root/$name"
  echo "${name} 就绪（许可证 ${license}）"
done < scripts/models.txt
