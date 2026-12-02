# 多跳跳转

这个仓库已有核心骨架、两个插件（监测插件（拨测）和 Cloudflare 插件）、存储层（SQLite）、跳转引擎、页面层、管理后台和 HTTP 服务。主程序启动后，带 Host 的请求会走完入口、中转、出口到目标链接的整条链路，两个插件的定时任务一直在跑，每一轮读当前配置（后台设置优先，其次环境变量），缺配置或被停用就跳过这一轮。Cloudflare 插件已接入 Cloudflare API：zone、被代理的 `@` 和 `*` 记录、灵活（flexible）SSL 模式和边缘证书（源站不需要证书，Cloudflare 用 HTTP 的 80 端口回源，所以服务器的 80 端口要转到本程序），添加和删除（含批量）经核心完成。配置项见 `docs/plugins/cloudflare.md` 和 `docs/plugins/monitor.md`，在后台「插件管理」里改，保存后不用重启。

## 版本和命令行

当前版本 1.0.0。版本号只写在 `Cargo.toml` 的 `version` 里，程序里的版本号都从它读。

```text
multihop                    启动服务（默认）
multihop update [选项]      从 GitHub Releases 检查并更新到最新版本
multihop mcp [选项]         启动 MCP 服务（stdio），让 AI 助手通过 /api/v1 管理网址
multihop --version          打印 multihop 1.0.0（也可用 -V 或 version）
multihop --help             中文帮助（也可用 -h 或 help）
```

后台每个页面的页头右上角，挨着「当前账号」，显示当前版本号和「检查更新」。

## 发版流程

发版全自动，人只做三步：

1. 改 `Cargo.toml` 里的 `version`（比如 `1.0.1`），提 PR 合并到 `main`。
2. 在 `main` 上打标签并推送：`git tag v1.0.1 && git push origin v1.0.1`。标签必须和 `Cargo.toml` 的版本一致（`v` 加版本号），不一致工作流会报错停下。
3. `.github/workflows/release.yml` 自动构建并发布 Release：编译 Linux x86_64，打包成固定名字的安装包，生成 `SHA256SUMS`，发布到 GitHub Release，说明是中文，写明这个版本的改动、两种升级方式和配置注意事项。

也可以在 GitHub 的 Actions 页面手动运行 Release 工作流，填一个已经存在的标签，用来重新发布。

Release 里只发布 Linux 的包，文件名固定（内置更新按这些名字找，不要改）：

| 文件 | 内容 |
| --- | --- |
| `multihop-linux-x86_64.tar.gz` | `multihop`（目标 `x86_64-unknown-linux-gnu`） |
| `SHA256SUMS` | 上面这个文件的 SHA-256 |

## 怎么升级

**方式一：手动下载替换。** 停掉服务，下载安装包，用里面的 `multihop` 替换原来的程序，再启动。数据库文件不用动。Windows 没有发布安装包，请自行编译（`cargo build --release`）后替换 `multihop.exe`。

**方式二：用内置更新（Linux）。** 两个入口，做的是同一件事：访问 GitHub Releases 的最新版本，下载安装包和 `SHA256SUMS`，校验 SHA-256，通过才替换程序。校验不通过、下载失败、替换失败都会中止，原来的程序不受影响。

- 后台：页头右上角版本号旁的「检查更新」。已是最新版本会提示「已是最新版本 v1.0.0」；有新版本会弹出页内确认框，写明当前版本、新版本、发布时间和更新说明摘要，点「立即更新」，程序下载、校验、替换后自己重启，页面会提示「正在重启，几秒后自动刷新」并在服务恢复后自动刷新；点「稍后」就关掉。
  后台还会自动检查：每次打开后台页面时看一下上次检查的时间（浏览器 localStorage 的 `multihop:last-update-check`），满 24 小时才查一次，不轮询；有新版本才弹出上面的确认框，没有新版本、没有 Release 或出错都不打扰。手动点「检查更新」不受这个限制，任何时候都真的去查，查完刷新时间。
- 命令行：

  ```text
  multihop update --check     只检查有没有新版本，不下载
  multihop update             有新版本就问一句，确认后下载、校验、替换
  multihop update --yes       不询问，直接更新
  multihop update --force     版本相同时也重新安装一次
  ```

  命令行更新只替换程序文件，不会重启服务：替换完成后请自己重启服务，新版本才生效。仓库还没有 Release、或者没有网络时，命令会用中文说明情况，不会崩溃。

