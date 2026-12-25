use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::sync::{broadcast, Mutex as AsyncMutex};
use tokio_tungstenite::tungstenite::Message as WsClientMessage;

use rustfish_pro::ai_engine::AIEngine;
use rustfish_pro::api::{build_router, build_router_with_port, process_bridge_event, AppState};
use rustfish_pro::browser_manager::{MacChromeManager, NativeWindowManager};
use rustfish_pro::db::Database;
use rustfish_pro::models::{
    AIConfig, AIConfigView, AIReplyResult, AccountRow, AccountView, AnalyticsReport, AuditLogRow,
    AutoReplyRule, BackupPayload, BatchPriceResult, BrowserStatus, BuyerProfile, CdpSyncResult,
    ClientSettings, ComplianceCheckResp, ComplianceConfig, Conversation, DashboardStats,
    ListenerStatus, MarketingConfig, MarketingStats, Message, Order, PolishBatchResult, PolishLog,
    Product, QuickReply, ServiceKeyInfo, SyncActionResp, WsEvent,
};
use rustfish_pro::native_webview::{
    clear_window_command_handler, deterministic_data_store_id, format_data_store_hex,
    register_window_command_handler, WindowCommand, DEFAULT_ACCOUNT_WINDOW_URL,
};
use rustfish_pro::xianyu_worker::XianyuAccountManager;

fn window_cmd_test_lock() -> &'static AsyncMutex<()> {
    static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| AsyncMutex::new(()))
}

struct WindowHandlerResetGuard;

impl Drop for WindowHandlerResetGuard {
    fn drop(&mut self) {
        clear_window_command_handler();
    }
}

struct TestServer {
    base_url: String,
    ws_url: String,
    client: reqwest::Client,
    browser: Arc<MacChromeManager>,
    state: Arc<AppState>,
    _temp_dir: TempDir,
    server_handle: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.server_handle.abort();
    }
}

async fn spawn_test_server_with_cors_port(cors_port: Option<u16>) -> TestServer {
    let temp_dir = TempDir::new().expect("create temp dir");
    let db_path = temp_dir.path().join("test_xianyu.db");
    let profiles_dir = temp_dir.path().join("chrome_profiles");

    let db = Database::open(&db_path).expect("open temp sqlite db");
    let browser = Arc::new(MacChromeManager::new(profiles_dir, None, true));
    let listener = Arc::new(XianyuAccountManager::new());
    let ai = Arc::new(AIEngine::new());
    let (ws_tx, _) = broadcast::channel(256);
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web");

    let state = Arc::new(AppState {
        db,
        browser: browser.clone(),
        listener,
        ai,
        ws_tx,
        web_dir,
    });

    let router = match cors_port {
        Some(p) => build_router_with_port(state.clone(), p),
        None => build_router(state.clone()),
    };
    let tcp = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("bind random localhost port");
    let addr = tcp.local_addr().expect("get bound local addr");

    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(tcp, router).await;
    });

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("build reqwest client");

    TestServer {
        base_url: format!("http://{addr}"),
        ws_url: format!("ws://{addr}/ws"),
        client,
        browser,
        state,
        _temp_dir: temp_dir,
        server_handle,
    }
}

async fn spawn_test_server() -> TestServer {
    spawn_test_server_with_cors_port(None).await
}

fn sample_product() -> Product {
    Product {
        id: 1,
        account_id: 1,
        title: "Mac效率神器+AI自动化实战教程合集".to_string(),
        price: 29.9,
        min_price: 22.0,
        stock: 99,
        description: "包含完整视频教程和配置模板".to_string(),
        delivery_content: "网盘链接：https://pan.baidu.com/s/test123 提取码：8866".to_string(),
        status: "active".to_string(),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        polish_count: 0,
        last_polished_at: None,
        auto_polish: true,
        xianyu_coin_discount: 0,
        external_item_id: None,
        pic_url: None,
        source: "demo".to_string(),
    }
}

#[test]
fn test_mac_chrome_manager_dry_run_five_accounts() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let profiles_root = temp_dir.path().join("profiles");
    let mgr = NativeWindowManager::new(profiles_root.clone(), None, true);

    assert_eq!(mgr.count_running(), 0);

    let accounts: Vec<(i64, i32, String)> = (1..=5)
        .map(|i| {
            (
                i as i64,
                i,
                format!("http://user{i}:secretpass{i}@127.0.0.1:{}", 10800 + i),
            )
        })
        .collect();

    let statuses = mgr.launch_batch(&accounts);
    assert_eq!(statuses.len(), 5);
    assert_eq!(mgr.count_running(), 5);

    let mut user_data_dirs = HashSet::new();
    let mut window_positions = HashSet::new();
    let mut proxy_args = HashSet::new();
    let mut data_store_hexes = HashSet::new();

    for (idx, status) in statuses.iter().enumerate() {
        let account_id = (idx + 1) as i64;
        assert_eq!(status.account_id, account_id);
        assert!(status.running);
        assert!(status.pid.is_some());
        assert_eq!(status.window_mode, "headless_sim");
        assert!(
            status.debug_port.is_none(),
            "native WKWebView should not allocate external Chrome CDP port"
        );
        assert_eq!(
            status.active_url.as_deref(),
            Some(DEFAULT_ACCOUNT_WINDOW_URL)
        );

        let ds_hex = status
            .data_store_hex
            .clone()
            .expect("should allocate deterministic data_store_hex");
        assert_eq!(ds_hex.len(), 32);
        assert_eq!(ds_hex, NativeWindowManager::data_store_hex(account_id));
        assert!(
            data_store_hexes.insert(ds_hex.clone()),
            "duplicate data_store_hex {ds_hex}"
        );

        let expected_dir = profiles_root.join(format!("account_{account_id:02}"));
        assert!(expected_dir.exists(), "profile dir should be created");

        // 确认全面切换到应用内置原生 WKWebView，不再依赖外部 Google Chrome
        assert!(
            status.cmd.iter().any(|a| a == "native-wkwebview"),
            "expected native-wkwebview spec, got {:?}",
            status.cmd
        );
        assert!(
            !status
                .cmd
                .iter()
                .any(|a| a.contains("Google Chrome") || a.contains("--remote-debugging-port")),
            "must not invoke external Chrome or CDP: {:?}",
            status.cmd
        );
        assert!(
            status.cmd.contains(&format!("--data-store-id={ds_hex}")),
            "missing --data-store-id arg"
        );

        let ud_arg = status
            .cmd
            .iter()
            .find(|a| a.starts_with("--user-data-dir="))
            .expect("missing --user-data-dir")
            .clone();
        assert!(ud_arg.ends_with(&format!("account_{account_id:02}")));
        assert!(user_data_dirs.insert(ud_arg), "duplicate --user-data-dir");

        let pos_arg = status
            .cmd
            .iter()
            .find(|a| a.starts_with("--window-position="))
            .expect("missing --window-position")
            .clone();
        assert!(
            window_positions.insert(pos_arg),
            "duplicate --window-position"
        );

        // 展示用 proxy_url 与 cmd 中必须隐藏代理明文账密
        let expected_masked_proxy = format!("--proxy-server=http://***@127.0.0.1:{}", 10801 + idx);
        assert!(
            status.cmd.contains(&expected_masked_proxy),
            "expected masked proxy arg {expected_masked_proxy}, got {:?}",
            status.cmd
        );
        assert!(
            !status.proxy_url.contains("secretpass"),
            "proxy_url leaked password: {}",
            status.proxy_url
        );
        assert!(proxy_args.insert(expected_masked_proxy));
    }

    assert_eq!(user_data_dirs.len(), 5);
    assert_eq!(window_positions.len(), 5);
    assert_eq!(proxy_args.len(), 5);
    assert_eq!(data_store_hexes.len(), 5);

    // 非法代理直接拒绝，防止直连串 IP
    let bad_status = mgr.launch_account(99, 6, "not-a-proxy://??");
    assert!(!bad_status.running);
    assert!(bad_status.pid.is_none());

    // 单账号停止不影响其余 4 个窗口
    let stopped_one = mgr.stop_account(3);
    assert!(!stopped_one.running);
    assert_eq!(mgr.count_running(), 4);
    assert!(!mgr.get_status(3).running);
    assert!(mgr.get_status(1).running);

    // 批量全停
    let stopped_all = mgr.stop_all();
    assert_eq!(stopped_all.len(), 4);
    assert!(stopped_all.iter().all(|s| !s.running));
    assert_eq!(mgr.count_running(), 0);
}

#[tokio::test]
async fn test_ai_engine_rule_fallback_all_scenarios() {
    let engine = AIEngine::new();
    let cfg = AIConfig {
        api_key: String::new(),
        auto_deliver_enabled: true,
        min_delay_sec: 0.0,
        max_delay_sec: 0.0,
        ..AIConfig::default()
    };
    let product = sample_product();

    // 1. 砍价接受 (>= min_price 22.0)
    let accept = engine
        .generate_reply(&cfg, "24块能出吗？诚心要", &[], Some(&product), "闲鱼1号", true)
        .await;
    assert_eq!(accept.engine_mode, "rule_fallback");
    assert_eq!(accept.intent, "bargain");
    assert!(!accept.should_handoff);
    assert!(!accept.should_deliver);
    assert!(
        accept.reply.contains("24") && accept.reply.contains("给您出"),
        "expected bargain accept reply, got: {}",
        accept.reply
    );

    // 2. 砍价拒绝 (< min_price 22.0)
    let reject = engine
        .generate_reply(&cfg, "15元最低卖吗", &[], Some(&product), "闲鱼1号", true)
        .await;
    assert_eq!(reject.engine_mode, "rule_fallback");
    assert_eq!(reject.intent, "bargain");
    assert!(!reject.should_handoff);
    assert!(!reject.should_deliver);
    assert!(
        reject.reply.contains("出不了") && reject.reply.contains("22"),
        "expected bargain reject with floor price 22, got: {}",
        reject.reply
    );

    // 3. 型号/规格数字防误判（不应被误认为砍价 15/16 元）
    let model_inquiry = engine
        .generate_reply(
            &cfg,
            "请问 MacBook Pro 16寸 和 iPhone 15 Pro 能用吗？",
            &[],
            Some(&product),
            "闲鱼1号",
            true,
        )
        .await;
    assert_eq!(model_inquiry.intent, "inquiry");
    assert!(!model_inquiry.should_deliver);
    assert!(!model_inquiry.should_handoff);

    // 4. 拍前咨询「怎么发货/自动发货吗」绝不触发 should_deliver（防资损）
    for pre_order_q in ["请问怎么发货？", "这个是自动发货吗？", "拍下多久发？"] {
        let pre = engine
            .generate_reply_with_context(
                &cfg,
                pre_order_q,
                &[],
                Some(&product),
                "闲鱼1号",
                "虚拟资料秒发店",
                false,
                None,
                true,
            )
            .await;
        assert_eq!(pre.intent, "inquiry", "pre-order query: {pre_order_q}");
        assert!(
            !pre.should_deliver,
            "pre-order query must NEVER trigger auto delivery: {pre_order_q}"
        );
        assert!(pre.delivery_text.is_none());
    }

    // 5. 已拍下首次触发自动发货 (should_deliver=true + delivery_text)
    let deliver = engine
        .generate_reply_with_context(
            &cfg,
            "已经拍下付款啦，请发货",
            &[],
            Some(&product),
            "闲鱼1号",
            "",
            false,
            None,
            true,
        )
        .await;
    assert_eq!(deliver.engine_mode, "rule_fallback");
    assert_eq!(deliver.intent, "delivery");
    assert!(!deliver.should_handoff);
    assert!(deliver.should_deliver);
    assert_eq!(
        deliver.delivery_text.as_deref(),
        Some(product.delivery_content.as_str())
    );

    // 6. 二次催发（already_delivered=true）防重发跳过
    let dedup = engine
        .generate_reply_with_context(
            &cfg,
            "发货了吗谢谢",
            &[],
            Some(&product),
            "闲鱼1号",
            "",
            true,
            None,
            true,
        )
        .await;
    assert!(!dedup.should_deliver, "duplicate delivery must be skipped");
    assert!(dedup.delivery_text.is_none());
    assert!(
        dedup.delivery_skipped_reason.is_some(),
        "expected delivery_skipped_reason"
    );

    // 7. 投诉转人工 (should_handoff=true)
    let handoff = engine
        .generate_reply(&cfg, "我要投诉退款，转人工处理", &[], Some(&product), "闲鱼1号", true)
        .await;
    assert_eq!(handoff.engine_mode, "rule_fallback");
    assert_eq!(handoff.intent, "handoff");
    assert!(handoff.should_handoff);
    assert!(!handoff.should_deliver);
    assert!(handoff.delivery_text.is_none());

    // 8. 常规咨询
    let inquiry = engine
        .generate_reply(
            &cfg,
            "你好，这个教程还有货吗？Mac M3能用吗",
            &[],
            Some(&product),
            "闲鱼1号",
            true,
        )
        .await;
    assert_eq!(inquiry.engine_mode, "rule_fallback");
    assert_eq!(inquiry.intent, "inquiry");
    assert!(!inquiry.should_handoff);
    assert!(!inquiry.should_deliver);
    assert!(inquiry.reply.contains(&product.title));
}

#[tokio::test]
async fn test_xianyu_listener_manager_modes() {
    let mgr = XianyuAccountManager::new();
    assert_eq!(mgr.count_running(), 0);

    let acc_demo = AccountRow {
        id: 1,
        name: "演示号".to_string(),
        remark: String::new(),
        proxy_url: String::new(),
        cookie: String::new(),
        ai_enabled: true,
        auto_deliver: true,
        slot_index: 1,
        created_at: String::new(),
        updated_at: String::new(),
        goofish_nick: None,
        goofish_uid: None,
        bridge_connected: false,
    };
    let s1 = mgr.start_listener(&acc_demo);
    assert!(s1.running);
    assert_eq!(s1.mode, "standby_demo");
    assert_eq!(mgr.count_running(), 1);

    // 不完整 Cookie（缺 cookie2）应标记为 cookie_incomplete
    let acc_incomplete = AccountRow {
        id: 2,
        name: "缺字段号".to_string(),
        cookie: "unb=123456; _tb_token_=abcdef987654".to_string(),
        slot_index: 2,
        ..acc_demo.clone()
    };
    let s2 = mgr.start_listener(&acc_incomplete);
    assert!(s2.running);
    assert_eq!(s2.mode, "cookie_incomplete");
    assert!(s2.message.contains("cookie2"));
    assert_eq!(mgr.count_running(), 2);

    // 更新为完整 Cookie 后热重载 -> cookie_ready
    let acc_complete = AccountRow {
        cookie: "unb=123456; cookie2=xyz789; _tb_token_=abcdef987654".to_string(),
        ..acc_incomplete
    };
    let reloaded = mgr
        .reload_if_running(&acc_complete)
        .expect("should reload running listener");
    assert!(reloaded.running);
    assert_eq!(reloaded.mode, "cookie_ready");

    let stopped = mgr.stop_listener(1);
    assert!(!stopped.running);
    assert_eq!(mgr.count_running(), 1);

    mgr.stop_all();
    assert_eq!(mgr.count_running(), 0);
}

