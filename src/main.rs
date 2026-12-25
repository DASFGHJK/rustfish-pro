use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use serde_json::json;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tokio::sync::{broadcast, oneshot};
use wry::WebViewBuilder;

use rustfish_pro::ai_engine::AIEngine;
use rustfish_pro::api::{build_router_with_port, process_bridge_event, AppState};
use rustfish_pro::auto_publish::spawn_auto_publish_scheduler;
use rustfish_pro::browser_manager::NativeWindowManager;
use rustfish_pro::db::Database;
use rustfish_pro::models::{MarketingConfig, OrderFilter, UpdateAccountReq, UpdateOrderReq};
use rustfish_pro::native_webview::{
    format_window_title, register_window_command_handler, set_local_server_port,
    AccountWindowSpec, CloseAction, NativeWindowHost, WindowCommand,
};
use rustfish_pro::xianyu_worker::XianyuAccountManager;

struct LaunchOptions {
    headless: bool,
    port: u16,
    db_path: PathBuf,
    profiles_dir: PathBuf,
    chrome_bin: Option<String>,
    dry_run: bool,
    web_dir: PathBuf,
}

fn parse_env_bool(key: &str) -> bool {
    matches!(
        std::env::var(key)
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn resolve_web_dir() -> PathBuf {
    if let Ok(explicit) = std::env::var("XIANYU_WEB_DIR") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return p;
        }
    }
    let cwd_web = PathBuf::from("web");
    if cwd_web.join("index.html").exists() {
        return cwd_web;
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            let candidate = ancestor.join("web");
            if candidate.join("index.html").exists() {
                return candidate;
            }
        }
    }
    cwd_web
}

fn parse_options() -> LaunchOptions {
    let mut headless = parse_env_bool("XIANYU_HEADLESS");
    let mut port: u16 = std::env::var("XIANYU_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8765);

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--headless" => headless = true,
            "--port" => {
                if let Some(val) = args.next() {
                    if let Ok(p) = val.parse::<u16>() {
                        port = p;
                    }
                }
            }
            s if s.starts_with("--port=") => {
                if let Ok(p) = s.trim_start_matches("--port=").parse::<u16>() {
                    port = p;
                }
            }
            _ => {}
        }
    }

    let db_path = std::env::var("XIANYU_DB_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("data/xianyu_hub.db"));
    let profiles_dir = std::env::var("XIANYU_PROFILES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("data/chrome_profiles"));
    let chrome_bin = std::env::var("XIANYU_CHROME_BIN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let dry_run = parse_env_bool("XIANYU_BROWSER_DRY_RUN");
    let web_dir = resolve_web_dir();

    LaunchOptions {
        headless,
        port,
        db_path,
        profiles_dir,
        chrome_bin,
        dry_run,
        web_dir,
    }
}

fn build_app_state(opts: &LaunchOptions) -> Result<Arc<AppState>, Box<dyn std::error::Error>> {
    let db = Database::open(&opts.db_path)?;
    let browser = Arc::new(NativeWindowManager::new(
        opts.profiles_dir.clone(),
        opts.chrome_bin.clone(),
        opts.dry_run,
    ));
    let listener = Arc::new(XianyuAccountManager::new());
    let ai = Arc::new(AIEngine::new());
    let (ws_tx, _) = broadcast::channel(256);

    Ok(Arc::new(AppState {
        db,
        browser,
        listener,
        ai,
        ws_tx,
        web_dir: opts.web_dir.clone(),
    }))
}

fn cleanup_once(state: &AppState, cleaned: &AtomicBool) {
    if !cleaned.swap(true, Ordering::SeqCst) {
        state.listener.stop_all();
        let _ = state.browser.stop_all();
    }
}

/// 后台巡检协程：兼容状态巡检与未来外部进程回收扩展
fn spawn_browser_watchdog(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(3));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            let exited = state.browser.poll_exited_accounts();
            for st in exited {
                state.broadcast(
                    "account_updated",
                    json!({ "account_id": st.account_id, "browser_status": &st }),
                );
                state.record_audit(
                    "browser",
                    "warn",
                    Some(st.account_id),
                    &format!("检测到账号 #{} 的内置独立小窗已关闭", st.account_id),
                    Some(json!({ "profile_dir": st.profile_dir })),
                );
            }
        }
    })
}

