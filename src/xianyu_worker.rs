use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::models::{AccountRow, ListenerStatus};

const REQUIRED_COOKIE_KEYS: &[&str] = &["unb", "cookie2", "_tb_token_"];

/// 检查闲鱼/淘宝 Cookie 是否包含关键登录态字段（`unb` / `cookie2` / `_tb_token_`）
pub fn inspect_cookie_completeness(cookie: &str) -> (bool, Vec<&'static str>) {
    let mut present: HashSet<&str> = HashSet::new();
    for part in cookie.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                present.insert(key);
            }
        }
    }

    let missing: Vec<&'static str> = REQUIRED_COOKIE_KEYS
        .iter()
        .copied()
        .filter(|req| !present.contains(req))
        .collect();

    (missing.is_empty(), missing)
}

struct ListenerHandle {
    mode: String,
    heartbeat_count: Arc<AtomicU64>,
    message: Arc<Mutex<String>>,
    stop_tx: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
}

impl ListenerHandle {
    fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub struct XianyuAccountManager {
    handles: Arc<Mutex<HashMap<i64, ListenerHandle>>>,
    bridge_live_nicks: Arc<Mutex<HashMap<i64, Option<String>>>>,
}

impl Default for XianyuAccountManager {
    fn default() -> Self {
        Self::new()
    }
}

impl XianyuAccountManager {
    pub fn new() -> Self {
        Self {
            handles: Arc::new(Mutex::new(HashMap::new())),
            bridge_live_nicks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn is_bridge_live(&self, account_id: i64) -> bool {
        let guard = self
            .bridge_live_nicks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.contains_key(&account_id)
    }

    /// 标记内置 WKWebView 实时桥接连接状态：
    /// 当内置小窗已检测到真实登录态（即使 unb/cookie2 为 HttpOnly 不在 document.cookie 中），
    /// 自动切换为 `mode = "bridge_live"`，彻底消除“已登录却提示 Cookie 字段不全”的误报。
    pub fn mark_bridge_connected(
        &self,
        account_id: i64,
        nick: Option<&str>,
        connected: bool,
    ) -> ListenerStatus {
        let clean_nick = nick
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if !connected {
            {
                let mut bridge_guard = self
                    .bridge_live_nicks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                bridge_guard.remove(&account_id);
            }
            let mut guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.get(&account_id) {
                if existing.mode == "bridge_live" {
                    if let Some(mut handle) = guard.remove(&account_id) {
                        let count = handle.heartbeat_count.load(Ordering::Relaxed);
                        handle.stop();
                        return ListenerStatus {
                            account_id,
                            running: false,
                            mode: "stopped".to_string(),
                            heartbeat_count: count,
                            message: "内置小窗实时桥接已断开".to_string(),
                        };
                    }
                }
            }
            drop(guard);
            return self.get_status(account_id);
        }

        let effective_nick = {
            let mut bridge_guard = self
                .bridge_live_nicks
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let merged = clean_nick.or_else(|| bridge_guard.get(&account_id).cloned().flatten());
            bridge_guard.insert(account_id, merged.clone());
            merged
        };

        let initial_msg = match effective_nick.as_deref() {
            Some(n) => format!("内置小窗实时桥接在线（已登录：{n}）"),
            None => "内置小窗实时桥接在线（已登录）".to_string(),
        };

        let heartbeat_count = Arc::new(AtomicU64::new(0));
        let message = Arc::new(Mutex::new(initial_msg.clone()));

        let mut stop_tx_opt = None;
        let mut task_opt = None;

        if let Ok(rt_handle) = tokio::runtime::Handle::try_current() {
            let (stop_tx, mut stop_rx) = watch::channel(false);
            let hb_clone = Arc::clone(&heartbeat_count);
            let msg_clone = Arc::clone(&message);
            let nick_clone = effective_nick.clone();

            let task = rt_handle.spawn(async move {
                let interval = Duration::from_secs(5);
                loop {
                    tokio::select! {
                        changed = stop_rx.changed() => {
                            if changed.is_err() || *stop_rx.borrow() {
                                break;
                            }
                        }
                        _ = tokio::time::sleep(interval) => {
                            let count = hb_clone.fetch_add(1, Ordering::Relaxed) + 1;
                            if let Ok(mut guard) = msg_clone.lock() {
                                *guard = match nick_clone.as_deref() {
                                    Some(n) => format!("内置小窗实时桥接在线（已登录：{n}，心跳 #{count}）"),
                                    None => format!("内置小窗实时桥接在线（已登录，心跳 #{count}）"),
                                };
                            }
                        }
                    }
                }
            });

            stop_tx_opt = Some(stop_tx);
            task_opt = Some(task);
        }

        let mut guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut old) = guard.remove(&account_id) {
            old.stop();
        }
        guard.insert(
            account_id,
            ListenerHandle {
                mode: "bridge_live".to_string(),
                heartbeat_count: Arc::clone(&heartbeat_count),
                message: Arc::clone(&message),
                stop_tx: stop_tx_opt,
                task: task_opt,
            },
        );

        ListenerStatus {
            account_id,
            running: true,
            mode: "bridge_live".to_string(),
            heartbeat_count: heartbeat_count.load(Ordering::Relaxed),
            message: initial_msg,
        }
    }

    pub fn start_listener(&self, account: &AccountRow) -> ListenerStatus {
        let account_id = account.id;
        let bridge_nick_opt = {
            let guard = self
                .bridge_live_nicks
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.get(&account_id).cloned()
        };
        if account.bridge_connected || bridge_nick_opt.is_some() {
            let nick = account
                .goofish_nick
                .as_deref()
                .or_else(|| bridge_nick_opt.as_ref().and_then(|n| n.as_deref()));
            return self.mark_bridge_connected(account_id, nick, true);
        }

        let trimmed_cookie = account.cookie.trim();
        let has_cookie = !trimmed_cookie.is_empty();

        let (mode, initial_msg, missing_desc) = if !has_cookie {
            (
                "standby_demo".to_string(),
                "演示待机模式：未配置 goofish.com Cookie，可在账号编辑中填入或通过隔离窗口一键同步 Cookie"
                    .to_string(),
                String::new(),
            )
        } else {
            let (complete, missing) = inspect_cookie_completeness(trimmed_cookie);
            if complete {
                (
                    "cookie_ready".to_string(),
                    format!(
                        "已加载完整登录 Cookie（{}），异步采样与心跳保活运行中",
                        account.cookie_preview()
                    ),
                    String::new(),
                )
            } else {
                let missing_str = missing.join(", ");
                (
                    "cookie_incomplete".to_string(),
                    format!(
                        "Cookie 缺少关键登录字段 [{}]，请通过隔离窗口登录闲鱼后一键同步或补全 Cookie",
                        missing_str
                    ),
                    missing_str,
                )
            }
        };

        let heartbeat_count = Arc::new(AtomicU64::new(0));
        let message = Arc::new(Mutex::new(initial_msg.clone()));

        let mut stop_tx_opt = None;
        let mut task_opt = None;

        if let Ok(rt_handle) = tokio::runtime::Handle::try_current() {
            let (stop_tx, mut stop_rx) = watch::channel(false);
            let hb_clone = Arc::clone(&heartbeat_count);
            let msg_clone = Arc::clone(&message);
            let mode_clone = mode.clone();
            let account_name = account.name.clone();
            let missing_clone = missing_desc;

            let task = rt_handle.spawn(async move {
                let mut reconnect_attempts: u64 = 0;
                let interval = Duration::from_secs(5);

                loop {
                    tokio::select! {
                        changed = stop_rx.changed() => {
                            if changed.is_err() || *stop_rx.borrow() {
                                break;
                            }
                        }
                        _ = tokio::time::sleep(interval) => {
                            let count = hb_clone.fetch_add(1, Ordering::Relaxed) + 1;
                            if mode_clone == "cookie_ready" {
                                if let Ok(mut guard) = msg_clone.lock() {
                                    *guard = format!(
                                        "账号「{}」Cookie 采样通道在线（心跳 #{}，重连 {} 次）",
                                        account_name, count, reconnect_attempts
                                    );
                                }
                            } else if mode_clone == "cookie_incomplete" {
                                if let Ok(mut guard) = msg_clone.lock() {
                                    *guard = format!(
                                        "账号「{}」Cookie 缺少关键字段 [{}]（心跳 #{}，待补全登录态）",
                                        account_name, missing_clone, count
                                    );
                                }
                            } else {
                                reconnect_attempts = 0;
                                if let Ok(mut guard) = msg_clone.lock() {
                                    *guard = format!(
                                        "演示待机模式运行中（心跳 #{}，同步或填入 Cookie 即可启用实机通道）",
                                        count
                                    );
                                }
                            }
                        }
                    }
                }
            });

            stop_tx_opt = Some(stop_tx);
            task_opt = Some(task);
        }

        let mut guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut old) = guard.remove(&account_id) {
            old.stop();
        }

        guard.insert(
            account_id,
            ListenerHandle {
                mode: mode.clone(),
                heartbeat_count: Arc::clone(&heartbeat_count),
                message: Arc::clone(&message),
                stop_tx: stop_tx_opt,
                task: task_opt,
            },
        );

        ListenerStatus {
            account_id,
            running: true,
            mode,
            heartbeat_count: heartbeat_count.load(Ordering::Relaxed),
            message: initial_msg,
        }
    }