#[tokio::test]
async fn test_full_rest_websocket_and_static_assets_e2e() {
    let srv = spawn_test_server().await;

    // 1. 前端静态资源 GET /、/styles.css、/app.js 均返回 200
    for (path, expected_snippet) in [
        ("/", "<html"),
        ("/styles.css", ":root"),
        ("/app.js", "/api/accounts"),
    ] {
        let resp = srv
            .client
            .get(format!("{}{path}", srv.base_url))
            .send()
            .await
            .expect("request static asset");
        assert_eq!(resp.status(), reqwest::StatusCode::OK, "path {path}");
        let body = resp.text().await.expect("read static body");
        assert!(
            body.contains(expected_snippet),
            "static asset {path} missing expected snippet"
        );
    }

    // 2. GET /api/health 与 GET /api/stats，校验预置 5 账号 & 2 商品
    let health: Value = srv
        .client
        .get(format!("{}/api/health", srv.base_url))
        .send()
        .await
        .expect("health req")
        .json()
        .await
        .expect("health json");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["engine"], "rust-axum");

    let stats: DashboardStats = srv
        .client
        .get(format!("{}/api/stats", srv.base_url))
        .send()
        .await
        .expect("stats req")
        .json()
        .await
        .expect("stats json");
    assert_eq!(stats.total_accounts, 5);
    assert_eq!(stats.ai_enabled_accounts, 5);
    assert_eq!(stats.running_browsers, 0);
    assert_eq!(stats.running_listeners, 0);

    let accounts: Vec<AccountView> = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("list accounts")
        .json()
        .await
        .expect("accounts json");
    assert_eq!(accounts.len(), 5);

    let products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products", srv.base_url))
        .send()
        .await
        .expect("list products")
        .json()
        .await
        .expect("products json");
    assert_eq!(products.len(), 4);

    let first_acc_id = accounts[0].id;
    let first_prod_id = products
        .iter()
        .find(|p| p.account_id == first_acc_id)
        .expect("seeded product for account 1")
        .id;

    // 3. 账号 CRUD + 单账号与批量 Chrome 窗口启停 + 监听启停
    let created_acc: AccountView = srv
        .client
        .post(format!("{}/api/accounts", srv.base_url))
        .json(&json!({
            "name": "闲鱼6号-测试新增",
            "remark": "集成测试专用号",
            "proxy_url": "http://127.0.0.1:19999",
            "cookie": "unb=999888; cookie2=testtoken123; _tb_token_=tok999",
            "ai_enabled": true,
            "auto_deliver": true,
            "slot_index": 6
        }))
        .send()
        .await
        .expect("create account")
        .json()
        .await
        .expect("created account json");
    assert_eq!(created_acc.name, "闲鱼6号-测试新增");
    assert!(created_acc.has_cookie);
    assert!(!created_acc.cookie_preview.is_empty());

    let updated_acc: AccountView = srv
        .client
        .patch(format!("{}/api/accounts/{}", srv.base_url, created_acc.id))
        .json(&json!({
            "remark": "已更新备注",
            "auto_deliver": false
        }))
        .send()
        .await
        .expect("patch account")
        .json()
        .await
        .expect("patched account json");
    assert_eq!(updated_acc.remark, "已更新备注");
    assert!(!updated_acc.auto_deliver);

    // 单账号内置原生小窗启停
    let b_start: BrowserStatus = srv
        .client
        .post(format!(
            "{}/api/accounts/{}/browser/start",
            srv.base_url, created_acc.id
        ))
        .send()
        .await
        .expect("start single browser")
        .json()
        .await
        .expect("browser start json");
    assert!(b_start.running);
    assert!(b_start.debug_port.is_none());
    assert_eq!(b_start.window_mode, "headless_sim");
    assert!(b_start.data_store_hex.is_some());

    let b_stop: BrowserStatus = srv
        .client
        .post(format!(
            "{}/api/accounts/{}/browser/stop",
            srv.base_url, created_acc.id
        ))
        .send()
        .await
        .expect("stop single browser")
        .json()
        .await
        .expect("browser stop json");
    assert!(!b_stop.running);

    // 批量内置小窗启停（当前共 6 个账号）
    let b_all: Vec<BrowserStatus> = srv
        .client
        .post(format!("{}/api/accounts/browser/start-all", srv.base_url))
        .send()
        .await
        .expect("start all browsers")
        .json()
        .await
        .expect("start all json");
    assert_eq!(b_all.len(), 6);
    assert!(b_all
        .iter()
        .all(|s| s.running && s.debug_port.is_none() && s.data_store_hex.is_some()));

    let stats_running: DashboardStats = srv
        .client
        .get(format!("{}/api/stats", srv.base_url))
        .send()
        .await
        .expect("stats running")
        .json()
        .await
        .expect("stats json");
    assert_eq!(stats_running.running_browsers, 6);

    let b_stop_all: Vec<BrowserStatus> = srv
        .client
        .post(format!("{}/api/accounts/browser/stop-all", srv.base_url))
        .send()
        .await
        .expect("stop all browsers")
        .json()
        .await
        .expect("stop all json");
    assert_eq!(b_stop_all.len(), 6);
    assert!(b_stop_all.iter().all(|s| !s.running));

    // 监听启停（带完整 Cookie -> cookie_ready）
    let l_start: ListenerStatus = srv
        .client
        .post(format!(
            "{}/api/accounts/{}/listener/start",
            srv.base_url, created_acc.id
        ))
        .send()
        .await
        .expect("start listener")
        .json()
        .await
        .expect("listener start json");
    assert!(l_start.running);
    assert_eq!(l_start.mode, "cookie_ready");

    let l_stop: ListenerStatus = srv
        .client
        .post(format!(
            "{}/api/accounts/{}/listener/stop",
            srv.base_url, created_acc.id
        ))
        .send()
        .await
        .expect("stop listener")
        .json()
        .await
        .expect("listener stop json");
    assert!(!l_stop.running);

    // 删除新建账号
    let del_acc: Value = srv
        .client
        .delete(format!("{}/api/accounts/{}", srv.base_url, created_acc.id))
        .send()
        .await
        .expect("delete account")
        .json()
        .await
        .expect("delete account json");
    assert_eq!(del_acc["deleted"], true);

    // 4. 商品 CRUD
    let created_prod: Product = srv
        .client
        .post(format!("{}/api/products", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "title": "Rust实战测试商品",
            "price": 50.0,
            "min_price": 40.0,
            "stock": 10,
            "description": "测试商品描述",
            "delivery_content": "自动发货卡密：RUST-2026-OK",
            "status": "active"
        }))
        .send()
        .await
        .expect("create product")
        .json()
        .await
        .expect("created product json");
    assert_eq!(created_prod.title, "Rust实战测试商品");

    let updated_prod: Product = srv
        .client
        .patch(format!("{}/api/products/{}", srv.base_url, created_prod.id))
        .json(&json!({
            "price": 48.0,
            "min_price": 38.0,
            "stock": 8
        }))
        .send()
        .await
        .expect("patch product")
        .json()
        .await
        .expect("patched product json");
    assert!((updated_prod.price - 48.0).abs() < 1e-6);
    assert_eq!(updated_prod.stock, 8);

    let del_prod: Value = srv
        .client
        .delete(format!("{}/api/products/{}", srv.base_url, created_prod.id))
        .send()
        .await
        .expect("delete product")
        .json()
        .await
        .expect("delete product json");
    assert_eq!(del_prod["deleted"], true);

    // 5. WebSocket /ws 连接并准备捕获 simulate/incoming 广播事件
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect websocket /ws");

    let first_ws_msg = tokio::time::timeout(Duration::from_secs(3), ws_stream.next())
        .await
        .expect("ws connected timeout")
        .expect("ws stream item")
        .expect("ws frame ok");
    if let WsClientMessage::Text(txt) = first_ws_msg {
        let ev: WsEvent = serde_json::from_str(&txt).expect("parse connected ws event");
        assert_eq!(ev.event, "connected");
    } else {
        panic!("expected text connected frame from /ws");
    }

    // 6. POST /api/simulate/incoming 全链路：
    // 6a. 买家砍价 -> AI 自动回复
    let bargain_res: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_name": "测试买家小王",
            "content": "25块能出吗？",
            "product_id": first_prod_id,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate bargain")
        .json()
        .await
        .expect("simulate bargain json");

    let conv_id = bargain_res["conversation"]["id"]
        .as_i64()
        .expect("conversation id");
    assert_eq!(bargain_res["ai_result"]["intent"], "bargain");
    assert_eq!(bargain_res["ai_message"]["sender_type"], "ai");
    assert!(bargain_res["delivery_message"].is_null());

    // 验证 WebSocket 实时收到 message_created 和 audit_log_created 广播事件
    let mut saw_message_created = false;
    let mut saw_audit_created = false;
    for _ in 0..8 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "message_created"
                    && ev.data["conversation_id"].as_i64() == Some(conv_id)
                {
                    saw_message_created = true;
                }
                if ev.event == "audit_log_created" && ev.data["category"].is_string() {
                    saw_audit_created = true;
                }
                if saw_message_created && saw_audit_created {
                    break;
                }
            }
        }
    }
    assert!(
        saw_message_created,
        "WebSocket /ws should receive message_created event"
    );
    assert!(
        saw_audit_created,
        "WebSocket /ws should receive audit_log_created event"
    );

    // 验证 WebSocket ping/pong
    ws_stream
        .send(WsClientMessage::Text("ping".to_string()))
        .await
        .expect("send ws ping");

    // 6b. 买家已拍下 -> 触发自动发货
    let deliver_res: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_name": "测试买家小王",
            "content": "已拍下付款了，请发货",
            "product_id": first_prod_id,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate deliver")
        .json()
        .await
        .expect("simulate deliver json");
    assert_eq!(deliver_res["ai_result"]["should_deliver"], true);
    assert_eq!(deliver_res["delivery_message"]["sender_type"], "system");
    assert_eq!(deliver_res["delivery_message"]["intent"], "auto_delivery");
    assert!(deliver_res["delivery_message"]["content"]
        .as_str()
        .unwrap_or_default()
        .contains("pan.baidu.com"));

    // 6c. 买家投诉 -> 会话转 handoff
    let handoff_res: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_name": "测试买家小王",
            "content": "链接打不开我要投诉退款找人工",
            "product_id": first_prod_id,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate handoff")
        .json()
        .await
        .expect("simulate handoff json");
    assert_eq!(handoff_res["ai_result"]["should_handoff"], true);
    assert_eq!(handoff_res["conversation"]["status"], "handoff");

    // 6d. 人工回复后关闭 AI
    let human_msg: Message = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "亲您好，人工客服已接手，马上为您补发新链接。",
            "pause_ai": true
        }))
        .send()
        .await
        .expect("send human reply")
        .json()
        .await
        .expect("human msg json");
    assert_eq!(human_msg.sender_type, "human");

    let convs: Vec<Conversation> = srv
        .client
        .get(format!(
            "{}/api/conversations?account_id={first_acc_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("list conversations")
        .json()
        .await
        .expect("conversations json");
    let target_conv = convs
        .iter()
        .find(|c| c.id == conv_id)
        .expect("conversation exists");
    assert!(!target_conv.ai_enabled, "human reply should disable AI");
    assert_eq!(target_conv.status, "open");
    assert_eq!(target_conv.unread_count, 0);

    // 验证关闭 AI 后再来买家消息不再自动生成 AI 回复
    let after_pause: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_name": "测试买家小王",
            "content": "好的我等一下",
            "product_id": first_prod_id,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate after ai pause")
        .json()
        .await
        .expect("simulate after ai pause json");
    assert!(after_pause["ai_message"].is_null());

    // 校验会话消息列表完整落库
    let msgs: Vec<Message> = srv
        .client
        .get(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .send()
        .await
        .expect("list messages")
        .json()
        .await
        .expect("messages json");
    assert!(msgs.len() >= 8, "expected full conversation history");

    // 7. AI 配置 GET / PUT (返回脱敏 AIConfigView) 与 POST /api/ai/test
    let ai_cfg_view: AIConfigView = srv
        .client
        .get(format!("{}/api/ai/config", srv.base_url))
        .send()
        .await
        .expect("get ai config")
        .json()
        .await
        .expect("ai config view json");
    assert_eq!(ai_cfg_view.provider, "deepseek");
    assert!(!ai_cfg_view.has_api_key);
    assert_eq!(ai_cfg_view.timeout_secs, 25);

    let saved_cfg: AIConfigView = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "qwen",
            "base_url": "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "api_key": "",
            "model": "qwen-plus",
            "system_prompt": ai_cfg_view.system_prompt,
            "min_delay_sec": 0.0,
            "max_delay_sec": 0.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 30
        }))
        .send()
        .await
        .expect("put ai config")
        .json()
        .await
        .expect("saved ai config view json");
    assert_eq!(saved_cfg.provider, "qwen");
    assert_eq!(saved_cfg.model, "qwen-plus");
    assert_eq!(saved_cfg.timeout_secs, 30);

    let ai_test: AIReplyResult = srv
        .client
        .post(format!("{}/api/ai/test", srv.base_url))
        .json(&json!({
            "buyer_message": "18块能卖吗",
            "product_id": first_prod_id,
            "account_name": "闲鱼1号-主力接单"
        }))
        .send()
        .await
        .expect("post ai test")
        .json()
        .await
        .expect("ai test json");
    assert_eq!(ai_test.engine_mode, "rule_fallback");
    assert_eq!(ai_test.intent, "bargain");
    assert!(ai_test.reply.contains("22"));

    let _ = ws_stream.close(None).await;
}

#[tokio::test]
async fn test_service_key_and_external_v1_ai_api() {
    let srv = spawn_test_server().await;

    // 启动本地 Mock OpenAI 兼容服务端，返回 usage tokens 并验证动态覆写生效
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(
            |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                let model = body["model"].as_str().unwrap_or("");
                let reply_json = json!({
                    "reply": format!("动态LLM已响应(model={model}, auth_ok={})", auth == "Bearer sk-dynamic-test-999"),
                    "intent": "inquiry",
                    "should_handoff": false,
                    "should_deliver": false
                });
                axum::Json(json!({
                    "model": model,
                    "choices": [{
                        "message": {
                            "content": reply_json.to_string()
                        }
                    }],
                    "usage": {
                        "prompt_tokens": 120,
                        "completion_tokens": 45,
                        "total_tokens": 165
                    }
                }))
            },
        ),
    );
    let mock_tcp = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("bind mock llm port");
    let mock_addr = mock_tcp.local_addr().expect("mock llm addr");
    let mock_handle = tokio::spawn(async move {
        let _ = axum::serve(mock_tcp, mock_router).await;
    });

    let accounts: Vec<AccountView> = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("list accounts")
        .json()
        .await
        .expect("accounts json");
    let products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products", srv.base_url))
        .send()
        .await
        .expect("list products")
        .json()
        .await
        .expect("products json");
    let first_acc_id = accounts[0].id;
    let first_prod_id = products
        .iter()
        .find(|p| p.account_id == first_acc_id)
        .expect("product for account 1")
        .id;

    // 1. GET /api/service-key 获取自动初始化的服务 Key
    let key_info: ServiceKeyInfo = srv
        .client
        .get(format!("{}/api/service-key", srv.base_url))
        .send()
        .await
        .expect("get service key")
        .json()
        .await
        .expect("service key json");
    assert!(
        key_info.api_key.starts_with("xyhub_"),
        "expected xyhub_ prefix, got {}",
        key_info.api_key
    );
    assert_eq!(key_info.source, "db");

    // 2. POST /api/v1/ai/reply 无 Key -> 401
    let unauth_resp = srv
        .client
        .post(format!("{}/api/v1/ai/reply", srv.base_url))
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_message": "你好有货吗"
        }))
        .send()
        .await
        .expect("unauth reply req");
    assert_eq!(unauth_resp.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 3. 连接 WebSocket /ws，验证 POST /api/v1/ai/reply 带 X-API-Key 落库并触发 WS 广播
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    let reply_resp = srv
        .client
        .post(format!("{}/api/v1/ai/reply", srv.base_url))
        .header("X-API-Key", &key_info.api_key)
        .json(&json!({
            "account_id": first_acc_id,
            "buyer_name": "外部Webhook买家",
            "buyer_message": "26元能出吗？",
            "product_id": first_prod_id,
            "save_to_conversation": true,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("v1 ai reply req");
    assert_eq!(reply_resp.status(), reqwest::StatusCode::OK);
    let reply_body: Value = reply_resp.json().await.expect("v1 reply json");
    assert_eq!(reply_body["ok"], true);
    let conv_id = reply_body["conversation_id"]
        .as_i64()
        .expect("saved conversation_id");
    assert_eq!(reply_body["ai_result"]["intent"], "bargain");
    assert_eq!(reply_body["messages"].as_array().map(Vec::len), Some(2));

    let mut saw_ws_msg = false;
    for _ in 0..8 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "message_created"
                    && ev.data["conversation_id"].as_i64() == Some(conv_id)
                {
                    saw_ws_msg = true;
                    break;
                }
            }
        }
    }
    assert!(
        saw_ws_msg,
        "POST /api/v1/ai/reply should broadcast WS message_created"
    );

    // 4. POST /api/v1/ai/reply 动态传入 base_url / api_key / model 覆写直连本地 Mock LLM，校验 token 与 latency_ms
    let override_resp = srv
        .client
        .post(format!("{}/api/v1/ai/reply", srv.base_url))
        .header("X-API-Key", &key_info.api_key)
        .json(&json!({
            "buyer_message": "支持Mac吗？",
            "product_id": first_prod_id,
            "save_to_conversation": false,
            "skip_delay": true,
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "sk-dynamic-test-999",
            "model": "mock-gpt-override"
        }))
        .send()
        .await
        .expect("v1 ai reply override req");
    assert_eq!(override_resp.status(), reqwest::StatusCode::OK);
    let override_body: Value = override_resp.json().await.expect("override json");
    assert_eq!(override_body["ai_result"]["engine_mode"], "llm");
    assert_eq!(override_body["ai_result"]["prompt_tokens"], 120);
    assert_eq!(override_body["ai_result"]["completion_tokens"], 45);
    assert_eq!(override_body["ai_result"]["total_tokens"], 165);
    assert_eq!(override_body["ai_result"]["model_used"], "mock-gpt-override");
    assert!(override_body["ai_result"]["latency_ms"].is_u64());
    assert!(override_body["ai_result"]["reply"]
        .as_str()
        .unwrap_or_default()
        .contains("model=mock-gpt-override, auth_ok=true"));

    // 5. POST /api/service-key/rotate：轮换后旧 Key 立即 401，新 Key (Bearer) 200
    let rotated: ServiceKeyInfo = srv
        .client
        .post(format!("{}/api/service-key/rotate", srv.base_url))
        .send()
        .await
        .expect("rotate key")
        .json()
        .await
        .expect("rotated json");
    assert!(rotated.api_key.starts_with("xyhub_"));
    assert_ne!(rotated.api_key, key_info.api_key);

    let old_key_resp = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("X-API-Key", &key_info.api_key)
        .json(&json!({ "action": "get_status" }))
        .send()
        .await
        .expect("old key action req");
    assert_eq!(old_key_resp.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 6. POST /api/v1/ai/action：测试 update_llm_credentials 返回脱敏 AIConfigView
    let update_llm_resp = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("Authorization", format!("Bearer {}", rotated.api_key))
        .json(&json!({
            "action": "update_llm_credentials",
            "provider": "openai",
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "sk-dynamic-test-999",
            "model": "hot-injected-model"
        }))
        .send()
        .await
        .expect("update_llm_credentials req");
    assert_eq!(update_llm_resp.status(), reqwest::StatusCode::OK);
    let update_llm_body: Value = update_llm_resp.json().await.expect("update_llm json");
    assert_eq!(update_llm_body["ok"], true);
    assert_eq!(update_llm_body["ai_config"]["provider"], "openai");
    assert_eq!(update_llm_body["ai_config"]["model"], "hot-injected-model");
    assert_eq!(update_llm_body["ai_config"]["has_api_key"], true);
    assert!(update_llm_body["ai_config"].get("api_key").is_none());

    // 确认 GET /api/ai/config 已热更新且不泄露明文 Key
    let persisted_raw: Value = srv
        .client
        .get(format!("{}/api/ai/config", srv.base_url))
        .send()
        .await
        .expect("get ai config after hot update")
        .json()
        .await
        .expect("ai config raw json");
    assert!(persisted_raw.get("api_key").is_none());
    assert_eq!(persisted_raw["model"], "hot-injected-model");
    assert_eq!(persisted_raw["has_api_key"], true);
    assert_eq!(persisted_raw["api_key_masked"], "sk-d***-999");

    // toggle_account_ai 远程关闭并重新开启账号 AI
    let toggle_off: Value = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("X-API-Key", &rotated.api_key)
        .json(&json!({
            "action": "toggle_account_ai",
            "account_id": first_acc_id,
            "ai_enabled": false
        }))
        .send()
        .await
        .expect("toggle off")
        .json()
        .await
        .expect("toggle off json");
    assert_eq!(toggle_off["ok"], true);
    assert_eq!(toggle_off["account"]["ai_enabled"], false);

    let toggle_on: Value = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("X-API-Key", &rotated.api_key)
        .json(&json!({
            "action": "toggle_account_ai",
            "account_id": first_acc_id,
            "ai_enabled": true
        }))
        .send()
        .await
        .expect("toggle on")
        .json()
        .await
        .expect("toggle on json");
    assert_eq!(toggle_on["ok"], true);
    assert_eq!(toggle_on["account"]["ai_enabled"], true);

    // get_status 校验统计与大模型凭据就绪状态
    let status_body: Value = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("X-API-Key", &rotated.api_key)
        .json(&json!({ "action": "get_status" }))
        .send()
        .await
        .expect("get_status req")
        .json()
        .await
        .expect("get_status json");
    assert_eq!(status_body["ok"], true);
    assert_eq!(status_body["stats"]["total_accounts"], 5);
    assert_eq!(status_body["ai_config"]["has_api_key"], true);
    assert_eq!(status_body["ai_config"]["model"], "hot-injected-model");

    // POST /api/ai/test 临时覆写验证（含 tokens & latency_ms）
    let test_override: AIReplyResult = srv
        .client
        .post(format!("{}/api/ai/test", srv.base_url))
        .json(&json!({
            "buyer_message": "你好",
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "sk-dynamic-test-999",
            "model": "test-temp-model"
        }))
        .send()
        .await
        .expect("ai test override")
        .json()
        .await
        .expect("ai test override json");
    assert_eq!(test_override.engine_mode, "llm");
    assert_eq!(test_override.total_tokens, Some(165));
    assert!(test_override
        .reply
        .contains("model=test-temp-model, auth_ok=true"));

    let _ = ws_stream.close(None).await;
    mock_handle.abort();
}

#[tokio::test]
async fn test_security_cors_and_secret_masking() {
    let srv = spawn_test_server_with_cors_port(Some(8765)).await;

    // 1. CORS 拦截：https://evil.com 绝不返回 access-control-allow-origin
    let evil_preflight = srv
        .client
        .request(
            reqwest::Method::OPTIONS,
            format!("{}/api/ai/config", srv.base_url),
        )
        .header("Origin", "https://evil.com")
        .header("Access-Control-Request-Method", "GET")
        .send()
        .await
        .expect("evil preflight");
    assert!(
        evil_preflight
            .headers()
            .get("access-control-allow-origin")
            .is_none(),
        "evil.com must NOT receive access-control-allow-origin header"
    );

    let evil_get = srv
        .client
        .get(format!("{}/api/ai/config", srv.base_url))
        .header("Origin", "https://evil.com")
        .send()
        .await
        .expect("evil get");
    assert!(
        evil_get
            .headers()
            .get("access-control-allow-origin")
            .is_none(),
        "evil.com GET must NOT receive access-control-allow-origin header"
    );

    // 同源 http://127.0.0.1:8765 与 http://localhost:8765 允许
    for allowed_origin in ["http://127.0.0.1:8765", "http://localhost:8765"] {
        let ok_preflight = srv
            .client
            .request(
                reqwest::Method::OPTIONS,
                format!("{}/api/ai/config", srv.base_url),
            )
            .header("Origin", allowed_origin)
            .header("Access-Control-Request-Method", "PUT")
            .send()
            .await
            .expect("allowed preflight");
        assert_eq!(
            ok_preflight
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(allowed_origin),
            "origin {allowed_origin} should be allowed"
        );
    }

    // 2. 启动本地 Mock LLM 验证留空 api_key 提交后库中原 Key 仍然真实保留
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|headers: axum::http::HeaderMap| async move {
            let auth = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let ok = auth == "Bearer sk-secret-prod-987654321";
            axum::Json(json!({
                "choices": [{
                    "message": {
                        "content": json!({
                            "reply": format!("key_retained={ok}"),
                            "intent": "inquiry",
                            "should_handoff": false,
                            "should_deliver": false
                        }).to_string()
                    }
                }],
                "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
            }))
        }),
    );
    let mock_tcp = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("bind mock llm");
    let mock_addr = mock_tcp.local_addr().expect("mock addr");
    let mock_handle = tokio::spawn(async move {
        let _ = axum::serve(mock_tcp, mock_router).await;
    });

    // 保存真实 API Key
    let save_resp = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "openai",
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "sk-secret-prod-987654321",
            "model": "gpt-4o-mini",
            "system_prompt": "你是闲鱼卖家",
            "min_delay_sec": 0.0,
            "max_delay_sec": 0.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 20
        }))
        .send()
        .await
        .expect("save ai config");
    assert_eq!(save_resp.status(), reqwest::StatusCode::OK);
    let saved_raw: Value = save_resp.json().await.expect("saved json");
    assert!(saved_raw.get("api_key").is_none());
    assert_eq!(saved_raw["has_api_key"], true);
    assert_eq!(saved_raw["api_key_masked"], "sk-s***4321");
    assert!(
        !saved_raw.to_string().contains("sk-secret-prod-987654321"),
        "GET/PUT /api/ai/config must never leak plaintext api_key"
    );

    // 留空 api_key 再次 PUT /api/ai/config，必须保留库中原 Key
    let keep_resp = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "openai",
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "",
            "model": "gpt-4o-mini-v2",
            "system_prompt": "你是闲鱼卖家",
            "min_delay_sec": 0.0,
            "max_delay_sec": 0.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 25
        }))
        .send()
        .await
        .expect("put ai config empty key");
    assert_eq!(keep_resp.status(), reqwest::StatusCode::OK);
    let kept_view: AIConfigView = keep_resp.json().await.expect("kept view");
    assert!(kept_view.has_api_key);
    assert_eq!(kept_view.api_key_masked, "sk-s***4321");
    assert_eq!(kept_view.model, "gpt-4o-mini-v2");

    // 实测 POST /api/ai/test 留空 api_key 调用 Mock LLM，验证库中原 Key 确实保留并随请求发出
    let test_res: AIReplyResult = srv
        .client
        .post(format!("{}/api/ai/test", srv.base_url))
        .json(&json!({ "buyer_message": "在吗" }))
        .send()
        .await
        .expect("ai test retained key")
        .json()
        .await
        .expect("ai test retained key json");
    assert_eq!(test_res.engine_mode, "llm");
    assert!(
        test_res.reply.contains("key_retained=true"),
        "expected retained API key to reach LLM, got: {}",
        test_res.reply
    );

    // 3. 账号代理账密脱敏：GET /api/accounts 与编辑不覆盖
    let acc_resp = srv
        .client
        .post(format!("{}/api/accounts", srv.base_url))
        .json(&json!({
            "name": "代理脱敏验证号",
            "proxy_url": "http://proxy_user:TopSecretPwd99@127.0.0.1:18080",
            "slot_index": 7
        }))
        .send()
        .await
        .expect("create proxy acc");
    assert_eq!(acc_resp.status(), reqwest::StatusCode::CREATED);
    let acc_body = acc_resp.text().await.expect("acc body");
    assert!(
        !acc_body.contains("TopSecretPwd99") && !acc_body.contains("proxy_user"),
        "account creation response leaked proxy credentials: {acc_body}"
    );
    let acc_view: AccountView = serde_json::from_str(&acc_body).expect("parse acc view");
    assert_eq!(acc_view.proxy_masked, "http://***@127.0.0.1:18080");
    assert_eq!(acc_view.proxy_url, "http://***@127.0.0.1:18080");

    let list_text = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("list accounts text")
        .text()
        .await
        .expect("read list accounts text");
    assert!(
        !list_text.contains("TopSecretPwd99"),
        "GET /api/accounts leaked proxy password"
    );

    mock_handle.abort();
}

