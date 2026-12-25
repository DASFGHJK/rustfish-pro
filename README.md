# 锈鱼引擎 · RustFish Pro

一套基于纯 Rust 构建的 macOS 原生多闲鱼号聚合客服、内置独立小窗与全量 ERP 营销自动化桌面工作台。采用 **Axum 本地服务 + `tao` / `wry` 原生 macOS 多窗口 WKWebView + SQLite 嵌入式存储 + Tokio 后台营销/定时上架调度器**，**彻底告别外部 Google Chrome 与 Electron 内存膨胀**，单二进制仅 ~15 MB，后台常驻内存仅 ~15 MB。

在一台 Mac 上统一管控多闲鱼号 **应用内置原生 WKWebView 独立小窗**（每号通过 `with_data_store_identifier([u8; 16])` 确定性派生独立持久化沙箱，重启登录态保留、彻底防关联串号）与 **紧凑置顶迷你聊单浮窗 (`/?mini=1`)**；1:1 完整覆盖 6 大分组后台菜单（特色服务、销售管理、常用功能、卡密仓库、闲鱼分销、开放平台），深度融合 **闲鱼一键/定时防风控擦亮与营销自动化中心**、**真 LLM 大模型（DeepSeek / Qwen / OpenAI / Ollama）**、**站外引流防封敏感词合规中心**、**全链路操作审计日志** 与 **后台 API + Key 外部远程调用**。

---

## 一、系统架构总览（纯 Rust 原生 · 零外部 Chrome）

```text
┌───────────────────────────────────────────────────────────────────────────┐
│              锈鱼引擎 · RustFish Pro（单二进制 · macOS 原生桌面端）          │
├─────────────────────────────┬─────────────────────────────────────────────┤
│  tao EventLoop + wry 原生窗 │  Axum HTTP / WebSocket + Tokio 后台调度      │
│  ┌───────────────────────┐  │  ┌───────────────────────────────────────┐  │
│  │ 主控台窗口 (WKWebView) │  │  │ REST API (/api/*, /api/erp/*, /v1/*)  │  │
│  │ 6大分组菜单 / IM聚聊  │◄─┼─►│ WebSocket 实时推送 (/ws)              │  │
│  │ 营销擦亮 / ERP全量后台 │  │  │ 静态零CDN前端 (web/index.html + js)   │  │
│  └───────────────────────┘  │  └───────────────────┬───────────────────┘  │
│  ┌───────────────────────┐  │                      │                      │
│  │ 迷你聊单浮窗 (?mini=1) │  │  ┌───────────────────▼───────────────────┐  │
│  │ 440x760 置顶紧凑聊单   │  │  │ 业务引擎层                             │  │
│  └───────────────────────┘  │  │ • 6级自动接待与真LLM防封合规流水线     │  │
│  ┌───────────────────────┐  │  │ • 后台30s定时自动擦亮/营销巡检调度器   │  │
│  │ 多号内置独立闲鱼小窗   │  │  │ • 多店铺独立 WKWebView 生命周期管理    │  │
│  │ • 每号唯一16B沙箱UUID  │◄─┼─►│ • ERP (售后/搬家/卡密/分销/开放平台)  │  │
│  │ • 独立HTTP/SOCKS5代理 │  │  └───────────────────┬───────────────────┘  │
│  │ • IPC 一键同步登录态   │  │                      │                      │
│  └───────────────────────┘  │  ┌───────────────────▼───────────────────┐  │
│                             │  │ SQLite 嵌入式单文件数据库 (WAL)        │  │
│  彻底不启动外部 Chrome！    │  │ 100% 本地数据主权 + 全量JSON快照备份   │  │
└─────────────────────────────┴──┴──────────────────────────────────────────┘
```

### 纯 Rust 原生工作台 vs Electron 原版对比

