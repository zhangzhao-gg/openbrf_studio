# .github/workflows/
> L2 | 父级 [GitHub 配置](../AGENTS.md)

- `check.yml` 在拉取请求和 main 上检查格式、静态分析、单元测试、真实语料和两套桌面窗口的编译，覆盖三个平台。
- `desktop.yml` 在 release 分支推送或手动触发时使用原生运行器，核对版本、Skill 和迁移入口，输出二进制、来源提交与 Linux 依赖。工作流不连接官网服务器。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