#[tokio::test]
async fn test_input_validation_and_foreign_key_prechecks() {
    let srv = spawn_test_server().await;

    // 辅助断言：校验返回指定 4xx 且响应体是 {"error": "..."} JSON（零 500）
    async fn assert_error_json(resp: reqwest::Response, expected: reqwest::StatusCode, label: &str) {
        let status = resp.status();
        let text = resp.text().await.expect("read err body");
        assert_eq!(status, expected, "{label}: unexpected status, body={text}");
        let val: Value =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{label}: non-JSON error body ({e}): {text}"));
        assert!(
            val.get("error").and_then(Value::as_str).is_some_and(|s| !s.is_empty()),
            "{label}: missing non-empty error field in {text}"
        );
    }

    // 1. 非法 proxy_url -> 400
    let r = srv
        .client
        .post(format!("{}/api/accounts", srv.base_url))
        .json(&json!({ "name": "坏代理号", "proxy_url": "not-a-proxy://??" }))
        .send()
        .await
        .expect("bad proxy");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "invalid proxy_url").await;

    // 2. 负 price / min_price > price / 负 stock -> 400
    for (label, body) in [
        (
            "negative price",
            json!({ "account_id": 1, "title": "坏商品1", "price": -10.5, "min_price": 0.0, "stock": 5 }),
        ),
        (
            "min_price > price",
            json!({ "account_id": 1, "title": "坏商品2", "price": 20.0, "min_price": 99.0, "stock": 5 }),
        ),
        (
            "negative stock",
            json!({ "account_id": 1, "title": "坏商品3", "price": 20.0, "min_price": 10.0, "stock": -20 }),
        ),
        (
            "invalid status",
            json!({ "account_id": 1, "title": "坏商品4", "price": 20.0, "min_price": 10.0, "stock": 5, "status": "deleted" }),
        ),
    ] {
        let r = srv
            .client
            .post(format!("{}/api/products", srv.base_url))
            .json(&body)
            .send()
            .await
            .expect(label);
        assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, label).await;
    }

    // 3. 外键预检：PATCH /api/products/1 传不存在 account_id: 99999 -> 404
    let r = srv
        .client
        .patch(format!("{}/api/products/1", srv.base_url))
        .json(&json!({ "account_id": 99999 }))
        .send()
        .await
        .expect("patch product bad fk");
    assert_error_json(r, reqwest::StatusCode::NOT_FOUND, "patch product fk 99999").await;

    // 4. 外键预检：POST /api/simulate/incoming 传不存在 product_id: 99999 -> 404
    let r = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "测试买家",
            "content": "你好",
            "product_id": 99999,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate bad product fk");
    assert_error_json(
        r,
        reqwest::StatusCode::NOT_FOUND,
        "simulate product_id 99999",
    )
    .await;

    // 5. PUT /api/ai/config 传 ftp://bad 或 min_delay > max_delay -> 400
    let r = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "custom",
            "base_url": "ftp://bad",
            "api_key": "",
            "model": "gpt-4o",
            "system_prompt": "hi",
            "min_delay_sec": 0.5,
            "max_delay_sec": 1.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 25
        }))
        .send()
        .await
        .expect("put ai config ftp");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "ai config ftp://bad").await;

    let r = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "custom",
            "base_url": "https://api.deepseek.com/v1",
            "api_key": "",
            "model": "deepseek-chat",
            "system_prompt": "hi",
            "min_delay_sec": 10.0,
            "max_delay_sec": 1.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 25
        }))
        .send()
        .await
        .expect("put ai config delay inverted");
    assert_error_json(
        r,
        reqwest::StatusCode::BAD_REQUEST,
        "ai config min_delay > max_delay",
    )
    .await;

    // 6. 先创建一个合法会话，再验证 PATCH /api/conversations/:id 传非法 status 或负 unread_count -> 400
    let sim: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "边界测试买家",
            "content": "在吗",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("seed conv")
        .json()
        .await
        .expect("seed conv json");
    let conv_id = sim["conversation"]["id"].as_i64().expect("conv id");

    let r = srv
        .client
        .patch(format!("{}/api/conversations/{conv_id}", srv.base_url))
        .json(&json!({ "status": "arbitrary_garbage" }))
        .send()
        .await
        .expect("patch conv bad status");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "conv bad status").await;

    let r = srv
        .client
        .patch(format!("{}/api/conversations/{conv_id}", srv.base_url))
        .json(&json!({ "unread_count": -99 }))
        .send()
        .await
        .expect("patch conv negative unread");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "conv negative unread").await;

    // 7. 非法 JSON 语法与非法路径 ID -> 统一 400 JSON {"error": ...}
    let r = srv
        .client
        .post(format!("{}/api/accounts", srv.base_url))
        .header("Content-Type", "application/json")
        .body("{not valid json")
        .send()
        .await
        .expect("malformed json");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "malformed json syntax").await;

    let r = srv
        .client
        .patch(format!("{}/api/accounts/not_an_int", srv.base_url))
        .json(&json!({ "remark": "x" }))
        .send()
        .await
        .expect("bad path param");
    assert_error_json(r, reqwest::StatusCode::BAD_REQUEST, "invalid path id").await;
}

#[tokio::test]
async fn test_anti_loss_delivery_dedup_and_manual_redeliver() {
    let srv = spawn_test_server().await;

    // 1. 拍前咨询「怎么发货/自动发货吗」绝不触发自动发货
    let pre: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "防重发买家A",
            "content": "请问怎么发货？支持自动发货吗？",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("pre-order inquiry")
        .json()
        .await
        .expect("pre-order json");
    let conv_id = pre["conversation"]["id"].as_i64().expect("conv id");
    assert_eq!(pre["ai_result"]["intent"], "inquiry");
    assert_eq!(pre["ai_result"]["should_deliver"], false);
    assert!(pre["delivery_message"].is_null());

    // 2. 首次「已拍下请发货」触发自动发货
    let first_deliver: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "防重发买家A",
            "content": "已拍下付款了，请发货",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("first deliver")
        .json()
        .await
        .expect("first deliver json");
    assert_eq!(first_deliver["ai_result"]["should_deliver"], true);
    assert_eq!(
        first_deliver["delivery_message"]["intent"],
        "auto_delivery"
    );
    assert!(first_deliver["delivery_message"]["content"]
        .as_str()
        .unwrap_or_default()
        .contains("pan.baidu.com"));

    // 3. 二次「发货了吗谢谢」被防重发机制跳过，不重复发出卡密
    let second_ask: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "防重发买家A",
            "content": "发货了吗谢谢",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("second deliver ask")
        .json()
        .await
        .expect("second deliver json");
    assert_eq!(second_ask["ai_result"]["should_deliver"], false);
    assert!(second_ask["delivery_message"].is_null());
    assert!(second_ask["ai_result"]["delivery_skipped_reason"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));

    // 4. POST /api/conversations/:id/redeliver 手动补发成功
    let redeliver_resp = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/redeliver",
            srv.base_url
        ))
        .send()
        .await
        .expect("manual redeliver");
    assert_eq!(redeliver_resp.status(), reqwest::StatusCode::OK);
    let redeliver_body: Value = redeliver_resp.json().await.expect("redeliver json");
    assert_eq!(redeliver_body["ok"], true);
    assert_eq!(redeliver_body["message"]["sender_type"], "system");
    assert_eq!(redeliver_body["message"]["intent"], "manual_redeliver");
    assert!(redeliver_body["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .contains("pan.baidu.com"));
}

#[tokio::test]
async fn test_compliance_rules_and_llm_sensitive_filtering() {
    let srv = spawn_test_server().await;

    // 1. 读取默认规则并追加自定义敏感词
    let mut rules: ComplianceConfig = srv
        .client
        .get(format!("{}/api/compliance/rules", srv.base_url))
        .send()
        .await
        .expect("get compliance rules")
        .json()
        .await
        .expect("rules json");
    assert!(rules.enabled);
    assert!(rules.builtin_words.iter().any(|w| w == "微信"));

    rules.custom_words = vec!["独家站外群".to_string()];
    rules.replacement = "[已屏蔽]".to_string();
    let saved_rules: ComplianceConfig = srv
        .client
        .put(format!("{}/api/compliance/rules", srv.base_url))
        .json(&rules)
        .send()
        .await
        .expect("put compliance rules")
        .json()
        .await
        .expect("saved rules json");
    assert_eq!(saved_rules.replacement, "[已屏蔽]");
    assert_eq!(saved_rules.custom_words, vec!["独家站外群".to_string()]);

    // 2. POST /api/compliance/check 命中微信/VX/支付宝转账/自定义词并过滤
    let check: ComplianceCheckResp = srv
        .client
        .post(format!("{}/api/compliance/check", srv.base_url))
        .json(&json!({
            "text": "亲加我微 信或者VX，支付宝转账后进独家站外群"
        }))
        .send()
        .await
        .expect("compliance check")
        .json()
        .await
        .expect("compliance check json");
    assert!(check.filtered);
    assert!(check.hits.len() >= 4, "expected >=4 hits, got {:?}", check.hits);
    assert!(check.clean_text.contains("[已屏蔽]"));
    assert!(!check.clean_text.contains("独家站外群"));

    // 3. 模拟 LLM 回复中夹带违禁词 -> 强制触发 compliance_filtered=true 并写入审计日志
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|| async move {
            axum::Json(json!({
                "choices": [{
                    "message": {
                        "content": json!({
                            "reply": "亲可以加我VX或者支付宝转账优惠5元哦",
                            "intent": "bargain",
                            "should_handoff": false,
                            "should_deliver": false
                        }).to_string()
                    }
                }],
                "usage": { "prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70 }
            }))
        }),
    );
    let mock_tcp = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("bind mock llm");
    let mock_addr = mock_tcp.local_addr().expect("mock addr");
    let mock_handle = tokio::spawn(async move {
        let _ = axum::serve(mock_tcp, mock_router).await;
    });

    let _ = srv
        .client
        .put(format!("{}/api/ai/config", srv.base_url))
        .json(&json!({
            "provider": "openai",
            "base_url": format!("http://{mock_addr}/v1"),
            "api_key": "sk-compliance-test-key",
            "model": "mock-llm",
            "system_prompt": "test",
            "min_delay_sec": 0.0,
            "max_delay_sec": 0.0,
            "auto_deliver_enabled": true,
            "timeout_secs": 15
        }))
        .send()
        .await
        .expect("configure mock llm");

    let sim: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "合规测试买家",
            "content": "能便宜点吗",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate compliance")
        .json()
        .await
        .expect("simulate compliance json");

    assert_eq!(sim["ai_result"]["engine_mode"], "llm");
    assert_eq!(sim["ai_result"]["compliance_filtered"], true);
    assert!(sim["ai_result"]["sensitive_hits"]
        .as_array()
        .is_some_and(|arr| !arr.is_empty()));
    let reply_text = sim["ai_message"]["content"].as_str().unwrap_or_default();
    assert!(!reply_text.contains("VX") && !reply_text.contains("支付宝"));
    assert!(reply_text.contains("[已屏蔽]"));

    let comp_logs: Vec<AuditLogRow> = srv
        .client
        .get(format!(
            "{}/api/audit-logs?category=compliance&level=warn&limit=20",
            srv.base_url
        ))
        .send()
        .await
        .expect("list compliance audit logs")
        .json()
        .await
        .expect("audit logs json");
    assert!(
        comp_logs
            .iter()
            .any(|row| row.message.contains("命中闲鱼防封敏感词")),
        "expected compliance audit log entry, got: {comp_logs:?}"
    );

    mock_handle.abort();
}

#[tokio::test]
async fn test_ops_endpoints_audit_export_backup_and_cdp_sync() {
    let srv = spawn_test_server().await;

    // 1. 生成一条会话用于导出测试
    let sim: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "导出测试买家",
            "content": "你好在吗",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate for export")
        .json()
        .await
        .expect("simulate json");
    let conv_id = sim["conversation"]["id"].as_i64().expect("conv id");

    // 2. GET /api/conversations/:id/export
    let exported_conv: Value = srv
        .client
        .get(format!(
            "{}/api/conversations/{conv_id}/export",
            srv.base_url
        ))
        .send()
        .await
        .expect("export conv")
        .json()
        .await
        .expect("export conv json");
    assert_eq!(exported_conv["conversation"]["id"], conv_id);
    assert!(exported_conv["exported_at"].is_string());
    assert!(exported_conv["messages"]
        .as_array()
        .is_some_and(|m| m.len() >= 2));

    // 3. POST /api/accounts/:id/browser/sync-cookie（dry_run 下未启动与已启动均返回 200 清晰结构，不 500）
    let sync_before_start = srv
        .client
        .post(format!(
            "{}/api/accounts/1/browser/sync-cookie",
            srv.base_url
        ))
        .send()
        .await
        .expect("sync cookie before browser start");
    assert_eq!(sync_before_start.status(), reqwest::StatusCode::OK);
    let sync_res1: CdpSyncResult = sync_before_start.json().await.expect("sync res 1");
    assert_eq!(sync_res1.account_id, 1);
    assert!(!sync_res1.ok);
    assert!(!sync_res1.message.is_empty());

    let _ = srv
        .client
        .post(format!("{}/api/accounts/1/browser/start", srv.base_url))
        .send()
        .await
        .expect("start browser 1");
    let sync_after_start = srv
        .client
        .post(format!(
            "{}/api/accounts/1/browser/sync-cookie",
            srv.base_url
        ))
        .send()
        .await
        .expect("sync cookie in dry_run");
    assert_eq!(sync_after_start.status(), reqwest::StatusCode::OK);
    let sync_res2: CdpSyncResult = sync_after_start.json().await.expect("sync res 2");
    assert_eq!(sync_res2.account_id, 1);
    assert!(!sync_res2.message.is_empty());

    // 4. GET /api/backup/export 与 POST /api/backup/import 完整往返恢复
    let backup: BackupPayload = srv
        .client
        .get(format!("{}/api/backup/export", srv.base_url))
        .send()
        .await
        .expect("export backup")
        .json()
        .await
        .expect("backup json");
    assert_eq!(backup.accounts.len(), 5);
    assert_eq!(backup.products.len(), 4);

    // 新增一个临时账号后再用备份恢复，校验还原回 5 个账号
    let extra_acc: AccountView = srv
        .client
        .post(format!("{}/api/accounts", srv.base_url))
        .json(&json!({ "name": "待被覆盖的临时号", "slot_index": 9 }))
        .send()
        .await
        .expect("create temp acc")
        .json()
        .await
        .expect("temp acc json");
    assert_eq!(extra_acc.name, "待被覆盖的临时号");

    let import_resp = srv
        .client
        .post(format!("{}/api/backup/import", srv.base_url))
        .json(&backup)
        .send()
        .await
        .expect("import backup");
    assert_eq!(import_resp.status(), reqwest::StatusCode::OK);
    let import_body: Value = import_resp.json().await.expect("import json");
    assert_eq!(import_body["ok"], true);
    assert_eq!(import_body["accounts_imported"], 5);
    assert_eq!(import_body["products_imported"], 4);

    let restored_accounts: Vec<AccountView> = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("accounts after restore")
        .json()
        .await
        .expect("restored accounts json");
    assert_eq!(restored_accounts.len(), 5);

    // 5. GET /api/audit-logs 与 DELETE /api/audit-logs
    let logs: Vec<AuditLogRow> = srv
        .client
        .get(format!("{}/api/audit-logs?limit=50", srv.base_url))
        .send()
        .await
        .expect("list audit logs")
        .json()
        .await
        .expect("audit logs json");
    assert!(!logs.is_empty(), "expected audit logs to be recorded");

    let cleared: Value = srv
        .client
        .delete(format!("{}/api/audit-logs", srv.base_url))
        .send()
        .await
        .expect("clear audit logs")
        .json()
        .await
        .expect("cleared json");
    assert!(cleared["cleared"].as_u64().unwrap_or(0) >= 1);

    let logs_after: Vec<AuditLogRow> = srv
        .client
        .get(format!("{}/api/audit-logs", srv.base_url))
        .send()
        .await
        .expect("list audit logs after clear")
        .json()
        .await
        .expect("audit logs after clear json");
    assert!(logs_after.is_empty());
}

