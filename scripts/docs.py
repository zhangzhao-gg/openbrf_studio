# [INPUT]: git 跟踪的文件
# [OUTPUT]: 漏写或过时的模块清单、缺少的文件头和失效的相对链接
# [POS]: 文档与代码保持一致的检查
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parent.parent
listed = subprocess.run(
    ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
    cwd=root,
    capture_output=True,
    encoding="utf-8",
    check=True,
).stdout
files = [p for p in map(pathlib.PurePosixPath, listed.splitlines()) if (root / p).is_file()]
names = {p.name for p in files}
problems = []


def text(path):
    return (root / path).read_text(encoding="utf-8")


# 每个模块说明列出同目录的全部文件，不提已经删除的文件
sources = r"[\w-]+\.(?:rs|sh|py|wgsl|yml|manifest)"
for guide in (p for p in files if p.name == "AGENTS.md"):
    body = text(guide)
    for file in files:
        if file.parent == guide.parent and file.name != "AGENTS.md" and file.name not in body:
            problems.append(f"{guide} 没有写 {file.name}")
    for name in sorted(set(re.findall(rf"`({sources})`", body)) - names):
        problems.append(f"{guide} 提到不存在的 {name}")

for file in files:
    if file.suffix in {".rs", ".sh", ".py"} and "[INPUT]" not in text(file)[:800]:
        problems.append(f"{file} 缺少文件头")
    if file.suffix != ".md":
        continue
    for link in re.findall(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", text(file)):
        if not re.match(r"[a-z]+:", link) and not (root / file.parent / link).exists():
            problems.append(f"{file} 的链接失效 {link}")

print("\n".join(problems) or f"{len(files)} 个文件的说明与链接一致")
sys.exit(bool(problems))
