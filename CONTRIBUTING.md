# 贡献指南 / Contributing to RustFish Pro

感谢你对 **RustFish Pro（锈鱼引擎）** 的关注与支持！欢迎通过提交 Issue、完善文档或发起 Pull Request 参与项目共建。

Thank you for your interest in **RustFish Pro**! Issues, documentation improvements, and Pull Requests are all welcome.

---

## 简体中文

### 1. 开发环境准备

- **操作系统**：macOS（推荐 Apple Silicon arm64，亦支持 Intel x86_64；原生窗口基于 `tao` + `wry` WKWebView）
- **Rust 工具链**：最新 `stable` 版本（需包含 `clippy` 与 `rustfmt`）
  ```bash
  rustup toolchain install stable
  rustup component add clippy rustfmt
  ```
- **Node.js**：用于前端与桥接脚本的语法校验（`node --check`）

### 2. 本地运行与调试

```bash
# 1. 复制示例环境变量（严禁提交个人 .env）
cp config.example.env .env

# 2. 原生桌面窗口模式启动
./run.sh

# 3. 无头服务模式启动（便于接口与前端联调，使用独立测试库避免污染本地数据）
XIANYU_DB_PATH=/tmp/rustfish_dev.db \
XIANYU_PROFILES_DIR=/tmp/rustfish_dev_profiles \
XIANYU_BROWSER_DRY_RUN=1 \
cargo run -- --headless --port 8765
```

### 3. 提交前必须通过的本地检查

所有 PR 均需通过与 GitHub Actions CI 一致的本地质量检查：

```bash
# Rust 代码格式检查
cargo fmt --all -- --check

# Rust 静态检查（零警告要求）
cargo clippy --all-targets -- -D warnings

# 运行全部单元测试与集成测试
cargo test

# 前端与 WKWebView 桥接脚本语法检查
node --check src/goofish_bridge.js && node --check web/app.js && node --check web/erp.js

# 启动脚本语法检查
bash -n run.sh && bash -n 启动锈鱼引擎.command
```

### 4. 隐私与安全红线

提交代码或截图前，请务必确认仓库中**不包含**以下内容：

- `.env`、`data/`、`*.db`、`*.sqlite` 或任何运行时持久化数据
- 真实账号 Cookie、Token、大模型 API Key、Webhook 密钥
- 个人本机绝对路径或买家/店铺隐私信息

### 5. Pull Request 规范

1. 从 `main` 分支切出特性分支（如 `feat/auto-polish-jitter`、`fix/webview-cookie-sync`）。
2. 提交信息请遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范：
   - `feat:` 新增功能
   - `fix:` 缺陷修复
   - `docs:` 文档更新
   - `refactor:` 代码重构
   - `test:` 补充或修正测试
   - `chore:` 构建、CI 或杂项变更
3. 单个 PR 尽量聚焦单一主题，变更逻辑附带对应的单元测试或复现验证步骤。
4. 在 PR 描述中简要说明：变更动机、核心改动点、以及本地已验证的测试项。

---

## English

### 1. Development Environment

- **OS**: macOS (Apple Silicon arm64 recommended; Intel x86_64 also supported; native window uses `tao` + `wry` WKWebView)
- **Rust Toolchain**: Latest `stable` with `clippy` and `rustfmt`
  ```bash
  rustup toolchain install stable
  rustup component add clippy rustfmt
  ```
- **Node.js**: Required for JavaScript syntax verification (`node --check`)

### 2. Running Locally

```bash
# 1. Copy example environment file (never commit your personal .env)
cp config.example.env .env

# 2. Launch in native desktop mode
./run.sh

# 3. Launch in headless mode with isolated temporary storage
XIANYU_DB_PATH=/tmp/rustfish_dev.db \
XIANYU_PROFILES_DIR=/tmp/rustfish_dev_profiles \
XIANYU_BROWSER_DRY_RUN=1 \
cargo run -- --headless --port 8765
```

### 3. Pre-Submission Quality Checks

Every Pull Request must pass the same checks enforced by GitHub Actions CI:

```bash
# Formatting check
cargo fmt --all -- --check

# Clippy lints (zero warnings allowed)
cargo clippy --all-targets -- -D warnings

# Full test suite
cargo test

# JavaScript syntax check
node --check src/goofish_bridge.js && node --check web/app.js && node --check web/erp.js

# Shell script syntax check
bash -n run.sh && bash -n 启动锈鱼引擎.command
```

### 4. Privacy & Security Rules

Before pushing commits or uploading screenshots, make sure you NEVER include:

- `.env`, `data/`, `*.db`, `*.sqlite`, or any runtime database/profile files
- Real cookies, session tokens, LLM API keys, or webhook secrets
- Personal local filesystem paths or private account/buyer records

### 5. Pull Request Guidelines

1. Create a focused branch from `main` (e.g., `feat/your-feature`, `fix/your-bugfix`).
2. Follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).
3. Keep PRs concise and single-purpose, adding unit/integration tests for new behavior or bug fixes.
4. Clearly describe the motivation, key changes, and verification steps in the PR description.
