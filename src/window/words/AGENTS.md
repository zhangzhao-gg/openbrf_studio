# src/window/words/
> L2 | 父级 [窗口地图](../AGENTS.md)

- `zh.rs` 中文界面文字。
- `en.rs` 英文界面文字，数量为 1 时用单数。
- `library.rs` 把解析库的中文错误和提示换成当前语言的写法，命令行仍显示原文。
- `library.en.tsv` 解析库每条提示的英文，`{名称}` 处填入每次不同的内容。
- `library.zh.tsv` 中文界面里需要改写的几条，把命令行参数换成界面上的名称。

新增文字时先在 `../words.rs` 写字段，再在每种语言里各写一条。解析库新增提示时，在 `library.en.tsv` 补一行，测试会指出缺少的条目。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