#[tokio::test]
async fn test_order_full_lifecycle_and_chat_cards() {
    let srv = spawn_test_server().await;

    // 连接 WS 监听 order_updated 与 message_created 实时推送
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    // 1. 校验预置订单列表（4 条覆盖 pending_payment / pending_shipment / shipped / refunding）
    let seeded_orders: Vec<Order> = srv
        .client
        .get(format!("{}/api/orders", srv.base_url))
        .send()
        .await
        .expect("list seeded orders")
        .json()
        .await
        .expect("seeded orders json");
    assert!(seeded_orders.len() >= 4, "expected >=4 seeded orders");

    // 2. 创建一条会话 + 创建新订单（自动关联会话）
    let sim: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "订单全周期买家",
            "content": "我想买这个商品",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("seed conv for order")
        .json()
        .await
        .expect("seed conv json");
    let conv_id = sim["conversation"]["id"].as_i64().expect("conv id");

    // 边界校验：不存在 account_id -> 404，负数价格 -> 400
    let bad_acc = srv
        .client
        .post(format!("{}/api/orders", srv.base_url))
        .json(&json!({
            "account_id": 99999,
            "buyer_name": "X",
            "product_title": "坏单",
            "original_price": 10.0
        }))
        .send()
        .await
        .expect("bad account order");
    assert_eq!(bad_acc.status(), reqwest::StatusCode::NOT_FOUND);

    let bad_price = srv
        .client
        .post(format!("{}/api/orders", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "X",
            "product_title": "负价单",
            "original_price": -5.0
        }))
        .send()
        .await
        .expect("negative price order");
    assert_eq!(bad_price.status(), reqwest::StatusCode::BAD_REQUEST);

    // 正常创建待付款订单（不显式传 conversation_id，验证自动关联同店同买家会话）
    let create_resp = srv
        .client
        .post(format!("{}/api/orders", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "product_id": 1,
            "buyer_name": "订单全周期买家",
            "product_title": "Mac效率神器+AI自动化实战教程合集",
            "original_price": 39.9,
            "final_price": 39.9,
            "status": "pending_payment",
            "remark": "初始待付订单"
        }))
        .send()
        .await
        .expect("create order");
    assert_eq!(create_resp.status(), reqwest::StatusCode::CREATED);
    let order: Order = create_resp.json().await.expect("created order json");
    assert_eq!(order.status, "pending_payment");
    assert_eq!(order.conversation_id, Some(conv_id));
    assert!(!order.reminded_pay);
    assert!(!order.evaluated);

    // 3. 改价 change-price -> 更新 final_price 并向聊天推 order_card（intent=order_change_price）
    let cp_resp = srv
        .client
        .post(format!(
            "{}/api/orders/{}/change-price",
            srv.base_url, order.id
        ))
        .json(&json!({
            "final_price": 28.8,
            "reason": "老客户直降优惠"
        }))
        .send()
        .await
        .expect("change price");
    assert_eq!(cp_resp.status(), reqwest::StatusCode::OK);
    let cp_body: Value = cp_resp.json().await.expect("cp json");
    assert_eq!(cp_body["ok"], true);
    assert!((cp_body["order"]["final_price"].as_f64().unwrap_or(0.0) - 28.8).abs() < 1e-6);
    assert_eq!(cp_body["message"]["msg_type"], "order_card");
    assert_eq!(cp_body["message"]["intent"], "order_change_price");

    // 4. 催付 remind-pay -> reminded_pay=true 并推 order_remind_pay 卡片
    let remind_resp = srv
        .client
        .post(format!(
            "{}/api/orders/{}/remind-pay",
            srv.base_url, order.id
        ))
        .json(&json!({
            "custom_message": "亲，帮您改好 28.8 元啦，付款后立即发出哦~"
        }))
        .send()
        .await
        .expect("remind pay");
    assert_eq!(remind_resp.status(), reqwest::StatusCode::OK);
    let remind_body: Value = remind_resp.json().await.expect("remind json");
    assert_eq!(remind_body["ok"], true);
    assert_eq!(remind_body["order"]["reminded_pay"], true);
    assert_eq!(remind_body["message"]["msg_type"], "order_card");
    assert_eq!(remind_body["message"]["intent"], "order_remind_pay");

    // 5. 模拟买家已付款，再执行物流发货 ship（先校验缺运单号 -> 400，再带顺丰运单号发货）
    let bad_ship = srv
        .client
        .post(format!("{}/api/orders/{}/ship", srv.base_url, order.id))
        .json(&json!({ "is_virtual": false, "express_company": "顺丰速运" }))
        .send()
        .await
        .expect("bad ship missing tracking");
    assert_eq!(bad_ship.status(), reqwest::StatusCode::BAD_REQUEST);

    let ship_resp = srv
        .client
        .post(format!("{}/api/orders/{}/ship", srv.base_url, order.id))
        .json(&json!({
            "express_company": "顺丰速运",
            "tracking_no": "SF1029384756001",
            "is_virtual": false,
            "delivery_note": "已打包顺丰发出"
        }))
        .send()
        .await
        .expect("ship order");
    assert_eq!(ship_resp.status(), reqwest::StatusCode::OK);
    let ship_body: Value = ship_resp.json().await.expect("ship json");
    assert_eq!(ship_body["ok"], true);
    assert_eq!(ship_body["order"]["status"], "shipped");
    assert_eq!(ship_body["order"]["express_company"], "顺丰速运");
    assert_eq!(ship_body["order"]["tracking_no"], "SF1029384756001");
    assert_eq!(ship_body["message"]["msg_type"], "order_card");
    assert_eq!(ship_body["message"]["intent"], "order_shipped");

    // 已发货订单再次催付应被 400 拒绝
    let remind_after_ship = srv
        .client
        .post(format!(
            "{}/api/orders/{}/remind-pay",
            srv.base_url, order.id
        ))
        .send()
        .await
        .expect("remind after ship");
    assert_eq!(remind_after_ship.status(), reqwest::StatusCode::BAD_REQUEST);

    // 6. 自动评价 rate -> evaluated=true 且 shipped 自动转为 completed 并推 order_rated 卡片
    let rate_resp = srv
        .client
        .post(format!("{}/api/orders/{}/rate", srv.base_url, order.id))
        .json(&json!({
            "rating": "good",
            "comment": "爽快好买家，五星好评，欢迎下次光临！"
        }))
        .send()
        .await
        .expect("rate order");
    assert_eq!(rate_resp.status(), reqwest::StatusCode::OK);
    let rate_body: Value = rate_resp.json().await.expect("rate json");
    assert_eq!(rate_body["ok"], true);
    assert_eq!(rate_body["order"]["evaluated"], true);
    assert_eq!(rate_body["order"]["status"], "completed");
    assert_eq!(rate_body["message"]["msg_type"], "order_card");
    assert_eq!(rate_body["message"]["intent"], "order_rated");

    // 7. 另建一笔待发货订单测试虚拟发货 + 退款全流程（request -> reject -> request -> agree）
    let order2: Order = srv
        .client
        .post(format!("{}/api/orders", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "conversation_id": conv_id,
            "product_id": 1,
            "buyer_name": "订单全周期买家",
            "product_title": "虚拟资料发货测试单",
            "original_price": 19.9,
            "status": "pending_shipment"
        }))
        .send()
        .await
        .expect("create virtual order")
        .json()
        .await
        .expect("virtual order json");

    let vship_body: Value = srv
        .client
        .post(format!("{}/api/orders/{}/ship", srv.base_url, order2.id))
        .json(&json!({ "is_virtual": true }))
        .send()
        .await
        .expect("virtual ship")
        .json()
        .await
        .expect("virtual ship json");
    assert_eq!(vship_body["order"]["status"], "shipped");
    assert!(!vship_body["order"]["tracking_no"]
        .as_str()
        .unwrap_or_default()
        .is_empty());

    // 发起退款 -> 拒绝退款 -> 再次申请 -> 同意退款（转为 closed）
    let req_refund: Value = srv
        .client
        .post(format!(
            "{}/api/orders/{}/refund-action",
            srv.base_url, order2.id
        ))
        .json(&json!({ "action": "request", "reason": "拍错了" }))
        .send()
        .await
        .expect("request refund")
        .json()
        .await
        .expect("req refund json");
    assert_eq!(req_refund["order"]["status"], "refunding");
    assert_eq!(req_refund["message"]["intent"], "order_refund");

    let rej_refund: Value = srv
        .client
        .post(format!(
            "{}/api/orders/{}/refund-action",
            srv.base_url, order2.id
        ))
        .json(&json!({ "action": "reject", "reason": "资料已发出请先核实" }))
        .send()
        .await
        .expect("reject refund")
        .json()
        .await
        .expect("rej refund json");
    assert_ne!(rej_refund["order"]["status"], "closed");

    let _ = srv
        .client
        .post(format!(
            "{}/api/orders/{}/refund-action",
            srv.base_url, order2.id
        ))
        .json(&json!({ "action": "request", "reason": "协商退单" }))
        .send()
        .await
        .expect("re-request refund");

    let agree_refund: Value = srv
        .client
        .post(format!(
            "{}/api/orders/{}/refund-action",
            srv.base_url, order2.id
        ))
        .json(&json!({ "action": "agree", "reason": "已同意全额退款" }))
        .send()
        .await
        .expect("agree refund")
        .json()
        .await
        .expect("agree refund json");
    assert_eq!(agree_refund["order"]["status"], "closed");
    assert_eq!(agree_refund["message"]["msg_type"], "order_card");

    // 按状态与会话筛选订单
    let conv_orders: Vec<Order> = srv
        .client
        .get(format!(
            "{}/api/orders?conversation_id={conv_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("filter orders by conv")
        .json()
        .await
        .expect("filtered orders json");
    assert_eq!(conv_orders.len(), 2);

    // 验证 WS 收到 order_updated 事件
    let mut saw_order_updated = false;
    for _ in 0..25 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "order_updated" {
                    saw_order_updated = true;
                    break;
                }
            }
        } else {
            break;
        }
    }
    assert!(saw_order_updated, "WS should receive order_updated event");

    // 校验 PATCH 备注与 DELETE 订单
    let patched_order: Order = srv
        .client
        .patch(format!("{}/api/orders/{}", srv.base_url, order2.id))
        .json(&json!({ "remark": "已归档关闭单" }))
        .send()
        .await
        .expect("patch order")
        .json()
        .await
        .expect("patch order json");
    assert_eq!(patched_order.remark, "已归档关闭单");

    let del_order: Value = srv
        .client
        .delete(format!("{}/api/orders/{}", srv.base_url, order2.id))
        .send()
        .await
        .expect("delete order")
        .json()
        .await
        .expect("delete order json");
    assert_eq!(del_order["deleted"], true);

    let _ = ws_stream.close(None).await;
}

#[tokio::test]
async fn test_enhanced_chat_pin_star_transfer_cards_and_recall() {
    let srv = spawn_test_server().await;

    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    // 1. 触发一条买家进线
    let sim: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "增强聊天买家",
            "content": "请问能发下商品链接和实物图吗？",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("simulate incoming")
        .json()
        .await
        .expect("simulate json");
    let conv_id = sim["conversation"]["id"].as_i64().expect("conv id");

    // 2. 置顶 + 标星 + 转接客服 + 待回复状态切换
    let updated_conv: Conversation = srv
        .client
        .patch(format!("{}/api/conversations/{conv_id}", srv.base_url))
        .json(&json!({
            "is_pinned": true,
            "is_starred": true,
            "needs_reply": true,
            "assigned_agent": "资深客服-小美"
        }))
        .send()
        .await
        .expect("patch conv flags")
        .json()
        .await
        .expect("patched conv json");
    assert!(updated_conv.is_pinned);
    assert!(updated_conv.is_starred);
    assert!(updated_conv.needs_reply);
    assert_eq!(updated_conv.assigned_agent, "资深客服-小美");

    // 按置顶/标星/转接坐席/待回复筛选
    let pinned_list: Vec<Conversation> = srv
        .client
        .get(format!(
            "{}/api/conversations?is_pinned=true&is_starred=true&needs_reply=true&assigned_agent=%E8%B5%84%E6%B7%B1%E5%AE%A2%E6%9C%8D-%E5%B0%8F%E7%BE%8E",
            srv.base_url
        ))
        .send()
        .await
        .expect("filter enhanced convs")
        .json()
        .await
        .expect("filtered convs json");
    assert!(
        pinned_list.iter().any(|c| c.id == conv_id),
        "filtered list should contain pinned/starred/assigned conv"
    );

    // 3. 发送商品卡片、订单卡片、图片消息，并校验非法 msg_type 返回 400
    let prod_card: Message = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "推荐商品：Mac效率神器+AI自动化实战教程合集 ¥29.90",
            "msg_type": "product_card",
            "pause_ai": false,
            "meta_json": json!({"product_id": 1, "price": 29.9}).to_string()
        }))
        .send()
        .await
        .expect("send product_card")
        .json()
        .await
        .expect("product_card json");
    assert_eq!(prod_card.msg_type, "product_card");

    let order_card: Message = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "订单卡片：待付款 ¥29.90",
            "msg_type": "order_card",
            "pause_ai": false,
            "meta_json": json!({"order_no": "XYTEST001", "final_price": 29.9}).to_string()
        }))
        .send()
        .await
        .expect("send order_card")
        .json()
        .await
        .expect("order_card json");
    assert_eq!(order_card.msg_type, "order_card");

    let img_msg: Message = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
            "msg_type": "image",
            "pause_ai": false
        }))
        .send()
        .await
        .expect("send image msg")
        .json()
        .await
        .expect("image msg json");
    assert_eq!(img_msg.msg_type, "image");
    assert!(!img_msg.is_recalled);

    let bad_msg_type = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "bad",
            "msg_type": "unknown_type"
        }))
        .send()
        .await
        .expect("bad msg_type");
    assert_eq!(bad_msg_type.status(), reqwest::StatusCode::BAD_REQUEST);

    // 4. 撤回消息 recall -> is_recalled=true, msg_type="recalled"，并收到 WS message_recalled
    let recall_resp = srv
        .client
        .post(format!(
            "{}/api/conversations/{conv_id}/messages/{}/recall",
            srv.base_url, img_msg.id
        ))
        .send()
        .await
        .expect("recall message");
    assert_eq!(recall_resp.status(), reqwest::StatusCode::OK);
    let recall_body: Value = recall_resp.json().await.expect("recall json");
    assert_eq!(recall_body["ok"], true);
    assert_eq!(recall_body["message"]["is_recalled"], true);
    assert_eq!(recall_body["message"]["msg_type"], "recalled");

    // 5. 一键清除未读 /api/conversations/clear-unread
    let clear_resp: Value = srv
        .client
        .post(format!("{}/api/conversations/clear-unread", srv.base_url))
        .json(&json!({}))
        .send()
        .await
        .expect("clear unread")
        .json()
        .await
        .expect("clear unread json");
    assert_eq!(clear_resp["ok"], true);

    let mut saw_recalled = false;
    let mut saw_cleared = false;
    for _ in 0..30 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "message_recalled" {
                    saw_recalled = true;
                }
                if ev.event == "conversations_unread_cleared" {
                    saw_cleared = true;
                }
                if saw_recalled && saw_cleared {
                    break;
                }
            }
        } else {
            break;
        }
    }
    assert!(saw_recalled, "WS should emit message_recalled");
    assert!(saw_cleared, "WS should emit conversations_unread_cleared");

    let _ = ws_stream.close(None).await;
}

#[tokio::test]
async fn test_quick_replies_crud_use_count_group_filter_and_import_export() {
    let srv = spawn_test_server().await;

    // 1. 预置快捷话术与分组
    let seeded: Vec<QuickReply> = srv
        .client
        .get(format!("{}/api/quick-replies", srv.base_url))
        .send()
        .await
        .expect("list quick replies")
        .json()
        .await
        .expect("qr json");
    assert!(seeded.len() >= 9, "expected >=9 seeded quick replies");

    let groups: Vec<String> = srv
        .client
        .get(format!("{}/api/quick-replies/groups", srv.base_url))
        .send()
        .await
        .expect("list qr groups")
        .json()
        .await
        .expect("qr groups json");
    assert!(groups.len() >= 3, "expected >=3 seeded groups");

    // 2. CRUD: 创建 -> 分组筛选 -> 更新 -> use 计数递增
    let created: QuickReply = srv
        .client
        .post(format!("{}/api/quick-replies", srv.base_url))
        .json(&json!({
            "group_name": "测试专属分组",
            "title": "秒发指南",
            "content": "拍下后系统 3 秒内自动发网盘链接，亲直接下单即可~",
            "shortcut": "/mf",
            "sort_order": 1
        }))
        .send()
        .await
        .expect("create qr")
        .json()
        .await
        .expect("created qr json");
    assert_eq!(created.group_name, "测试专属分组");
    assert_eq!(created.use_count, 0);

    let filtered: Vec<QuickReply> = srv
        .client
        .get(format!(
            "{}/api/quick-replies?group_name=%E6%B5%8B%E8%AF%95%E4%B8%93%E5%B1%9E%E5%88%86%E7%BB%84",
            srv.base_url
        ))
        .send()
        .await
        .expect("filter qr by group")
        .json()
        .await
        .expect("filtered qr json");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, created.id);

    let updated: QuickReply = srv
        .client
        .patch(format!("{}/api/quick-replies/{}", srv.base_url, created.id))
        .json(&json!({
            "title": "秒发指南-修订版",
            "shortcut": "/miaofa"
        }))
        .send()
        .await
        .expect("patch qr")
        .json()
        .await
        .expect("patched qr json");
    assert_eq!(updated.title, "秒发指南-修订版");
    assert_eq!(updated.shortcut, "/miaofa");

    // 连续触发 2 次 /use，验证 use_count 从 0 -> 1 -> 2
    let used1: QuickReply = srv
        .client
        .post(format!(
            "{}/api/quick-replies/{}/use",
            srv.base_url, created.id
        ))
        .send()
        .await
        .expect("use qr 1")
        .json()
        .await
        .expect("use1 json");
    assert_eq!(used1.use_count, 1);

    let used2: QuickReply = srv
        .client
        .post(format!(
            "{}/api/quick-replies/{}/use",
            srv.base_url, created.id
        ))
        .send()
        .await
        .expect("use qr 2")
        .json()
        .await
        .expect("use2 json");
    assert_eq!(used2.use_count, 2);

    // 3. 导出与导入往返
    let exported: Value = srv
        .client
        .get(format!("{}/api/quick-replies/export", srv.base_url))
        .send()
        .await
        .expect("export qr")
        .json()
        .await
        .expect("export qr json");
    assert!(exported["count"].as_u64().unwrap_or(0) >= 10);

    let imported: Value = srv
        .client
        .post(format!("{}/api/quick-replies/import", srv.base_url))
        .json(&json!({
            "replace_existing": false,
            "items": [{
                "group_name": "批量导入组",
                "title": "导入话术1",
                "content": "感谢关注本店，支持7天无忧售后。",
                "shortcut": "/imp1",
                "sort_order": 5
            }]
        }))
        .send()
        .await
        .expect("import qr")
        .json()
        .await
        .expect("import qr json");
    assert_eq!(imported["ok"], true);
    assert_eq!(imported["imported"], 1);

    // 4. 删除话术
    let deleted: Value = srv
        .client
        .delete(format!("{}/api/quick-replies/{}", srv.base_url, created.id))
        .send()
        .await
        .expect("delete qr")
        .json()
        .await
        .expect("delete qr json");
    assert_eq!(deleted["deleted"], true);
}

