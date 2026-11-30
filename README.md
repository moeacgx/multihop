# 多跳跳转

这个仓库已有核心骨架、两个插件（监测插件（拨测）和 Cloudflare 插件）、存储层（SQLite）、跳转引擎、页面层、管理后台和 HTTP 服务。主程序启动后，带 Host 的请求会走完入口、中转、出口到目标链接的整条链路，两个插件的定时任务一直在跑，每一轮读当前配置（后台设置优先，其次环境变量），缺配置或被停用就跳过这一轮。Cloudflare 插件已接入 Cloudflare API：zone、被代理的 `@` 和 `*` 记录、灵活（flexible）SSL 模式和边缘证书（源站不需要证书，Cloudflare 用 HTTP 的 80 端口回源，所以服务器的 80 端口要转到本程序），添加和删除（含批量）经核心完成。配置项见 `docs/plugins/cloudflare.md` 和 `docs/plugins/monitor.md`，在后台「插件管理」里改，保存后不用重启。

## 文档索引

- [AGENTS.md](AGENTS.md)：改动规则，以及核心和插件的边界
- [docs/architecture.md](docs/architecture.md)：服务器形态、核心、三个域名池、三个全局开关、插件宿主
- [docs/spec.md](docs/spec.md)：入口、中转、出口、页面开关、调度、网址和分类
- [docs/plugins/monitor.md](docs/plugins/monitor.md)：域名监测插件
- [docs/plugins/cloudflare.md](docs/plugins/cloudflare.md)：Cloudflare 插件
