use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Deserialize;
use serde_json::{json, Value};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Window, WindowBuilder, WindowId};
#[cfg(any(target_os = "macos", target_os = "ios"))]
use wry::WebViewBuilderExtDarwin;
use wry::{PageLoadEvent, ProxyConfig, ProxyEndpoint, WebView, WebViewBuilder};

pub const DEFAULT_ACCOUNT_WINDOW_URL: &str = "https://www.goofish.com/im";
pub const DEFAULT_WINDOW_WIDTH: f64 = 480.0;
pub const DEFAULT_WINDOW_HEIGHT: f64 = 780.0;
pub const MINI_CHAT_WIDTH: f64 = 440.0;
pub const MINI_CHAT_HEIGHT: f64 = 760.0;
pub const DESKTOP_SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15";

/// 注入到每个账号内置 WKWebView 的双向桥接初始化脚本（零外部依赖，仅在 goofish.com / taobao.com 激活）
pub const GOOFISH_BRIDGE_JS: &str = include_str!("goofish_bridge.js");

/// 注入到内置 WKWebView 的轻量脚本：采集当前页面 URL 与 document.cookie 并通过 wry IPC 回传 Rust 主进程
pub const COOKIE_SYNC_JS: &str = r#"(function(){
  try {
    if (window.ipc && typeof window.ipc.postMessage === 'function') {
      window.ipc.postMessage(JSON.stringify({
        type: 'cookie_sync',
        url: String(window.location.href || ''),
        cookie: String(document.cookie || ''),
        title: String(document.title || '')
      }));
    }
    if (window.__XYHUB_BRIDGE__ && typeof window.__XYHUB_BRIDGE__.checkLogin === 'function') {
      window.__XYHUB_BRIDGE__.checkLogin(true);
    }
  } catch (_e) {}
})();"#;

/// 内置小窗真实发布商品负载
#[derive(Debug, Clone)]
pub struct PublishPayload {
    pub account_id: i64,
    pub task_id: u64,
    pub product_id: i64,
    pub title: String,
    pub description: String,
    pub price: f64,
    pub image_name: Option<String>,
    pub image_base64: Option<String>,
    pub auto_submit: bool,
    pub publish_url: String,
}

/// 跨线程发送给主线程 macOS `tao` EventLoop 的原生窗口控制指令
#[derive(Debug, Clone)]
pub enum WindowCommand {
    SetAlwaysOnTop(bool),
    SetTitle(String),
    UpdateUnreadTitle(i64),
    OpenAccountWindow {
        account_id: i64,
        account_name: String,
        slot_index: i32,
        proxy_url: String,
        url: String,
        data_store_id: [u8; 16],
    },
    CloseAccountWindow {
        account_id: i64,
    },
    CloseAllAccountWindows,
    OpenMiniChatWindow {
        account_id: Option<i64>,
        title: String,
        url: String,
        always_on_top: bool,
    },
    RequestCookieSync {
        account_id: i64,
    },
    SyncRealProducts {
        account_id: i64,
        clear_demo: bool,
    },
    SyncRealChats {
        account_id: i64,
        clear_demo: bool,
    },
    SyncAllRealData {
        account_id: i64,
        clear_demo: bool,
    },
    SendRealMessage {
        account_id: i64,
        session_id: Option<String>,
        buyer_name: String,
        content: String,
    },
    PolishRealProduct {
        account_id: i64,
        product_id: i64,
        external_item_id: String,
    },
    PublishRealProduct(Box<PublishPayload>),
}

type WindowCmdCallback = Box<dyn Fn(WindowCommand) + Send + Sync>;

static WINDOW_CMD_HANDLER: OnceLock<Mutex<Option<WindowCmdCallback>>> = OnceLock::new();
static LOCAL_SERVER_PORT: AtomicU16 = AtomicU16::new(8765);

pub fn set_local_server_port(port: u16) {
    if port > 0 {
        LOCAL_SERVER_PORT.store(port, Ordering::SeqCst);
    }
}

pub fn get_local_server_port() -> u16 {
    LOCAL_SERVER_PORT.load(Ordering::SeqCst)
}