#[tokio::test]
async fn test_multilayer_auto_reply_pipeline_rules_blacklist_and_compliance() {
    let srv = spawn_test_server().await;

    // 1. 规则非法输入预检：非法正则与非法时段均返回 400 JSON
    let bad_regex = srv
        .client
        .post(format!("{}/api/auto-reply-rules", srv.base_url))
        .json(&json!({
            "rule_type": "keyword",
            "name": "坏正则",
            "match_mode": "regex",
            "keywords": ["[unclosed"],
            "reply_content": "test"
        }))
        .send()
        .await
        .expect("bad regex rule");
    assert_eq!(bad_regex.status(), reqwest::StatusCode::BAD_REQUEST);

    let bad_hours = srv
        .client
        .post(format!("{}/api/auto-reply-rules", srv.base_url))
        .json(&json!({
            "rule_type": "night_duty",
            "name": "坏时段",
            "keywords": [],
            "reply_content": "test",
            "active_hours": "99:99-abc"
        }))
        .send()
        .await
        .expect("bad hours rule");
    assert_eq!(bad_hours.status(), reqwest::StatusCode::BAD_REQUEST);

    // 选用 5 号店铺做独立多层流水线验证，先创建 4 条受控规则：
    // (a) 欢迎语 welcome（仅限店铺 5）
    let welcome_rule: AutoReplyRule = srv
        .client
        .post(format!("{}/api/auto-reply-rules", srv.base_url))
        .json(&json!({
            "rule_type": "welcome",
            "name": "5号店新客欢迎语",
            "match_mode": "contains",
            "keywords": [],
            "reply_content": "欢迎光临{shop_name}，{buyer_name}您好！请直接发问题~",
            "account_scope": [5],
            "enabled": true,
            "priority": 1
        }))
        .send()
        .await
        .expect("create welcome rule")
        .json()
        .await
        .expect("welcome rule json");

    // (b) 关键词正则规则（仅限店铺 5，回复中刻意夹带“微信”验证合规过滤仍拦截规则回复！）
    let regex_rule: AutoReplyRule = srv
        .client
        .post(format!("{}/api/auto-reply-rules", srv.base_url))
        .json(&json!({
            "rule_type": "keyword",
            "name": "优惠码正则规则",
            "match_mode": "regex",
            "keywords": ["VIP\\d{3}"],
            "reply_content": "尊贵VIP您好，优惠码已生效，请勿加微信站外交易哦！",
            "account_scope": [5],
            "enabled": true,
            "priority": 5
        }))
        .send()
        .await
        .expect("create regex rule")
        .json()
        .await
        .expect("regex rule json");

    // (c) 夜间值守规则（全天候时段 00:00-23:59，先禁用，后面开启测夜间层）
    let night_rule: AutoReplyRule = srv
        .client
        .post(format!("{}/api/auto-reply-rules", srv.base_url))
        .json(&json!({
            "rule_type": "night_duty",
            "name": "5号店值守测试",
            "match_mode": "contains",
            "keywords": [],
            "reply_content": "夜间自动值守中：亲请自助下单，明早优先处理！",
            "account_scope": [5],
            "active_hours": "00:00-23:59",
            "enabled": false,
            "priority": 2
        }))
        .send()
        .await
        .expect("create night rule")
        .json()
        .await
        .expect("night rule json");

    // Step 1: 首次进线 -> 命中欢迎语 (welcome)
    let r1: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 5,
            "buyer_name": "流水线买家甲",
            "content": "你好呀",
            "skip_delay": true
        }))
        .send()
        .await
        .expect("step 1 welcome")
        .json()
        .await
        .expect("step 1 json");
    assert_eq!(r1["blocked_by_blacklist"], false);
    assert_eq!(r1["ai_result"]["engine_mode"], "auto_rule:welcome");
    assert_eq!(r1["matched_rule"]["rule_id"], welcome_rule.id);
    assert!(r1["ai_message"]["content"]
        .as_str()
        .unwrap_or_default()
        .contains("流水线买家甲"));

    // Step 2: 同一会话第二条消息命中正则规则 + 验证敏感词“微信”被合规过滤器强制脱敏
    let r2: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 5,
            "buyer_name": "流水线买家甲",
            "content": "我有口令 VIP888 怎么用",
            "skip_delay": true
        }))
        .send()
        .await
        .expect("step 2 regex")
        .json()
        .await
        .expect("step 2 json");
    assert_eq!(r2["ai_result"]["engine_mode"], "auto_rule:keyword");
    assert_eq!(r2["matched_rule"]["rule_id"], regex_rule.id);
    assert_eq!(r2["ai_result"]["compliance_filtered"], true);
    let r2_text = r2["ai_message"]["content"].as_str().unwrap_or_default();
    assert!(
        !r2_text.contains("微信"),
        "rule reply containing sensitive word must still be filtered: {r2_text}"
    );

    // Step 3: 同一会话第三条未命中任何规则 -> 走 AI 兜底 (rule_fallback)
    let r3: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 5,
            "buyer_name": "流水线买家甲",
            "content": "这个支持苹果电脑安装吗？",
            "product_id": 1,
            "skip_delay": true
        }))
        .send()
        .await
        .expect("step 3 ai fallback")
        .json()
        .await
        .expect("step 3 json");
    assert_eq!(r3["ai_result"]["engine_mode"], "rule_fallback");
    assert!(r3["matched_rule"].is_null());

    // Step 4: 开启夜间值守规则 -> 非首条消息优先命中夜间值守 (night_duty)
    let _ = srv
        .client
        .patch(format!(
            "{}/api/auto-reply-rules/{}",
            srv.base_url, night_rule.id
        ))
        .json(&json!({ "enabled": true }))
        .send()
        .await
        .expect("enable night rule");

    let r4: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 5,
            "buyer_name": "流水线买家甲",
            "content": "半夜有人值班吗",
            "skip_delay": true
        }))
        .send()
        .await
        .expect("step 4 night duty")
        .json()
        .await
        .expect("step 4 json");
    assert_eq!(r4["ai_result"]["engine_mode"], "auto_rule:night_duty");
    assert_eq!(r4["matched_rule"]["rule_id"], night_rule.id);

    // Step 5: 将该买家加入黑名单 -> 最高优先级拦截（blocked_by_blacklist=true，不生成 AI/规则回复）
    let bl_resp = srv
        .client
        .put(format!(
            "{}/api/buyers/5/%E6%B5%81%E6%B0%B4%E7%BA%BF%E4%B9%B0%E5%AE%B6%E7%94%B2",
            srv.base_url
        ))
        .json(&json!({
            "is_blacklisted": true,
            "notes": "恶意骚扰测试拉黑"
        }))
        .send()
        .await
        .expect("blacklist buyer");
    assert_eq!(bl_resp.status(), reqwest::StatusCode::OK);

    let r5: Value = srv
        .client
        .post(format!("{}/api/simulate/incoming", srv.base_url))
        .json(&json!({
            "account_id": 5,
            "buyer_name": "流水线买家甲",
            "content": "VIP888 赶紧回复我",
            "skip_delay": true
        }))
        .send()
        .await
        .expect("step 5 blacklist")
        .json()
        .await
        .expect("step 5 json");
    assert_eq!(r5["blocked_by_blacklist"], true);
    assert!(r5["ai_message"].is_null());
    assert!(r5["delivery_message"].is_null());
    assert!(r5["matched_rule"].is_null());

    // 清理临时规则
    for rid in [welcome_rule.id, regex_rule.id, night_rule.id] {
        let del: Value = srv
            .client
            .delete(format!("{}/api/auto-reply-rules/{rid}", srv.base_url))
            .send()
            .await
            .expect("delete rule")
            .json()
            .await
            .expect("delete rule json");
        assert_eq!(del["deleted"], true);
    }
}

#[tokio::test]
async fn test_buyer_profile_tags_notes_blacklist_and_order_stats() {
    let srv = spawn_test_server().await;

    // 1. 预置买家画像列表（含黑名单筛选）
    let all_buyers: Vec<BuyerProfile> = srv
        .client
        .get(format!("{}/api/buyers", srv.base_url))
        .send()
        .await
        .expect("list buyers")
        .json()
        .await
        .expect("buyers json");
    assert!(all_buyers.len() >= 4, "expected >=4 seeded buyer profiles");

    let blacklisted: Vec<BuyerProfile> = srv
        .client
        .get(format!("{}/api/buyers?blacklisted_only=true", srv.base_url))
        .send()
        .await
        .expect("list blacklisted buyers")
        .json()
        .await
        .expect("blacklisted json");
    assert!(!blacklisted.is_empty());
    assert!(blacklisted.iter().all(|b| b.is_blacklisted));

    // 2. PUT 写入新买家的标签、备注与非黑名单状态
    let buyer_encoded = "VIP%E7%94%BB%E5%83%8F%E4%B9%B0%E5%AE%B6";
    let upserted: Value = srv
        .client
        .put(format!("{}/api/buyers/1/{buyer_encoded}", srv.base_url))
        .json(&json!({
            "tags": ["大客户", "复购常客", "爽快"],
            "notes": "喜欢顺丰包邮，每次下单都很爽快",
            "is_blacklisted": false
        }))
        .send()
        .await
        .expect("upsert buyer profile")
        .json()
        .await
        .expect("upsert buyer json");
    assert_eq!(upserted["buyer_name"], "VIP画像买家");
    assert_eq!(upserted["notes"], "喜欢顺丰包邮，每次下单都很爽快");
    assert_eq!(upserted["is_blacklisted"], false);
    assert_eq!(
        upserted["tags"].as_array().map(Vec::len),
        Some(3),
        "expected 3 tags"
    );

    // 3. 为该买家创建 2 笔订单（1 笔已发货 100 元，1 笔待发货 55.5 元），验证订单统计自动汇总
    for (title, price, status) in [
        ("画像订单1", 100.0, "shipped"),
        ("画像订单2", 55.5, "pending_shipment"),
    ] {
        let resp = srv
            .client
            .post(format!("{}/api/orders", srv.base_url))
            .json(&json!({
                "account_id": 1,
                "buyer_name": "VIP画像买家",
                "product_title": title,
                "original_price": price,
                "final_price": price,
                "status": status
            }))
            .send()
            .await
            .expect("create buyer order");
        assert_eq!(resp.status(), reqwest::StatusCode::CREATED);
    }

    // 4. GET /api/buyers/1/:name 验证画像 + 关联订单 + 累计消费额
    let detail: Value = srv
        .client
        .get(format!("{}/api/buyers/1/{buyer_encoded}", srv.base_url))
        .send()
        .await
        .expect("get buyer detail")
        .json()
        .await
        .expect("buyer detail json");
    assert_eq!(detail["order_count"], 2);
    assert!((detail["total_spent"].as_f64().unwrap_or(0.0) - 155.5).abs() < 1e-6);
    assert_eq!(detail["orders"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn test_analytics_client_settings_and_window_always_on_top() {
    let _win_lock = window_cmd_test_lock().lock().await;
    clear_window_command_handler();
    let srv = spawn_test_server().await;

    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    // 1. 多维运营统计 GET /api/analytics
    let report: AnalyticsReport = srv
        .client
        .get(format!("{}/api/analytics", srv.base_url))
        .send()
        .await
        .expect("get analytics")
        .json()
        .await
        .expect("analytics json");
    assert_eq!(report.shop_stats.len(), 5, "expected 5 shop analytics rows");
    assert!(report.total_orders >= 4);
    assert!(report.total_conversations >= 3);
    assert!(report.blacklisted_buyers >= 1);
    assert!(!report.top_quick_replies.is_empty());

    // 2. 客户端设置 GET / PUT（含非法 send_hotkey 与越界音量 400 校验）
    let default_cs: ClientSettings = srv
        .client
        .get(format!("{}/api/client-settings", srv.base_url))
        .send()
        .await
        .expect("get client settings")
        .json()
        .await
        .expect("client settings json");
    assert!(default_cs.sound_enabled);
    assert_eq!(default_cs.send_hotkey, "enter");

    let bad_cs = srv
        .client
        .put(format!("{}/api/client-settings", srv.base_url))
        .json(&json!({
            "sound_enabled": true,
            "sound_volume": 2.5,
            "desktop_notify": true,
            "send_hotkey": "invalid_key",
            "always_on_top": false,
            "auto_mark_read": true,
            "night_duty_range": "23:00-08:00",
            "auto_remind_pay": false,
            "auto_evaluate": true
        }))
        .send()
        .await
        .expect("put invalid client settings");
    assert_eq!(bad_cs.status(), reqwest::StatusCode::BAD_REQUEST);

    let saved_cs: ClientSettings = srv
        .client
        .put(format!("{}/api/client-settings", srv.base_url))
        .json(&json!({
            "sound_enabled": false,
            "sound_volume": 0.4,
            "desktop_notify": true,
            "send_hotkey": "ctrl_enter",
            "always_on_top": false,
            "auto_mark_read": false,
            "night_duty_range": "22:30-07:30",
            "auto_remind_pay": true,
            "auto_evaluate": true
        }))
        .send()
        .await
        .expect("put valid client settings")
        .json()
        .await
        .expect("saved cs json");
    assert!(!saved_cs.sound_enabled);
    assert!((saved_cs.sound_volume - 0.4).abs() < 1e-6);
    assert_eq!(saved_cs.send_hotkey, "ctrl_enter");
    assert!(saved_cs.auto_remind_pay);

    // 3. 窗口置顶 POST /api/window/always-on-top（headless/测试模式优雅返回 200 不 500）
    let pin_resp = srv
        .client
        .post(format!("{}/api/window/always-on-top", srv.base_url))
        .json(&json!({ "always_on_top": true }))
        .send()
        .await
        .expect("post always-on-top");
    assert_eq!(pin_resp.status(), reqwest::StatusCode::OK);
    let pin_body: Value = pin_resp.json().await.expect("pin body json");
    assert_eq!(pin_body["ok"], true);
    assert_eq!(pin_body["always_on_top"], true);
    assert_eq!(pin_body["native_window_applied"], false);

    // 确认 always_on_top 已持久化到 client-settings
    let after_pin_cs: ClientSettings = srv
        .client
        .get(format!("{}/api/client-settings", srv.base_url))
        .send()
        .await
        .expect("get client settings after pin")
        .json()
        .await
        .expect("cs after pin json");
    assert!(after_pin_cs.always_on_top);

    // 验证 WS 收到 client_settings_updated 与 window_state_updated
    let mut saw_cs_updated = false;
    let mut saw_win_updated = false;
    for _ in 0..15 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(400), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "client_settings_updated" {
                    saw_cs_updated = true;
                }
                if ev.event == "window_state_updated" {
                    saw_win_updated = true;
                }
                if saw_cs_updated && saw_win_updated {
                    break;
                }
            }
        } else {
            break;
        }
    }
    assert!(saw_cs_updated, "WS should emit client_settings_updated");
    assert!(saw_win_updated, "WS should emit window_state_updated");

    // 4. 新版全量备份导出/导入验证（orders / quick_replies / auto_reply_rules / buyer_profiles / client_settings 全部往返一致）
    let backup: BackupPayload = srv
        .client
        .get(format!("{}/api/backup/export", srv.base_url))
        .send()
        .await
        .expect("export full backup")
        .json()
        .await
        .expect("full backup json");
    assert!(backup.orders.len() >= 4);
    assert!(backup.quick_replies.len() >= 9);
    assert!(backup.auto_reply_rules.len() >= 4);
    assert!(backup.buyer_profiles.len() >= 4);
    assert!(backup.client_settings.always_on_top);

    let import_body: Value = srv
        .client
        .post(format!("{}/api/backup/import", srv.base_url))
        .json(&backup)
        .send()
        .await
        .expect("re-import full backup")
        .json()
        .await
        .expect("re-import json");
    assert_eq!(import_body["ok"], true);

    let _ = ws_stream.close(None).await;
}