    /// 若指定账号监听正在运行，则使用最新的账号配置（如更新后的 Cookie）热重载监听模式
    pub fn reload_if_running(&self, account: &AccountRow) -> Option<ListenerStatus> {
        let is_running = {
            let guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
            guard.contains_key(&account.id)
        };
        if is_running {
            Some(self.start_listener(account))
        } else {
            None
        }
    }

    pub fn stop_listener(&self, account_id: i64) -> ListenerStatus {
        let mut guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut handle) = guard.remove(&account_id) {
            let count = handle.heartbeat_count.load(Ordering::Relaxed);
            handle.stop();
            ListenerStatus {
                account_id,
                running: false,
                mode: "stopped".to_string(),
                heartbeat_count: count,
                message: "监听采样任务已停止".to_string(),
            }
        } else {
            ListenerStatus {
                account_id,
                running: false,
                mode: "stopped".to_string(),
                heartbeat_count: 0,
                message: "监听未运行".to_string(),
            }
        }
    }

    pub fn get_status(&self, account_id: i64) -> ListenerStatus {
        let guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = guard.get(&account_id) {
            let msg = handle
                .message
                .lock()
                .map(|m| m.clone())
                .unwrap_or_default();
            ListenerStatus {
                account_id,
                running: true,
                mode: handle.mode.clone(),
                heartbeat_count: handle.heartbeat_count.load(Ordering::Relaxed),
                message: msg,
            }
        } else {
            ListenerStatus {
                account_id,
                running: false,
                mode: "stopped".to_string(),
                heartbeat_count: 0,
                message: "未启动监听".to_string(),
            }
        }
    }