pub fn format_window_title(unread_count: i64) -> String {
    if unread_count > 0 {
        format!("锈鱼引擎 · RustFish Pro ({unread_count}条未读)")
    } else {
        "锈鱼引擎 · RustFish Pro".to_string()
    }
}

pub fn register_window_command_handler<F>(handler: F)
where
    F: Fn(WindowCommand) + Send + Sync + 'static,
{
    let lock = WINDOW_CMD_HANDLER.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(Box::new(handler));
    }
}

pub fn clear_window_command_handler() {
    if let Some(lock) = WINDOW_CMD_HANDLER.get() {
        if let Ok(mut guard) = lock.lock() {
            *guard = None;
        }
    }
}

pub fn is_native_gui_attached() -> bool {
    let Some(lock) = WINDOW_CMD_HANDLER.get() else {
        return false;
    };
    let Ok(guard) = lock.lock() else {
        return false;
    };
    guard.is_some()
}

pub fn dispatch_window_command(cmd: WindowCommand) -> bool {
    let Some(lock) = WINDOW_CMD_HANDLER.get() else {
        return false;
    };
    let Ok(guard) = lock.lock() else {
        return false;
    };
    if let Some(ref handler) = *guard {
        handler(cmd);
        true
    } else {
        false
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// 为每个账号确定性派生唯一 16 字节 RFC4122 UUID，用于 macOS `WKWebsiteDataStore.dataStoreForIdentifier`
/// 重启后同一 account_id 始终映射到同一个持久化沙箱目录，多账号 100% 彻底隔离不串号
pub fn deterministic_data_store_id(account_id: i64) -> [u8; 16] {
    let raw = account_id as u64;
    let hi = splitmix64(raw ^ 0x5849_414E_5955_4855); // "XIANYUHU"
    let lo = splitmix64(raw.rotate_left(17) ^ 0x474F_4F46_4953_4821); // "GOOFISH!"
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_be_bytes());
    bytes[8..].copy_from_slice(&lo.to_be_bytes());
    // 规范化为 UUID v5 + RFC 4122 variant，保证 macOS NSUUID::from_bytes 100% 合法
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes
}

/// 将 16 字节沙箱 ID 格式化为 32 位小写十六进制字符串
pub fn format_data_store_hex(id: &[u8; 16]) -> String {
    let mut out = String::with_capacity(32);
    for b in id {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 适配 13/14 寸 MacBook 逻辑屏宽（~1440px）的内置小窗阶梯错位坐标，避免窗口右侧溢出且各槽位互异
pub fn account_window_position(slot_index: i32) -> (i32, i32) {
    let zero_based = (slot_index - 1).max(0);
    let col = zero_based % 5;
    let row = zero_based / 5;
    let x = 40 + col * 180 + (row % 3) * 32;
    let y = 52 + col * 26 + (row % 4) * 34;
    (x, y)
}

/// 将已校验过的代理 URL 转换为 `wry::ProxyConfig`（供内置 WKWebView 代理隔离）
pub fn parse_wry_proxy_config(proxy_url: &str) -> Option<ProxyConfig> {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    let authority = rest.split('/').next()?;
    let host_port = match authority.rsplit_once('@') {
        Some((_, hp)) => hp,
        None => authority,
    };
    let (host, port) = if let Some(after_bracket) = host_port.strip_prefix('[') {
        after_bracket.split_once("]:")?
    } else {
        host_port.rsplit_once(':')?
    };
    if host.is_empty() || port.is_empty() {
        return None;
    }
    let endpoint = ProxyEndpoint {
        host: host.to_string(),
        port: port.to_string(),
    };
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => Some(ProxyConfig::Http(endpoint)),
        "socks5" | "socks5h" => Some(ProxyConfig::Socks5(endpoint)),
        _ => None,
    }
}

/// 构造迷你聊单浮窗 URL（本机 `/?mini=1` 或 `/?mini=1&account_id=X`）
pub fn build_mini_chat_url(port: u16, account_id: Option<i64>) -> String {
    match account_id {
        Some(id) => format!("http://127.0.0.1:{port}/?mini=1&account_id={id}"),
        None => format!("http://127.0.0.1:{port}/?mini=1"),
    }
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.syncProducts(...)` 的 JS 脚本
pub fn build_sync_products_script(clear_demo: bool) -> String {
    format!(
        "(function(){{try{{if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.syncProducts==='function'){{window.__XYHUB_BRIDGE__.syncProducts({clear_demo});}}}}catch(_e){{}}}})();"
    )
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.syncChats(...)` 的 JS 脚本
pub fn build_sync_chats_script(clear_demo: bool) -> String {
    format!(
        "(function(){{try{{if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.syncChats==='function'){{window.__XYHUB_BRIDGE__.syncChats({clear_demo});}}}}catch(_e){{}}}})();"
    )
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.syncAll(...)` 的 JS 脚本
pub fn build_sync_all_script(clear_demo: bool) -> String {
    format!(
        "(function(){{try{{if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.syncAll==='function'){{window.__XYHUB_BRIDGE__.syncAll({clear_demo});}}}}catch(_e){{}}}})();"
    )
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.sendMessage(...)` 的 JS 脚本（使用 JSON 编码防引号/换行注入）
pub fn build_send_message_script(
    session_id: Option<&str>,
    buyer_name: &str,
    content: &str,
) -> String {
    let payload = json!({
        "session_id": session_id.unwrap_or(""),
        "buyer_name": buyer_name,
        "content": content,
    });
    let encoded = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    format!(
        "(function(){{try{{var p={encoded};if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.sendMessage==='function'){{window.__XYHUB_BRIDGE__.sendMessage(p);}}else if(window.ipc&&typeof window.ipc.postMessage==='function'){{window.ipc.postMessage(JSON.stringify({{type:'send_message_result',ok:false,session_id:p.session_id||undefined,buyer_name:p.buyer_name||'',detail:'内置小窗桥接脚本尚未就绪，请确认页面位于 goofish.com'}}));}}}}catch(_e){{}}}})();"
    )
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.polishProduct(...)` 的 JS 脚本
pub fn build_polish_product_script(product_id: i64, external_item_id: &str) -> String {
    let payload = json!({
        "product_id": product_id,
        "external_item_id": external_item_id,
    });
    let encoded = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    format!(
        "(function(){{try{{var p={encoded};if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.polishProduct==='function'){{window.__XYHUB_BRIDGE__.polishProduct(p);}}else if(window.ipc&&typeof window.ipc.postMessage==='function'){{window.ipc.postMessage(JSON.stringify({{type:'polish_result',ok:false,product_id:p.product_id,external_item_id:p.external_item_id||'',message:'内置小窗桥接脚本尚未就绪，请确认页面位于 goofish.com'}}));}}}}catch(_e){{}}}})();"
    )
}

/// 构造安全调用 `window.__XYHUB_BRIDGE__.publishProduct(...)` 的 JS 脚本（支持自动跳转 /publish 并接续填图填文案发品）
pub fn build_publish_product_script(payload: &PublishPayload) -> String {
    let data = json!({
        "task_id": payload.task_id,
        "product_id": payload.product_id,
        "title": payload.title,
        "description": payload.description,
        "price": payload.price,
        "image_name": payload.image_name,
        "image_base64": payload.image_base64,
        "auto_submit": payload.auto_submit,
        "publish_url": payload.publish_url,
    });
    let encoded = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_string());
    format!(
        "(function(){{try{{var p={encoded};if(window.__XYHUB_BRIDGE__&&typeof window.__XYHUB_BRIDGE__.publishProduct==='function'){{window.__XYHUB_BRIDGE__.publishProduct(p);}}else{{try{{sessionStorage.setItem('__XYHUB_PENDING_PUBLISH__',JSON.stringify(p));}}catch(_s){{}}if(p.publish_url&&String(location.href||'').indexOf('/publish')<0){{location.href=p.publish_url;}}}}}}catch(_e){{}}}})();"
    )
}

/// 解析来自内置 WKWebView IPC 的 JSON 负载，返回 `(event_type, payload_value)`
pub fn parse_bridge_ipc_payload(raw: &str) -> Option<(String, Value)> {
    let val: Value = serde_json::from_str(raw.trim()).ok()?;
    let event_type = val.get("type")?.as_str()?.trim().to_string();
    if event_type.is_empty() {
        return None;
    }
    Some((event_type, val))
}

#[derive(Debug, Clone, Deserialize)]
pub struct IpcCookiePayload {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub cookie: String,
    #[serde(default)]
    pub title: String,
}

pub type IpcCookieCallback = Arc<dyn Fn(i64, String, String) + Send + Sync>;
pub type PageUrlCallback = Arc<dyn Fn(i64, String) + Send + Sync>;
pub type IpcBridgeCallback = Arc<dyn Fn(i64, Value) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    ExitApp,
    ClosedAccount(i64),
    ClosedMiniChat,
    Ignored,
}

#[derive(Debug, Clone)]
pub struct AccountWindowSpec<'a> {
    pub account_id: i64,
    pub account_name: &'a str,
    pub slot_index: i32,
    pub proxy_url: &'a str,
    pub url: &'a str,
    pub data_store_id: [u8; 16],
}

/// 运行于 macOS 主线程 `tao` EventLoop 中的多账号内置 WKWebView 与迷你聊天浮窗宿主
pub struct NativeWindowHost {
    account_windows: HashMap<i64, (Window, WebView)>,
    window_to_account: HashMap<WindowId, i64>,
    mini_chat_window: Option<(Window, WebView)>,
    mini_chat_window_id: Option<WindowId>,
    on_ipc_cookie: Option<IpcCookieCallback>,
    on_page_url: Option<PageUrlCallback>,
    on_bridge_event: Option<IpcBridgeCallback>,
}

impl Default for NativeWindowHost {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeWindowHost {
    pub fn new() -> Self {
        Self {
            account_windows: HashMap::new(),
            window_to_account: HashMap::new(),
            mini_chat_window: None,
            mini_chat_window_id: None,
            on_ipc_cookie: None,
            on_page_url: None,
            on_bridge_event: None,
        }
    }

    pub fn with_callbacks(
        on_ipc_cookie: IpcCookieCallback,
        on_page_url: PageUrlCallback,
    ) -> Self {
        Self {
            account_windows: HashMap::new(),
            window_to_account: HashMap::new(),
            mini_chat_window: None,
            mini_chat_window_id: None,
            on_ipc_cookie: Some(on_ipc_cookie),
            on_page_url: Some(on_page_url),
            on_bridge_event: None,
        }
    }

    pub fn with_bridge_callbacks(
        on_ipc_cookie: IpcCookieCallback,
        on_page_url: PageUrlCallback,
        on_bridge_event: IpcBridgeCallback,
    ) -> Self {
        Self {
            account_windows: HashMap::new(),
            window_to_account: HashMap::new(),
            mini_chat_window: None,
            mini_chat_window_id: None,
            on_ipc_cookie: Some(on_ipc_cookie),
            on_page_url: Some(on_page_url),
            on_bridge_event: Some(on_bridge_event),
        }
    }

    pub fn account_window_count(&self) -> usize {
        self.account_windows.len()
    }

    /// 打开或聚焦指定账号的应用内置独立 WKWebView 小窗（每号独立 macOS 持久化 DataStore 隔离 + 双向桥接脚本注入）
    pub fn open_account_window(
        &mut self,
        target: &EventLoopWindowTarget<WindowCommand>,
        spec: AccountWindowSpec<'_>,
    ) -> Result<(), String> {
        let AccountWindowSpec {
            account_id,
            account_name,
            slot_index,
            proxy_url,
            url,
            data_store_id,
        } = spec;
        let effective_url = if url.trim().is_empty() {
            DEFAULT_ACCOUNT_WINDOW_URL
        } else {
            url.trim()
        };
        let window_title = format!("闲鱼内置窗 · {account_name}");

        if let Some((existing_win, existing_wv)) = self.account_windows.get(&account_id) {
            existing_win.set_title(&window_title);
            if let Ok(current_url) = existing_wv.url() {
                if !effective_url.is_empty() && current_url != effective_url {
                    let _ = existing_wv.load_url(effective_url);
                }
            }
            existing_win.set_focus();
            return Ok(());
        }

        let (pos_x, pos_y) = account_window_position(slot_index);
        let window = WindowBuilder::new()
            .with_title(&window_title)
            .with_inner_size(LogicalSize::new(DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT))
            .with_position(LogicalPosition::new(f64::from(pos_x), f64::from(pos_y)))
            .with_resizable(true)
            .build(target)
            .map_err(|e| format!("创建账号 #{account_id} 原生小窗口失败: {e}"))?;

        let window_id = window.id();

        let ipc_cb = self.on_ipc_cookie.clone();
        let page_cb = self.on_page_url.clone();
        let bridge_cb = self.on_bridge_event.clone();

        let mut builder = WebViewBuilder::new()
            .with_url(effective_url)
            .with_user_agent(DESKTOP_SAFARI_UA)
            .with_devtools(true)
            .with_accept_first_mouse(true)
            .with_initialization_script(GOOFISH_BRIDGE_JS)
            .with_ipc_handler(move |req| {
                let body = req.body();
                let Some((event_type, val)) = parse_bridge_ipc_payload(body) else {
                    return;
                };
                if event_type == "cookie_sync" {
                    if let Ok(payload) = serde_json::from_value::<IpcCookiePayload>(val) {
                        if let Some(ref cb) = ipc_cb {
                            cb(account_id, payload.url, payload.cookie);
                        }
                    }
                    return;
                }
                if let Some(ref cb) = bridge_cb {
                    cb(account_id, val);
                }
            })
            .with_on_page_load_handler(move |event, loaded_url| {
                if matches!(event, PageLoadEvent::Finished) {
                    if let Some(ref cb) = page_cb {
                        cb(account_id, loaded_url);
                    }
                }
            });

        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            builder = builder.with_data_store_identifier(data_store_id);
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        {
            let _ = data_store_id;
        }

        if let Some(proxy_cfg) = parse_wry_proxy_config(proxy_url) {
            builder = builder.with_proxy_config(proxy_cfg);
        }

        let webview = builder
            .build(&window)
            .map_err(|e| format!("初始化账号 #{account_id} 内置 WKWebView 失败: {e}"))?;

        self.window_to_account.insert(window_id, account_id);
        self.account_windows.insert(account_id, (window, webview));
        Ok(())
    }

    pub fn close_account_window(&mut self, account_id: i64) -> bool {
        if let Some((window, _webview)) = self.account_windows.remove(&account_id) {
            self.window_to_account.remove(&window.id());
            true
        } else {
            false
        }
    }

    pub fn close_all_account_windows(&mut self) {
        self.account_windows.clear();
        self.window_to_account.clear();
    }

    /// 打开或聚焦应用内置「迷你聊天小窗」（紧凑浮窗，默认可置顶，直接加载本机 `/?mini=1`）
    pub fn open_mini_chat_window(
        &mut self,
        target: &EventLoopWindowTarget<WindowCommand>,
        title: &str,
        url: &str,
        always_on_top: bool,
    ) -> Result<(), String> {
        let effective_title = if title.trim().is_empty() {
            "锈鱼引擎 · 迷你聊单小窗"
        } else {
            title.trim()
        };

        if let Some((existing_win, existing_wv)) = &self.mini_chat_window {
            existing_win.set_title(effective_title);
            existing_win.set_always_on_top(always_on_top);
            let _ = existing_wv.load_url(url);
            existing_win.set_focus();
            return Ok(());
        }

        let window = WindowBuilder::new()
            .with_title(effective_title)
            .with_inner_size(LogicalSize::new(MINI_CHAT_WIDTH, MINI_CHAT_HEIGHT))
            .with_position(LogicalPosition::new(960.0, 64.0))
            .with_always_on_top(always_on_top)
            .with_resizable(true)
            .build(target)
            .map_err(|e| format!("创建内置迷你聊天小窗失败: {e}"))?;

        let window_id = window.id();
        let webview = WebViewBuilder::new()
            .with_url(url)
            .with_devtools(true)
            .with_accept_first_mouse(true)
            .build(&window)
            .map_err(|e| format!("初始化内置迷你聊天小窗 WebView 失败: {e}"))?;

        self.mini_chat_window_id = Some(window_id);
        self.mini_chat_window = Some((window, webview));
        Ok(())
    }

    pub fn close_mini_chat_window(&mut self) -> bool {
        self.mini_chat_window_id = None;
        self.mini_chat_window.take().is_some()
    }

    /// 触发指定账号内置 WKWebView 同步当前页面 URL 与 Cookie：
    /// 1) 优先通过 wry 原生 `WKHTTPCookieStore` (`webview.cookies()`) 读取含 HttpOnly 在内的完整 goofish/taobao Cookie；
    /// 2) 同步向页面注入 `COOKIE_SYNC_JS` 经 `window.ipc.postMessage(...)` 回传 `location.href` + `document.cookie` 并触发 `checkLogin(true)`。
    pub fn request_cookie_sync(&self, account_id: i64) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };

        let current_url = webview.url().unwrap_or_default();

        // 1. 原生 WKHTTPCookieStore 读取（可拿到 HttpOnly 登录凭据如 cookie2 / unb）
        if let Ok(all_cookies) = webview.cookies() {
            let mut pairs = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for c in all_cookies {
                let domain = c.domain().unwrap_or("").to_ascii_lowercase();
                let is_target = domain.is_empty()
                    || domain.contains("goofish.com")
                    || domain.contains("taobao.com")
                    || domain.contains("tmall.com");
                let name = c.name().trim();
                let val = c.value().trim();
                if is_target && !name.is_empty() && !val.is_empty() && seen.insert(name.to_string())
                {
                    pairs.push(format!("{name}={val}"));
                }
            }
            if !pairs.is_empty() {
                let merged = pairs.join("; ");
                if let Some(ref cb) = self.on_ipc_cookie {
                    cb(account_id, current_url, merged);
                }
            }
        }

        // 2. 注入 JS 触发 window.ipc.postMessage 实时回传 location.href 与 document.cookie
        let _ = webview.evaluate_script(COOKIE_SYNC_JS);
        true
    }

    /// 下行指令：触发指定账号内置 WKWebView 抓取真实发布商品
    pub fn sync_real_products(&self, account_id: i64, clear_demo: bool) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };
        let script = build_sync_products_script(clear_demo);
        webview.evaluate_script(&script).is_ok()
    }

    /// 下行指令：触发指定账号内置 WKWebView 抓取真实聊天会话与消息
    pub fn sync_real_chats(&self, account_id: i64, clear_demo: bool) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };
        let script = build_sync_chats_script(clear_demo);
        webview.evaluate_script(&script).is_ok()
    }

    /// 下行指令：一键触发指定账号内置 WKWebView 同步登录态 + 真实商品 + 真实聊天
    pub fn sync_all_real_data(&self, account_id: i64, clear_demo: bool) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };
        let _ = self.request_cookie_sync(account_id);
        let script = build_sync_all_script(clear_demo);
        webview.evaluate_script(&script).is_ok()
    }

    /// 下行指令：通过内置 WKWebView 向指定闲鱼买家真正发送聊天消息
    pub fn send_real_message(
        &self,
        account_id: i64,
        session_id: Option<&str>,
        buyer_name: &str,
        content: &str,
    ) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };
        let script = build_send_message_script(session_id, buyer_name, content);
        webview.evaluate_script(&script).is_ok()
    }

    /// 下行指令：通过内置 WKWebView 对指定真实闲鱼商品发起实盘擦亮
    pub fn polish_real_product(
        &self,
        account_id: i64,
        product_id: i64,
        external_item_id: &str,
    ) -> bool {
        let Some((_win, webview)) = self.account_windows.get(&account_id) else {
            return false;
        };
        let script = build_polish_product_script(product_id, external_item_id);
        webview.evaluate_script(&script).is_ok()
    }

    /// 下行指令：通过内置 WKWebView 自动填图、填文案、填价格并触发闲鱼发布
    pub fn publish_real_product(&self, payload: &PublishPayload) -> bool {
        let Some((win, webview)) = self.account_windows.get(&payload.account_id) else {
            return false;
        };
        win.set_focus();
        let script = build_publish_product_script(payload);
        webview.evaluate_script(&script).is_ok()
    }

    /// 按 `WindowId` 精确区分关闭主窗 vs 账号子窗 vs 迷你聊单小窗：
    /// 仅关闭主控台才退出应用；关闭子窗只销毁该子窗，绝不关闭主控台！
    pub fn handle_close_requested(
        &mut self,
        window_id: WindowId,
        main_window_id: WindowId,
    ) -> CloseAction {
        if window_id == main_window_id {
            self.close_all_account_windows();
            self.close_mini_chat_window();
            return CloseAction::ExitApp;
        }

        if let Some(account_id) = self.window_to_account.remove(&window_id) {
            self.account_windows.remove(&account_id);
            return CloseAction::ClosedAccount(account_id);
        }

        if self.mini_chat_window_id == Some(window_id) {
            self.mini_chat_window_id = None;
            self.mini_chat_window = None;
            return CloseAction::ClosedMiniChat;
        }

        CloseAction::Ignored
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn test_deterministic_data_store_id_unique_and_stable() {
        let mut seen = HashSet::new();
        for account_id in 1..=20 {
            let id1 = deterministic_data_store_id(account_id);
            let id2 = deterministic_data_store_id(account_id);
            assert_eq!(id1, id2, "account {account_id} data_store_id must be stable");
            // RFC 4122 UUID v5 version & variant bits
            assert_eq!(id1[6] & 0xf0, 0x50);
            assert_eq!(id1[8] & 0xc0, 0x80);
            let hex = format_data_store_hex(&id1);
            assert_eq!(hex.len(), 32);
            assert!(
                seen.insert(hex),
                "duplicate data_store_hex for account {account_id}"
            );
        }
    }

    #[test]
    fn test_parse_wry_proxy_config_variants() {
        assert!(parse_wry_proxy_config("").is_none());
        assert!(matches!(
            parse_wry_proxy_config("http://user:pass@127.0.0.1:7897"),
            Some(ProxyConfig::Http(ep)) if ep.host == "127.0.0.1" && ep.port == "7897"
        ));
        assert!(matches!(
            parse_wry_proxy_config("socks5h://[::1]:1080"),
            Some(ProxyConfig::Socks5(ep)) if ep.host == "::1" && ep.port == "1080"
        ));
    }

    #[test]
    fn test_account_window_position_within_macbook_screen() {
        let mut coords = HashSet::new();
        for slot in 1..=10 {
            let (x, y) = account_window_position(slot);
            assert!(
                f64::from(x) + DEFAULT_WINDOW_WIDTH <= 1440.0,
                "slot {slot} x={x} overflows 1440px"
            );
            assert!(coords.insert((x, y)), "slot {slot} duplicates position");
        }
    }

    #[test]
    fn test_bridge_script_builders_and_ipc_parser() {
        assert!(GOOFISH_BRIDGE_JS.contains("__XYHUB_BRIDGE__"));
        assert!(GOOFISH_BRIDGE_JS.contains("mtop.idle.web.xyh.item.list"));
        assert!(GOOFISH_BRIDGE_JS.contains("wss-goofish.dingtalk.com"));

        let s_prod = build_sync_products_script(true);
        assert!(s_prod.contains("syncProducts(true)"));

        let s_chat = build_sync_chats_script(false);
        assert!(s_chat.contains("syncChats(false)"));

        let s_all = build_sync_all_script(true);
        assert!(s_all.contains("syncAll(true)"));

        let s_send = build_send_message_script(
            Some("sess_1001@goofish"),
            "买家\"测试\"",
            "亲在的\n马上发",
        );
        assert!(s_send.contains("sendMessage"));
        assert!(s_send.contains("sess_1001@goofish"));
        assert!(s_send.contains("\\n"));

        let s_polish = build_polish_product_script(42, "798123456789");
        assert!(s_polish.contains("polishProduct"));
        assert!(s_polish.contains("798123456789"));

        let (kind, val) = parse_bridge_ipc_payload(
            r#"{"type":"login_state","logged_in":true,"nick":"闲鱼大卖家","uid":"22001234"}"#,
        )
        .expect("should parse valid bridge ipc");
        assert_eq!(kind, "login_state");
        assert_eq!(val["nick"], "闲鱼大卖家");
        assert!(parse_bridge_ipc_payload("not-json").is_none());
        assert!(parse_bridge_ipc_payload(r#"{"foo":"bar"}"#).is_none());
    }
}