fn parse_hhmm_minutes(hhmm: &str) -> Option<u32> {
    let (h_str, m_str) = hhmm.trim().split_once(':')?;
    let h: u32 = h_str.parse().ok()?;
    let m: u32 = m_str.parse().ok()?;
    if h < 24 && m < 60 {
        Some(h * 60 + m)
    } else {
        None
    }
}

fn should_trigger_auto_polish(cfg: &MarketingConfig, now_local: DateTime<Local>) -> bool {
    if !cfg.auto_polish_enabled {
        return false;
    }
    let Some(target_mins) = parse_hhmm_minutes(&cfg.polish_time) else {
        return false;
    };
    let now_mins = now_local
        .format("%H")
        .to_string()
        .parse::<u32>()
        .unwrap_or(0)
        * 60
        + now_local
            .format("%M")
            .to_string()
            .parse::<u32>()
            .unwrap_or(0);
    if now_mins < target_mins {
        return false;
    }

    let Some(ref last_iso) = cfg.last_auto_polish_at else {
        return true;
    };
    let Ok(last_utc) = DateTime::parse_from_rfc3339(last_iso) else {
        return true;
    };
    let last_local = last_utc.with_timezone(&Local);
    if last_local.date_naive() == now_local.date_naive() {
        return false;
    }
    let elapsed_secs = now_local
        .with_timezone(&Utc)
        .signed_duration_since(last_utc.with_timezone(&Utc))
        .num_seconds();
    let min_interval_secs = i64::from(cfg.polish_interval_hours.max(1)) * 3600;
    elapsed_secs >= min_interval_secs
}

fn parse_rfc3339_age_secs(iso: &str, now_utc: DateTime<Utc>) -> Option<i64> {
    let parsed = DateTime::parse_from_rfc3339(iso).ok()?;
    Some(
        now_utc
            .signed_duration_since(parsed.with_timezone(&Utc))
            .num_seconds(),
    )
}