| 对比维度 | 闲管家 v1.21.92（Electron 原版实证） | 本项目（纯 Rust 原生统一工作台） |
|---|---|---|
| **核心技术栈** | Electron + Vue 2 + ElementUI + Node N-API + 多 Chromium `<webview>` | 纯 Rust（`tao` + `wry` + `Axum` + `rusqlite` + `reqwest` + `tokio`）+ 零外部 CDN 原生 HTML/CSS/JS |
| **产物与包体积** | Electron 客户端体积约 **106 MB+**（DMG 约 111 MB） | 单一 Release 可执行文件约 **10 MB**（零 Chrome / Python / Node / Electron 依赖） |
| **常驻内存占用 (RSS)** | Electron 主进程 + 多 Chromium 渲染进程，通常 **300 MB ~ 1 GB+** | Headless 后台服务约 **~13 MB**；桌面模式直调系统原生 WKWebView，极低开销 |
| **多店铺独立小窗隔离** | Electron `<webview partition="persist:${user_id}">` | **应用内置原生 macOS WKWebView 独立小窗** + `with_data_store_identifier([u8; 16])` 每号独立持久化沙箱 + 独立代理 + IPC 一键同步登录态，**彻底不启动外部 Chrome** |
| **紧凑迷你聊单浮窗** | 仅主窗或重型窗口切换 | 顶栏与侧栏一键弹出 **440×760 置顶内置迷你聊单小窗 (`/?mini=1`)**，自动隐藏大菜单，专注店铺切换、会话与快捷话术 |
| **闲鱼擦亮与营销自动化** | 云端定时擦亮与部分基础营销工具 | **本地 1:1 营销与擦亮中心**：每日定时防风控擦亮调度器、一键批量/单品擦亮、批量提醒收货、批量求小红花、批量调价/闲鱼币抵扣与执行流水 |
| **自动接待与 AI 融合** | 规则型智能回复，**未内置 LLM 大模型** | **6 级自动接待流水线**（黑名单拦截 → 欢迎语 → 夜间值守 → 关键词/正则 → 真 LLM 大模型/底价议价 → 站外防封敏感词净化） |
| **全量 ERP 后台覆盖** | 依赖 `goofish.pro` 云端 SaaS 付费订阅 | 本地原生 1:1 覆盖 6 大菜单分组：售后、跨店搬家、限购、财务报表(CSV)、黑名单、无忧卖、限时售、卡密仓库 6 子模块、闲鱼分销与开放平台 |

---

## 二、核心能力清单（1:1 复现与超越增强）

### 1. 应用内置原生 WKWebView 独立小窗与真实闲鱼双向桥接（零外部 Chrome）
- **独立持久化沙箱防串号**：每个闲鱼账号按 `account_id` 确定性派生 16 字节唯一沙箱 ID（`data_store_hex`），调用 macOS 原生 `WKWebView` `with_data_store_identifier` 彻底隔离 Cookie、LocalStorage 与会话，重启应用自动保留登录态。
- **独立窗口管理**：支持单店「打开内置小窗 / 关闭内置小窗」、「一键打开全部内置小窗」、「一键关闭全部内置小窗」，子窗默认 `480×780` 阶梯错位排布；手动关闭任意子窗仅释放该子窗并同步状态，绝不影响主控台与其他店铺小窗。
- **实时桥接自动识别真实登录态**：内置小窗自动注入零侵入双向桥接脚本，扫码登录 `goofish.com` 后自动捕获真实闲鱼昵称（`@真实昵称`）与 UID，即使关键 Cookie 为 `HttpOnly` 也会显示绿色 **`内置小窗实时桥接在线`**，彻底告别“Cookie 字段不全”误报。
- **一键真实同步与双向真发/真擦亮**：支持在「店铺」「商品」「IM 聚聊工作台」一键同步当前账号的真实在售商品（带商品缩略图、真实 `external_item_id` 与 `真实商品` 徽章）与真实买家聊天会话（带 `实盘` 标签）；人工回复或 AI 自动回复实盘会话时自动下行至内置小窗真实发送，真实商品点击擦亮时同步下发真实擦亮指令。
- **紧凑迷你聊单浮窗 (`/?mini=1`)**：顶栏「迷你聊单小窗」一键弹出应用内置独立置顶浮窗（`440×760`），自动进入 `.mini-chat-mode` 极简聊单视图（支持按 `&account_id=X` 聚焦单店），边忙别的边高效聊单。

