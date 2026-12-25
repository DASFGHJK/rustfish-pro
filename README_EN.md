<div align="center">

<img src="docs/screenshots/hero-banner.png" alt="RustFish Pro Banner" width="100%" />

# RustFish Pro

**Pure Rust Native Multi-Window WKWebView Workbench, AI Customer Service Agent & Local-First SQLite ERP**

[简体中文](./README.md) &nbsp;|&nbsp; **English**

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
  <strong>15 MB Single Binary + ~15 MB Resident RAM (RSS)</strong> vs. <strong>300–600 MB+ Electron Bloat</strong><br />
  Zero External Chrome · Native macOS Multi-Window WKWebView Isolation (<code>tao</code> + <code>wry</code>) · OpenAI / DeepSeek / Qwen / Ollama Agent · Full Local SQLite ERP
</p>

<p>
  <a href="#live-screenshots-gallery">Screenshots</a> &nbsp;·&nbsp;
  <a href="#why-pure-rust-over-electron">Rust vs Electron</a> &nbsp;·&nbsp;
  <a href="#architecture-overview">Architecture</a> &nbsp;·&nbsp;
  <a href="#feature-matrix-6-groups-22-modules">Features</a> &nbsp;·&nbsp;
  <a href="#5-second-quick-start">Quick Start</a> &nbsp;·&nbsp;
  <a href="#external-api--key-automation">External API</a> &nbsp;·&nbsp;
  <a href="#roadmap">Roadmap</a>
</p>

</div>

---

**RustFish Pro** is a high-performance, local-first macOS native desktop workbench engineered in **Pure Rust** (**Axum + `tao` / `wry` + SQLite WAL + Tokio**) for multi-account Xianyu (Goofish) store operations, unified IM customer service, AI agent auto-reply, and full-stack e-commerce ERP automation.

Instead of spawning heavy Chromium or Electron processes, RustFish Pro embeds **true native macOS `WKWebView` isolated sub-windows** inside a single ~15 MB Rust binary. Each store account gets a deterministic 16-byte RFC4122 UUID v5 sandbox via `WebViewBuilderExtDarwin::with_data_store_identifier([u8; 16])`, isolating cookies (including `HttpOnly`), LocalStorage, sessions, and per-account HTTP/SOCKS5 proxies across restarts with zero external Chrome dependency.

---

## Live Screenshots Gallery

