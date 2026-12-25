use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use tao::event_loop::EventLoopProxy;
use tokio::sync::oneshot;

use crate::models::{mask_proxy_url, validate_proxy_url, BrowserStatus};
use crate::native_webview::{
    account_window_position, deterministic_data_store_id as derive_data_store_id,
    dispatch_window_command, format_data_store_hex, is_native_gui_attached, WindowCommand,
    DEFAULT_ACCOUNT_WINDOW_URL, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH,
};
use crate::xianyu_worker::inspect_cookie_completeness;

/// 保留旧常量名以兼容既有调用方；当前版本已彻底移除外部 Chrome 依赖，全面切换至内置 macOS WKWebView
pub const DEFAULT_CHROME_BIN: &str = "builtin://macos-wkwebview";
pub const DEFAULT_TARGET_URL: &str = DEFAULT_ACCOUNT_WINDOW_URL;

pub type NativeWindowManager = MacChromeManager;

struct ManagedWindow {
    account_name: String,
    profile_dir: String,
    proxy_url: String,
    cmd: Vec<String>,
    window_mode: String,
    data_store_hex: String,
    login_detected: Option<bool>,
    active_url: Option<String>,
    last_cookie: Option<String>,
    last_cookie_count: usize,
    bridge_connected: bool,
}

#[derive(Debug, Clone, Default)]
struct BridgeRuntimeState {
    connected: bool,
    login_detected: Option<bool>,
    active_url: Option<String>,
}

