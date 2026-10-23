# 发版说明索引

各版本的完整发版说明按版本号存放在 [`changelog/`](./changelog/) 目录：

| 版本 | 说明 |
|---|---|
| v0.1.1 | [changelog/release_notes_v0.1.1.md](./changelog/release_notes_v0.1.1.md) |

## v0.1.1 摘要

首个独立版本：Windows Fluent 2 界面、列表排版优化（连续图片聚合为卡片网格、
连续文本聚合为行组）、修复开发环境内存泄漏、全新品牌标识与图标体系。

CI 在 tag push 时会读取 `changelog/release_notes_v<版本>.md` 作为 GitHub Release
正文；文件不存在则发布空说明。新增版本时请同时补一份该文件。