#[tokio::test]
async fn test_native_webview_windows_isolation_sync_and_mini_chat() {
    let srv = spawn_test_server_with_cors_port(Some(8765)).await;

    // 1. 验证 5 个账号的 data_store_id / data_store_hex 确定性且互不冲突
    let mut store_ids = HashSet::new();
    let mut store_hexes = HashSet::new();
    for account_id in 1..=5_i64 {
        let id_a = deterministic_data_store_id(account_id);
        let id_b = deterministic_data_store_id(account_id);
        assert_eq!(id_a, id_b, "account {account_id} data_store_id must be deterministic");
        let hex_a = format_data_store_hex(&id_a);
        let hex_b = NativeWindowManager::data_store_hex(account_id);
        assert_eq!(hex_a, hex_b);
        assert_eq!(hex_a.len(), 32);
        assert!(store_ids.insert(id_a), "duplicate data_store_id for {account_id}");
        assert!(store_hexes.insert(hex_a), "duplicate data_store_hex for {account_id}");
    }

    // 2. 启动全部 5 个账号内置原生小窗，校验 window_mode、URL、data_store_hex 且无外部 Chrome
    let all_started: Vec<BrowserStatus> = srv
        .client
        .post(format!("{}/api/accounts/browser/start-all", srv.base_url))
        .send()
        .await
        .expect("start-all windows")
        .json()
        .await
        .expect("start-all json");
    assert_eq!(all_started.len(), 5);
    let mut api_hexes = HashSet::new();
    for st in &all_started {
        assert!(st.running);
        assert_eq!(st.window_mode, "headless_sim");
        assert!(st.debug_port.is_none());
        assert_eq!(st.active_url.as_deref(), Some(DEFAULT_ACCOUNT_WINDOW_URL));
        let hex = st.data_store_hex.clone().expect("data_store_hex");
        assert_eq!(hex, NativeWindowManager::data_store_hex(st.account_id));
        assert!(api_hexes.insert(hex));
    }
    assert_eq!(api_hexes.len(), 5);

    // 3. 别名路由 /api/accounts/:id/window/open 支持自定义 URL（并校验非法 URL 返 400）
    let bad_url_resp = srv
        .client
        .post(format!("{}/api/accounts/1/window/open", srv.base_url))
        .json(&json!({ "url": "javascript:alert(1)" }))
        .send()
        .await
        .expect("bad window url");
    assert_eq!(bad_url_resp.status(), reqwest::StatusCode::BAD_REQUEST);

    let custom_open: BrowserStatus = srv
        .client
        .post(format!("{}/api/accounts/1/window/open", srv.base_url))
        .json(&json!({ "url": "https://www.goofish.com/" }))
        .send()
        .await
        .expect("window/open custom url")
        .json()
        .await
        .expect("window/open json");
    assert!(custom_open.running);
    assert_eq!(custom_open.window_mode, "headless_sim");
    assert_eq!(
        custom_open.active_url.as_deref(),
        Some("https://www.goofish.com/")
    );

    // 4. 关闭单窗（含 /window/close 别名）不影响其他 4 个窗口
    let closed_2: BrowserStatus = srv
        .client
        .post(format!("{}/api/accounts/2/window/close", srv.base_url))
        .send()
        .await
        .expect("close window 2")
        .json()
        .await
        .expect("close window 2 json");
    assert!(!closed_2.running);

    let stats_after_close_one: DashboardStats = srv
        .client
        .get(format!("{}/api/stats", srv.base_url))
        .send()
        .await
        .expect("stats after single close")
        .json()
        .await
        .expect("stats json");
    assert_eq!(stats_after_close_one.running_browsers, 4);

    // 确认 1 号窗仍在运行，且通过 IPC 上报 Cookie 后 /sync-cookie 完整同步进 DB
    let (cnt, logged_in) = srv.browser.on_ipc_cookie_report(
        1,
        "https://www.goofish.com/im".to_string(),
        "unb=778899; cookie2=native_wk_token_abc; _tb_token_=tb_native_999".to_string(),
    );
    assert_eq!(cnt, 3);
    assert!(logged_in);

    let sync_res: CdpSyncResult = srv
        .client
        .post(format!(
            "{}/api/accounts/1/browser/sync-cookie",
            srv.base_url
        ))
        .send()
        .await
        .expect("sync native window cookie")
        .json()
        .await
        .expect("sync cookie json");
    assert!(sync_res.ok);
    assert!(sync_res.login_detected);
    assert_eq!(sync_res.cookie_count, 3);
    assert_eq!(
        sync_res.active_url.as_deref(),
        Some("https://www.goofish.com/im")
    );

    let accounts_after_sync: Vec<AccountView> = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("list accounts after sync")
        .json()
        .await
        .expect("accounts json");
    let acc1 = accounts_after_sync
        .iter()
        .find(|a| a.id == 1)
        .expect("account 1");
    assert!(acc1.has_cookie);
    assert!(acc1.browser_status.running);

    // 5. 内置迷你聊单小窗 POST /api/window/mini-chat（无参与带 account_id）
    let mini_default: Value = srv
        .client
        .post(format!("{}/api/window/mini-chat", srv.base_url))
        .send()
        .await
        .expect("mini-chat default")
        .json()
        .await
        .expect("mini-chat default json");
    assert_eq!(mini_default["ok"], true);
    assert_eq!(mini_default["always_on_top"], true);
    assert!(mini_default["url"]
        .as_str()
        .unwrap_or_default()
        .ends_with("/?mini=1"));

    let mini_scoped: Value = srv
        .client
        .post(format!("{}/api/window/mini-chat", srv.base_url))
        .json(&json!({ "account_id": 1, "always_on_top": false }))
        .send()
        .await
        .expect("mini-chat scoped")
        .json()
        .await
        .expect("mini-chat scoped json");
    assert_eq!(mini_scoped["ok"], true);
    assert_eq!(mini_scoped["account_id"], 1);
    assert_eq!(mini_scoped["always_on_top"], false);
    assert!(mini_scoped["url"]
        .as_str()
        .unwrap_or_default()
        .ends_with("/?mini=1&account_id=1"));

    // 不存在账号请求 mini-chat 返 404
    let mini_bad = srv
        .client
        .post(format!("{}/api/window/mini-chat", srv.base_url))
        .json(&json!({ "account_id": 99999 }))
        .send()
        .await
        .expect("mini-chat bad account");
    assert_eq!(mini_bad.status(), reqwest::StatusCode::NOT_FOUND);

    // 6. 批量全停 stop-all
    let stopped_all: Vec<BrowserStatus> = srv
        .client
        .post(format!("{}/api/accounts/browser/stop-all", srv.base_url))
        .send()
        .await
        .expect("stop-all")
        .json()
        .await
        .expect("stop-all json");
    assert_eq!(stopped_all.len(), 4);
    assert!(stopped_all.iter().all(|s| !s.running));
}

#[tokio::test]
async fn test_polish_and_marketing_automation_e2e() {
    let srv = spawn_test_server().await;

    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    // 1. 单品擦亮：首次 success -> 冷却期二次 skipped 防刷 -> force=true 强制 success
    let first_polish: PolishLog = srv
        .client
        .post(format!("{}/api/products/1/polish", srv.base_url))
        .send()
        .await
        .expect("first polish")
        .json()
        .await
        .expect("first polish json");
    assert_eq!(first_polish.product_id, 1);
    assert_eq!(first_polish.status, "success");
    assert_eq!(first_polish.trigger_mode, "manual");

    let prods_after_first: Vec<Product> = srv
        .client
        .get(format!("{}/api/products", srv.base_url))
        .send()
        .await
        .expect("list products")
        .json()
        .await
        .expect("products json");
    let p1_after_first = prods_after_first
        .iter()
        .find(|p| p.id == 1)
        .expect("product 1");
    assert_eq!(p1_after_first.polish_count, 1);
    assert!(p1_after_first.last_polished_at.is_some());

    let second_polish: PolishLog = srv
        .client
        .post(format!("{}/api/products/1/polish", srv.base_url))
        .send()
        .await
        .expect("cooldown polish")
        .json()
        .await
        .expect("cooldown polish json");
    assert_eq!(second_polish.status, "skipped");

    let forced_polish: PolishLog = srv
        .client
        .post(format!("{}/api/products/1/polish", srv.base_url))
        .json(&json!({ "force": true }))
        .send()
        .await
        .expect("forced polish")
        .json()
        .await
        .expect("forced polish json");
    assert_eq!(forced_polish.status, "success");

    let prods_after_force: Vec<Product> = srv
        .client
        .get(format!("{}/api/products", srv.base_url))
        .send()
        .await
        .expect("list products after force")
        .json()
        .await
        .expect("products json");
    let p1_after_force = prods_after_force
        .iter()
        .find(|p| p.id == 1)
        .expect("product 1");
    assert_eq!(p1_after_force.polish_count, 2);

    // 2. 批量擦亮（全店与按店铺筛选）+ polish-logs 查询与清空
    let batch_all: PolishBatchResult = srv
        .client
        .post(format!("{}/api/products/polish-all", srv.base_url))
        .json(&json!({ "force": false }))
        .send()
        .await
        .expect("polish-all")
        .json()
        .await
        .expect("polish-all json");
    assert!(batch_all.ok);
    assert_eq!(batch_all.polished_count, 3, "3 unpolished active products");
    assert_eq!(batch_all.skipped_count, 1, "product 1 still in cooldown");

    let batch_shop2: PolishBatchResult = srv
        .client
        .post(format!("{}/api/products/polish-all", srv.base_url))
        .json(&json!({ "account_id": 2, "force": true }))
        .send()
        .await
        .expect("polish-all shop 2 force")
        .json()
        .await
        .expect("polish-all shop 2 json");
    assert!(batch_shop2.ok);
    assert!(batch_shop2.polished_count >= 1);
    assert!(batch_shop2.logs.iter().all(|l| l.account_id == 2));

    let polish_logs: Vec<PolishLog> = srv
        .client
        .get(format!("{}/api/marketing/polish-logs?limit=50", srv.base_url))
        .send()
        .await
        .expect("list polish logs")
        .json()
        .await
        .expect("polish logs json");
    assert!(polish_logs.len() >= 8);

    // 3. 营销配置 GET/PUT（含非法 polish_time 与越界 default_coin_discount -> 400 JSON）+ 统计
    let mut mcfg: MarketingConfig = srv
        .client
        .get(format!("{}/api/marketing/config", srv.base_url))
        .send()
        .await
        .expect("get marketing config")
        .json()
        .await
        .expect("marketing config json");
    assert_eq!(mcfg.polish_time, "09:30");

    let mut bad_time_cfg = mcfg.clone();
    bad_time_cfg.polish_time = "25:99".to_string();
    let bad_time_resp = srv
        .client
        .put(format!("{}/api/marketing/config", srv.base_url))
        .json(&bad_time_cfg)
        .send()
        .await
        .expect("put invalid polish_time");
    assert_eq!(bad_time_resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let bad_time_json: Value = bad_time_resp.json().await.expect("bad time json");
    assert!(bad_time_json["error"].is_string());

    let mut bad_coin_cfg = mcfg.clone();
    bad_coin_cfg.default_coin_discount = 55;
    let bad_coin_resp = srv
        .client
        .put(format!("{}/api/marketing/config", srv.base_url))
        .json(&bad_coin_cfg)
        .send()
        .await
        .expect("put invalid coin discount");
    assert_eq!(bad_coin_resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let bad_coin_json: Value = bad_coin_resp.json().await.expect("bad coin json");
    assert!(bad_coin_json["error"].is_string());

    mcfg.auto_polish_enabled = true;
    mcfg.polish_time = "08:45".to_string();
    mcfg.default_coin_discount = 10;
    let saved_mcfg: MarketingConfig = srv
        .client
        .put(format!("{}/api/marketing/config", srv.base_url))
        .json(&mcfg)
        .send()
        .await
        .expect("put valid marketing config")
        .json()
        .await
        .expect("saved marketing config json");
    assert!(saved_mcfg.auto_polish_enabled);
    assert_eq!(saved_mcfg.polish_time, "08:45");
    assert_eq!(saved_mcfg.default_coin_discount, 10);

    let mstats: MarketingStats = srv
        .client
        .get(format!("{}/api/marketing/stats", srv.base_url))
        .send()
        .await
        .expect("get marketing stats")
        .json()
        .await
        .expect("marketing stats json");
    assert!(mstats.total_polished_today >= 5);
    assert!(mstats.total_polished_all >= 5);
    assert!(mstats.auto_polish_enabled);

    // 4. 批量调价与闲鱼币设置：百分比降价保持 min_price <= price、固定加减、设闲鱼币及非法 400
    let pct_res: BatchPriceResult = srv
        .client
        .post(format!("{}/api/marketing/batch-price", srv.base_url))
        .json(&json!({
            "product_ids": [1],
            "mode": "percent",
            "value": -50.0
        }))
        .send()
        .await
        .expect("batch price percent")
        .json()
        .await
        .expect("batch price percent json");
    assert!(pct_res.ok);
    assert_eq!(pct_res.updated_count, 1);
    let p1_pct = &pct_res.products[0];
    assert!(
        p1_pct.min_price <= p1_pct.price + 1e-6,
        "min_price {} must stay <= price {}",
        p1_pct.min_price,
        p1_pct.price
    );

    let delta_res: BatchPriceResult = srv
        .client
        .post(format!("{}/api/marketing/batch-price", srv.base_url))
        .json(&json!({
            "product_ids": [1],
            "mode": "fixed_delta",
            "value": 5.0
        }))
        .send()
        .await
        .expect("batch price delta")
        .json()
        .await
        .expect("batch price delta json");
    assert!(delta_res.ok);
    assert!((delta_res.products[0].price - (p1_pct.price + 5.0)).abs() < 0.02);

    let coin_res: BatchPriceResult = srv
        .client
        .post(format!("{}/api/marketing/batch-price", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "mode": "set_coin_discount",
            "value": 15.0
        }))
        .send()
        .await
        .expect("batch set coin discount")
        .json()
        .await
        .expect("batch coin json");
    assert!(coin_res.ok);
    assert!(coin_res.products.iter().all(|p| p.xianyu_coin_discount == 15));

    for (label, payload) in [
        (
            "bad mode",
            json!({ "mode": "invalid_mode", "value": 10.0 }),
        ),
        (
            "coin out of range",
            json!({ "mode": "set_coin_discount", "value": 45.0 }),
        ),
        (
            "percent out of range",
            json!({ "mode": "percent", "value": -95.0 }),
        ),
    ] {
        let bad = srv
            .client
            .post(format!("{}/api/marketing/batch-price", srv.base_url))
            .json(&payload)
            .send()
            .await
            .expect(label);
        assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST, "{label}");
    }

    // 5. 提醒收货与求小红花：校验实际写入买家会话消息、审计日志并广播 WS marketing_updated
    let remind_res: Value = srv
        .client
        .post(format!("{}/api/marketing/remind-receipt", srv.base_url))
        .json(&json!({
            "custom_message": "亲，您的【{product_title}】已送达，确认收货后享专属售后~"
        }))
        .send()
        .await
        .expect("remind receipt")
        .json()
        .await
        .expect("remind receipt json");
    assert_eq!(remind_res["ok"], true);
    let reminded_ids = remind_res["order_ids"].as_array().expect("order_ids");
    assert!(!reminded_ids.is_empty(), "should remind >=1 shipped order");
    let target_oid = reminded_ids[0].as_i64().expect("target order id");

    let flower_res: Value = srv
        .client
        .post(format!("{}/api/marketing/request-flower", srv.base_url))
        .json(&json!({
            "order_id": target_oid,
            "custom_message": "亲满意请点个小红花五星好评哦，感谢支持！"
        }))
        .send()
        .await
        .expect("request flower")
        .json()
        .await
        .expect("request flower json");
    assert_eq!(flower_res["ok"], true);
    assert_eq!(flower_res["sent_count"], 1);

    let target_order: Order = srv
        .client
        .get(format!("{}/api/orders/{target_oid}", srv.base_url))
        .send()
        .await
        .expect("get target order")
        .json()
        .await
        .expect("target order json");
    let conv_id = target_order
        .conversation_id
        .expect("order should link to buyer conversation");
    let conv_msgs: Vec<Message> = srv
        .client
        .get(format!(
            "{}/api/conversations/{conv_id}/messages",
            srv.base_url
        ))
        .send()
        .await
        .expect("list conv msgs")
        .json()
        .await
        .expect("conv msgs json");
    assert!(
        conv_msgs
            .iter()
            .any(|m| m.intent == "marketing_remind_receipt"),
        "expected marketing_remind_receipt message in conversation {conv_id}"
    );
    assert!(
        conv_msgs
            .iter()
            .any(|m| m.intent == "marketing_request_flower"),
        "expected marketing_request_flower message in conversation {conv_id}"
    );

    let audit_logs: Vec<AuditLogRow> = srv
        .client
        .get(format!(
            "{}/api/audit-logs?category=marketing&limit=50",
            srv.base_url
        ))
        .send()
        .await
        .expect("list marketing audit logs")
        .json()
        .await
        .expect("audit logs json");
    assert!(audit_logs.iter().any(|l| l.message.contains("提醒确认收货")));
    assert!(audit_logs.iter().any(|l| l.message.contains("求小红花")));

    // 6. 外部 v1 API 带 Key 触发 action = "polish_all"
    let key_info: ServiceKeyInfo = srv
        .client
        .get(format!("{}/api/service-key", srv.base_url))
        .send()
        .await
        .expect("get service key")
        .json()
        .await
        .expect("service key json");
    let v1_polish: Value = srv
        .client
        .post(format!("{}/api/v1/ai/action", srv.base_url))
        .header("X-API-Key", &key_info.api_key)
        .json(&json!({
            "action": "polish_all",
            "account_id": 1,
            "buyer_message": "force"
        }))
        .send()
        .await
        .expect("v1 polish_all")
        .json()
        .await
        .expect("v1 polish_all json");
    assert_eq!(v1_polish["ok"], true);
    assert_eq!(v1_polish["action"], "polish_all");
    assert!(v1_polish["polished_count"].as_u64().unwrap_or(0) >= 1);

    // 清空擦亮日志 DELETE /api/marketing/polish-logs
    let cleared_logs: Value = srv
        .client
        .delete(format!("{}/api/marketing/polish-logs", srv.base_url))
        .send()
        .await
        .expect("clear polish logs")
        .json()
        .await
        .expect("clear polish logs json");
    assert_eq!(cleared_logs["ok"], true);
    assert!(cleared_logs["cleared"].as_u64().unwrap_or(0) >= 1);

    // 校验 WebSocket 收到 marketing_updated 广播
    let mut saw_marketing_updated = false;
    for _ in 0..40 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(300), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "marketing_updated" {
                    saw_marketing_updated = true;
                    break;
                }
            }
        } else {
            break;
        }
    }
    assert!(
        saw_marketing_updated,
        "WebSocket /ws should receive marketing_updated event"
    );

    let _ = ws_stream.close(None).await;
}

