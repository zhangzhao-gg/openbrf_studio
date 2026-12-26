# .github/workflows/
> L2 | 父级 [GitHub 配置](../AGENTS.md)

- `check.yml` 在拉取请求和 main 上检查格式、静态分析、单元测试、真实语料和窗口操作，覆盖三个平台。仅在一次性 Linux 环境实测 apt 安装与依赖失败。
- `desktop.yml` 在 release 分支推送或手动触发时使用原生运行器打包，核对版本、签名、Skill 和迁移入口，输出三个系统的安装包与来源提交。工作流不连接官网服务器。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