替换方式：

- Linux：新程序先写成同目录下的 `.new` 文件、设成可执行，原程序复制成 `.old`，再用原子 rename 把新程序覆盖到原位置，然后重新启动。
- Windows：检查新版本照常可用，但不发布 Windows 安装包，所以不能自动更新，后台会提示「当前是 Windows，自动更新只支持 Linux，请手动下载替换」，不显示「立即更新」。代码里仍保留 Windows 的替换逻辑（正在运行的 exe 不能覆盖但可以改名：当前程序改名为 `multihop.exe.old`、新程序写到原位置、第二步失败就把 `.old` 改回去），暂时没有对应的安装包用到它。

旧程序保留为 `.old` 文件，作为退路；下次更新时会先删除它。

服务启动时不会联网检查更新。程序只在这三种情况访问 GitHub：后台页面每天自动检查一次、你点「检查更新」、你运行 `multihop update`。请求里只带一个固定的 User-Agent（`multihop-updater/版本号`）。其他平台（非 Linux x86_64 glibc）会提示「暂不支持在当前平台自动更新，请手动下载」。

环境变量 `MULTIHOP_UPDATE_DISABLE=1`（或 `true`）关闭内置更新：`multihop update` 直接报「内置更新已被禁用」，后台不显示「检查更新」，也不会自动检查，两个更新接口一律拒绝；版本号仍然显示。

## API 与 MCP

后台每个网址有一个编号（短链列表的「编号」列，编辑页标题里的「编号 #id」），对外 API 和 MCP 都用它指这一条网址。

**创建密钥。** 登录后台，打开菜单「接口与 MCP」，点「创建密钥」，填名称（一个程序一把，出问题时可以单独禁用或删除）。密钥以 `mh_` 开头，只在创建后显示一次，请当场复制保存；库里只存哈希，丢了只能删除后重建。

**调用 API。** 接口在后台同一个地址的 `/api/v1` 下，只认密钥（`Authorization: Bearer <密钥>` 或 `X-API-Key`），不认后台登录：

```text
GET    /api/v1/urls                  列表
POST   /api/v1/urls                  新增（name、link、entry_domain 必填）
GET    /api/v1/urls/{id}             查询
PATCH  /api/v1/urls/{id}             局部修改
DELETE /api/v1/urls/{id}             删除
POST   /api/v1/urls/{id}/rotate      换目标链接，body 是 {"link": "..."}，编号和短码不变，返回 previous_link
GET    /api/v1/urls/{id}/stats       最近几天的访问，?days=7（1 到 366）
GET    /api/v1/domains               域名池
```

```text
curl -H "Authorization: Bearer mh_你的密钥" http://127.0.0.1:3000/api/v1/urls
curl -X POST -H "Authorization: Bearer mh_你的密钥" -H "Content-Type: application/json" \
  -d '{"link":"https://example.com/b"}' http://127.0.0.1:3000/api/v1/urls/12/rotate
```

出错时统一返回 `{"error":{"code":"...","message":"..."}}`：401 `unauthorized`、404 `not_found`、422 `invalid`、400 `bad_json`。校验规则和后台表单是同一套。

**接入 MCP。** `multihop mcp` 是一个 stdio 的 MCP 服务，在运行 AI 助手的那台电脑上启动，工具都通过上面的接口执行：

```json
{
  "mcpServers": {
    "multihop": {
      "command": "multihop",
      "args": ["mcp", "--url", "http://127.0.0.1:3000", "--token", "mh_你的密钥"]
    }
  }
}
```

`--url` 和 `--token` 也可以改用环境变量 `MULTIHOP_API_URL`、`MULTIHOP_API_TOKEN`。工具有 `list_urls`、`get_url`、`create_url`、`update_url`、`rotate_url`、`delete_url`、`get_url_stats`、`list_domains`。标准输出只写协议，日志在标准错误。

## 文档索引

- [AGENTS.md](AGENTS.md)：改动规则，以及核心和插件的边界
- [docs/architecture.md](docs/architecture.md)：服务器形态、核心、三个域名池、三个全局开关、插件宿主
- [docs/spec.md](docs/spec.md)：入口、中转、出口、页面开关、调度、网址和分类
- [docs/plugins/monitor.md](docs/plugins/monitor.md)：域名监测插件
- [docs/plugins/cloudflare.md](docs/plugins/cloudflare.md)：Cloudflare 插件