> Zero-CDN native web UI served locally from Axum, supporting seamless **Dark & Light themes** and a **440x760 always-on-top Mini Chat overlay (`/?mini=1`)**.

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/01-chat-workspace.png">
        <img src="docs/screenshots/01-chat-workspace.png" alt="Unified 3-Pane IM Workspace (Dark Theme)" width="100%" />
      </a>
      <br />
      <strong>01 · Unified 3-Pane IM Workspace (Dark Theme)</strong><br />
      <sub>Real-time multi-store chat aggregation, live two-way dispatch, slash quick-replies, in-chat order actions, and AI co-pilot.</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/02-accounts-matrix.png">
        <img src="docs/screenshots/02-accounts-matrix.png" alt="Multi-Store Matrix & Native WKWebView Sandboxes" width="100%" />
      </a>
      <br />
      <strong>02 · Multi-Store Matrix & Native WKWebView Sandboxes</strong><br />
      <sub>Deterministic 16-byte persistent WebView data stores per account, isolated proxies, and one-click IPC session sync.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/03-products-autopublish.png">
        <img src="docs/screenshots/03-products-autopublish.png" alt="Product Catalog & Randomized Anti-Throttle Publish Queue" width="100%" />
      </a>
      <br />
      <strong>03 · Product Catalog & Randomized Publish Queue</strong><br />
      <sub>Live listing sync plus a configurable randomized-interval auto-publish queue with pause, resume, and single-step trigger.</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/04-marketing-polish.png">
        <img src="docs/screenshots/04-marketing-polish.png" alt="Marketing Automation & Scheduled Polish Center" width="100%" />
      </a>
      <br />
      <strong>04 · Marketing Automation & Scheduled Polish Center</strong><br />
      <sub>Tokio background scheduler for daily anti-throttle item polishing, receipt reminders, review prompts, and batch repricing.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/screenshots/05-erp-cards-light.png">
        <img src="docs/screenshots/05-erp-cards-light.png" alt="Full Local-First SQLite ERP (Light Theme)" width="100%" />
      </a>
      <br />
      <strong>05 · Full Local-First SQLite ERP (Light Theme)</strong><br />
      <sub>Transactional digital card/key vault, after-sales refunds, cross-store migration, CSV financial reports, distribution, and Open API.</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/screenshots/06-ai-open-api.png">
        <img src="docs/screenshots/06-ai-open-api.png" alt="LLM Agent (DeepSeek/Qwen/Ollama) & External API Key Integration" width="100%" />
      </a>
      <br />
      <strong>06 · LLM Agent & External API Key Integration</strong><br />
      <sub>Plug in DeepSeek, Qwen, OpenAI, or local Ollama with negotiation guardrails, compliance sanitizer, and authenticated <code>/api/v1/*</code> endpoints.</sub>
    </td>
  </tr>
</table>

---

## Why Pure Rust Over Electron?

| Dimension | Typical Electron Multi-Account Clients | RustFish Pro (Pure Rust Native) |
|---|---|---|
| **Core Stack** | Electron + Multiple Chromium Processes + Node.js | Pure Rust (`tao` + `wry` + `Axum` + `rusqlite` + `tokio`) + Zero-CDN Frontend |
| **Binary / Installer Size** | **100 MB – 200 MB+** DMG / bundle | **~15 MB single release binary** (zero Chrome, Node, Python, or Electron runtime) |
| **Resident Memory (RSS)** | **300 – 600 MB+** idle (1 GB+ with multi-account views) | **~15 MB RSS** backend footprint; native OS WebKit/WKWebView rendering |
| **Multi-Account Isolation** | External Chrome profiles or heavy `<webview>` partitions | **Native macOS WKWebView windows** with deterministic `with_data_store_identifier([u8; 16])` + per-account proxy |
| **Compact Floating Chat** | Heavy full-window switching | One-click **440x760 always-on-top Mini Chat window (`/?mini=1`)** |
| **Scheduling & Publishing** | Cloud SaaS add-ons or fragile external scripts | Built-in **randomized-interval auto-publish queue** & **Tokio 30s marketing/polish scheduler** |
| **AI Agent Pipeline** | Static keyword auto-replies only | **6-stage hybrid LLM pipeline** (Blacklist -> Greeting -> Night Mode -> Rules/Regex -> DeepSeek/Qwen/OpenAI/Ollama -> Compliance Filter) |
| **Data Sovereignty** | Vendor cloud database & recurring SaaS fees | **100% local SQLite WAL file** + full JSON snapshot export/import + 22+ native ERP modules |

---

## Architecture Overview

```text
┌───────────────────────────────────────────────────────────────────────────────┐
│                RustFish Pro (~15 MB Single Binary · Native macOS)             │
├──────────────────────────────┬────────────────────────────────────────────────┤
│  tao EventLoop + wry Windows │  Axum HTTP / WebSocket + Tokio Schedulers      │
│  ┌────────────────────────┐  │  ┌──────────────────────────────────────────┐  │
│  │ Main Console (WKWebView│  │  │ REST API (/api/*, /api/erp/*, /api/v1/*) │  │
│  │ 6 Groups / Unified IM  │◄─┼─►│ Real-Time WebSocket Event Bus (/ws)      │  │
│  │ Publish Queue / ERP    │  │  │ Zero-CDN Static Web Assets (web/*)       │  │
│  └────────────────────────┘  │  └────────────────────┬─────────────────────┘  │
│  ┌────────────────────────┐  │                       │                        │
│  │ Mini Chat (?mini=1)    │  │  ┌────────────────────▼─────────────────────┐  │
│  │ 440x760 Always-On-Top  │  │  │ Domain & Automation Engines              │  │
│  └────────────────────────┘  │  │ • 6-Stage Hybrid AI & Compliance Engine  │  │
│  ┌────────────────────────┐  │  │ • Randomized Auto-Publish Queue Worker   │  │
│  │ Isolated Store Windows │  │  │ • 30s Tokio Polish & Marketing Scheduler │  │
│  │ • 16B Sandbox UUID v5  │◄─┼─►│ • Native WKWebView Lifecycle + IPC Bridge│  │
│  │ • HTTP / SOCKS5 Proxy  │  │  │ • Full ERP (Cards/Refunds/Reports/Open)  │  │
│  │ • goofish_bridge.js IPC│  │  └────────────────────┬─────────────────────┘  │
│  └────────────────────────┘  │                       │                        │
│                              │  ┌────────────────────▼─────────────────────┐  │
│  Zero External Chrome!       │  │ Embedded SQLite Database (WAL Mode)      │  │
│  ~15 MB RSS Footprint        │  │ 100% Local Sovereignty + JSON Snapshots  │  │
└──────────────────────────────┴──┴─────────────────────────────────────────────┘
```

---

## Feature Matrix (6 Groups · 22+ Modules)

| Group | Modules | Capabilities |
|---|---|---|
| **Core Services** | Unified IM Workbench / Mini Chat Window / AI LLM & API / Auto-Reply Rules / Quick Replies / Compliance Guard | Multi-store 3-pane inbox, pinning, starring, transfer, 2-min recall, audio alerts, slash templates, OpenAI-compatible LLM integration (DeepSeek/Qwen/OpenAI/Ollama), and 30+ off-platform keyword compliance rules |
| **Sales Management** | Analytics / Store Matrix / Product Catalog & Publish Queue / Orders / After-Sales / Cross-Store Migration | KPI dashboard, isolated native WKWebView matrix, live listing sync & randomized-interval auto-publish queue, order repricing/shipping/payment reminders/refunds/ratings, return-address management, and deduplicated cross-store item migration |
| **Operations & Marketing** | Polish & Marketing Center / Purchase Limits / Financial Reports / Blacklist / Worry-Free Restock / Flash Sales | Scheduled anti-throttle item polishing, batch receipt reminders, review prompts, percentage/fixed repricing & coin discounts, buyer purchase limits, daily/store CSV financial exports, blacklist filtering, auto-restock, and flash-sale campaigns |
| **Digital Card Vault** | Card Types / Atomic Dispatch / Bundles / Templates / Delivery Logs / Recycle Bin | Inventory aggregation, batch code import with SQLite transactional atomic deduction, multi-card bundles, variable-interpolated templates, one-click resend, and soft-delete recycle bin |
| **Distribution** | Supplier Pool / Supply Listings | Browse wholesale source pools with one-click markup publishing to target stores, plus supply-side commission management |
| **Open Platform** | API Apps / Interactive Docs / Audit Logs / Webhooks / IP Whitelist | AppID/AppSecret lifecycle, interactive curl docs, full-chain audit trail, outbound Webhook delivery with connectivity testing, and IP allowlisting |

---

## 5-Second Quick Start

### Prerequisites
- **OS**: macOS (Apple Silicon or Intel — uses native WebKit/WKWebView, **no external Chrome required**)
- **Building from source**: Rust stable `1.80+` via [rustup](https://rustup.rs/)

### Option A: Pre-Built Release Binary (Fastest)

1. Download the latest `rustfish-pro-v*-macos-arm64.tar.gz` from [GitHub Releases](https://github.com/DASFGHJK/rustfish-pro/releases/latest);
2. Extract and launch:
   ```bash
   tar -xzf rustfish-pro-v1.0.0-macos-arm64.tar.gz
   cd rustfish-pro-v1.0.0-macos-arm64
   cp config.example.env .env
   ./run.sh
   ```
   Or double-click `启动锈鱼引擎.command` directly in macOS Finder.

### Option B: Build & Run From Source

```bash
git clone https://github.com/DASFGHJK/rustfish-pro.git
cd rustfish-pro
cp config.example.env .env

# Native macOS multi-window desktop mode (auto-builds release binary if needed)
./run.sh

# Headless daemon mode (~15 MB RSS, open http://127.0.0.1:8765 or /?mini=1 in any browser)
./run.sh --headless --port 8765
```

<details>
<summary><strong>Environment Variables Reference (<code>.env</code>)</strong></summary>

| Variable | Description | Default / Example |
|---|---|---|
| `XIANYU_AI_PROVIDER` | LLM provider preset (`deepseek` / `qwen` / `openai` / `ollama`) | `deepseek` |
| `XIANYU_AI_BASE_URL` | OpenAI-compatible API base URL | `https://api.deepseek.com/v1` |
| `XIANYU_AI_API_KEY` | LLM API key (masked in UI responses) | Empty (falls back to rule engine) |
| `XIANYU_AI_MODEL` | Model identifier | `deepseek-chat` |
| `XIANYU_SERVICE_API_KEY` | Static key for `/api/v1/*` (auto-generates `xyhub_*` if unset) | Auto-generated |
| `XIANYU_PORT` | Local HTTP / WebSocket listening port | `8765` |
| `XIANYU_HEADLESS` | Set to `1` to run headless without GUI windows | `0` |
| `XIANYU_DB_PATH` | SQLite database file path | `data/xianyu_hub.db` |
| `XIANYU_BROWSER_DRY_RUN` | Set to `1` for dry-run native window simulation (CI / testing) | `0` |
| `XIANYU_CORS_ORIGINS` | Additional comma-separated CORS origins | Local same-origin only |

</details>

---

## External API + Key Automation

Connect external AI agents, n8n workflows, or cron jobs to the local Axum backend (`http://127.0.0.1:8765`) using `X-API-Key` or `Authorization: Bearer <key>`:

```bash
# Trigger a store-wide anti-throttle polish run remotely
# Supported actions: get_status | reply_and_deliver | toggle_account_ai | update_llm_credentials | polish_all
curl -X POST "http://127.0.0.1:8765/api/v1/ai/action" \
  -H "Content-Type: application/json" \
  -H "X-API-Key: <YOUR_SERVICE_API_KEY>" \
  -d '{ "action": "polish_all" }'

# Inspect runtime status across all managed accounts
curl -X POST "http://127.0.0.1:8765/api/v1/ai/action" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <YOUR_SERVICE_API_KEY>" \
  -d '{ "action": "get_status" }'
```

Real-time structured JSON events are also streamed over `ws://127.0.0.1:8765/ws` (`account_updated`, `product_updated`, `marketing_updated`, `erp_updated`, `message_created`, `order_updated`, `window_state_updated`, `audit_log_created`).

---

## Project Layout

```text
rustfish-pro/
├── Cargo.toml                   # Rust package manifest (rustfish_pro)
├── src/
│   ├── lib.rs                   # Library exports
│   ├── main.rs                  # tao + wry native window event loop & background schedulers
│   ├── native_webview.rs        # Deterministic 16B WKWebView sandbox builder & IPC bridge
│   ├── browser_manager.rs       # Per-account window lifecycle & session state coordinator
│   ├── goofish_bridge.js        # Non-intrusive in-page bridge for live sync & dispatch
│   ├── auto_publish.rs          # Randomized-interval auto-publish queue state machine
│   ├── models.rs                # Core domain models
│   ├── db.rs                    # Embedded SQLite WAL persistence, migrations & JSON backup
│   ├── ai_engine.rs             # 6-stage rule engine, OpenAI-compatible LLM & compliance filter
│   ├── xianyu_worker.rs         # Multi-account listener & hot cookie reload manager
│   ├── api.rs                   # Axum REST endpoints, WebSocket broadcaster & static host
│   └── erp.rs                   # Modular ERP backend (cards, refunds, reports, distribution, open)
├── web/                         # Zero-CDN HTML/CSS/JS workbench (dark/light + mini chat)
├── tests/integration_tests.rs   # 48/48 end-to-end integration & regression tests
├── docs/screenshots/            # Product gallery screenshots & banner
├── .github/workflows/           # macOS CI & tagged release automation
├── config.example.env           # Environment variable template
├── run.sh                       # Port check, incremental release build & launch script
├── 启动锈鱼引擎.command           # macOS Finder double-click launcher
├── CONTRIBUTING.md              # Bilingual contribution guide
└── LICENSE                      # MIT License
```

---

## Testing & Quality Gates

All unit and end-to-end integration tests run completely offline with zero external Chrome dependency (**48/48 passing**):

```bash
# Run full unit & integration test suite (48/48 passing)
cargo test

# Zero-warning strict Clippy lint check
cargo clippy --all-targets -- -D warnings

# Frontend & bridge JavaScript syntax verification
node --check src/goofish_bridge.js && node --check web/app.js && node --check web/erp.js

# Shell launcher syntax verification
bash -n run.sh && bash -n 启动锈鱼引擎.command

# Build ~15 MB single release binary
cargo build --release
```

---

## Roadmap

Feedback and pull requests are welcome — see [Issues](https://github.com/DASFGHJK/rustfish-pro/issues) and [CONTRIBUTING.md](./CONTRIBUTING.md):

- [x] Pure Rust native macOS multi-window `WKWebView` sandboxing with zero external Chrome
- [x] Compact always-on-top Mini Chat overlay (`/?mini=1`) & 3-pane multi-account IM workbench
- [x] 6-stage hybrid AI agent pipeline (DeepSeek / Qwen / OpenAI / local Ollama + compliance guardrails)
- [x] Randomized-interval auto-publish queue & Tokio scheduled polish/marketing center
- [x] Full local-first SQLite ERP (atomic digital card vault, refunds, migration, CSV reports, distribution, Open Platform)
- [x] macOS Apple Silicon release packaging & GitHub Actions CI pipeline
- [ ] Cross-platform native WebView support for Windows (WebView2) and Linux (WebKitGTK)
- [ ] Native Model Context Protocol (MCP) server for direct external AI agent orchestration
- [ ] Vision-LLM listing assistant for automatic photo-to-copy generation and dynamic pricing
- [ ] Outbound alert plugins for Feishu, DingTalk, WeCom, and Telegram
- [ ] End-to-end encrypted local backups and cross-device incremental sync

---

## Star History

If **RustFish Pro** helps you reclaim hundreds of megabytes of RAM or serves as a reference for building native multi-window Rust + `wry` + Axum + AI Agent desktop apps, please consider giving it a **Star**!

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

## Disclaimer & License

> **Disclaimer**: RustFish Pro is an open-source, local-first desktop productivity workbench built strictly for managing your own accounts, maintaining local data ownership, and studying Rust / `tao` / `wry` / AI Agent engineering. Users are solely responsible for complying with applicable laws and platform terms of service. Unauthorized account access, spam, harassment, or policy-violating automation is strictly prohibited.

Released under the [MIT License](./LICENSE). Copyright (c) 2026 DASFGHJK.