fn count_cookie_pairs(cookie_header: &str) -> usize {
    cookie_header
        .split(';')
        .filter(|part| {
            part.split_once('=')
                .map(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
                .unwrap_or(false)
        })
        .count()
}

type CookieWaiterMap = HashMap<i64, Vec<oneshot::Sender<(String, String)>>>;

/// 应用内置原生 macOS WKWebView 多号独立小窗管理器
/// （保留 `MacChromeManager` 类型名并导出 `NativeWindowManager` 别名，保持 API 与测试 100% 兼容）
pub struct MacChromeManager {
    profiles_root: PathBuf,
    dry_run: bool,
    event_loop_proxy: Mutex<Option<EventLoopProxy<WindowCommand>>>,
    instances: Mutex<HashMap<i64, ManagedWindow>>,
    bridge_states: Mutex<HashMap<i64, BridgeRuntimeState>>,
    pending_cookie_waiters: Mutex<CookieWaiterMap>,
}

impl MacChromeManager {
    pub fn new(profiles_root: PathBuf, _chrome_bin: Option<String>, dry_run: bool) -> Self {
        Self {
            profiles_root,
            dry_run,
            event_loop_proxy: Mutex::new(None),
            instances: Mutex::new(HashMap::new()),
            bridge_states: Mutex::new(HashMap::new()),
            pending_cookie_waiters: Mutex::new(HashMap::new()),
        }
    }

    /// 注入主线程 `tao::event_loop::EventLoopProxy<WindowCommand>`，启用真机原生 WKWebView 弹窗
    pub fn attach_event_loop_proxy(&self, proxy: EventLoopProxy<WindowCommand>) {
        if let Ok(mut guard) = self.event_loop_proxy.lock() {
            *guard = Some(proxy);
        }
    }

    pub fn deterministic_data_store_id(account_id: i64) -> [u8; 16] {
        derive_data_store_id(account_id)
    }

    pub fn data_store_hex(account_id: i64) -> String {
        format_data_store_hex(&Self::deterministic_data_store_id(account_id))
    }

    /// 适配 13/14 寸 MacBook 逻辑屏宽（~1440px）的阶梯排布算法，避免窗口右侧溢出且坐标互异
    pub fn window_position_for(slot_index: i32) -> (i32, i32) {
        account_window_position(slot_index)
    }

    fn profile_dir_for(&self, account_id: i64) -> PathBuf {
        self.profiles_root.join(format!("account_{:02}", account_id))
    }

    fn has_direct_proxy(&self) -> bool {
        self.event_loop_proxy
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    fn current_window_mode(&self) -> &'static str {
        if !self.dry_run && (self.has_direct_proxy() || is_native_gui_attached()) {
            "native_webview"
        } else {
            "headless_sim"
        }
    }

    fn send_window_command(&self, cmd: WindowCommand) -> bool {
        if self.dry_run {
            return false;
        }
        if let Ok(guard) = self.event_loop_proxy.lock() {
            if let Some(ref proxy) = *guard {
                if proxy.send_event(cmd.clone()).is_ok() {
                    return true;
                }
            }
        }
        dispatch_window_command(cmd)
    }

    fn build_native_window_spec(
        &self,
        account_id: i64,
        slot_index: i32,
        proxy_url: &str,
        target_url: &str,
        data_store_hex: &str,
    ) -> Result<Vec<String>, String> {
        let trimmed_proxy = proxy_url.trim();
        validate_proxy_url(trimmed_proxy)?;

        let profile_dir = self.profile_dir_for(account_id);
        let _ = std::fs::create_dir_all(&profile_dir);

        let (pos_x, pos_y) = Self::window_position_for(slot_index);
        let effective_url = if target_url.trim().is_empty() {
            DEFAULT_TARGET_URL
        } else {
            target_url.trim()
        };

        let mut spec = vec![
            "native-wkwebview".to_string(),
            format!("--account-id={account_id}"),
            format!("--data-store-id={data_store_hex}"),
            format!("--user-data-dir={}", profile_dir.display()),
            format!(
                "--window-size={},{}",
                DEFAULT_WINDOW_WIDTH as i32, DEFAULT_WINDOW_HEIGHT as i32
            ),
            format!("--window-position={pos_x},{pos_y}"),
            format!("--url={effective_url}"),
        ];

        if !trimmed_proxy.is_empty() {
            spec.push(format!("--proxy-server={}", mask_proxy_url(trimmed_proxy)));
        }

        Ok(spec)
    }

    pub fn build_launch_cmd(
        &self,
        account_id: i64,
        slot_index: i32,
        proxy_url: &str,
        target_url: &str,
    ) -> Vec<String> {
        let hex = Self::data_store_hex(account_id);
        self.build_native_window_spec(account_id, slot_index, proxy_url, target_url, &hex)
            .unwrap_or_default()
    }

    /// 打开指定账号的应用内置独立 WKWebView 小窗口（支持指定店铺名与初始 URL，默认 `https://www.goofish.com/im`）
    pub fn launch_account_window(
        &self,
        account_id: i64,
        account_name: &str,
        slot_index: i32,
        proxy_url: &str,
        url: Option<&str>,
    ) -> BrowserStatus {
        let trimmed_proxy = proxy_url.trim();
        let masked_proxy = mask_proxy_url(trimmed_proxy);
        let profile_dir = self.profile_dir_for(account_id).display().to_string();
        let data_store_id = Self::deterministic_data_store_id(account_id);
        let data_store_hex = format_data_store_hex(&data_store_id);
        let window_mode = self.current_window_mode().to_string();
        let effective_url = url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_TARGET_URL)
            .to_string();
        let display_name = if account_name.trim().is_empty() {
            format!("账号 #{account_id}")
        } else {
            account_name.trim().to_string()
        };

        if let Err(err) = validate_proxy_url(trimmed_proxy) {
            return BrowserStatus {
                account_id,
                running: false,
                pid: None,
                profile_dir,
                proxy_url: masked_proxy,
                cmd: Vec::new(),
                message: format!("代理格式非法，已阻止打开内置小窗以防直连串 IP：{err}"),
                debug_port: None,
                login_detected: None,
                active_url: None,
                window_mode,
                data_store_hex: Some(data_store_hex),
                bridge_connected: false,
            };
        }

        let spec = match self.build_native_window_spec(
            account_id,
            slot_index,
            trimmed_proxy,
            &effective_url,
            &data_store_hex,
        ) {
            Ok(s) => s,
            Err(err) => {
                return BrowserStatus {
                    account_id,
                    running: false,
                    pid: None,
                    profile_dir,
                    proxy_url: masked_proxy,
                    cmd: Vec::new(),
                    message: format!("构造内置小窗配置失败：{err}"),
                    debug_port: None,
                    login_detected: None,
                    active_url: None,
                    window_mode,
                    data_store_hex: Some(data_store_hex),
                    bridge_connected: false,
                };
            }
        };

        let dispatched = self.send_window_command(WindowCommand::OpenAccountWindow {
            account_id,
            account_name: display_name.clone(),
            slot_index,
            proxy_url: trimmed_proxy.to_string(),
            url: effective_url.clone(),
            data_store_id,
        });

        let actual_mode = if dispatched {
            "native_webview".to_string()
        } else {
            "headless_sim".to_string()
        };

        let prev_bridge = self
            .bridge_states
            .lock()
            .ok()
            .and_then(|g| g.get(&account_id).cloned())
            .unwrap_or_default();

        let app_pid = std::process::id();
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard.get_mut(&account_id) {
            existing.account_name = display_name;
            existing.proxy_url = masked_proxy.clone();
            existing.cmd = spec.clone();
            existing.window_mode = actual_mode.clone();
            existing.active_url = Some(effective_url.clone());

            return BrowserStatus {
                account_id,
                running: true,
                pid: Some(app_pid),
                profile_dir: existing.profile_dir.clone(),
                proxy_url: existing.proxy_url.clone(),
                cmd: existing.cmd.clone(),
                message: if dispatched {
                    "已聚焦应用内置闲鱼独立小窗（macOS 原生 WKWebView）".to_string()
                } else {
                    "内置独立小窗已在无头/模拟模式下运行".to_string()
                },
                debug_port: None,
                login_detected: existing.login_detected,
                active_url: existing.active_url.clone(),
                window_mode: existing.window_mode.clone(),
                data_store_hex: Some(existing.data_store_hex.clone()),
                bridge_connected: existing.bridge_connected || prev_bridge.connected,
            };
        }

        let initial_login = prev_bridge.login_detected.or(Some(false));
        let managed = ManagedWindow {
            account_name: display_name,
            profile_dir: profile_dir.clone(),
            proxy_url: masked_proxy.clone(),
            cmd: spec.clone(),
            window_mode: actual_mode.clone(),
            data_store_hex: data_store_hex.clone(),
            login_detected: initial_login,
            active_url: Some(effective_url.clone()),
            last_cookie: None,
            last_cookie_count: 0,
            bridge_connected: prev_bridge.connected,
        };
        guard.insert(account_id, managed);

        let short_hex = &data_store_hex[..8];
        let message = if dispatched {
            format!("已打开应用内置闲鱼小窗（独立持久化沙箱 {short_hex}…）")
        } else {
            format!("无头/模拟模式：已登记应用内置闲鱼小窗（独立沙箱 {short_hex}…）")
        };

        BrowserStatus {
            account_id,
            running: true,
            pid: Some(app_pid),
            profile_dir,
            proxy_url: masked_proxy,
            cmd: spec,
            message,
            debug_port: None,
            login_detected: initial_login,
            active_url: Some(effective_url),
            window_mode: actual_mode,
            data_store_hex: Some(data_store_hex),
            bridge_connected: prev_bridge.connected,
        }
    }

    pub fn launch_account(
        &self,
        account_id: i64,
        slot_index: i32,
        proxy_url: &str,
    ) -> BrowserStatus {
        self.launch_account_window(
            account_id,
            &format!("账号 #{account_id}"),
            slot_index,
            proxy_url,
            None,
        )
    }

    pub fn stop_account(&self, account_id: i64) -> BrowserStatus {
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let default_profile = self.profile_dir_for(account_id).display().to_string();
        let default_hex = Self::data_store_hex(account_id);
        let default_mode = self.current_window_mode().to_string();

        if let Ok(mut bguard) = self.bridge_states.lock() {
            bguard.remove(&account_id);
        }

        if let Some(managed) = guard.remove(&account_id) {
            drop(guard);
            let _ = self.send_window_command(WindowCommand::CloseAccountWindow { account_id });
            self.clear_cookie_waiters(account_id);
            BrowserStatus {
                account_id,
                running: false,
                pid: None,
                profile_dir: managed.profile_dir,
                proxy_url: managed.proxy_url,
                cmd: Vec::new(),
                message: format!("内置小窗「{}」已关闭", managed.account_name),
                debug_port: None,
                login_detected: None,
                active_url: None,
                window_mode: managed.window_mode,
                data_store_hex: Some(managed.data_store_hex),
                bridge_connected: false,
            }
        } else {
            BrowserStatus {
                account_id,
                running: false,
                pid: None,
                profile_dir: default_profile,
                proxy_url: String::new(),
                cmd: Vec::new(),
                message: "内置小窗未打开".to_string(),
                debug_port: None,
                login_detected: None,
                active_url: None,
                window_mode: default_mode,
                data_store_hex: Some(default_hex),
                bridge_connected: false,
            }
        }
    }

    pub fn launch_batch(&self, accounts: &[(i64, i32, String)]) -> Vec<BrowserStatus> {
        accounts
            .iter()
            .map(|(account_id, slot_index, proxy_url)| {
                self.launch_account(*account_id, *slot_index, proxy_url)
            })
            .collect()
    }

    pub fn launch_batch_named(&self, accounts: &[(i64, String, i32, String)]) -> Vec<BrowserStatus> {
        accounts
            .iter()
            .map(|(account_id, name, slot_index, proxy_url)| {
                self.launch_account_window(*account_id, name, *slot_index, proxy_url, None)
            })
            .collect()
    }

    pub fn stop_all(&self) -> Vec<BrowserStatus> {
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let mut ids: Vec<i64> = guard.keys().copied().collect();
        ids.sort_unstable();

        let mut results = Vec::with_capacity(ids.len());
        for account_id in ids {
            if let Some(managed) = guard.remove(&account_id) {
                results.push(BrowserStatus {
                    account_id,
                    running: false,
                    pid: None,
                    profile_dir: managed.profile_dir,
                    proxy_url: managed.proxy_url,
                    cmd: Vec::new(),
                    message: format!("内置小窗「{}」已关闭", managed.account_name),
                    debug_port: None,
                    login_detected: None,
                    active_url: None,
                    window_mode: managed.window_mode,
                    data_store_hex: Some(managed.data_store_hex),
                    bridge_connected: false,
                });
            }
        }
        drop(guard);

        if let Ok(mut bguard) = self.bridge_states.lock() {
            bguard.clear();
        }
        if !results.is_empty() {
            let _ = self.send_window_command(WindowCommand::CloseAllAccountWindows);
        }
        if let Ok(mut waiters) = self.pending_cookie_waiters.lock() {
            waiters.clear();
        }
        results
    }

    /// 打开应用内置紧凑「迷你聊单小窗」
    pub fn open_mini_chat(
        &self,
        account_id: Option<i64>,
        title: String,
        url: String,
        always_on_top: bool,
    ) -> (bool, String) {
        let dispatched = self.send_window_command(WindowCommand::OpenMiniChatWindow {
            account_id,
            title,
            url: url.clone(),
            always_on_top,
        });
        if dispatched {
            (true, format!("已打开应用内置迷你聊单小窗：{url}"))
        } else {
            (
                false,
                format!("当前为无头/测试模式，未挂载 macOS 原生窗口（目标地址：{url}）"),
            )
        }
    }

    /// 主线程捕获到用户手动点击某个账号子窗关闭按钮时回调：仅将该账号置为关闭，不影响主控台及其他窗口
    pub fn on_native_window_closed(&self, account_id: i64) -> Option<BrowserStatus> {
        if let Ok(mut bguard) = self.bridge_states.lock() {
            bguard.remove(&account_id);
        }
        let mut guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let managed = guard.remove(&account_id)?;
        drop(guard);
        self.clear_cookie_waiters(account_id);

        Some(BrowserStatus {
            account_id,
            running: false,
            pid: None,
            profile_dir: managed.profile_dir,
            proxy_url: managed.proxy_url,
            cmd: Vec::new(),
            message: format!("内置小窗「{}」已由用户手动关闭", managed.account_name),
            debug_port: None,
            login_detected: None,
            active_url: None,
            window_mode: managed.window_mode,
            data_store_hex: Some(managed.data_store_hex),
            bridge_connected: false,
        })
    }

    /// 页面加载完成后刷新活跃 URL
    pub fn update_active_url(&self, account_id: i64, url: String) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.instances.lock() {
            if let Some(managed) = guard.get_mut(&account_id) {
                managed.active_url = Some(trimmed.to_string());
            }
        }
        if let Ok(mut bguard) = self.bridge_states.lock() {
            let entry = bguard.entry(account_id).or_default();
            entry.active_url = Some(trimmed.to_string());
        }
    }

    /// 更新内置 WKWebView 双向桥接在线态与登录态（供 `process_bridge_event` 及 IPC 回调调用）
    pub fn set_bridge_state(
        &self,
        account_id: i64,
        connected: bool,
        login_detected: Option<bool>,
        active_url: Option<String>,
    ) {
        let clean_url = active_url
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty());

        if let Ok(mut bguard) = self.bridge_states.lock() {
            let entry = bguard.entry(account_id).or_default();
            entry.connected = connected;
            if let Some(logged) = login_detected {
                entry.login_detected = Some(logged);
            }
            if let Some(ref url) = clean_url {
                entry.active_url = Some(url.clone());
            }
        }

        if let Ok(mut guard) = self.instances.lock() {
            if let Some(managed) = guard.get_mut(&account_id) {
                managed.bridge_connected = connected;
                if let Some(logged) = login_detected {
                    managed.login_detected = Some(logged);
                }
                if let Some(url) = clean_url {
                    managed.active_url = Some(url);
                }
            }
        }
    }

    pub fn is_bridge_connected(&self, account_id: i64) -> bool {
        let from_instance = self
            .instances
            .lock()
            .ok()
            .and_then(|g| g.get(&account_id).map(|m| m.bridge_connected))
            .unwrap_or(false);
        if from_instance {
            return true;
        }
        self.bridge_states
            .lock()
            .ok()
            .and_then(|g| g.get(&account_id).map(|b| b.connected))
            .unwrap_or(false)
    }

    pub fn is_window_running(&self, account_id: i64) -> bool {
        self.instances
            .lock()
            .map(|g| g.contains_key(&account_id))
            .unwrap_or(false)
    }

    /// 下行便捷方法：触发内置小窗同步真实商品
    pub fn trigger_sync_products(&self, account_id: i64, clear_demo: bool) -> bool {
        self.send_window_command(WindowCommand::SyncRealProducts {
            account_id,
            clear_demo,
        })
    }

    /// 下行便捷方法：触发内置小窗同步真实聊天
    pub fn trigger_sync_chats(&self, account_id: i64, clear_demo: bool) -> bool {
        self.send_window_command(WindowCommand::SyncRealChats {
            account_id,
            clear_demo,
        })
    }

    /// 下行便捷方法：一键触发内置小窗同步登录态 + 真实商品 + 真实聊天
    pub fn trigger_sync_all(&self, account_id: i64, clear_demo: bool) -> bool {
        self.send_window_command(WindowCommand::SyncAllRealData {
            account_id,
            clear_demo,
        })
    }

    /// 下行便捷方法：发送真实消息到内置小窗
    pub fn send_real_message(
        &self,
        account_id: i64,
        session_id: Option<String>,
        buyer_name: String,
        content: String,
    ) -> bool {
        self.send_window_command(WindowCommand::SendRealMessage {
            account_id,
            session_id,
            buyer_name,
            content,
        })
    }

    /// 下行便捷方法：触发内置小窗擦亮真实商品
    pub fn polish_real_product(
        &self,
        account_id: i64,
        product_id: i64,
        external_item_id: String,
    ) -> bool {
        self.send_window_command(WindowCommand::PolishRealProduct {
            account_id,
            product_id,
            external_item_id,
        })
    }

    /// 接收来自内置 WKWebView（WKHTTPCookieStore 或 `window.ipc.postMessage`）的 URL 与 Cookie 回传
    /// 返回 `(cookie_count, login_detected)`
    pub fn on_ipc_cookie_report(
        &self,
        account_id: i64,
        url: String,
        cookie: String,
    ) -> (usize, bool) {
        let trimmed_url = url.trim().to_string();
        let trimmed_cookie = cookie.trim().to_string();
        let cookie_count = count_cookie_pairs(&trimmed_cookie);
        let (login_detected, _) = inspect_cookie_completeness(&trimmed_cookie);

        if let Ok(mut guard) = self.instances.lock() {
            if let Some(managed) = guard.get_mut(&account_id) {
                if !trimmed_url.is_empty() {
                    managed.active_url = Some(trimmed_url.clone());
                }
                if cookie_count > 0 {
                    // 若新上报包含更多 cookie 或更完整登录态，则合并更新，防止 document.cookie 覆盖 HttpOnly cookie
                    let should_replace = managed.last_cookie.is_none()
                        || login_detected
                        || cookie_count >= managed.last_cookie_count;
                    if should_replace {
                        managed.last_cookie = Some(trimmed_cookie.clone());
                        managed.last_cookie_count = cookie_count;
                    }
                    managed.login_detected =
                        Some(login_detected || managed.login_detected.unwrap_or(false));
                } else if managed.login_detected.is_none() {
                    managed.login_detected = Some(false);
                }
            }
        }

        if let Ok(mut waiters) = self.pending_cookie_waiters.lock() {
            if let Some(list) = waiters.remove(&account_id) {
                for tx in list {
                    let _ = tx.send((trimmed_url.clone(), trimmed_cookie.clone()));
                }
            }
        }

        (cookie_count, login_detected)
    }

    fn clear_cookie_waiters(&self, account_id: i64) {
        if let Ok(mut waiters) = self.pending_cookie_waiters.lock() {
            waiters.remove(&account_id);
        }
    }

    /// 原生窗口关闭通过 EventLoop 事件实时回调 `on_native_window_closed`，此处保留签名兼容旧 watchdog
    pub fn poll_exited_accounts(&self) -> Vec<BrowserStatus> {
        Vec::new()
    }

    pub fn get_status(&self, account_id: i64) -> BrowserStatus {
        let guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let bridge_state = self
            .bridge_states
            .lock()
            .ok()
            .and_then(|g| g.get(&account_id).cloned())
            .unwrap_or_default();
        let default_profile = self.profile_dir_for(account_id).display().to_string();
        let default_hex = Self::data_store_hex(account_id);
        let default_mode = self.current_window_mode().to_string();

        if let Some(managed) = guard.get(&account_id) {
            let bridge_connected = managed.bridge_connected || bridge_state.connected;
            let login_detected = if bridge_connected && bridge_state.login_detected == Some(true) {
                Some(true)
            } else {
                managed.login_detected.or(bridge_state.login_detected)
            };
            return BrowserStatus {
                account_id,
                running: true,
                pid: Some(std::process::id()),
                profile_dir: managed.profile_dir.clone(),
                proxy_url: managed.proxy_url.clone(),
                cmd: managed.cmd.clone(),
                message: if bridge_connected {
                    "内置小窗实时桥接在线".to_string()
                } else if managed.window_mode == "native_webview" {
                    "内置原生小窗运行中".to_string()
                } else {
                    "无头/模拟模式：内置小窗运行中".to_string()
                },
                debug_port: None,
                login_detected,
                active_url: managed.active_url.clone().or(bridge_state.active_url),
                window_mode: managed.window_mode.clone(),
                data_store_hex: Some(managed.data_store_hex.clone()),
                bridge_connected,
            };
        }

        BrowserStatus {
            account_id,
            running: false,
            pid: None,
            profile_dir: default_profile,
            proxy_url: String::new(),
            cmd: Vec::new(),
            message: if bridge_state.connected {
                "内置小窗实时桥接在线".to_string()
            } else {
                "未打开".to_string()
            },
            debug_port: None,
            login_detected: bridge_state.login_detected,
            active_url: bridge_state.active_url,
            window_mode: default_mode,
            data_store_hex: Some(default_hex),
            bridge_connected: bridge_state.connected,
        }
    }

    pub fn count_running(&self) -> usize {
        self.instances
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// 兼容探测接口：返回 `Some((active_url, is_native_gui))`
    pub async fn probe_cdp_state(&self, account_id: i64) -> Option<(Option<String>, bool)> {
        let guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
        let managed = guard.get(&account_id)?;
        let is_native = managed.window_mode == "native_webview";
        Some((managed.active_url.clone(), is_native))
    }

    /// 向内置 WKWebView 发起实时 Cookie & 登录态同步
    /// 返回 `Ok((cookie_header, cookie_count, login_detected, active_url))`
    pub async fn sync_window_cookie(
        &self,
        account_id: i64,
    ) -> Result<(String, usize, bool, Option<String>), String> {
        let (is_native, cached_cookie, cached_url, bridge_logged_in) = {
            let guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
            let Some(managed) = guard.get(&account_id) else {
                return Err(
                    "该账号内置小窗尚未打开，请先点击「打开内置小窗」并扫码登录闲鱼".to_string(),
                );
            };
            (
                managed.window_mode == "native_webview",
                managed.last_cookie.clone(),
                managed.active_url.clone(),
                managed.bridge_connected && managed.login_detected == Some(true),
            )
        };

        if is_native {
            let (tx, rx) = oneshot::channel::<(String, String)>();
            if let Ok(mut waiters) = self.pending_cookie_waiters.lock() {
                waiters.entry(account_id).or_default().push(tx);
            }

            let sent = self.send_window_command(WindowCommand::RequestCookieSync { account_id });
            if sent {
                if let Ok(Ok((reported_url, reported_cookie))) =
                    tokio::time::timeout(Duration::from_secs(3), rx).await
                {
                    let (final_cookie, final_url, live_bridge) = {
                        let guard = self.instances.lock().unwrap_or_else(|e| e.into_inner());
                        let managed = guard.get(&account_id);
                        let cookie_val = managed
                            .and_then(|m| m.last_cookie.clone())
                            .filter(|c| !c.trim().is_empty())
                            .unwrap_or(reported_cookie);
                        let url_val = managed
                            .and_then(|m| m.active_url.clone())
                            .or_else(|| {
                                if reported_url.trim().is_empty() {
                                    None
                                } else {
                                    Some(reported_url)
                                }
                            });
                        let live = managed
                            .map(|m| m.bridge_connected && m.login_detected == Some(true))
                            .unwrap_or(false);
                        (cookie_val, url_val, live)
                    };
                    let cookie_count = count_cookie_pairs(&final_cookie);
                    let (cookie_ok, _) = inspect_cookie_completeness(&final_cookie);
                    return Ok((final_cookie, cookie_count, cookie_ok || live_bridge, final_url));
                }
            }

            if let Some(cookie_val) = cached_cookie.filter(|c| !c.trim().is_empty()) {
                let cookie_count = count_cookie_pairs(&cookie_val);
                let (cookie_ok, _) = inspect_cookie_completeness(&cookie_val);
                return Ok((
                    cookie_val,
                    cookie_count,
                    cookie_ok || bridge_logged_in,
                    cached_url,
                ));
            }

            return Ok((String::new(), 0, bridge_logged_in, cached_url));
        }

        // 无头/模拟模式：若已通过 IPC 回调注入过样本 Cookie（用于测试验证），则直接返回
        if let Some(cookie_val) = cached_cookie.filter(|c| !c.trim().is_empty()) {
            let cookie_count = count_cookie_pairs(&cookie_val);
            let (cookie_ok, _) = inspect_cookie_completeness(&cookie_val);
            return Ok((
                cookie_val,
                cookie_count,
                cookie_ok || bridge_logged_in,
                cached_url,
            ));
        }

        if bridge_logged_in {
            return Ok((String::new(), 0, true, cached_url));
        }

        Err(
            "当前处于无头/模拟模式（headless_sim），未挂载 macOS 原生 WKWebView 窗口，无法读取实机闲鱼 Cookie；请以桌面原生模式打开内置闲鱼小窗并扫码登录后再同步"
                .to_string(),
        )
    }

    /// 兼容旧方法名，底层直接走内置 WKWebView 同步
    pub async fn extract_goofish_cookies(
        &self,
        account_id: i64,
    ) -> Result<(String, usize, bool, Option<String>), String> {
        self.sync_window_cookie(account_id).await
    }
}