/// 后台营销与定时自动擦亮调度器：每 30 秒巡检一次
/// 1) 定时自动擦亮（遵守每日时段、间隔与单店上限，写 polish_logs + 审计日志 + 广播 WS marketing_updated）
/// 2) 自动提醒确认收货 / 自动求小红花 / 自动催付（按冷却间隔与去重集合安全触发，防刷屏）
fn spawn_marketing_scheduler(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut reminded_receipt_orders: HashSet<i64> = HashSet::new();
        let mut requested_flower_orders: HashSet<i64> = HashSet::new();
        let mut last_receipt_sweep: Option<Instant> = None;
        let mut last_flower_sweep: Option<Instant> = None;
        let mut last_pay_sweep: Option<Instant> = None;

        // 跳过启动瞬间首 tick，避免与冷启动建库争抢锁
        ticker.tick().await;

        loop {
            ticker.tick().await;

            let now_local = Local::now();
            let now_utc = Utc::now();

            // 1. 定时自动擦亮 + 自动提醒收货 + 自动求小红花
            if let Ok(mut cfg) = state.db.get_marketing_config() {
                if should_trigger_auto_polish(&cfg, now_local) {
                    if let Ok(result) = state.db.polish_products_batch(
                        None,
                        "scheduled",
                        false,
                        cfg.polish_interval_hours,
                        cfg.polish_daily_limit,
                    ) {
                        cfg.last_auto_polish_at = Some(now_utc.to_rfc3339());
                        let _ = state.db.save_marketing_config(&cfg);

                        state.record_audit(
                            "marketing",
                            "info",
                            None,
                            &format!(
                                "后台定时自动擦亮执行完成：成功 {} 件，跳过 {} 件",
                                result.polished_count, result.skipped_count
                            ),
                            Some(json!({
                                "trigger": "scheduled",
                                "polished_count": result.polished_count,
                                "skipped_count": result.skipped_count,
                            })),
                        );
                        state.broadcast(
                            "product_updated",
                            json!({
                                "action": "scheduled_polish",
                                "polished_count": result.polished_count,
                            }),
                        );
                        state.broadcast(
                            "marketing_updated",
                            json!({
                                "action": "scheduled_polish",
                                "polished_count": result.polished_count,
                                "skipped_count": result.skipped_count,
                            }),
                        );
                    }
                }

                // 2. 自动提醒确认收货（每 30 分钟巡检一次，订单发货满 remind_receipt_days 天且不重复提醒）
                let receipt_cooldown_ok = last_receipt_sweep
                    .map(|t| t.elapsed() >= Duration::from_secs(1800))
                    .unwrap_or(true);
                if cfg.auto_remind_receipt && receipt_cooldown_ok {
                    last_receipt_sweep = Some(Instant::now());
                    let min_age_secs = i64::from(cfg.remind_receipt_days.max(1)) * 86_400;
                    if let Ok(orders) = state.db.list_orders_for_receipt_remind(None) {
                        let mut sent_ids = Vec::new();
                        for order in orders {
                            if reminded_receipt_orders.contains(&order.id) {
                                continue;
                            }
                            let age_ok = parse_rfc3339_age_secs(&order.updated_at, now_utc)
                                .map(|secs| secs >= min_age_secs)
                                .unwrap_or(false);
                            if !age_ok {
                                continue;
                            }

                            let conv_id = match order.conversation_id {
                                Some(cid) => Some(cid),
                                None => state
                                    .db
                                    .find_or_create_conversation(
                                        order.account_id,
                                        &order.buyer_name,
                                        order.product_id,
                                    )
                                    .ok()
                                    .map(|c| c.id),
                            };
                            if let Some(cid) = conv_id {
                                if let Ok(msg) = state.db.add_message(
                                    cid,
                                    "ai",
                                    &cfg.remind_receipt_template,
                                    "remind_receipt",
                                    "marketing_scheduler",
                                    false,
                                ) {
                                    reminded_receipt_orders.insert(order.id);
                                    sent_ids.push(order.id);
                                    state.broadcast(
                                        "message_created",
                                        json!({ "conversation_id": cid, "message": &msg }),
                                    );
                                }
                            }
                        }
                        if !sent_ids.is_empty() {
                            state.record_audit(
                                "marketing",
                                "info",
                                None,
                                &format!("后台定时自动提醒确认收货：已发送 {} 笔订单", sent_ids.len()),
                                Some(json!({ "order_ids": &sent_ids })),
                            );
                            state.broadcast(
                                "marketing_updated",
                                json!({
                                    "action": "auto_remind_receipt",
                                    "sent_count": sent_ids.len(),
                                    "order_ids": sent_ids,
                                }),
                            );
                        }
                    }
                }

                // 3. 自动求小红花 / 好评提醒（每 30 分钟巡检一次，针对已完成未评价订单去重发送）
                let flower_cooldown_ok = last_flower_sweep
                    .map(|t| t.elapsed() >= Duration::from_secs(1800))
                    .unwrap_or(true);
                if cfg.auto_request_flower && flower_cooldown_ok {
                    last_flower_sweep = Some(Instant::now());
                    if let Ok(orders) = state.db.list_orders_for_flower_request(None) {
                        let mut sent_ids = Vec::new();
                        for order in orders {
                            if order.status != "completed"
                                || requested_flower_orders.contains(&order.id)
                            {
                                continue;
                            }
                            let conv_id = match order.conversation_id {
                                Some(cid) => Some(cid),
                                None => state
                                    .db
                                    .find_or_create_conversation(
                                        order.account_id,
                                        &order.buyer_name,
                                        order.product_id,
                                    )
                                    .ok()
                                    .map(|c| c.id),
                            };
                            if let Some(cid) = conv_id {
                                if let Ok(msg) = state.db.add_message(
                                    cid,
                                    "ai",
                                    &cfg.request_flower_template,
                                    "request_flower",
                                    "marketing_scheduler",
                                    false,
                                ) {
                                    requested_flower_orders.insert(order.id);
                                    sent_ids.push(order.id);
                                    state.broadcast(
                                        "message_created",
                                        json!({ "conversation_id": cid, "message": &msg }),
                                    );
                                }
                            }
                        }
                        if !sent_ids.is_empty() {
                            state.record_audit(
                                "marketing",
                                "info",
                                None,
                                &format!("后台定时自动求小红花：已发送 {} 笔订单", sent_ids.len()),
                                Some(json!({ "order_ids": &sent_ids })),
                            );
                            state.broadcast(
                                "marketing_updated",
                                json!({
                                    "action": "auto_request_flower",
                                    "sent_count": sent_ids.len(),
                                    "order_ids": sent_ids,
                                }),
                            );
                        }
                    }
                }
            }

            // 4. 自动催付（每 10 分钟巡检一次，针对待付款超过 15 分钟且未催付的订单安全发送一次）
            let pay_cooldown_ok = last_pay_sweep
                .map(|t| t.elapsed() >= Duration::from_secs(600))
                .unwrap_or(true);
            if pay_cooldown_ok {
                if let Ok(client_settings) = state.db.get_client_settings() {
                    if client_settings.auto_remind_pay {
                        last_pay_sweep = Some(Instant::now());
                        let filter = OrderFilter {
                            status: Some("pending_payment".to_string()),
                            ..Default::default()
                        };
                        if let Ok(orders) = state.db.list_orders(&filter) {
                            let mut reminded_ids = Vec::new();
                            for order in orders {
                                if order.reminded_pay {
                                    continue;
                                }
                                let age_ok = parse_rfc3339_age_secs(&order.created_at, now_utc)
                                    .map(|secs| secs >= 900)
                                    .unwrap_or(false);
                                if !age_ok {
                                    continue;
                                }
                                let conv_id = match order.conversation_id {
                                    Some(cid) => Some(cid),
                                    None => state
                                        .db
                                        .find_or_create_conversation(
                                            order.account_id,
                                            &order.buyer_name,
                                            order.product_id,
                                        )
                                        .ok()
                                        .map(|c| c.id),
                                };
                                if let Some(cid) = conv_id {
                                    let text = format!(
                                        "亲您好，您拍下的「{}」（订单 {}）还未付款哦，尽快付款我这边马上给您安排发货！",
                                        order.product_title, order.order_no
                                    );
                                    if let Ok(msg) = state.db.add_message(
                                        cid,
                                        "ai",
                                        &text,
                                        "remind_pay",
                                        "marketing_scheduler",
                                        false,
                                    ) {
                                        let _ = state.db.update_order(
                                            order.id,
                                            &UpdateOrderReq {
                                                reminded_pay: Some(true),
                                                ..Default::default()
                                            },
                                        );
                                        reminded_ids.push(order.id);
                                        state.broadcast(
                                            "message_created",
                                            json!({ "conversation_id": cid, "message": &msg }),
                                        );
                                    }
                                }
                            }
                            if !reminded_ids.is_empty() {
                                state.record_audit(
                                    "marketing",
                                    "info",
                                    None,
                                    &format!("后台自动催付已发送 {} 笔待付款订单", reminded_ids.len()),
                                    Some(json!({ "order_ids": &reminded_ids })),
                                );
                                state.broadcast(
                                    "order_updated",
                                    json!({ "action": "auto_remind_pay", "order_ids": &reminded_ids }),
                                );
                                state.broadcast(
                                    "marketing_updated",
                                    json!({
                                        "action": "auto_remind_pay",
                                        "sent_count": reminded_ids.len(),
                                        "order_ids": reminded_ids,
                                    }),
                                );
                            }
                        }
                    }
                }
            }
        }
    })
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut sigterm) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = sigterm.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn run_headless(state: Arc<AppState>, port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let rt = tokio::runtime::Runtime::new()?;
    let cleanup_state = Arc::clone(&state);
    let cleaned = Arc::new(AtomicBool::new(false));

    rt.block_on(async move {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let tcp = tokio::net::TcpListener::bind(addr).await?;
        let local_addr = tcp.local_addr()?;
        set_local_server_port(local_addr.port());
        println!("锈鱼引擎 · RustFish Pro (Headless) 已启动: http://{local_addr}");

        let watchdog = spawn_browser_watchdog(Arc::clone(&state));
        let marketing_scheduler = spawn_marketing_scheduler(Arc::clone(&state));
        let publish_scheduler = spawn_auto_publish_scheduler(Arc::clone(&state));
        let router = build_router_with_port(state, local_addr.port());
        axum::serve(tcp, router)
            .with_graceful_shutdown(wait_for_shutdown_signal())
            .await?;

        publish_scheduler.abort();
        marketing_scheduler.abort();
        watchdog.abort();
        cleanup_once(&cleanup_state, &cleaned);
        Ok::<(), Box<dyn std::error::Error>>(())
    })
}