#### 真实闲鱼账号登录与一键同步操作步骤
1. **打开内置独立小窗**：进入左侧 **「销售管理 → 店铺」**，点击对应店铺卡片的 **「打开内置小窗」**（首次会自动打开 `https://www.goofish.com/im`）。
2. **扫码登录并自动桥接在线**：在内置小窗内使用闲鱼 App 扫码登录；登录成功后主控台卡片会自动出现绿色 **`内置小窗实时桥接在线`** 徽章与真实昵称 `@你的闲鱼昵称`（如需手动刷新，也可点击 **「同步登录态」**）。
3. **一键同步真实商品与聊天**：
   - 在店铺卡片点击显眼的 **「同步真实商品与聊天」**（默认自动清理系统预置的假演示数据），或分别前往 **「商品 → 同步真实商品」**、**「IM 聚聊工作台 → 同步真实聊天」** 单独触发抓取；
   - 同步完成后页面通过 WebSocket 自动刷新并提示已同步条数：真实商品带真实主图缩略图、绿色 **`真实商品`** 徽章与 `external_item_id`，真实会话带绿色 **`实盘`** 标签。
4. **一键清空演示数据**：在「商品」顶部工具栏点击 **「清空演示数据」** 或在「IM 聚聊工作台」左栏点击 **「清空演示」**，二次确认后仅清理系统预置的 `demo` 假数据，绝不误删真实同步商品和用户手动创建的商品。
5. **真回复买家与真擦亮商品**：
   - 在 **「IM 聚聊工作台」** 选中带 `实盘` 标签的买家会话，输入内容发送（或开启 **AI 自动托管** 响应买家新进线消息），回复内容在落库的同时自动下发至内置小窗真实发送给买家，并提示“已下发至内置小窗发送”；
   - 在 **「商品」** 或 **「营销擦亮」** 页面对真实商品点击 **「一键擦亮」**（或批量/定时擦亮），将同步向内置小窗派发真实商品擦亮指令。

### 2. 闲鱼一键/定时擦亮与营销自动化中心
- **一键擦亮与每日定时自动擦亮**：
  - 支持单品「立即擦亮 / 强制擦亮」、商品管理页行内「一键擦亮」、营销中心「一键批量擦亮（遵守间隔）」与「强制立即全量擦亮」；
  - 后台 Tokio 定时任务每 30 秒巡检配置，到达每日设定时间（`HH:MM`）且满足最小间隔（默认 24 小时）与单店每日上限时自动执行擦亮，并遵守防风控随机延迟。
- **订单营销自动化**：
  - **一键批量提醒收货**：配置发货后天数与话术模板，向已发货订单买家自动发送提醒收货消息；
  - **一键批量求小红花 / 好评**：向已发货/已完成未评价订单买家批量发送求好评小红花话术；
  - **批量改价与闲鱼币抵扣**：按店铺或全店执行百分比涨跌（降价自动保持 `min_price <= price`）、固定金额加减、或批量设置闲鱼币抵扣比例（0~30%）。
- **实时执行记录与远程触发**：完整记录每次手动/批量/定时擦亮流水（`success`/`skipped`）并通过 WebSocket `marketing_updated` 实时刷新；外部 v1 API 支持 `action: "polish_all"` 远程触发擦亮。

### 3. 1:1 复现 `goofish.pro` 六大分组后台菜单

| 侧栏分组 | 功能入口 | 核心能力说明 |
|---|---|---|
| **特色服务** | IM 聚聊工作台 / 迷你聊单小窗 / AI 大模型与 API / 自动回复规则 / 快捷话术 / 防封合规 | 多店聚合三栏客服台、置顶/标星/转接/2分钟撤回/富媒体卡片、Web Audio 叮咚提示音、斜杠联想、真 LLM 融合、30+ 站外引流敏感词防封净化 |
| **销售管理** | 统计 / 店铺 / 商品 / 订单 / 售后 / 搬家 | 经营看板、内置独立小窗矩阵、商品擦亮与自动发货、订单改价/发货/催付/退款/评价、售后中心（退款/退货地址）、跨店商品去重一键搬家 |
| **常用功能** | 营销擦亮 / 限购 / 报表 / 黑名单 / 无忧卖 / 限时售 | 定时自动擦亮、提醒收货、求小红花、批量调价/闲鱼币、限购风控、日/店经营财务报表与 CSV 导出、黑名单管理、无忧卖自动补货、限时特惠活动 |
| **卡密仓库** | 卡种 / 发货 / 组合 / 模板 / 记录 / 回收站 | 卡种库存聚合、卡密批量导入与事务原子扣发、多卡种组合套餐、变量发货模板预览、发卡流水重发、回收站作废还原与清空 |
| **闲鱼分销** | 找货 / 供货 | 分销货源池浏览与一键加价铺货到指定闲鱼号、本店商品设为分销供货与佣金管理 |
| **开放平台** | 应用 / 文档 / 日志 / 设置 / 白名单 | AppID/AppSecret 凭证管理、交互式 API 文档与 curl 复制、全链路审计与开放平台调用日志、Webhook 回调配置与测试、IP 白名单控制 |