impl Drop for MacChromeManager {
    fn drop(&mut self) {
        let _ = self.stop_all();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_native_window_isolation_proxy_masking_and_zero_chrome() {
        let tmp = TempDir::new().expect("temp dir");
        let mgr = NativeWindowManager::new(tmp.path().to_path_buf(), None, true);

        // 非法代理必须拒绝启动
        let bad = mgr.launch_account(1, 1, "not-a-proxy://??");
        assert!(!bad.running);
        assert!(bad.message.contains("代理格式非法"));

        // 5 个账号独立沙箱 data_store_id 确定性且互不冲突
        let accounts: Vec<(i64, String, i32, String)> = (1..=5)
            .map(|i| {
                (
                    i as i64,
                    format!("闲鱼{i}号"),
                    i,
                    format!("http://alice{i}:secret123@127.0.0.1:{}", 18080 + i),
                )
            })
            .collect();
        let statuses = mgr.launch_batch_named(&accounts);
        assert_eq!(statuses.len(), 5);
        assert_eq!(mgr.count_running(), 5);

        let mut store_hexes = HashSet::new();
        let mut positions = HashSet::new();
        for (idx, st) in statuses.iter().enumerate() {
            let aid = (idx + 1) as i64;
            assert!(st.running);
            assert_eq!(st.window_mode, "headless_sim");
            assert!(st.debug_port.is_none());
            assert_eq!(st.active_url.as_deref(), Some(DEFAULT_ACCOUNT_WINDOW_URL));
            let hex = st
                .data_store_hex
                .clone()
                .expect("should carry deterministic data_store_hex");
            assert_eq!(hex, NativeWindowManager::data_store_hex(aid));
            assert!(store_hexes.insert(hex));
            assert!(!st.proxy_url.contains("secret123"));
            assert!(!st.cmd.iter().any(|a| a.contains("secret123")));
            assert!(!st.cmd.iter().any(|a| a.contains("Google Chrome")));
            assert!(st.cmd.iter().any(|a| a == "native-wkwebview"));
            let pos = st
                .cmd
                .iter()
                .find(|a| a.starts_with("--window-position="))
                .expect("window position")
                .clone();
            assert!(positions.insert(pos));
        }

        // 关闭单窗不影响其他 4 个窗口
        let closed = mgr.on_native_window_closed(3).expect("should close #3");
        assert!(!closed.running);
        assert_eq!(mgr.count_running(), 4);
        assert!(mgr.get_status(1).running);
        assert!(!mgr.get_status(3).running);

        // 窗口坐标在 13/14 寸屏右侧不溢出（x + 480 <= 1440）
        for slot in 1..=10 {
            let (x, _) = MacChromeManager::window_position_for(slot);
            assert!(x + 480 <= 1440, "slot {slot} x={x} overflows 1440px");
        }
    }

    #[tokio::test]
    async fn test_ipc_cookie_report_and_headless_sync() {
        let tmp = TempDir::new().expect("temp dir");
        let mgr = MacChromeManager::new(tmp.path().to_path_buf(), None, true);
        let st = mgr.launch_account(2, 2, "");
        assert!(st.running);

        // 无 Cookie 上报时，headless_sim 给出清晰提示
        let err = mgr.sync_window_cookie(2).await.unwrap_err();
        assert!(err.contains("headless_sim"));

        // 模拟内置 WKWebView IPC 上报登录 Cookie
        let (cnt, logged_in) = mgr.on_ipc_cookie_report(
            2,
            "https://www.goofish.com/im".to_string(),
            "unb=123456; cookie2=abc987; _tb_token_=tok111".to_string(),
        );
        assert_eq!(cnt, 3);
        assert!(logged_in);

        let (cookie_header, count, detected, url) =
            mgr.extract_goofish_cookies(2).await.expect("should sync");
        assert_eq!(count, 3);
        assert!(detected);
        assert_eq!(url.as_deref(), Some("https://www.goofish.com/im"));
        assert!(cookie_header.contains("unb=123456"));

        // 验证桥接在线状态设置与清理
        assert!(mgr.is_window_running(2));
        assert!(!mgr.is_bridge_connected(2));
        mgr.set_bridge_state(
            2,
            true,
            Some(true),
            Some("https://www.goofish.com/personal".to_string()),
        );
        assert!(mgr.is_bridge_connected(2));
        let updated_status = mgr.get_status(2);
        assert!(updated_status.bridge_connected);
        assert_eq!(updated_status.login_detected, Some(true));
        assert_eq!(
            updated_status.active_url.as_deref(),
            Some("https://www.goofish.com/personal")
        );

        let stopped = mgr.stop_account(2);
        assert!(!stopped.running);
        assert!(!stopped.bridge_connected);
        assert!(!mgr.is_bridge_connected(2));
    }
}
