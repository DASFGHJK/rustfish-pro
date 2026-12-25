<div align="center">

<img src="docs/screenshots/hero-banner.png" alt="锈鱼引擎 · RustFish Pro Banner" width="100%" />

# 锈鱼引擎 · RustFish Pro

**纯 Rust 原生多店铺聚合客服、内置独立沙箱小窗与全量本地 ERP 自动化桌面工作台**

**简体中文** &nbsp;|&nbsp; [English](./README_EN.md)

<p>
  <a href="https://github.com/DASFGHJK/rustfish-pro/actions/workflows/ci.yml">
    <img src="https://github.com/DASFGHJK/rustfish-pro/actions/workflows/ci.yml/badge.svg" alt="CI Status" />
  </a>
  <a href="https://github.com/DASFGHJK/rustfish-pro/releases">
    <img src="https://img.shields.io/github/v/release/DASFGHJK/rustfish-pro?color=f97316" alt="GitHub Release" />
  </a>
  <a href="https://github.com/DASFGHJK/rustfish-pro/stargazers">
    <img src="https://img.shields.io/github/stars/DASFGHJK/rustfish-pro?style=social" alt="GitHub Stars" />
  </a>
  <br />
  <img src="https://img.shields.io/badge/Rust-1.80%2B-dea584?logo=rust&logoColor=white" alt="Rust 1.80+" />
  <img src="https://img.shields.io/badge/Platform-macOS%20Apple%20Silicon%20%7C%20Intel-111827?logo=apple&logoColor=white" alt="Platform macOS" />
  <img src="https://img.shields.io/badge/Memory-~15MB%20RSS-10b981" alt="Memory ~15MB RSS" />
  <a href="./LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-3b82f6" alt="MIT License" />
  </a>
</p>

<p>
  <strong>15 MB 单二进制 + ~15 MB 常驻内存</strong> vs 传统 Electron 客户端 <strong>300~600 MB+ 内存膨胀</strong><br />
  零外部 Chrome · 真原生 macOS 多窗口 WKWebView 独立沙箱 · 内置 DeepSeek / Qwen / Ollama 大模型 · 全量 SQLite 本地 ERP
</p>

<p>
  <a href="#产品实机截图画廊">实机截图</a> &nbsp;·&nbsp;
  <a href="#核心对比为什么是纯-rust-原生工作台">性能对比</a> &nbsp;·&nbsp;
  <a href="#系统架构总览">系统架构</a> &nbsp;·&nbsp;
  <a href="#六大分组-22-项完整能力矩阵">功能矩阵</a> &nbsp;·&nbsp;
  <a href="#5-秒快速启动">5 秒启动</a> &nbsp;·&nbsp;
  <a href="#外部-api--key-远程调用">API 接入</a> &nbsp;·&nbsp;
  <a href="#路线图-roadmap">路线图</a>
</p>

</div>

---

**锈鱼引擎 · RustFish Pro** 是一套基于纯 Rust（**Axum + `tao` / `wry` + SQLite WAL + Tokio**）构建的 macOS 原生多闲鱼号聚合客服、内置独立小窗与全量 ERP 营销自动化工作台。

在一台 Mac 上即可统一管理多个闲鱼账号的 **应用内置原生 macOS WKWebView 独立小窗**（按 `account_id` 确定性派生 16 字节 RFC4122 沙箱标识，通过 `with_data_store_identifier([u8; 16])` 彻底隔离 Cookie、LocalStorage 与登录态，重启保留、防关联串号）与 **440x760 置顶紧凑迷你聊单浮窗 (`/?mini=1`)**；完整覆盖 6 大分组 22+ 项本地 ERP 后台能力，内置 **防合规校验定时/随机间隔上架队列**、**营销自动化与定时防合规校验擦亮中心**、**6 级真 LLM 大模型接待流水线** 与 **后台 API + Key 外部远程控制接口**，100% 本地数据主权，彻底告别重型 Electron、外部 Chrome 进程与云端 SaaS 订阅依赖。

---

