# 多跳跳转

这个仓库已有核心骨架、两个空插件、存储层（SQLite）、跳转引擎和页面层，但后台、拨测、Cloudflare API 还没有。

## 文档索引

- [AGENTS.md](AGENTS.md)：改动规则，以及核心和插件的边界
- [docs/architecture.md](docs/architecture.md)：服务器形态、核心、三个域名池、三个全局开关、插件宿主
- [docs/spec.md](docs/spec.md)：入口、中转、出口、页面开关、调度、网址和分类
- [docs/plugins/monitor.md](docs/plugins/monitor.md)：域名监测插件
- [docs/plugins/cloudflare.md](docs/plugins/cloudflare.md)：Cloudflare 插件