---

## 三、目录结构

```text
咸鱼研究/
├── Cargo.toml                 # Rust 依赖与包定义（rustfish_pro）
├── src/
│   ├── lib.rs                 # 库导出入口（含 native_webview、erp 模块）
│   ├── main.rs                # macOS 原生多窗口（tao + wry）、迷你浮窗、后台营销定时调度器
│   ├── native_webview.rs      # 原生 WKWebView 多号独立沙箱构建器、IPC 桥与窗口命令分发
│   ├── browser_manager.rs     # 多账号内置原生小窗生命周期、确定性沙箱 ID 与登录态状态管理
│   ├── models.rs              # 全量业务模型（账号/商品擦亮/会话/订单/营销配置/统计/设置）
│   ├── db.rs                  # SQLite 事务存储、自动幂等迁移、擦亮流水、聚合统计与备份恢复
│   ├── ai_engine.rs           # 多层规则引擎 + OpenAI 兼容 LLM + 规则降级 + 防封敏感词净化
│   ├── xianyu_worker.rs       # 多账号闲鱼 IM 监听与 Cookie 热重载管理器
│   ├── api.rs                 # Axum REST API（同源安全/校验/脱敏）+ WebSocket + 静态托管
│   └── erp.rs                 # 独立高内聚 ERP 后端模块（售后/搬家/报表/卡密/分销/开放平台）
├── web/
│   ├── index.html             # 6 大分组可折叠侧栏桌面工作台（含营销擦亮中心与 ERP 容器）
│   ├── styles.css             # 零外部 CDN 全语义 CSS 变量样式表（浅色/暗黑双主题 + 迷你浮窗模式）
│   ├── app.js                 # 主前端控制器（内置小窗 / 迷你模式 / 营销擦亮 / IM 聚聊 / WS 推送）
│   ├── erp.css                # ERP 5 大板块扩展样式（全语义变量适配双主题）
│   └── erp.js                 # ERP 5 大板块前端控制器（售后/搬家/报表/卡密/分销/开放平台）
├── tests/
│   └── integration_tests.rs   # 全链路回归、内置小窗、擦亮营销、ERP 与安全边界集成测试
├── data/                      # 运行时自动生成：SQLite 数据库
├── config.example.env         # .env 环境变量预埋模板
├── run.sh                     # 自动加载 .env、端口检测、增量编译并启动 release 二进制
├── 启动闲鱼管理台.command       # macOS Finder 双击一键启动器
└── README.md
```

---

## 四、环境要求与一键启动

### 环境要求
- **操作系统**：macOS（直接调用系统原生 WebKit / WKWebView 渲染主控台、多号独立小窗与迷你聊单浮窗，**无需安装外部 Google Chrome**）
- **工具链**：Rust 稳定版（`cargo` / `rustc`，默认查找 `$HOME/.cargo/bin`）

### `.env` 环境变量配置

```bash
cp config.example.env .env
```

| 环境变量 | 说明 | 默认值 / 示例 |
|---|---|---|
| `XIANYU_AI_PROVIDER` | 大模型厂商预设（`deepseek` / `qwen` / `openai` / `ollama`） | `deepseek` |
| `XIANYU_AI_BASE_URL` | OpenAI 兼容接口 Base URL | `https://api.deepseek.com/v1` |
| `XIANYU_AI_API_KEY` | 大模型 API Key（前端全程脱敏） | 留空（走内置规则降级） |
| `XIANYU_AI_MODEL` | 大模型名称 | `deepseek-chat` |
| `XIANYU_SERVICE_API_KEY` | 外部调用 `/api/v1/ai/*` 的固定鉴权 Key（留空首次自动生成 `xyhub_*`） | 自动生成 |
| `XIANYU_PORT` | 本地 HTTP / WebSocket 监听端口 | `8765` |
| `XIANYU_HEADLESS` | 设为 `1` 时启用无头后台模式（不弹 GUI 窗口） | `0` |
| `XIANYU_DB_PATH` | 自定义 SQLite 数据库文件路径 | `data/xianyu_hub.db` |
| `XIANYU_BROWSER_DRY_RUN` | 设为 `1` 时启用内置小窗干跑模拟模式（适合自动化测试） | `0` |
| `XIANYU_CORS_ORIGINS` | 额外允许的跨域白名单来源（默认仅放行本地同源） | 仅本地同源 |

