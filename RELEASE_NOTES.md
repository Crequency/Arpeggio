# 发版说明索引

各版本的完整发版说明按版本号存放在 [`changelog/`](./changelog/) 目录：

| 版本 | 说明 |
|---|---|
| v0.1.2 | [changelog/release_notes_v0.1.2.md](./changelog/release_notes_v0.1.2.md) |
| v0.1.1 | [changelog/release_notes_v0.1.1.md](./changelog/release_notes_v0.1.1.md) |

## v0.1.2 摘要

去上游化与品牌重制：抹除全部上游品牌引用与依赖、重绘标识与全套图标（含 16/32px 简化版）、
开发实例与生产实例共存隔离、版本号三处自检；安装目录随公司名变化，数据目录不变。

## v0.1.1 摘要

首个独立版本：Windows Fluent 2 界面、列表排版优化（连续图片聚合为卡片网格、
连续文本聚合为行组）、修复开发环境内存泄漏。

CI 在 tag push 时会读取 `changelog/release_notes_v<版本>.md` 作为 GitHub Release
正文；文件不存在则发布空说明。新增版本时请同时补一份该文件。