fn run_desktop_window(state: Arc<AppState>, port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(SocketAddr, tokio::runtime::Handle), String>>();
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    let initial_always_on_top = state
        .db
        .get_client_settings()
        .map(|s| s.always_on_top)
        .unwrap_or(false);
    let initial_unread = state
        .db
        .get_db_stats()
        .map(|s| s.unread_messages)
        .unwrap_or(0);
    let initial_title = format_window_title(initial_unread);

    let event_loop = EventLoopBuilder::<WindowCommand>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    state.browser.attach_event_loop_proxy(proxy.clone());
    register_window_command_handler(move |cmd| {
        let _ = proxy.send_event(cmd);
    });

    let server_state = Arc::clone(&state);
    let server_thread = std::thread::spawn(move || {
        let rt = match tokio::runtime::Runtime::new() {
            Ok(r) => r,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("创建 Tokio 运行时失败: {e}")));
                return;
            }
        };

        rt.block_on(async move {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            let tcp = match tokio::net::TcpListener::bind(addr).await {
                Ok(t) => t,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("绑定端口 {addr} 失败: {e}")));
                    return;
                }
            };
            let local_addr = match tcp.local_addr() {
                Ok(a) => a,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("读取本地监听地址失败: {e}")));
                    return;
                }
            };
            set_local_server_port(local_addr.port());
            let _ = ready_tx.send(Ok((local_addr, tokio::runtime::Handle::current())));

            let watchdog = spawn_browser_watchdog(Arc::clone(&server_state));
            let marketing_scheduler = spawn_marketing_scheduler(Arc::clone(&server_state));
            let publish_scheduler = spawn_auto_publish_scheduler(Arc::clone(&server_state));
            let router = build_router_with_port(server_state, local_addr.port());
            let _ = axum::serve(tcp, router)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
            publish_scheduler.abort();
            marketing_scheduler.abort();
            watchdog.abort();
        });
    });

    let (bound_addr, rt_handle) = ready_rx
        .recv()
        .map_err(|e| format!("等待本地服务启动失败: {e}"))??;

    let url = format!("http://{bound_addr}");
    println!("锈鱼引擎 · RustFish Pro (macOS 原生桌面窗口 + 内置 WKWebView 多号小窗) 已就绪: {url}");

    let main_window = WindowBuilder::new()
        .with_title(&initial_title)
        .with_inner_size(LogicalSize::new(1400.0, 880.0))
        .with_always_on_top(initial_always_on_top)
        .with_resizable(true)
        .build(&event_loop)?;
    let main_window_id = main_window.id();

    let _main_webview = WebViewBuilder::new()
        .with_url(&url)
        .with_devtools(true)
        .with_accept_first_mouse(true)
        .build(&main_window)?;

    let ipc_state = Arc::clone(&state);
    let page_state = Arc::clone(&state);
    let bridge_state = Arc::clone(&state);
    let bridge_rt = rt_handle.clone();
    let mut window_host = NativeWindowHost::with_bridge_callbacks(
        Arc::new(move |account_id, active_url, cookie| {
            let (cookie_count, login_detected) =
                ipc_state
                    .browser
                    .on_ipc_cookie_report(account_id, active_url.clone(), cookie.clone());
            if cookie_count > 0 && !cookie.trim().is_empty() {
                if let Ok(Some(updated)) = ipc_state.db.update_account(
                    account_id,
                    &UpdateAccountReq {
                        cookie: Some(cookie),
                        ..Default::default()
                    },
                ) {
                    let _ = ipc_state.listener.reload_if_running(&updated);
                    let view = ipc_state.to_account_view(updated);
                    ipc_state.broadcast("account_updated", json!({ "account": &view }));
                    ipc_state.record_audit(
                        "browser",
                        if login_detected { "info" } else { "warn" },
                        Some(account_id),
                        &format!(
                            "内置小窗实时回传 {} 项 Cookie（登录态：{}）",
                            cookie_count,
                            if login_detected { "已登录" } else { "待完善" }
                        ),
                        Some(json!({ "active_url": active_url, "cookie_count": cookie_count })),
                    );
                }
            }
        }),
        Arc::new(move |account_id, loaded_url| {
            page_state.browser.update_active_url(account_id, loaded_url);
        }),
        Arc::new(move |account_id, payload| {
            let st = Arc::clone(&bridge_state);
            bridge_rt.spawn(async move {
                process_bridge_event(st, account_id, payload).await;
            });
        }),
    );

    let mut shutdown_tx = Some(shutdown_tx);
    let mut server_thread = Some(server_thread);
    let cleanup_state = Arc::clone(&state);
    let cleaned = Arc::new(AtomicBool::new(false));

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::UserEvent(WindowCommand::SetAlwaysOnTop(top)) => {
                main_window.set_always_on_top(top);
            }
            Event::UserEvent(WindowCommand::SetTitle(title)) => {
                main_window.set_title(&title);
            }
            Event::UserEvent(WindowCommand::UpdateUnreadTitle(unread)) => {
                main_window.set_title(&format_window_title(unread));
            }
            Event::UserEvent(WindowCommand::OpenAccountWindow {
                account_id,
                account_name,
                slot_index,
                proxy_url,
                url,
                data_store_id,
            }) => {
                if let Err(err) = window_host.open_account_window(
                    target,
                    AccountWindowSpec {
                        account_id,
                        account_name: &account_name,
                        slot_index,
                        proxy_url: &proxy_url,
                        url: &url,
                        data_store_id,
                    },
                ) {
                    eprintln!("[native_webview] 打开账号 #{account_id} 内置小窗失败: {err}");
                    if let Some(st) = cleanup_state.browser.on_native_window_closed(account_id) {
                        cleanup_state.broadcast(
                            "account_updated",
                            json!({ "account_id": account_id, "browser_status": &st }),
                        );
                    }
                    cleanup_state.record_audit("browser", "warn", Some(account_id), &err, None);
                }
            }
            Event::UserEvent(WindowCommand::CloseAccountWindow { account_id }) => {
                window_host.close_account_window(account_id);
            }
            Event::UserEvent(WindowCommand::CloseAllAccountWindows) => {
                window_host.close_all_account_windows();
            }
            Event::UserEvent(WindowCommand::OpenMiniChatWindow {
                title,
                url,
                always_on_top,
                ..
            }) => {
                if let Err(err) =
                    window_host.open_mini_chat_window(target, &title, &url, always_on_top)
                {
                    eprintln!("[native_webview] 打开内置迷你聊天小窗失败: {err}");
                    cleanup_state.record_audit("browser", "warn", None, &err, None);
                }
            }
            Event::UserEvent(WindowCommand::RequestCookieSync { account_id }) => {
                let _ = window_host.request_cookie_sync(account_id);
            }
            Event::UserEvent(WindowCommand::SyncRealProducts {
                account_id,
                clear_demo,
            }) => {
                let _ = window_host.sync_real_products(account_id, clear_demo);
            }
            Event::UserEvent(WindowCommand::SyncRealChats {
                account_id,
                clear_demo,
            }) => {
                let _ = window_host.sync_real_chats(account_id, clear_demo);
            }
            Event::UserEvent(WindowCommand::SyncAllRealData {
                account_id,
                clear_demo,
            }) => {
                let _ = window_host.sync_all_real_data(account_id, clear_demo);
            }
            Event::UserEvent(WindowCommand::SendRealMessage {
                account_id,
                session_id,
                buyer_name,
                content,
            }) => {
                let _ = window_host.send_real_message(
                    account_id,
                    session_id.as_deref(),
                    &buyer_name,
                    &content,
                );
            }
            Event::UserEvent(WindowCommand::PolishRealProduct {
                account_id,
                product_id,
                external_item_id,
            }) => {
                let _ = window_host.polish_real_product(account_id, product_id, &external_item_id);
            }
            Event::UserEvent(WindowCommand::PublishRealProduct(payload)) => {
                let _ = window_host.publish_real_product(&payload);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => match window_host.handle_close_requested(window_id, main_window_id) {
                CloseAction::ExitApp => {
                    cleanup_once(&cleanup_state, &cleaned);
                    if let Some(tx) = shutdown_tx.take() {
                        let _ = tx.send(());
                    }
                    if let Some(handle) = server_thread.take() {
                        let _ = handle.join();
                    }
                    *control_flow = ControlFlow::Exit;
                }
                CloseAction::ClosedAccount(account_id) => {
                    let _ = cleanup_state
                        .listener
                        .mark_bridge_connected(account_id, None, false);
                    if let Some(st) = cleanup_state.browser.on_native_window_closed(account_id) {
                        cleanup_state.broadcast(
                            "account_updated",
                            json!({ "account_id": account_id, "browser_status": &st }),
                        );
                        cleanup_state.record_audit(
                            "browser",
                            "info",
                            Some(account_id),
                            &format!("用户手动关闭了账号 #{account_id} 的内置独立小窗"),
                            None,
                        );
                    }
                }
                CloseAction::ClosedMiniChat => {
                    cleanup_state.record_audit(
                        "browser",
                        "info",
                        None,
                        "用户关闭了应用内置迷你聊单小窗",
                        None,
                    );
                }
                CloseAction::Ignored => {}
            },
            Event::LoopDestroyed => {
                window_host.close_all_account_windows();
                window_host.close_mini_chat_window();
                cleanup_once(&cleanup_state, &cleaned);
                if let Some(tx) = shutdown_tx.take() {
                    let _ = tx.send(());
                }
                if let Some(handle) = server_thread.take() {
                    let _ = handle.join();
                }
            }
            _ => {}
        }
    });
}

fn main() {
    let opts = parse_options();
    let state = match build_app_state(&opts) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("初始化服务失败: {err}");
            std::process::exit(1);
        }
    };

    let result = if opts.headless {
        run_headless(state, opts.port)
    } else {
        run_desktop_window(state, opts.port)
    };

    if let Err(err) = result {
        eprintln!("运行失败: {err}");
        std::process::exit(1);
    }
}