## 产品实机截图画廊

> 所有界面均由零外部 CDN 的原生前端资源直出渲染，完整支持 **暗黑 / 浅色双主题无缝切换** 与 **紧凑迷你聊单模式**。

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/01-chat-workspace.png">
        <img src="docs/screenshots/01-chat-workspace.png" alt="三栏聚合客服工作台（暗黑主题）" width="100%" />
      </a>
      <br />
      <strong>01 · 三栏聚合客服工作台（暗黑主题）</strong><br />
      <sub>多店会话实时聚合、实盘消息双向收发、快捷话术联想、订单改价发货与 AI 辅助接待一屏完成。</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/02-accounts-matrix.png">
        <img src="docs/screenshots/02-accounts-matrix.png" alt="多店铺矩阵与内置独立沙箱小窗" width="100%" />
      </a>
      <br />
      <strong>02 · 多店铺矩阵与内置独立沙箱小窗</strong><br />
      <sub>每号绑定唯一 16B 原生 WKWebView 持久化沙箱，零外部 Chrome、独立代理隔离、IPC 一键同步登录态。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/03-products-autopublish.png">
        <img src="docs/screenshots/03-products-autopublish.png" alt="商品库与防合规校验定时/随机间隔上架队列" width="100%" />
      </a>
      <br />
      <strong>03 · 商品库与防合规校验定时/随机间隔上架队列</strong><br />
      <sub>支持真实商品同步、批量建品与可调最小/最大随机延迟间隔队列，暂停/恢复/单步触发可控执行。</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/04-marketing-polish.png">
        <img src="docs/screenshots/04-marketing-polish.png" alt="营销自动化与定时防合规校验擦亮中心" width="100%" />
      </a>
      <br />
      <strong>04 · 营销自动化与定时防合规校验擦亮中心</strong><br />
      <sub>后台 Tokio 定时巡检自动擦亮、批量提醒收货、求小红花好评、批量改价与闲鱼币抵扣全流水追踪。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/05-erp-cards-light.png">
        <img src="docs/screenshots/05-erp-cards-light.png" alt="全量 ERP 业务模块（浅色主题）" width="100%" />
      </a>
      <br />
      <strong>05 · 全量 ERP 业务模块（浅色主题）</strong><br />
      <sub>本地 SQLite 事务驱动：卡密仓库原子扣发、售后退款、跨店搬家、经营财务报表 CSV、分销与开放平台。</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/06-ai-open-api.png">
        <img src="docs/screenshots/06-ai-open-api.png" alt="AI 大模型（DeepSeek/Qwen/Ollama）与后台 API + Key 接入" width="100%" />
      </a>
      <br />
      <strong>06 · AI 大模型与后台 API + Key 接入</strong><br />
      <sub>无缝接入 DeepSeek / Qwen / OpenAI / 本地 Ollama，内置底价议价与防封合规净化，提供 <code>/api/v1/*</code> 外部调度接口。</sub>
    </td>
  </tr>
</table>

---

## 核心对比：为什么是纯 Rust 原生工作台？

| 对比维度 | 传统 Electron 多开客户端 | 锈鱼引擎 · RustFish Pro（纯 Rust 原生） |
|---|---|---|
| **核心技术栈** | Electron + Chromium 多进程 + Node.js 运行时 | 纯 Rust（`tao` + `wry` + `Axum` + `rusqlite` + `tokio`）+ 零 CDN 原生前端 |
| **产物包体积** | 安装包 / DMG 通常 **100 MB ~ 200 MB+** | **单一 Release 二进制仅 ~15 MB**（零 Chrome / Node / Python / Electron 依赖） |
| **常驻内存占用 (RSS)** | 主进程 + 多 Chromium 渲染器，常驻 **300 ~ 600 MB+**（多号破 1 GB） | 后台服务常驻仅 **~15 MB RSS**；桌面端直调系统原生 WebKit/WKWebView |
| **多号沙箱防关联** | 外挂 Chrome 或重型 `<webview>` 进程，易占满内存 | **原生 macOS WKWebView 独立小窗** + `with_data_store_identifier([u8; 16])` 持久化隔离 + 独立代理 |
| **紧凑迷你聊单浮窗** | 重型窗口来回切换 | 顶栏一键弹出 **440x760 置顶内置迷你浮窗 (`/?mini=1`)**，专注高频聊单 |
| **上架与营销自动化** | 依赖云端付费插件或外部脚本 | **内置防合规校验定时/随机间隔上架队列** + **定时防合规校验擦亮/提醒收货/求小红花/批量改价** |
| **AI 自动接待引擎** | 仅固定关键词匹配，无本地大模型融合 | **6 级混合接待流水线**（黑名单 -> 欢迎语 -> 夜间值守 -> 规则/正则 -> DeepSeek/Qwen/Ollama -> 敏感词合规净化） |
| **全量 ERP 与数据主权** | 依赖外部 SaaS 付费订阅与云端托管 | **100% 本地 SQLite WAL 单文件存储** + 全量 JSON 快照备份 + 6 大分组 22+ 项完整 ERP 模块 |

---

## 系统架构总览

```text
┌───────────────────────────────────────────────────────────────────────────────┐
│                锈鱼引擎 · RustFish Pro（~15 MB 单二进制 · macOS 原生）           │
├──────────────────────────────┬────────────────────────────────────────────────┤
│  tao EventLoop + wry 原生窗   │  Axum HTTP / WebSocket + Tokio 后台并发调度      │
│  ┌────────────────────────┐  │  ┌──────────────────────────────────────────┐  │
│  │ 主控台窗口 (WKWebView)  │  │  │ REST API (/api/*, /api/erp/*, /api/v1/*)│  │
│  │ 6 大分组 / IM 聚聊      │◄─┼─►│ WebSocket 实时推送 (/ws)                 │  │
│  │ 商品上架队列 / 营销 ERP  │  │  │ 零外部 CDN 原生静态前端 (web/*)          │  │
│  └────────────────────────┘  │  └────────────────────┬─────────────────────┘  │
│  ┌────────────────────────┐  │                       │                        │
│  │ 迷你聊单浮窗 (?mini=1)  │  │  ┌────────────────────▼─────────────────────┐  │
│  │ 440x760 置顶紧凑聊单    │  │  │ 业务与自动化引擎层                         │  │
│  └────────────────────────┘  │  │ • 6 级自动接待与真 LLM 合规净化流水线      │  │
│  ┌────────────────────────┐  │  │ • 随机间隔防合规校验商品上架队列调度器      │  │
│  │ 多号内置独立闲鱼小窗    │  │  │ • 30s 定时防合规校验擦亮/提醒收货巡检器     │  │
│  │ • 16B 确定性沙箱 UUID   │◄─┼─►│ • 原生 WKWebView 多窗生命周期 + 双向桥接   │  │
│  │ • 独立 HTTP/SOCKS5 代理 │  │  │ • 全量 ERP (卡密/售后/搬家/报表/分销/开放) │  │
│  │ • goofish_bridge.js IPC│  │  └────────────────────┬─────────────────────┘  │
│  └────────────────────────┘  │                       │                        │
│                              │  ┌────────────────────▼─────────────────────┐  │
│  彻底不启动外部 Chrome！      │  │ SQLite 嵌入式单文件数据库 (WAL 模式)       │  │
│  后台常驻内存仅 ~15 MB RSS    │  │ 100% 本地数据主权 + 全量 JSON 快照导出恢复  │  │
└──────────────────────────────┴──┴─────────────────────────────────────────────┘
```

---

## 六大分组 22+ 项完整能力矩阵

| 侧栏分组 | 功能入口 | 核心能力说明 |
|---|---|---|
| **特色服务** | IM 聚聊工作台 / 迷你聊单小窗 / AI 大模型与 API / 自动回复规则 / 快捷话术 / 合规防封 | 多店聚合三栏客服台、置顶/标星/转接/2 分钟撤回/富媒体卡片、叮咚提示音、斜杠话术联想、DeepSeek/Qwen/OpenAI/Ollama 6 级融合、30+ 站外引流敏感词自动净化 |
| **销售管理** | 经营统计 / 店铺矩阵 / 商品库与上架队列 / 订单中心 / 售后处理 / 跨店搬家 | 经营看板、内置 WKWebView 独立小窗矩阵、真实商品同步与防合规校验定时随机间隔上架队列、订单改价/发货/催付/退款/评价、退货地址售后单、跨店去重一键搬家 |
| **常用功能** | 营销擦亮中心 / 限购风控 / 财务报表 / 黑名单 / 无忧卖 / 限时特惠 | 每日定时防合规校验擦亮、一键批量擦亮、提醒确认收货、求小红花、批量调价/闲鱼币抵扣、买家限购拦截、日/店经营报表与 CSV 导出、黑名单拦截、无忧卖自动补货、限时活动 |
| **卡密仓库** | 卡种管理 / 卡密发货 / 组合套餐 / 发货模板 / 发卡记录 / 回收站 | 卡种库存聚合、卡密批量导入与 SQLite 事务原子扣发、多卡种组合包、动态变量发货模板预览、流水记录一键重发、作废回收站还原与彻底清空 |
| **闲鱼分销** | 分销找货 / 本店供货 | 分销货源池检索与一键加价铺货到指定闲鱼号、本店商品设为分销供货与佣金比例管理 |
| **开放平台** | 应用凭证 / 接口文档 / 审计日志 / Webhook 设置 / IP 白名单 | AppID/AppSecret 管理、内置交互式 API 文档与 curl 一键复制、全链路操作审计日志、Webhook 事件回调与连通测试、IP 白名单访问控制 |

### 核心技术亮点拆解

1. **应用内置原生 WKWebView 独立小窗与真实闲鱼双向桥接（零外部 Chrome）**
   - 每个账号按 `account_id` 确定性派生 RFC4122 UUID v5 沙箱标识（`data_store_hex`），直接调用 macOS 原生 `WKWebView` 的 `with_data_store_identifier`，彻底隔离 Cookie、LocalStorage 与会话存储，重启应用登录态自动保留。
   - 支持单店开关、一键全开/全关、`480x780` 阶梯错位排布；手动关闭任意子窗仅释放该子窗并同步状态，不影响主控台与其他店铺。
   - 内置 `src/goofish_bridge.js` 零侵入双向桥接脚本，配合 `WKHTTPCookieStore` 读取含 `HttpOnly` 的登录态，支持一键同步真实在售商品与真实买家实盘会话，人工/AI 回复与擦亮操作均可真实下行派发。
2. **商品库与防合规校验定时/随机间隔上架队列（`src/auto_publish.rs`）**
   - 支持勾选商品加入自动上架队列，自定义最小/最大随机等待秒数（默认 `180s ~ 360s` 防节奏异常）、自动提交开关与目标店铺窗口联动。
   - 提供完整的 `start` / `pause` / `resume` / `trigger-now` / `cancel` 队列状态机控制，实时展示当前任务、下一次执行倒计时与已发布/待人工处理/失败计数。
3. **营销自动化与后台 Tokio 定时防合规校验擦亮调度器**
   - 后台每 30 秒巡检配置，在设定时间窗内遵守冷却间隔、单店每日上限与随机抖动延迟，自动执行擦亮、提醒收货、求小红花与催付，并落盘执行流水与实时 WebSocket 广播。

<details>
<summary><strong>展开查看：真实闲鱼账号登录、一键同步与实盘收发完整操作步骤</strong></summary>

1. **打开内置独立小窗**：进入左侧 **「销售管理 -> 店铺」**，点击对应店铺卡片的 **「打开内置小窗」**（首次默认加载 `https://www.goofish.com/im`）。
2. **扫码登录并自动桥接在线**：在内置小窗内使用闲鱼 App 扫码登录；主控台卡片会自动显示绿色 **`内置小窗实时桥接在线`** 状态与真实昵称（也可手动点击 **「同步登录态」**）。
3. **一键同步真实商品与聊天**：
   - 在店铺卡片点击 **「同步真实商品与聊天」**（可选自动清理系统预置演示数据），或在 **「商品」** / **「IM 聚聊工作台」** 单独触发同步；
   - 真实商品携带真实主图缩略图、`真实商品` 徽章与 `external_item_id`，真实买家会话带有 `实盘` 标识。
4. **一键清理演示数据**：在「商品」顶部工具栏点击 **「清空演示数据」** 或在「IM 聚聊工作台」左栏点击 **「清空演示」**，仅清理系统预置 `demo` 数据，不触碰 `real_sync` 与 `manual` 业务数据。
5. **实盘双向收发与真擦亮**：选中带 `实盘` 标识的会话发送消息或开启 AI 自动托管，消息落库后自动下发至对应店铺内置小窗发送；点击商品擦亮或启动上架队列时同步驱动对应小窗执行。

</details>

---

## 5 秒快速启动

### 环境要求
- **操作系统**：macOS（Apple Silicon M1/M2/M3/M4 或 Intel，直调系统原生 WebKit / WKWebView，**无需安装外部 Google Chrome**）
- **源码编译需工具链**：Rust 稳定版 `1.80+`（通过 [rustup](https://rustup.rs/) 安装）

### 方式一：直接下载预编译安装包（推荐，5 秒上手）

1. 前往 [GitHub Releases](https://github.com/DASFGHJK/rustfish-pro/releases/latest) 下载最新的 `rustfish-pro-v*-macos-arm64.tar.gz`；
2. 解压后进入目录：
   ```bash
   tar -xzf rustfish-pro-v1.0.0-macos-arm64.tar.gz
   cd rustfish-pro-v1.0.0-macos-arm64
   cp config.example.env .env
   ```
3. **在 Finder 双击 `启动锈鱼引擎.command`**，或在终端直接运行：
   ```bash
   ./run.sh
   ```

### 方式二：源码克隆编译启动

```bash
git clone https://github.com/DASFGHJK/rustfish-pro.git
cd rustfish-pro
cp config.example.env .env

# 桌面原生模式（自动增量编译 Release 并拉起 macOS 原生多窗口工作台）
./run.sh

# 或者在 macOS Finder 中直接双击 启动锈鱼引擎.command

# 无头后台服务模式（常驻内存仅 ~15 MB，浏览器访问 http://127.0.0.1:8765 或 /?mini=1）
./run.sh --headless --port 8765
```

<details>
<summary><strong>展开查看：<code>.env</code> 环境变量完整说明</strong></summary>

| 环境变量 | 说明 | 默认值 / 示例 |
|---|---|---|
| `XIANYU_AI_PROVIDER` | 大模型厂商预设（`deepseek` / `qwen` / `openai` / `ollama`） | `deepseek` |
| `XIANYU_AI_BASE_URL` | OpenAI 兼容接口 Base URL | `https://api.deepseek.com/v1` |
| `XIANYU_AI_API_KEY` | 大模型 API Key（前端展示全程脱敏） | 留空（走内置规则引擎降级） |
| `XIANYU_AI_MODEL` | 大模型名称 | `deepseek-chat` |
| `XIANYU_SERVICE_API_KEY` | 外部调用 `/api/v1/*` 的固定鉴权 Key（留空首次自动生成 `xyhub_*`） | 自动生成 |
| `XIANYU_PORT` | 本地 HTTP / WebSocket 监听端口 | `8765` |
| `XIANYU_HEADLESS` | 设为 `1` 时启用无头后台模式（不弹 GUI 窗口） | `0` |
| `XIANYU_DB_PATH` | 自定义 SQLite 数据库文件路径 | `data/xianyu_hub.db` |
| `XIANYU_BROWSER_DRY_RUN` | 设为 `1` 时启用内置小窗干跑模拟模式（适合 CI / 自动化测试） | `0` |
| `XIANYU_CORS_ORIGINS` | 额外允许的跨域白名单来源（逗号分隔） | 默认仅放行本地同源 |

</details>

---

## 外部 API + Key 远程调用

RustFish Pro 内置标准本地 REST 与 WebSocket 服务（默认 `http://127.0.0.1:8765`），外部 Agent、n8n、定时脚本或自动化工作流可通过 `X-API-Key` 或 `Authorization: Bearer <key>` 远程安全调用 `/api/v1/ai/*`：

```bash
# 1. 远程触发全店一键防合规校验擦亮
# 支持动作: get_status | reply_and_deliver | toggle_account_ai | update_llm_credentials | polish_all
curl -X POST "http://127.0.0.1:8765/api/v1/ai/action" \
  -H "Content-Type: application/json" \
  -H "X-API-Key: <YOUR_SERVICE_API_KEY>" \
  -d '{ "action": "polish_all" }'

# 2. 远程查询引擎与各店铺运行状态
curl -X POST "http://127.0.0.1:8765/api/v1/ai/action" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <YOUR_SERVICE_API_KEY>" \
  -d '{ "action": "get_status" }'
```

<details>
<summary><strong>展开查看：全量 REST API 与 WebSocket 事件速查手册</strong></summary>

### 应用内置原生小窗与系统窗口控制
| 方法与路径 | 说明 |
|---|---|
| `POST /api/window/always-on-top` | 切换 macOS 原生主窗口置顶状态 `{"always_on_top": true}` |
| `POST /api/window/mini-chat` | 弹出应用内置紧凑迷你聊单浮窗 `{"account_id": 1, "always_on_top": true}` |
| `POST /api/accounts/:id/window/open` / `close` | 打开 / 关闭单店原生 WKWebView 独立小窗（兼容 `/browser/start` 与 `/stop`） |
| `POST /api/accounts/browser/start-all` / `stop-all` | 一键批量打开 / 关闭全部店铺内置独立小窗 |
| `POST /api/accounts/:id/browser/sync-cookie` | 通过原生 WKWebView IPC 一键读取登录态与 Cookie 并热重载监听 |
| `POST /api/accounts/:id/sync-products` / `sync-chats` / `sync-all` | 一键同步真实在售商品、买家实盘会话与登录态 |
| `POST /api/data/clear-demo` | 清空系统预置 `demo` 演示数据（保留真实同步与手动数据） |

### 商品防合规校验定时/随机间隔上架队列
| 方法与路径 | 说明 |
|---|---|
| `GET /api/publish-queue` | 查询当前上架队列状态、倒计时与任务执行统计 |
| `PUT /api/publish-queue/config` | 更新目标店铺、随机等待区间 (`interval_min_sec` ~ `interval_max_sec`) 与自动提交开关 |
| `POST /api/publish-queue/start` | 启动商品批量定时上架队列 |
| `POST /api/publish-queue/pause` / `resume` | 暂停 / 恢复正在运行的上架队列 |
| `POST /api/publish-queue/trigger-now` / `cancel` | 立即触发下一条上架 / 取消清空队列 |

### 商品擦亮与营销自动化中心
| 方法与路径 | 说明 |
|---|---|
| `POST /api/products/:id/polish` | 擦亮单个商品（支持 `force=true`）并写入流水广播事件 |
| `POST /api/products/polish-all` | 一键批量擦亮单店或全店在售商品（遵守冷却间隔与每日上限） |
| `GET / PUT /api/marketing/config` | 读取 / 保存每日定时擦亮、提醒收货、求小红花与闲鱼币抵扣配置 |
| `GET /api/marketing/stats` | 获取今日擦亮、累计擦亮、待擦亮与待跟进订单 KPI |
| `GET / DELETE /api/marketing/polish-logs` | 查询或清空擦亮与营销执行流水 |
| `POST /api/marketing/batch-price` | 批量调价或设置闲鱼币抵扣（`percent` / `fixed_delta` / `set_coin_discount`） |
| `POST /api/marketing/remind-receipt` / `request-flower` | 批量或单笔发送「提醒确认收货」/「求小红花好评」话术 |

### 核心客服、订单、AI 合规、备份与全量 ERP 接口
- **账号与商品**：`GET/POST /api/accounts`、`PATCH/DELETE /api/accounts/:id`、`GET/POST /api/products`、`PATCH/DELETE /api/products/:id`
- **聚合客服**：`GET /api/conversations`、`POST /api/conversations/clear-unread`、`GET/POST /api/conversations/:id/messages`、`POST /api/conversations/:id/messages/:msg_id/recall`、`GET /api/conversations/:id/export`
- **订单全流程**：`GET/POST /api/orders`、`PATCH/DELETE /api/orders/:id`、`POST /api/orders/:id/change-price|ship|remind-pay|refund-action|rate`
- **AI / 合规 / 审计 / 备份**：`GET/PUT /api/ai/config`、`POST /api/ai/test`、`GET/PUT /api/compliance/rules`、`POST /api/compliance/check`、`GET/DELETE /api/audit-logs`、`GET/POST /api/backup/export|import`、`GET /api/service-key`、`POST /api/service-key/rotate`
- **ERP 扩展（`/api/erp/*`）**：售后退款 (`/api/erp/refunds*`)、跨店搬家 (`/api/erp/migrate/*`)、限购 (`/api/erp/purchase-limits*`)、财务报表 (`/api/erp/reports/finance` & `.csv`)、无忧卖 (`/api/erp/worry-free*`)、限时售 (`/api/erp/flash-sales*`)、卡密仓库 (`/api/erp/cards/*`)、闲鱼分销 (`/api/erp/distribution/*`)、开放平台 (`/api/erp/open/*`)
- **WebSocket 实时推送（`GET /ws`）**：`connected`、`account_updated`、`product_updated`、`marketing_updated`、`erp_updated`、`message_created`、`message_recalled`、`conversation_updated`、`order_updated`、`window_state_updated`、`audit_log_created` 等。

</details>

---

## 目录结构

```text
rustfish-pro/
├── Cargo.toml                   # Rust 包定义与依赖声明 (rustfish_pro)
├── src/
│   ├── lib.rs                   # 库导出入口
│   ├── main.rs                  # macOS 原生多窗口事件循环 (tao + wry)、迷你浮窗与后台调度器
│   ├── native_webview.rs        # 原生 WKWebView 多号 16B 沙箱构建器、IPC 桥与窗口命令分发
│   ├── browser_manager.rs       # 多账号内置小窗生命周期、沙箱 ID 派生与登录态管理
│   ├── goofish_bridge.js        # 内置小窗双向零侵入桥接脚本（登录态/实盘商品/实盘聊天）
│   ├── auto_publish.rs          # 防合规校验定时/随机间隔商品自动上架队列状态机与调度器
│   ├── models.rs                # 全量业务数据结构定义
│   ├── db.rs                    # SQLite WAL 事务存储、幂等迁移、统计与全量快照备份
│   ├── ai_engine.rs             # 6 级自动接待规则 + OpenAI 兼容 LLM + 合规敏感词净化
│   ├── xianyu_worker.rs         # 多账号 IM 监听与热重载管理器
│   ├── api.rs                   # Axum REST API、同源安全/鉴权脱敏、WebSocket 与静态托管
│   └── erp.rs                   # 独立高内聚 ERP 后端模块（售后/搬家/报表/卡密/分销/开放平台）
├── web/
│   ├── index.html               # 6 大分组可折叠侧栏工作台骨架
│   ├── styles.css               # 零 CDN 全语义 CSS 变量样式（暗黑/浅色双主题 + 迷你浮窗）
│   ├── app.js                   # 主前端控制器（小窗联动/上架队列/营销擦亮/IM 聚聊/WS）
│   ├── erp.css                  # ERP 模块扩展样式
│   └── erp.js                   # ERP 前端控制器
├── tests/
│   └── integration_tests.rs     # 全链路端到端集成测试（48/48 项通过）
├── docs/screenshots/            # 产品实机截图与 Banner 资源
├── .github/workflows/           # macOS 原生 CI 质量门禁与 Release 自动发版流水线
├── config.example.env           # .env 环境变量配置模板
├── run.sh                       # 端口检测、自动增量编译与启动脚本
├── 启动锈鱼引擎.command           # macOS Finder 双击一键启动器
├── CONTRIBUTING.md              # 贡献指南
└── LICENSE                      # MIT 开源协议
```

---

## 自动化测试与质量保障

本项目内置完整的单元测试与端到端集成测试套件（零外部 Chrome 依赖，全链路 **48/48 全部通过**），并配置了 macOS 原生 GitHub Actions CI 流水线：

```bash
# 1. 运行全部单元测试与全链路集成测试（48/48 通过）
cargo test

# 2. 零警告严格 Clippy 静态检查
cargo clippy --all-targets -- -D warnings

# 3. 前端脚本与桥接脚本语法校验
node --check src/goofish_bridge.js && node --check web/app.js && node --check web/erp.js

# 4. 启动脚本 Shell 语法检查
bash -n run.sh && bash -n 启动锈鱼引擎.command

# 5. 构建单二进制 Release 产物（~15 MB）
cargo build --release
```

---

## 路线图 (Roadmap)

欢迎在 [Issues](https://github.com/DASFGHJK/rustfish-pro/issues) 提交需求建议或阅读 [CONTRIBUTING.md](./CONTRIBUTING.md) 参与共建：

- [x] 纯 Rust 原生 macOS 多窗口 `WKWebView` 独立持久化沙箱（零外部 Chrome）
- [x] 紧凑置顶迷你聊单浮窗 (`/?mini=1`) 与三栏多店聚合 IM 工作台
- [x] 6 级混合 AI 接待流水线（DeepSeek / Qwen / OpenAI / 本地 Ollama + 防封合规净化）
- [x] 商品库防合规校验定时/随机间隔上架队列与 Tokio 定时营销擦亮中心
- [x] 全量本地 SQLite ERP（卡密仓库原子发卡、售后、跨店搬家、财务 CSV、分销、开放平台）
- [x] macOS Apple Silicon 预编译 Release 打包与 GitHub Actions CI 门禁
- [ ] Windows (WebView2) 与 Linux (WebKitGTK) 跨平台原生窗口适配
- [ ] 原生 MCP (Model Context Protocol) Server 暴露，支持外部 AI Agent 直接编排店铺与订单
- [ ] 多模态视觉大模型自动识图生成商品文案与阶梯定价策略
- [ ] 飞书 / 钉钉 / 企业微信 / Telegram 实时订单与异常消息推送插件
- [ ] 端到端加密本地备份与跨设备增量同步

---

## Star History

如果 **锈鱼引擎 · RustFish Pro** 为你节省了数百 MB 内存或提升了多店运营与技术研究效率，欢迎点亮一颗 **Star** 支持项目持续迭代！

<div align="center">
  <a href="https://star-history.com/#DASFGHJK/rustfish-pro&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=DASFGHJK/rustfish-pro&type=Date&theme=dark" />
      <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=DASFGHJK/rustfish-pro&type=Date" />
      <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=DASFGHJK/rustfish-pro&type=Date" width="100%" />
    </picture>
  </a>
</div>

---

## 免责声明与开源协议

> **合规声明**：本项目（RustFish Pro / 锈鱼引擎）为纯本地运行的开源桌面效率工具与技术研究项目，**仅限用于个人自有账号的合法日常效率管理、本地数据留存与 Rust / WKWebView / AI Agent 工程技术学习研究**。使用者应严格遵守所在地区的法律法规及目标平台的服务条款，严禁将本项目用于未经授权的账号操作、批量垃圾信息、恶意骚扰或其他违规商业用途；因违规使用所产生的一切风险与法律责任均由使用者自行承担。

本项目基于 [MIT License](./LICENSE) 开源发布。Copyright (c) 2026 DASFGHJK.