#[tokio::test]
async fn test_erp_full_modules_e2e() {
    let srv = spawn_test_server().await;

    // 1. 售后中心 & 跨店商品搬家
    let refunds: Vec<Value> = srv
        .client
        .get(format!("{}/api/erp/refunds", srv.base_url))
        .send()
        .await
        .expect("list refunds")
        .json()
        .await
        .expect("refunds json");
    assert!(refunds.len() >= 2, "expected seeded refund orders");

    let created_refund: Value = srv
        .client
        .post(format!("{}/api/erp/refunds", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "buyer_name": "售后联调买家",
            "product_title": "Mac效率神器",
            "refund_type": "return_refund",
            "refund_amount": 29.9,
            "reason": "拍错规格申请退货"
        }))
        .send()
        .await
        .expect("create refund")
        .json()
        .await
        .expect("created refund json");
    let refund_id = created_refund["id"].as_i64().expect("refund id");
    assert_eq!(created_refund["status"], "pending");

    let set_addr: Value = srv
        .client
        .post(format!(
            "{}/api/erp/refunds/{refund_id}/action",
            srv.base_url
        ))
        .json(&json!({
            "action": "set_return_address",
            "return_address": "杭州市西湖区文三路100号售后仓",
            "seller_note": "请寄顺丰到付拒收"
        }))
        .send()
        .await
        .expect("set return address")
        .json()
        .await
        .expect("set addr json");
    assert_eq!(set_addr["status"], "return_requested");

    let agreed: Value = srv
        .client
        .post(format!(
            "{}/api/erp/refunds/{refund_id}/action",
            srv.base_url
        ))
        .json(&json!({ "action": "agree", "seller_note": "已签收同意退款" }))
        .send()
        .await
        .expect("agree refund")
        .json()
        .await
        .expect("agree refund json");
    assert_eq!(agreed["status"], "agreed");

    // 跨店搬家：将 1 号店商品搬到 5 号店（加价 10%），再次搬家验证去重跳过
    let migrate1: Value = srv
        .client
        .post(format!("{}/api/erp/migrate/products", srv.base_url))
        .json(&json!({
            "source_account_id": 1,
            "target_account_ids": [5],
            "title_prefix": "[搬家精选]",
            "price_mode": "percent",
            "price_value": 10.0
        }))
        .send()
        .await
        .expect("migrate products 1")
        .json()
        .await
        .expect("migrate 1 json");
    assert!(migrate1["copied_count"].as_u64().unwrap_or(0) >= 1);

    let migrate2: Value = srv
        .client
        .post(format!("{}/api/erp/migrate/products", srv.base_url))
        .json(&json!({
            "source_account_id": 1,
            "target_account_ids": [5],
            "title_prefix": "[搬家精选]",
            "price_mode": "percent",
            "price_value": 10.0
        }))
        .send()
        .await
        .expect("migrate products dedup")
        .json()
        .await
        .expect("migrate 2 json");
    assert_eq!(migrate2["copied_count"], 0);
    assert!(migrate2["skipped_count"].as_u64().unwrap_or(0) >= 1);

    let migrate_logs: Vec<Value> = srv
        .client
        .get(format!("{}/api/erp/migrate/logs", srv.base_url))
        .send()
        .await
        .expect("list migrate logs")
        .json()
        .await
        .expect("migrate logs json");
    assert!(migrate_logs.len() >= 2);

    // 2. 常用功能：限购 / 经营财务报表 CSV / 无忧卖 / 限时售
    let limit_created: Value = srv
        .client
        .post(format!("{}/api/erp/purchase-limits", srv.base_url))
        .json(&json!({
            "name": "测试单人限购",
            "account_id": 1,
            "max_per_buyer": 1,
            "daily_limit": 5,
            "block_blacklisted": true
        }))
        .send()
        .await
        .expect("create purchase limit")
        .json()
        .await
        .expect("limit json");
    let limit_id = limit_created["id"].as_i64().expect("limit id");
    let limit_patched: Value = srv
        .client
        .patch(format!(
            "{}/api/erp/purchase-limits/{limit_id}",
            srv.base_url
        ))
        .json(&json!({ "max_per_buyer": 2 }))
        .send()
        .await
        .expect("patch limit")
        .json()
        .await
        .expect("limit patched json");
    assert_eq!(limit_patched["max_per_buyer"], 2);
    let _ = srv
        .client
        .delete(format!(
            "{}/api/erp/purchase-limits/{limit_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("delete limit");

    let finance: Value = srv
        .client
        .get(format!("{}/api/erp/reports/finance?days=30", srv.base_url))
        .send()
        .await
        .expect("finance report")
        .json()
        .await
        .expect("finance json");
    assert!(finance["total_orders"].as_u64().unwrap_or(0) >= 4);
    assert!(finance["by_shop"].as_array().is_some_and(|a| a.len() == 5));

    let csv_resp = srv
        .client
        .get(format!(
            "{}/api/erp/reports/finance.csv?days=30",
            srv.base_url
        ))
        .send()
        .await
        .expect("finance csv");
    assert_eq!(csv_resp.status(), reqwest::StatusCode::OK);
    let ct = csv_resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(ct.contains("text/csv"), "expected text/csv, got {ct}");
    let csv_body = csv_resp.text().await.expect("csv text");
    assert!(
        csv_body.starts_with('\u{feff}'),
        "finance.csv should carry UTF-8 BOM"
    );

    let wf_created: Value = srv
        .client
        .post(format!("{}/api/erp/worry-free", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "product_id": 1,
            "target_stock": 200,
            "low_stock_threshold": 20,
            "auto_restock": true,
            "auto_relist": true,
            "price_strategy": "margin_guard",
            "min_price_floor": 18.0,
            "max_price_ceiling": 39.0
        }))
        .send()
        .await
        .expect("create worry-free")
        .json()
        .await
        .expect("wf json");
    let wf_id = wf_created["id"].as_i64().expect("wf id");
    let _ = srv
        .client
        .delete(format!("{}/api/erp/worry-free/{wf_id}", srv.base_url))
        .send()
        .await
        .expect("delete wf");

    let fs_created: Value = srv
        .client
        .post(format!("{}/api/erp/flash-sales", srv.base_url))
        .json(&json!({
            "title": "集成测试秒杀专场",
            "account_id": 1,
            "product_id": 1,
            "original_price": 29.9,
            "flash_price": 19.9,
            "start_time": "2026-12-26 10:00",
            "end_time": "2026-12-28 22:00",
            "quota": 20,
            "auto_schedule": true
        }))
        .send()
        .await
        .expect("create flash sale")
        .json()
        .await
        .expect("fs json");
    let fs_id = fs_created["id"].as_i64().expect("fs id");
    let _ = srv
        .client
        .delete(format!("{}/api/erp/flash-sales/{fs_id}", srv.base_url))
        .send()
        .await
        .expect("delete fs");

    // 3. 激活码仓库 6 大子流程：卡种 -> 批量导入(去重) -> 模板 -> 组合 -> 原子发卡(含库存不足回滚) -> 重发 -> 回收站还原/清空
    let card_type: Value = srv
        .client
        .post(format!("{}/api/erp/cards/types", srv.base_url))
        .json(&json!({
            "name": "QA 专属测试激活码",
            "category": "软件授权",
            "product_id": 1,
            "price": 19.9,
            "description": "自动化集成测试专用卡种"
        }))
        .send()
        .await
        .expect("create card type")
        .json()
        .await
        .expect("card type json");
    let ct_id = card_type["id"].as_i64().expect("card_type_id");

    let imported: Value = srv
        .client
        .post(format!("{}/api/erp/cards/codes/batch-import", srv.base_url))
        .json(&json!({
            "card_type_id": ct_id,
            "raw_lines": "QA-CODE-001\nQA-CODE-002\nQA-CODE-001\nQA-CODE-003",
            "batch_no": "QA-B01"
        }))
        .send()
        .await
        .expect("batch import codes")
        .json()
        .await
        .expect("import codes json");
    assert_eq!(imported["imported_count"], 3);
    assert_eq!(imported["duplicate_count"], 1);

    // 库存不足时原子扣发回滚返 400
    let over_dispatch = srv
        .client
        .post(format!("{}/api/erp/cards/dispatch", srv.base_url))
        .json(&json!({
            "card_type_id": ct_id,
            "quantity": 99,
            "buyer_name": "超发买家"
        }))
        .send()
        .await
        .expect("over dispatch");
    assert_eq!(over_dispatch.status(), reqwest::StatusCode::BAD_REQUEST);

    // 正常原子发卡 2 张并校验重发
    let dispatched: Value = srv
        .client
        .post(format!("{}/api/erp/cards/dispatch", srv.base_url))
        .json(&json!({
            "card_type_id": ct_id,
            "quantity": 2,
            "buyer_name": "发卡买家小张",
            "order_no": "XYQA2026001",
            "product_title": "QA 专属测试激活码"
        }))
        .send()
        .await
        .expect("dispatch cards")
        .json()
        .await
        .expect("dispatch json");
    let log_id = dispatched["id"].as_i64().expect("dispatch log id");
    assert_eq!(dispatched["card_codes"].as_array().map(Vec::len), Some(2));
    assert!(dispatched["rendered_text"]
        .as_str()
        .unwrap_or_default()
        .contains("发卡买家小张"));

    let resent: Value = srv
        .client
        .post(format!(
            "{}/api/erp/cards/logs/{log_id}/resend",
            srv.base_url
        ))
        .send()
        .await
        .expect("resend card log")
        .json()
        .await
        .expect("resend json");
    assert_eq!(resent["resend_count"], 1);

    // 剩余 1 张移入回收站 -> 还原 -> 再移入并彻底删除
    let avail_codes: Vec<Value> = srv
        .client
        .get(format!(
            "{}/api/erp/cards/codes?card_type_id={ct_id}&status=available",
            srv.base_url
        ))
        .send()
        .await
        .expect("list avail codes")
        .json()
        .await
        .expect("avail codes json");
    assert_eq!(avail_codes.len(), 1);
    let last_code_id = avail_codes[0]["id"].as_i64().expect("code id");

    let trashed: Value = srv
        .client
        .delete(format!(
            "{}/api/erp/cards/codes/{last_code_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("soft delete code")
        .json()
        .await
        .expect("trashed json");
    assert_eq!(trashed["trashed"], true);

    let restored: Value = srv
        .client
        .post(format!(
            "{}/api/erp/cards/recycle/{last_code_id}/restore",
            srv.base_url
        ))
        .send()
        .await
        .expect("restore code")
        .json()
        .await
        .expect("restored json");
    assert_eq!(restored["status"], "available");

    let _ = srv
        .client
        .delete(format!(
            "{}/api/erp/cards/codes/{last_code_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("re-trash code");
    let hard_del: Value = srv
        .client
        .delete(format!(
            "{}/api/erp/cards/recycle/{last_code_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("hard delete code")
        .json()
        .await
        .expect("hard del json");
    assert_eq!(hard_del["deleted"], true);

    // 组合与模板校验
    let bundles: Vec<Value> = srv
        .client
        .get(format!("{}/api/erp/cards/bundles", srv.base_url))
        .send()
        .await
        .expect("list bundles")
        .json()
        .await
        .expect("bundles json");
    assert!(!bundles.is_empty());

    let templates: Vec<Value> = srv
        .client
        .get(format!("{}/api/erp/cards/templates", srv.base_url))
        .send()
        .await
        .expect("list templates")
        .json()
        .await
        .expect("templates json");
    assert!(!templates.is_empty());

    // 4. 闲鱼分销：找货 -> 一键加价铺货 -> 供货
    let sources: Vec<Value> = srv
        .client
        .get(format!("{}/api/erp/distribution/sources", srv.base_url))
        .send()
        .await
        .expect("list dist sources")
        .json()
        .await
        .expect("sources json");
    assert!(!sources.is_empty());
    let src_id = sources[0]["id"].as_i64().expect("source id");

    let picked: Value = srv
        .client
        .post(format!("{}/api/erp/distribution/pick", srv.base_url))
        .json(&json!({
            "source_id": src_id,
            "target_account_id": 2,
            "markup_percent": 25.0,
            "stock": 50
        }))
        .send()
        .await
        .expect("pick dist source")
        .json()
        .await
        .expect("picked json");
    assert_eq!(picked["ok"], true);
    let picked_prod_id = picked["product"]["id"].as_i64().expect("picked product id");

    let supply: Value = srv
        .client
        .post(format!("{}/api/erp/distribution/supplies", srv.base_url))
        .json(&json!({
            "product_id": picked_prod_id,
            "supply_price": 12.0,
            "commission_rate": 15.0,
            "stock": 50
        }))
        .send()
        .await
        .expect("create supply")
        .json()
        .await
        .expect("supply json");
    let supply_id = supply["id"].as_i64().expect("supply id");
    let _ = srv
        .client
        .delete(format!(
            "{}/api/erp/distribution/supplies/{supply_id}",
            srv.base_url
        ))
        .send()
        .await
        .expect("delete supply");

    // 5. 开放平台：应用创建/脱敏/轮换密钥 + Webhook HMAC-SHA256 签名测试 + IP 白名单校验 + 文档
    let app_created: Value = srv
        .client
        .post(format!("{}/api/erp/open/apps", srv.base_url))
        .json(&json!({
            "name": "QA自动化对接应用",
            "scopes": ["orders:read", "cards:dispatch"],
            "remark": "集成测试创建"
        }))
        .send()
        .await
        .expect("create open app")
        .json()
        .await
        .expect("open app json");
    let app_id = app_created["id"].as_i64().expect("open app id");
    assert!(app_created["app_secret"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));

    let app_rotated: Value = srv
        .client
        .patch(format!("{}/api/erp/open/apps/{app_id}", srv.base_url))
        .json(&json!({ "rotate_secret": true }))
        .send()
        .await
        .expect("rotate open app secret")
        .json()
        .await
        .expect("rotated app json");
    assert!(app_rotated["new_app_secret"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));

    let wh_saved: Value = srv
        .client
        .put(format!("{}/api/erp/open/webhook", srv.base_url))
        .json(&json!({
            "enabled": true,
            "url": "https://example.com/webhook/xianyu",
            "signing_secret": "whsec_qa_super_secret_key_2026",
            "events": ["order.paid", "card.dispatched"],
            "timeout_ms": 5000,
            "retry_count": 3
        }))
        .send()
        .await
        .expect("put webhook")
        .json()
        .await
        .expect("webhook json");
    assert_eq!(wh_saved["enabled"], true);
    assert_eq!(wh_saved["has_secret"], true);

    let wh_test: Value = srv
        .client
        .post(format!("{}/api/erp/open/webhook/test", srv.base_url))
        .json(&json!({ "event": "order.paid" }))
        .send()
        .await
        .expect("test webhook")
        .json()
        .await
        .expect("wh test json");
    assert_eq!(wh_test["ok"], true);
    assert_eq!(wh_test["signature_algorithm"], "HMAC-SHA256");
    assert!(wh_test["signature"]
        .as_str()
        .unwrap_or_default()
        .starts_with("sha256="));

    let bad_ip = srv
        .client
        .put(format!("{}/api/erp/open/ip-whitelist", srv.base_url))
        .json(&json!({ "enabled": true, "ips": ["not.an.ip/99"] }))
        .send()
        .await
        .expect("bad ip whitelist");
    assert_eq!(bad_ip.status(), reqwest::StatusCode::BAD_REQUEST);

    let good_ip: Value = srv
        .client
        .put(format!("{}/api/erp/open/ip-whitelist", srv.base_url))
        .json(&json!({
            "enabled": true,
            "ips": ["127.0.0.1", "10.0.0.0/24", "::1"]
        }))
        .send()
        .await
        .expect("good ip whitelist")
        .json()
        .await
        .expect("good ip json");
    assert_eq!(good_ip["enabled"], true);
    assert_eq!(good_ip["ips"].as_array().map(Vec::len), Some(3));

    let docs: Value = srv
        .client
        .get(format!("{}/api/erp/open/docs", srv.base_url))
        .send()
        .await
        .expect("get open docs")
        .json()
        .await
        .expect("docs json");
    assert!(docs["endpoints"].as_array().is_some_and(|e| !e.is_empty()));
}

#[tokio::test]
async fn test_real_bridge_login_products_chats_ai_reply_and_polish_e2e() {
    let _win_lock = window_cmd_test_lock().lock().await;
    let captured_cmds: Arc<StdMutex<Vec<WindowCommand>>> = Arc::new(StdMutex::new(Vec::new()));
    let captured_ref = captured_cmds.clone();
    register_window_command_handler(move |cmd| {
        if let Ok(mut guard) = captured_ref.lock() {
            guard.push(cmd);
        }
    });
    let _reset_guard = WindowHandlerResetGuard;

    let srv = spawn_test_server().await;

    // 1. 登录态与 bridge_live 状态修正：
    // 先给账号 1 写入不含 unb/cookie2 的残缺 document.cookie 并启动监听，验证初始为 cookie_incomplete
    let patched_acc: AccountView = srv
        .client
        .patch(format!("{}/api/accounts/1", srv.base_url))
        .json(&json!({
            "cookie": "_m_h5_tk=deadbeef1234567890_1700000000; cna=testcna"
        }))
        .send()
        .await
        .expect("patch incomplete cookie")
        .json()
        .await
        .expect("patched acc json");
    assert_eq!(patched_acc.id, 1);

    let initial_listener: ListenerStatus = srv
        .client
        .post(format!("{}/api/accounts/1/listener/start", srv.base_url))
        .send()
        .await
        .expect("start listener")
        .json()
        .await
        .expect("listener json");
    assert_eq!(initial_listener.mode, "cookie_incomplete");

    // 连接 WS 以捕获全链路实时广播事件
    let (mut ws_stream, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("connect ws");
    let _ = tokio::time::timeout(Duration::from_secs(2), ws_stream.next()).await;

    // 上报内置小窗 login_state（即使 document.cookie 缺 unb/cookie2，小窗 HttpOnly 登录态仍应切 bridge_live）
    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "login_state",
            "logged_in": true,
            "nick": "闲鱼实盘测试掌柜",
            "uid": "220911223344",
            "url": "https://www.goofish.com/im"
        }),
    )
    .await;

    let accounts: Vec<AccountView> = srv
        .client
        .get(format!("{}/api/accounts", srv.base_url))
        .send()
        .await
        .expect("list accounts after login_state")
        .json()
        .await
        .expect("accounts json");
    let acc1 = accounts
        .iter()
        .find(|a| a.id == 1)
        .expect("account 1 exists");
    assert_eq!(acc1.goofish_nick.as_deref(), Some("闲鱼实盘测试掌柜"));
    assert_eq!(acc1.goofish_uid.as_deref(), Some("220911223344"));
    assert!(acc1.bridge_connected);
    assert!(acc1.browser_status.bridge_connected);
    assert_eq!(acc1.browser_status.login_detected, Some(true));
    assert!(acc1.listener_status.running);
    assert_eq!(
        acc1.listener_status.mode, "bridge_live",
        "bridge login_state must switch listener mode to bridge_live instead of cookie_incomplete"
    );

    // 验证 WS 收到 account_updated
    let mut saw_account_updated = false;
    for _ in 0..6 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(800), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "account_updated" && ev.data["account_id"].as_i64() == Some(1) {
                    saw_account_updated = true;
                    break;
                }
            }
        }
    }
    assert!(saw_account_updated, "expected account_updated WS event");

    // 2. 真实商品同步、幂等去重与 clear_demo: true（确保保留 manual 商品）
    let before_acc1_products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products?account_id=1", srv.base_url))
        .send()
        .await
        .expect("list acc1 products before sync")
        .json()
        .await
        .expect("acc1 products json");
    assert!(
        before_acc1_products.iter().any(|p| p.source == "demo"),
        "expected seeded demo product on account 1"
    );

    // 手动创建 1 件 manual 商品，验证 clear_demo: true 不会误删手动商品
    let manual_prod: Product = srv
        .client
        .post(format!("{}/api/products", srv.base_url))
        .json(&json!({
            "account_id": 1,
            "title": "手动建档商品-不可被clear_demo误删",
            "price": 66.0,
            "min_price": 55.0,
            "stock": 5,
            "description": "手工录入测试商品",
            "delivery_content": "MANUAL-KEY-001",
            "status": "active"
        }))
        .send()
        .await
        .expect("create manual product")
        .json()
        .await
        .expect("manual prod json");
    assert_eq!(manual_prod.source, "manual");

    // 首次同步 2 条真实闲鱼商品，并开启 clear_demo: true
    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "sync_products_result",
            "clear_demo": true,
            "items": [
                {
                    "external_item_id": "789001122334",
                    "title": "MacBook Air M3 16G+512G 实拍成色极新",
                    "price": 6299.0,
                    "stock": 1,
                    "description": "自用无拆修，箱说齐全",
                    "pic_url": "https://img.alicdn.com/bao/uploaded/real_item_1.jpg",
                    "status": "active"
                },
                {
                    "external_item_id": "789001122335",
                    "title": "索尼 WH-1000XM5 降噪耳机 国行在保",
                    "price": 1499.5,
                    "stock": 2,
                    "description": "配原装收纳盒",
                    "pic_url": "https://img.alicdn.com/bao/uploaded/real_item_2.jpg",
                    "status": "active"
                }
            ]
        }),
    )
    .await;

    // 确认 WS 收到 product_updated 且携带 source="real_sync" & synced_count=2
    let mut saw_product_sync_ws = false;
    for _ in 0..8 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(800), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "product_updated"
                    && ev.data["source"].as_str() == Some("real_sync")
                    && ev.data["synced_count"].as_u64() == Some(2)
                {
                    saw_product_sync_ws = true;
                    break;
                }
            }
        }
    }
    assert!(
        saw_product_sync_ws,
        "expected product_updated WS event with source=real_sync & synced_count=2"
    );

    let after_sync_products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products?account_id=1", srv.base_url))
        .send()
        .await
        .expect("list acc1 products after sync")
        .json()
        .await
        .expect("acc1 products json");
    assert_eq!(
        after_sync_products
            .iter()
            .filter(|p| p.source == "demo")
            .count(),
        0,
        "demo products on account 1 should be cleared when clear_demo=true"
    );
    assert_eq!(
        after_sync_products
            .iter()
            .filter(|p| p.source == "manual")
            .count(),
        1,
        "manual product must be preserved"
    );
    let real_prods: Vec<&Product> = after_sync_products
        .iter()
        .filter(|p| p.source == "real_sync")
        .collect();
    assert_eq!(real_prods.len(), 2);
    let real_item_1 = real_prods
        .iter()
        .find(|p| p.external_item_id.as_deref() == Some("789001122334"))
        .expect("real item 1 synced");
    assert_eq!(
        real_item_1.pic_url.as_deref(),
        Some("https://img.alicdn.com/bao/uploaded/real_item_1.jpg")
    );
    assert!((real_item_1.price - 6299.0).abs() < 1e-6);

    // 再次同步同 external_item_id，更新价格为 5999.0，验证去重更新不产生重复记录
    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "sync_products_result",
            "clear_demo": false,
            "items": [
                {
                    "external_item_id": "789001122334",
                    "title": "MacBook Air M3 16G+512G 急出降价",
                    "price": 5999.0,
                    "stock": 1,
                    "pic_url": "https://img.alicdn.com/bao/uploaded/real_item_1_v2.jpg",
                    "status": "active"
                }
            ]
        }),
    )
    .await;

    let after_resync_products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products?account_id=1", srv.base_url))
        .send()
        .await
        .expect("list acc1 products after resync")
        .json()
        .await
        .expect("resync products json");
    let matching_item_1: Vec<&Product> = after_resync_products
        .iter()
        .filter(|p| p.external_item_id.as_deref() == Some("789001122334"))
        .collect();
    assert_eq!(
        matching_item_1.len(),
        1,
        "resync with same external_item_id must update in-place without duplicates"
    );
    assert!((matching_item_1[0].price - 5999.0).abs() < 1e-6);
    assert_eq!(matching_item_1[0].title, "MacBook Air M3 16G+512G 急出降价");
    let real_product_id = matching_item_1[0].id;

    // 3. 真实聊天同步（幂等去重）+ 实时买家消息自动 AI 回复并下行真发
    let sync_chats_payload = json!({
        "type": "sync_conversations_result",
        "clear_demo": true,
        "conversations": [
            {
                "external_session_id": "gf_sess_99001",
                "buyer_name": "闲鱼实盘买家阿明",
                "item_id": "789001122334",
                "item_title": "MacBook Air M3 16G+512G 急出降价",
                "last_message": "你好，机器电池循环多少次？",
                "unread_count": 1,
                "messages": [
                    {
                        "sender_type": "buyer",
                        "content": "你好，机器电池循环多少次？",
                        "msg_type": "text"
                    },
                    {
                        "sender_type": "manual",
                        "content": "循环只有 28 次，健康度 100%",
                        "msg_type": "text"
                    }
                ]
            }
        ]
    });
    process_bridge_event(srv.state.clone(), 1, sync_chats_payload.clone()).await;
    // 二次重放相同 sync_conversations_result 验证会话与历史消息幂等去重
    process_bridge_event(srv.state.clone(), 1, sync_chats_payload).await;

    let acc1_convs: Vec<Conversation> = srv
        .client
        .get(format!("{}/api/conversations?account_id=1", srv.base_url))
        .send()
        .await
        .expect("list acc1 conversations")
        .json()
        .await
        .expect("convs json");
    assert_eq!(
        acc1_convs.iter().filter(|c| c.source == "demo").count(),
        0,
        "demo conversations on account 1 should be cleared"
    );
    let real_convs: Vec<&Conversation> = acc1_convs
        .iter()
        .filter(|c| c.external_session_id.as_deref() == Some("gf_sess_99001"))
        .collect();
    assert_eq!(
        real_convs.len(),
        1,
        "duplicate sync_conversations_result must be idempotent"
    );
    let real_conv_id = real_convs[0].id;
    assert_eq!(real_convs[0].source, "real_sync");
    assert_eq!(real_convs[0].product_id, Some(real_product_id));

    let hist_msgs: Vec<Message> = srv
        .client
        .get(format!(
            "{}/api/conversations/{real_conv_id}/messages",
            srv.base_url
        ))
        .send()
        .await
        .expect("get synced history messages")
        .json()
        .await
        .expect("hist msgs json");
    assert_eq!(
        hist_msgs.len(),
        2,
        "replaying same conversation history must not duplicate messages"
    );

    // 清空已捕获指令，准备验证实时买家新消息 -> AI 自动回复 -> WS message_created + WindowCommand::SendRealMessage
    captured_cmds.lock().expect("lock cmds").clear();
    // 消费掉队列中残留的旧 WS 帧，再重新订阅或直接排空
    while tokio::time::timeout(Duration::from_millis(80), ws_stream.next())
        .await
        .is_ok()
    {}

    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "incoming_live_message",
            "session_id": "gf_sess_99001",
            "buyer_name": "闲鱼实盘买家阿明",
            "content": "你好，请问还有货吗？能顺丰包邮发北京不",
            "item_id": "789001122334",
            "item_title": "MacBook Air M3 16G+512G 急出降价",
            "skip_delay": true
        }),
    )
    .await;

    // 校验真实买家消息与 AI 自动回复均已落库
    let live_msgs: Vec<Message> = srv
        .client
        .get(format!(
            "{}/api/conversations/{real_conv_id}/messages",
            srv.base_url
        ))
        .send()
        .await
        .expect("get live messages")
        .json()
        .await
        .expect("live msgs json");
    assert!(
        live_msgs
            .iter()
            .any(|m| m.sender_type == "buyer" && m.content.contains("顺丰包邮发北京")),
        "incoming live buyer message should be persisted"
    );
    let ai_reply_msg = live_msgs
        .iter()
        .rev()
        .find(|m| m.sender_type == "ai")
        .expect("expected AI auto-reply persisted for incoming_live_message");
    assert!(!ai_reply_msg.content.trim().is_empty());

    // 校验 WS 收到 message_created 广播事件（含 buyer 与 ai 消息，且 ai 消息携带 bridge_dispatched=true）
    let mut saw_buyer_ws = false;
    let mut saw_ai_ws = false;
    for _ in 0..12 {
        if let Ok(Some(Ok(WsClientMessage::Text(txt)))) =
            tokio::time::timeout(Duration::from_millis(800), ws_stream.next()).await
        {
            if let Ok(ev) = serde_json::from_str::<WsEvent>(&txt) {
                if ev.event == "message_created"
                    && ev.data["conversation_id"].as_i64() == Some(real_conv_id)
                {
                    let sender = ev.data["message"]["sender_type"].as_str();
                    if sender == Some("buyer") {
                        saw_buyer_ws = true;
                    }
                    if sender == Some("ai") {
                        assert_eq!(
                            ev.data["bridge_dispatched"], true,
                            "ai message_created WS event should indicate bridge_dispatched=true"
                        );
                        saw_ai_ws = true;
                    }
                    if saw_buyer_ws && saw_ai_ws {
                        break;
                    }
                }
            }
        }
    }
    assert!(
        saw_buyer_ws && saw_ai_ws,
        "expected WS message_created for both buyer ({saw_buyer_ws}) and ai ({saw_ai_ws})"
    );

    // 校验已下发 WindowCommand::SendRealMessage 给内置小窗
    {
        let cmds = captured_cmds.lock().expect("lock cmds");
        let sent_ai_cmd = cmds.iter().find_map(|c| match c {
            WindowCommand::SendRealMessage {
                account_id,
                session_id,
                buyer_name,
                content,
            } if *account_id == 1
                && session_id.as_deref() == Some("gf_sess_99001")
                && buyer_name == "闲鱼实盘买家阿明" =>
            {
                Some(content.clone())
            }
            _ => None,
        });
        assert_eq!(
            sent_ai_cmd.as_deref(),
            Some(ai_reply_msg.content.as_str()),
            "AI reply must dispatch WindowCommand::SendRealMessage with matching content"
        );
    }

    // 人工在客服台回复真实会话，校验 bridge_dispatched=true 且再次下发 SendRealMessage
    captured_cmds.lock().expect("lock cmds").clear();
    let manual_send: Value = srv
        .client
        .post(format!(
            "{}/api/conversations/{real_conv_id}/messages",
            srv.base_url
        ))
        .json(&json!({
            "content": "顺丰保价包邮，今天下午就能发走",
            "sender_type": "manual"
        }))
        .send()
        .await
        .expect("manual send to real conv")
        .json()
        .await
        .expect("manual send json");
    assert_eq!(manual_send["bridge_dispatched"], true);
    {
        let cmds = captured_cmds.lock().expect("lock cmds");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                WindowCommand::SendRealMessage {
                    account_id: 1,
                    session_id: Some(sid),
                    buyer_name,
                    content
                } if sid == "gf_sess_99001"
                    && buyer_name == "闲鱼实盘买家阿明"
                    && content == "顺丰保价包邮，今天下午就能发走"
            )),
            "manual reply to real_sync conversation must dispatch SendRealMessage"
        );
    }

    // 回传 send_message_result 验证无异常落库审计日志
    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "send_message_result",
            "ok": true,
            "session_id": "gf_sess_99001",
            "buyer_name": "闲鱼实盘买家阿明",
            "detail": "已通过 React 输入框成功发送"
        }),
    )
    .await;

    // 4. 真实商品擦亮下行指令：对带 external_item_id 的真实商品调用 POST /api/products/:id/polish
    captured_cmds.lock().expect("lock cmds").clear();
    let polish_log: PolishLog = srv
        .client
        .post(format!(
            "{}/api/products/{real_product_id}/polish",
            srv.base_url
        ))
        .json(&json!({ "force": true }))
        .send()
        .await
        .expect("polish real product")
        .json()
        .await
        .expect("polish log json");
    assert_eq!(polish_log.status, "success");
    assert_eq!(polish_log.product_id, real_product_id);

    let polished_prod = srv
        .client
        .get(format!("{}/api/products?account_id=1", srv.base_url))
        .send()
        .await
        .expect("list products after polish")
        .json::<Vec<Product>>()
        .await
        .expect("products json")
        .into_iter()
        .find(|p| p.id == real_product_id)
        .expect("polished product found");
    assert!(polished_prod.polish_count >= 1);
    assert!(polished_prod.last_polished_at.is_some());

    {
        let cmds = captured_cmds.lock().expect("lock cmds");
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                WindowCommand::PolishRealProduct {
                    account_id: 1,
                    product_id,
                    external_item_id
                } if *product_id == real_product_id && external_item_id == "789001122334"
            )),
            "polishing real product with external_item_id must dispatch WindowCommand::PolishRealProduct"
        );
    }

    // 回传 polish_result 验证闭环审计
    process_bridge_event(
        srv.state.clone(),
        1,
        json!({
            "type": "polish_result",
            "ok": true,
            "product_id": real_product_id,
            "external_item_id": "789001122334",
            "message": "SUCCESS::擦亮成功"
        }),
    )
    .await;

    let audit_logs: Vec<AuditLogRow> = srv
        .client
        .get(format!("{}/api/audit-logs?category=bridge&limit=20", srv.base_url))
        .send()
        .await
        .expect("get bridge audit logs")
        .json()
        .await
        .expect("audit logs json");
    assert!(
        audit_logs.len() >= 4,
        "expected bridge audit logs for login/sync/send/polish, got {}",
        audit_logs.len()
    );
}

