#!/usr/bin/env bash
# [INPUT]: 要检查的部分，docs、library、desktop，省略时依次全部执行
# [OUTPUT]: 文档清单、格式、静态检查与测试的结果
# [POS]: 本地与 CI 共用的合并前检查
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
set -euo pipefail
cd "$(dirname "$0")/.."

docs() {
  python3 scripts/docs.py
}

# 命令行与解析库，不含窗口
library() {
  cargo fmt --check
  cargo clippy --locked --all-targets --no-default-features --features render -- -D warnings
  cargo test --locked --no-default-features --features render
}

desktop() {
  cargo clippy --locked --all-targets -- -D warnings
  # 测试依赖会打开额外的功能，安装包没有它们，单独检查一次
  cargo clippy --locked -- -D warnings
  cargo test --locked --lib --bins --test window
}

for part in "${@:-docs library desktop}"; do
  for name in $part; do "$name"; done
done