### 一键启动方式

```bash
# 方式 1：macOS Finder 直接双击 启动闲鱼管理台.command

# 方式 2：终端启动桌面模式（自动增量编译 Release 并打开 macOS 原生工作台）
./run.sh

# 方式 3：无头后台模式（仅约 ~13 MB 内存，浏览器访问 http://127.0.0.1:8765 或 /?mini=1）
./run.sh --headless --port 8765
```

---

## 五、全量 REST / WebSocket 接口速查

本地服务默认监听 `http://127.0.0.1:8765`（同源安全保护开启；`/api/v1/*` 需携带 `X-API-Key` 或 `Authorization: Bearer <key>`）。

### 5.1 应用内置原生小窗与系统窗口控制

| 方法与路径 | 说明 |
|---|---|
| `POST /api/window/always-on-top` | 实时切换 macOS 原生主窗口置顶状态 `{"always_on_top": true}` |
| `POST /api/window/mini-chat` | 弹出应用内置紧凑迷你聊单浮窗 `{"account_id": 1, "always_on_top": true}`（加载 `/?mini=1`） |
| `POST /api/accounts/:id/window/open` / `close` | 打开 / 关闭单店应用内置 WKWebView 独立小窗（支持 `{"url": "..."}`；同时兼容 `/browser/start` 与 `/stop`） |
| `POST /api/accounts/browser/start-all` / `stop-all` | 一键批量打开 / 关闭全部店铺内置独立小窗 |
| `POST /api/accounts/:id/browser/sync-cookie` | 通过内置 WKWebView IPC 一键读取当前小窗登录态与 Cookie 并热重载监听 |
| `POST /api/accounts/:id/sync-products` | 触发内置小窗抓取当前账号真实在售商品并按 `external_item_id` 幂等落库（可选 `{"clear_demo": false}`） |
| `POST /api/accounts/:id/sync-chats` | 触发内置小窗抓取当前账号真实买家会话与历史消息并幂等合并落库 |
| `POST /api/accounts/:id/sync-all` | 一键同步登录态 + 真实商品 + 真实聊天（店铺卡片默认 `{"clear_demo": true}`） |
| `POST /api/data/clear-demo` | 一键清空系统预置的 `demo` 演示商品与演示会话（绝不误删 `real_sync` 与 `manual` 数据） |

### 5.2 商品擦亮与营销自动化中心

| 方法与路径 | 说明 |
|---|---|
| `POST /api/products/:id/polish` | 擦亮单个商品（支持 `force=true` 忽略冷却间隔），写入 `polish_logs` 并广播 `marketing_updated` & `product_updated` |
| `POST /api/products/polish-all` | 一键批量擦亮某店铺或全店在售商品 `{"account_id": null, "force": false}`，遵守间隔与每日上限 |
| `GET /api/marketing/config` / `PUT /api/marketing/config` | 读取 / 保存定时自动擦亮、提醒收货、求小红花与默认闲鱼币抵扣配置 |
| `GET /api/marketing/stats` | 获取营销概览 KPI（今日擦亮、累计擦亮、待擦亮商品、待提醒收货、待求小红花订单） |
| `GET /api/marketing/polish-logs` / `DELETE /api/marketing/polish-logs` | 查询（`?account_id=&limit=100`）/ 清空擦亮与营销执行流水 |
| `POST /api/marketing/batch-price` | 批量改价与设置闲鱼币抵扣（`mode`: `percent` / `fixed_delta` / `set_coin_discount`） |
| `POST /api/marketing/remind-receipt` | 一键批量或单笔发送「提醒确认收货」消息卡片到买家会话 |
| `POST /api/marketing/request-flower` | 一键批量或单笔发送「求小红花 / 好评」话术到买家会话 |

