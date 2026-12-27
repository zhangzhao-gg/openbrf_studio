# scripts/
> L2 | 父级 [项目规范](../AGENTS.md)

- `corpus.txt` 列出测试用的公开 MOD，固定到提交，写明许可证。
- `corpus.sh` 按清单下载到 `.local/corpus/`，只保留 BRF、DDS 和文本表。
- `models.txt` 列出测试用的公开骨骼模型，固定到提交，写明摘要和许可证。
- `models.sh` 按清单下载到 `.local/models/`，核对摘要。
- `check.sh` 合并前检查，本地与 CI 共用，可只运行 docs、library 或 desktop。
- `docs.py` 核对模块清单、文件头和相对链接。
- `package.sh` 生成当前系统的安装包，按应用内更新的规则校验路径、签名和版本。
- `release.sh` 核对官网签名清单和安装包，把同一份文件发布到 GitHub Release。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