#[tokio::test]
async fn test_real_bridge_sync_endpoints_and_clear_demo_api() {
    let _win_lock = window_cmd_test_lock().lock().await;
    let captured_cmds: Arc<StdMutex<Vec<WindowCommand>>> = Arc::new(StdMutex::new(Vec::new()));
    let captured_ref = captured_cmds.clone();
    register_window_command_handler(move |cmd| {
        if let Ok(mut guard) = captured_ref.lock() {
            guard.push(cmd);
        }
    });
    let _reset_guard = WindowHandlerResetGuard;

    let srv = spawn_test_server().await;

    // 1. POST /api/accounts/:id/sync-products（下发 SyncRealProducts 指令）
    let sp_resp: SyncActionResp = srv
        .client
        .post(format!("{}/api/accounts/1/sync-products", srv.base_url))
        .json(&json!({ "clear_demo": false }))
        .send()
        .await
        .expect("post sync-products")
        .json()
        .await
        .expect("sync-products json");
    assert!(sp_resp.ok);
    assert!(sp_resp.dispatched);

    // 2. POST /api/accounts/:id/sync-chats（下发 SyncRealChats 指令）
    let sc_resp: SyncActionResp = srv
        .client
        .post(format!("{}/api/accounts/1/sync-chats", srv.base_url))
        .json(&json!({ "clear_demo": true }))
        .send()
        .await
        .expect("post sync-chats")
        .json()
        .await
        .expect("sync-chats json");
    assert!(sc_resp.ok);
    assert!(sc_resp.dispatched);

    // 3. POST /api/accounts/:id/sync-all（下发 SyncAllRealData 指令）
    let sa_resp: SyncActionResp = srv
        .client
        .post(format!("{}/api/accounts/1/sync-all", srv.base_url))
        .json(&json!({ "clear_demo": true }))
        .send()
        .await
        .expect("post sync-all")
        .json()
        .await
        .expect("sync-all json");
    assert!(sa_resp.ok);
    assert!(sa_resp.dispatched);

    {
        let cmds = captured_cmds.lock().expect("lock cmds");
        assert!(cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SyncRealProducts {
                account_id: 1,
                clear_demo: false
            }
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SyncRealChats {
                account_id: 1,
                clear_demo: true
            }
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SyncAllRealData {
                account_id: 1,
                clear_demo: true
            }
        )));
    }

    // 4. 直传 items + conversations 走 sync-all 落库，再创建一个 manual 商品
    let direct_sync: SyncActionResp = srv
        .client
        .post(format!("{}/api/accounts/1/sync-all", srv.base_url))
        .json(&json!({
            "clear_demo": false,
            "items": [
                {
                    "external_item_id": "900100200300",
                    "title": "实盘直传同步商品-Nintendo Switch OLED",
                    "price": 1580.0,
                    "stock": 1,
                    "pic_url": "https://img.alicdn.com/switch_oled.jpg",
                    "status": "active"
                }
            ],
            "conversations": [
                {
                    "external_session_id": "gf_direct_sess_01",
                    "buyer_name": "直传实盘买家小李",
                    "item_id": "900100200300",
                    "last_message": "手柄无漂移吧？",
                    "unread_count": 1,
                    "messages": [
                        { "sender_type": "buyer", "content": "手柄无漂移吧？" }
                    ]
                }
            ]
        }))
        .send()
        .await
        .expect("direct sync-all")
        .json()
        .await
        .expect("direct sync-all json");
    assert!(direct_sync.ok);
    assert_eq!(direct_sync.synced_count, Some(2));

    let manual_prod: Product = srv
        .client
        .post(format!("{}/api/products", srv.base_url))
        .json(&json!({
            "account_id": 2,
            "title": "用户手动新建商品-需保留",
            "price": 88.0,
            "min_price": 70.0,
            "stock": 3,
            "description": "手动商品",
            "delivery_content": "KEY-KEEP-001"
        }))
        .send()
        .await
        .expect("create manual product")
        .json()
        .await
        .expect("manual prod json");
    assert_eq!(manual_prod.source, "manual");

    // 5. POST /api/data/clear-demo 全量清理：只删 source='demo'，保留 real_sync 和 manual
    let clear_resp: Value = srv
        .client
        .post(format!("{}/api/data/clear-demo", srv.base_url))
        .json(&json!({}))
        .send()
        .await
        .expect("post clear-demo")
        .json()
        .await
        .expect("clear-demo json");
    assert_eq!(clear_resp["ok"], true);
    assert!(
        clear_resp["products_deleted"].as_u64().unwrap_or(0) >= 4,
        "expected seeded demo products deleted, got {clear_resp}"
    );
    assert!(
        clear_resp["conversations_deleted"].as_u64().unwrap_or(0) >= 1,
        "expected seeded demo conversations deleted, got {clear_resp}"
    );

    let remaining_products: Vec<Product> = srv
        .client
        .get(format!("{}/api/products", srv.base_url))
        .send()
        .await
        .expect("list remaining products")
        .json()
        .await
        .expect("remaining products json");
    assert_eq!(
        remaining_products
            .iter()
            .filter(|p| p.source == "demo")
            .count(),
        0,
        "all demo products must be removed"
    );
    assert!(
        remaining_products
            .iter()
            .any(|p| p.source == "real_sync" && p.external_item_id.as_deref() == Some("900100200300")),
        "real_sync product must NOT be deleted by clear-demo"
    );
    assert!(
        remaining_products
            .iter()
            .any(|p| p.source == "manual" && p.id == manual_prod.id),
        "manual product must NOT be deleted by clear-demo"
    );

    let remaining_convs: Vec<Conversation> = srv
        .client
        .get(format!("{}/api/conversations", srv.base_url))
        .send()
        .await
        .expect("list remaining convs")
        .json()
        .await
        .expect("remaining convs json");
    assert_eq!(
        remaining_convs.iter().filter(|c| c.source == "demo").count(),
        0,
        "all demo conversations must be removed"
    );
    assert!(
        remaining_convs.iter().any(|c| {
            c.source == "real_sync" && c.external_session_id.as_deref() == Some("gf_direct_sess_01")
        }),
        "real_sync conversation must NOT be deleted by clear-demo"
    );

    // 6. 非法账号调用同步/清理均返回 404
    let bad_sync = srv
        .client
        .post(format!("{}/api/accounts/99999/sync-all", srv.base_url))
        .json(&json!({}))
        .send()
        .await
        .expect("sync bad account");
    assert_eq!(bad_sync.status(), reqwest::StatusCode::NOT_FOUND);

    let bad_clear = srv
        .client
        .post(format!("{}/api/data/clear-demo", srv.base_url))
        .json(&json!({ "account_id": 99999 }))
        .send()
        .await
        .expect("clear-demo bad account");
    assert_eq!(bad_clear.status(), reqwest::StatusCode::NOT_FOUND);

    // 7. 卸载 GUI handler 且未开小窗时，sync-all 优雅返回 ok=false 提示先开窗
    clear_window_command_handler();
    let no_win_resp: SyncActionResp = srv
        .client
        .post(format!("{}/api/accounts/1/sync-all", srv.base_url))
        .json(&json!({}))
        .send()
        .await
        .expect("sync-all without open window")
        .json()
        .await
        .expect("no win json");
    assert!(!no_win_resp.ok);
    assert!(!no_win_resp.dispatched);
}
