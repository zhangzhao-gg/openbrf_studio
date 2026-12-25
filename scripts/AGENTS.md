# scripts/
> L2 | 父级 [项目规范](../AGENTS.md)

- `corpus.txt` 列出测试用的公开 MOD，固定到提交，写明许可证。
- `corpus.sh` 按清单下载到 `.local/corpus/`，只保留 BRF、DDS 和文本表。
- `package.sh` 生成当前系统的安装包，按应用内更新的规则校验路径、签名和版本。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