### 5.3 核心客服、订单、商品、规则、合规与备份接口
- **账号与商品**：`GET/POST /api/accounts`、`PATCH/DELETE /api/accounts/:id`、`POST /api/accounts/:id/listener/start|stop`、`GET/POST /api/products`、`PATCH/DELETE /api/products/:id`
- **聚合客服与消息**：`GET /api/conversations`、`POST /api/conversations/clear-unread`、`PATCH /api/conversations/:id`、`GET/POST /api/conversations/:id/messages`、`POST /api/conversations/:id/messages/:msg_id/recall`、`POST /api/conversations/:id/redeliver`、`GET /api/conversations/:id/export`
- **订单全流程**：`GET/POST /api/orders`、`GET/PATCH/DELETE /api/orders/:id`、`POST /api/orders/:id/change-price|ship|remind-pay|refund-action|rate`
- **话术 / 规则 / 买家 / 统计 / 设置**：`/api/quick-replies*`、`/api/auto-reply-rules*`、`/api/buyers*`、`GET /api/stats`、`GET /api/analytics`、`GET/PUT /api/client-settings`
- **AI / 合规 / 审计 / 备份**：`POST /api/simulate/incoming`、`GET/PUT /api/ai/config`、`POST /api/ai/test`、`GET/PUT /api/compliance/rules`、`POST /api/compliance/check`、`GET/DELETE /api/audit-logs`、`GET/POST /api/backup/export|import`、`GET /api/service-key`、`POST /api/service-key/rotate`

### 5.4 ERP 后台扩展接口（`/api/erp/*`）
- **售后与搬家**：`GET/POST /api/erp/refunds`、`POST /api/erp/refunds/:id/action`、`POST /api/erp/migrate/products`、`GET /api/erp/migrate/logs`
- **常用功能**：`/api/erp/purchase-limits*`、`GET /api/erp/reports/finance`、`GET /api/erp/reports/finance.csv`、`/api/erp/worry-free*`、`/api/erp/flash-sales*`
- **卡密仓库**：`/api/erp/cards/types*`、`/api/erp/cards/codes*`、`POST /api/erp/cards/codes/batch-import`、`POST /api/erp/cards/dispatch`、`/api/erp/cards/bundles*`、`/api/erp/cards/templates*`、`/api/erp/cards/logs*`、`POST /api/erp/cards/logs/:id/resend`、`POST /api/erp/cards/recycle/:id/restore`、`DELETE /api/erp/cards/recycle/:id`、`DELETE /api/erp/cards/recycle/empty`
- **闲鱼分销与开放平台**：`GET/POST /api/erp/distribution/sources`、`POST /api/erp/distribution/pick`、`GET/POST /api/erp/distribution/supplies`、`DELETE /api/erp/distribution/supplies/:id`、`GET/POST/PATCH/DELETE /api/erp/open/apps*`、`GET /api/erp/open/docs`、`GET/PUT /api/erp/open/webhook`、`POST /api/erp/open/webhook/test`、`GET/PUT /api/erp/open/ip-whitelist`

### 5.5 外部后台远程调用（`/api/v1/ai/*`）

```bash
# 使用 Service API Key 远程触发全店一键擦亮（支持 get_status | reply_and_deliver | toggle_account_ai | update_llm_credentials | polish_all）
curl -X POST "http://127.0.0.1:8765/api/v1/ai/action" \
  -H "Content-Type: application/json" \
  -H "X-API-Key: <你的Service_API_Key>" \
  -d '{ "action": "polish_all" }'
```

### 5.6 实时 WebSocket 推送事件（`GET /ws`）
连接 `ws://127.0.0.1:8765/ws` 实时接收结构化 JSON 事件：
- `connected`、`account_updated`、`product_updated`、`marketing_updated`、`erp_updated`、`message_created`、`message_recalled`、`conversation_updated`、`conversations_unread_cleared`、`order_updated`、`quick_replies_updated`、`auto_reply_rules_updated`、`buyer_profile_updated`、`client_settings_updated`、`window_state_updated`、`audit_log_created`。

---

## 六、自动化测试与静态质量校验

```bash
# 1. 运行全部单元测试与全链路集成测试（零外部 Chrome 依赖）
cargo test

# 2. 零警告严格 Clippy 静态检查
cargo clippy --all-targets -- -D warnings

# 3. 前端脚本语法校验
node --check web/app.js && node --check web/erp.js

# 4. 构建单二进制 Release 产物
cargo build --release
```
