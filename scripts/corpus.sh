#!/usr/bin/env bash
# [INPUT]: scripts/corpus.txt 中的固定提交，可选的语料名称
# [OUTPUT]: .local/corpus/<名称>/ 下的真实 MOD，只含测试需要的文件
# [POS]: 真实语料测试与基准的数据来源
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
#
# 用法 scripts/corpus.sh [名称…]，不带参数时下载全部（约 4 GB）。
set -euo pipefail
cd "$(dirname "$0")/.."
root=${CORPUS_DIR:-.local/corpus}
mkdir -p "$root"
while IFS=$'\t' read -r name repo commit dir license; do
  [[ -z "$name" || "$name" == \#* ]] && continue
  if (($#)) && [[ " $* " != *" $name "* ]]; then continue; fi
  if [[ -f "$root/$name/.commit" && "$(<"$root/$name/.commit")" == "$commit" ]]; then
    echo "${name} 已是 ${commit:0:10}"
    continue
  fi
  target=$(mktemp -d "$root/.$name.XXXXXX")
  curl -fsSL --retry 3 --connect-timeout 20 --max-time 1500 \
    "https://codeload.github.com/$repo/tar.gz/$commit" -o "$target/archive.tar.gz"
  mkdir "$target/files"
  tar -xzf "$target/archive.tar.gz" -C "$target/files" --strip-components=1
  mkdir -p "$target/module"
  (
    cd "$target/files/$dir"
    find . -type f \( -iname '*.brf' -o -iname '*.dds' -o -iname '*.txt' -o -iname '*.csv' \
      -o -iname 'module.ini' -o -iname 'LICENSE*' \) -not -path './.git/*' -print0
  ) | while IFS= read -r -d '' file; do
    mkdir -p "$target/module/$(dirname "$file")"
    mv "$target/files/$dir/$file" "$target/module/$file"
  done
  echo "$commit" > "$target/module/.commit"
  if [[ -e "$root/$name" ]]; then
    echo "$root/$name 是另一个提交，请先移走再下载" >&2
    exit 1
  fi
  mv "$target/module" "$root/$name"
  # 只清理本次下载产生的临时目录
  find "$target" -depth -delete
  echo "${name} ${commit:0:10} 就绪（许可证 ${license}）"
done < scripts/corpus.txt