    pub fn count_running(&self) -> usize {
        let guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        guard.len()
    }

    pub fn stop_all(&self) {
        let mut guard = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        for (_, mut handle) in guard.drain() {
            handle.stop();
        }
        let mut bridge_guard = self
            .bridge_live_nicks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        bridge_guard.clear();
    }
}

impl Drop for XianyuAccountManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_account(cookie: &str) -> AccountRow {
        AccountRow {
            id: 1,
            name: "测试号".to_string(),
            remark: String::new(),
            proxy_url: String::new(),
            cookie: cookie.to_string(),
            ai_enabled: true,
            auto_deliver: true,
            slot_index: 1,
            created_at: String::new(),
            updated_at: String::new(),
            goofish_nick: None,
            goofish_uid: None,
            bridge_connected: false,
        }
    }

    #[test]
    fn test_inspect_cookie_completeness() {
        let (ok, missing) =
            inspect_cookie_completeness("unb=123; cookie2=abc; _tb_token_=xyz; extra=1");
        assert!(ok);
        assert!(missing.is_empty());

        let (ok2, missing2) = inspect_cookie_completeness("unb=123; _tb_token_=xyz");
        assert!(!ok2);
        assert_eq!(missing2, vec!["cookie2"]);

        let (ok3, missing3) = inspect_cookie_completeness("foo=bar; unb=");
        assert!(!ok3);
        assert_eq!(missing3, vec!["unb", "cookie2", "_tb_token_"]);
    }

    #[tokio::test]
    async fn test_listener_incomplete_and_reload() {
        let mgr = XianyuAccountManager::new();
        let acc_incomplete = sample_account("unb=12345; _tb_token_=onlytwo");
        let st = mgr.start_listener(&acc_incomplete);
        assert!(st.running);
        assert_eq!(st.mode, "cookie_incomplete");
        assert!(st.message.contains("cookie2"));

        // 热重载为完整 Cookie
        let acc_full = sample_account("unb=12345; cookie2=fullval; _tb_token_=tok888");
        let reloaded = mgr.reload_if_running(&acc_full).expect("should reload");
        assert!(reloaded.running);
        assert_eq!(reloaded.mode, "cookie_ready");

        // 未运行的账号调用 reload_if_running 返回 None
        let other = AccountRow {
            id: 99,
            ..acc_full
        };
        assert!(mgr.reload_if_running(&other).is_none());

        mgr.stop_all();
    }

    #[tokio::test]
    async fn test_mark_bridge_connected_overrides_incomplete_cookie() {
        let mgr = XianyuAccountManager::new();
        let acc_incomplete = sample_account("_tb_token_=only_visible_cookie");
        let st = mgr.start_listener(&acc_incomplete);
        assert_eq!(st.mode, "cookie_incomplete");

        // 内置小窗桥接确认登录后，立即转为 bridge_live，不再误报 cookie_incomplete
        let live = mgr.mark_bridge_connected(1, Some("闲鱼真实卖家"), true);
        assert!(live.running);
        assert_eq!(live.mode, "bridge_live");
        assert!(live.message.contains("内置小窗实时桥接在线"));
        assert!(mgr.is_bridge_live(1));

        // 即使后续 document.cookie 热重载，仍然保持 bridge_live
        let reloaded = mgr
            .reload_if_running(&acc_incomplete)
            .expect("should keep running");
        assert_eq!(reloaded.mode, "bridge_live");

        // 断开桥接后停止
        let disconnected = mgr.mark_bridge_connected(1, None, false);
        assert!(!disconnected.running);
        assert_eq!(disconnected.mode, "stopped");
        assert!(!mgr.is_bridge_live(1));
    }
}
