use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::async_trait;
use axum::body::Bytes;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{
    DefaultBodyLimit, FromRequest, FromRequestParts, Path as AxumPath, Query, Request, State,
};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeDir;

use crate::ai_engine::{
    apply_compliance_filter, current_local_minutes, match_auto_reply_rules, render_rule_reply,
    validate_active_hours, AIEngine,
};
use crate::browser_manager::MacChromeManager;
use crate::db::Database;
use crate::models::{
    is_valid_batch_price_mode, is_valid_hhmm, is_valid_match_mode, is_valid_msg_type,
    is_valid_order_status, is_valid_rule_type, is_valid_send_hotkey, validate_proxy_url, AIConfig,
    AIConfigView, AIReplyResult, AITestReq, AccountRow, AccountView, AlwaysOnTopReq,
    AnalyticsReport, AuditLogRow, AutoReplyRule, BackupPayload, BatchPriceReq, BatchPriceResult,
    BrowserStatus, BuyerProfile, CdpSyncResult, ChangeOrderPriceReq, ClearDemoReq, ClientSettings,
    ComplianceCheckReq, ComplianceCheckResp, ComplianceConfig, Conversation, ConversationFilter,
    CreateAccountReq, CreateAutoReplyRuleReq, CreateOrderReq, CreateProductReq,
    CreateQuickReplyReq, DashboardStats, ExternalAIActionReq, ExternalAIReplyReq, ListenerStatus,
    MarketingConfig, MarketingStats, Message, OpenAccountWindowReq, OpenMiniChatReq, Order,
    OrderFilter, OrderMarketingActionReq, PolishAllReq, PolishBatchResult, PolishLog, Product,
    QuickReply, QuickReplyImportReq, RateOrderReq, RefundActionReq, SendHumanMessageReq,
    ServiceKeyInfo, ShipOrderReq, SimulateIncomingReq, SyncActionResp, SyncRequest,
    SyncedRealConversation, SyncedRealMessage, SyncedRealProduct, UpdateAccountReq,
    UpdateAutoReplyRuleReq, UpdateConversationReq, UpdateOrderReq, UpdateProductReq,
    UpdateQuickReplyReq, UpsertBuyerProfileReq, WsEvent,
};
use crate::native_webview::{
    build_mini_chat_url, get_local_server_port, is_native_gui_attached, set_local_server_port,
};
use crate::xianyu_worker::XianyuAccountManager;

pub use crate::native_webview::{
    clear_window_command_handler, dispatch_window_command, format_window_title,
    register_window_command_handler, WindowCommand,
};

const MAX_BODY_BYTES: usize = 4 * 1024 * 1024; // 4 MB（支持聊天图片 DataURL 与大备份导入）
const MAX_IMAGE_DATA_BYTES: usize = 2 * 1024 * 1024; // 单张图片消息上限 2 MB

// ==================== AppState ====================

pub struct AppState {
    pub db: Database,
    pub browser: Arc<MacChromeManager>,
    pub listener: Arc<XianyuAccountManager>,
    pub ai: Arc<AIEngine>,
    pub ws_tx: broadcast::Sender<String>,
    pub web_dir: PathBuf,
}

impl AppState {
    pub fn broadcast(&self, event: &str, data: Value) {
        let payload = WsEvent {
            event: event.to_string(),
            data,
        };
        if let Ok(text) = serde_json::to_string(&payload) {
            let _ = self.ws_tx.send(text);
        }
    }

    pub fn to_account_view(&self, mut row: AccountRow) -> AccountView {
        let browser_status = self.browser.get_status(row.id);
        let listener_status = self.listener.get_status(row.id);
        row.bridge_connected = row.bridge_connected
            || browser_status.bridge_connected
            || listener_status.mode == "bridge_live";
        row.to_view(browser_status, listener_status)
    }

    pub fn is_account_bridge_online(&self, account_id: i64) -> bool {
        let bs = self.browser.get_status(account_id);
        let ls = self.listener.get_status(account_id);
        bs.running || bs.bridge_connected || ls.mode == "bridge_live"
    }

    pub fn record_audit(
        &self,
        category: &str,
        level: &str,
        account_id: Option<i64>,
        message: &str,
        detail: Option<Value>,
    ) {
        let detail_str = detail.and_then(|v| serde_json::to_string(&v).ok());
        if let Ok(row) =
            self.db
                .add_audit_log(category, level, account_id, message, detail_str.as_deref())
        {
            self.broadcast("audit_log_created", json!(row));
        }
    }

    /// 同步原生桌面窗口标题栏未读消息数（如 `锈鱼引擎 · RustFish Pro (3条未读)`）
    pub fn sync_window_unread_title(&self) {
        if let Ok(stats) = self.db.get_db_stats() {
            let title = format_window_title(stats.unread_messages);
            let _ = dispatch_window_command(WindowCommand::SetTitle(title));
        }
    }
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }

    fn unauthorized(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: msg.into(),
        }
    }

    fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }

    fn conflict(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: msg.into(),
        }
    }

    fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(err: rusqlite::Error) -> Self {
        Self::internal(format!("database error: {err}"))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

/// 统一 JSON Extractor：确保非法 JSON 语法或字段类型错误均返回 `400` + `{"error": ...}` JSON
pub struct AppJson<T>(pub T);

#[async_trait]
impl<S, T> FromRequest<S> for AppJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(val)) => Ok(AppJson(val)),
            Err(rejection) => Err(ApiError::bad_request(format!(
                "请求 JSON 格式或参数无效：{}",
                rejection.body_text()
            ))),
        }
    }
}

/// 可选 JSON Body Extractor：空请求体走 `T::default()`，非空时严格校验 JSON 语法
pub struct OptionalAppJson<T>(pub T);

#[async_trait]
impl<S, T> FromRequest<S> for OptionalAppJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Default,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|e| ApiError::bad_request(format!("读取请求体失败：{e}")))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(OptionalAppJson(T::default()));
        }
        let val = serde_json::from_slice::<T>(&bytes)
            .map_err(|e| ApiError::bad_request(format!("请求 JSON 格式或参数无效：{e}")))?;
        Ok(OptionalAppJson(val))
    }
}

/// 统一路径参数 Extractor：确保非法路径 ID 也返回 `400` JSON
pub struct AppPath<T>(pub T);

#[async_trait]
impl<S, T> FromRequestParts<S> for AppPath<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
    AxumPath<T>: FromRequestParts<S, Rejection = PathRejection>,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match AxumPath::<T>::from_request_parts(parts, state).await {
            Ok(AxumPath(val)) => Ok(AppPath(val)),
            Err(rejection) => Err(ApiError::bad_request(format!(
                "路径参数无效：{}",
                rejection.body_text()
            ))),
        }
    }
}

// ==================== Query & Auxiliary DTOs ====================

#[derive(Debug, Deserialize)]
struct AccountFilterQuery {
    account_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct AuditLogFilterQuery {
    category: Option<String>,
    level: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct ConversationQuery {
    account_id: Option<i64>,
    status: Option<String>,
    is_pinned: Option<bool>,
    is_starred: Option<bool>,
    needs_reply: Option<bool>,
    unread_only: Option<bool>,
    assigned_agent: Option<String>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct ClearUnreadReq {
    account_id: Option<i64>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct OrderQuery {
    account_id: Option<i64>,
    conversation_id: Option<i64>,
    buyer_name: Option<String>,
    status: Option<String>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RemindPayReq {
    custom_message: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct QuickReplyQuery {
    group_name: Option<String>,
    group: Option<String>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct AutoReplyRuleQuery {
    rule_type: Option<String>,
    enabled_only: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct BuyerListQuery {
    account_id: Option<i64>,
    blacklisted_only: Option<bool>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct PolishSingleQuery {
    force: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct PolishSingleReq {
    force: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct PolishLogQuery {
    account_id: Option<i64>,
    limit: Option<usize>,
}

#[derive(Debug, Serialize)]
struct BuyerDetailResp {
    #[serde(flatten)]
    profile: BuyerProfile,
    orders: Vec<Order>,
    conversations: Vec<Conversation>,
}

#[derive(Debug, Serialize)]
struct SendMessageResp {
    #[serde(flatten)]
    message: Message,
    bridge_dispatched: bool,
}

// ==================== CORS & Router ====================

fn is_local_loopback_origin(origin: &str) -> bool {
    let rest = match origin.strip_prefix("http://") {
        Some(r) => r,
        None => return false,
    };
    let host_port = rest.strip_suffix('/').unwrap_or(rest);
    if host_port == "127.0.0.1" || host_port == "localhost" {
        return true;
    }
    if let Some((host, port_str)) = host_port.rsplit_once(':') {
        if (host == "127.0.0.1" || host == "localhost")
            && port_str.parse::<u16>().map(|p| p > 0).unwrap_or(false)
        {
            return true;
        }
    }
    false
}

fn build_cors_layer(port: u16) -> CorsLayer {
    let mut allowed_exact: HashSet<String> = HashSet::new();
    allowed_exact.insert("http://127.0.0.1:8765".to_string());
    allowed_exact.insert("http://localhost:8765".to_string());
    if port > 0 {
        allowed_exact.insert(format!("http://127.0.0.1:{port}"));
        allowed_exact.insert(format!("http://localhost:{port}"));
    }
    if let Ok(raw) = std::env::var("XIANYU_CORS_ORIGINS") {
        for item in raw.split(',') {
            let trimmed = item.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                allowed_exact.insert(trimmed.to_string());
            }
        }
    }

    let allow_dynamic_loopback = port == 0;
    let allowed_exact = Arc::new(allowed_exact);

    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(
            move |origin: &HeaderValue, _req_parts| {
                let Ok(origin_str) = origin.to_str() else {
                    return false;
                };
                let normalized = origin_str.trim().trim_end_matches('/');
                if allowed_exact.contains(normalized) {
                    return true;
                }
                if allow_dynamic_loopback && is_local_loopback_origin(normalized) {
                    return true;
                }
                false
            },
        ))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            CONTENT_TYPE,
            AUTHORIZATION,
            HeaderName::from_static("x-api-key"),
        ])
}

pub fn build_router(state: Arc<AppState>) -> Router {
    build_router_with_port(state, 0)
}

pub fn build_router_with_port(state: Arc<AppState>, port: u16) -> Router {
    set_local_server_port(port);
    let _ = crate::erp::init_erp_tables(&state.db);
    let static_dir = ServeDir::new(&state.web_dir);

    Router::new()
        // Static / WS / Health / Stats / Analytics
        .route("/", get(serve_index))
        .route("/ws", get(ws_handler))
        .route("/api/health", get(health_check))
        .route("/api/stats", get(get_stats))
        .route("/api/analytics", get(get_analytics))
        // Accounts & Native Built-in Window & Listener
        .route("/api/accounts", get(list_accounts).post(create_account))
        .route(
            "/api/accounts/browser/start-all",
            post(start_all_browsers),
        )
        .route("/api/accounts/browser/stop-all", post(stop_all_browsers))
        .route(
            "/api/accounts/:id",
            patch(update_account).delete(delete_account),
        )
        .route(
            "/api/accounts/:id/browser/start",
            post(start_account_browser),
        )
        .route(
            "/api/accounts/:id/browser/stop",
            post(stop_account_browser),
        )
        .route(
            "/api/accounts/:id/window/open",
            post(start_account_browser),
        )
        .route(
            "/api/accounts/:id/window/close",
            post(stop_account_browser),
        )
        .route(
            "/api/accounts/:id/browser/sync-cookie",
            post(sync_account_browser_cookie),
        )
        .route(
            "/api/accounts/:id/listener/start",
            post(start_account_listener),
        )
        .route(
            "/api/accounts/:id/listener/stop",
            post(stop_account_listener),
        )
        // Real Goofish Bridge Sync & Clear Demo Data
        .route(
            "/api/accounts/:id/sync-products",
            post(sync_account_products),
        )
        .route("/api/accounts/:id/sync-chats", post(sync_account_chats))
        .route("/api/accounts/:id/sync-all", post(sync_account_all))
        .route("/api/data/clear-demo", post(clear_demo_data))
        // Products & Polish
        .route("/api/products", get(list_products).post(create_product))
        .route("/api/products/polish-all", post(polish_all_products))
        .route(
            "/api/products/:id",
            patch(update_product).delete(delete_product),
        )
        .route("/api/products/:id/polish", post(polish_single_product))
        // Marketing Center (1:1 XianGuanJia)
        .route(
            "/api/marketing/config",
            get(get_marketing_config).put(put_marketing_config),
        )
        .route("/api/marketing/stats", get(get_marketing_stats))
        .route(
            "/api/marketing/polish-logs",
            get(list_polish_logs).delete(clear_polish_logs),
        )
        .route("/api/marketing/batch-price", post(batch_adjust_prices))
        .route(
            "/api/marketing/remind-receipt",
            post(remind_receipt_marketing),
        )
        .route(
            "/api/marketing/request-flower",
            post(request_flower_marketing),
        )
        // Conversations & Messages (1:1 Enhanced)
        .route("/api/conversations", get(list_conversations))
        .route(
            "/api/conversations/clear-unread",
            post(clear_all_unread),
        )
        .route("/api/conversations/:id", patch(update_conversation))
        .route(
            "/api/conversations/:id/messages",
            get(list_messages).post(send_human_message),
        )
        .route(
            "/api/conversations/:id/messages/:msg_id/recall",
            post(recall_message),
        )
        .route(
            "/api/conversations/:id/redeliver",
            post(redeliver_conversation),
        )
        .route(
            "/api/conversations/:id/export",
            get(export_conversation),
        )
        // Orders Lifecycle (1:1 XianGuanJia)
        .route("/api/orders", get(list_orders).post(create_order))
        .route(
            "/api/orders/:id",
            get(get_order).patch(update_order).delete(delete_order),
        )
        .route(
            "/api/orders/:id/change-price",
            post(change_order_price),
        )
        .route("/api/orders/:id/ship", post(ship_order))
        .route("/api/orders/:id/remind-pay", post(remind_order_pay))
        .route(
            "/api/orders/:id/refund-action",
            post(handle_order_refund),
        )
        .route("/api/orders/:id/rate", post(rate_order))
        // Quick Replies
        .route(
            "/api/quick-replies",
            get(list_quick_replies).post(create_quick_reply),
        )
        .route(
            "/api/quick-replies/groups",
            get(list_quick_reply_groups),
        )
        .route(
            "/api/quick-replies/export",
            get(export_quick_replies),
        )
        .route(
            "/api/quick-replies/import",
            post(import_quick_replies),
        )
        .route(
            "/api/quick-replies/:id",
            patch(update_quick_reply).delete(delete_quick_reply),
        )
        .route(
            "/api/quick-replies/:id/use",
            post(use_quick_reply),
        )
        // Auto Reply Rules
        .route(
            "/api/auto-reply-rules",
            get(list_auto_reply_rules).post(create_auto_reply_rule),
        )
        .route(
            "/api/auto-reply-rules/:id",
            patch(update_auto_reply_rule).delete(delete_auto_reply_rule),
        )
        // Buyer Profiles & Blacklist
        .route("/api/buyers", get(list_buyers))
        .route(
            "/api/buyers/:account_id/:buyer_name",
            get(get_buyer_detail).put(put_buyer_profile),
        )
        // Client Settings & Native Window Control
        .route(
            "/api/client-settings",
            get(get_client_settings).put(put_client_settings),
        )
        .route(
            "/api/window/always-on-top",
            post(set_window_always_on_top),
        )
        .route("/api/window/mini-chat", post(open_mini_chat_window))
        // Simulate Incoming Pipeline & AI Config / Test
        .route("/api/simulate/incoming", post(simulate_incoming))
        .route("/api/ai/config", get(get_ai_config).put(put_ai_config))
        .route("/api/ai/test", post(test_ai))
        // Audit / Compliance / Backup / External v1 API
        .route(
            "/api/audit-logs",
            get(list_audit_logs).delete(clear_audit_logs),
        )
        .route(
            "/api/compliance/rules",
            get(get_compliance_rules).put(put_compliance_rules),
        )
        .route("/api/compliance/check", post(check_compliance))
        .route("/api/backup/export", get(export_backup))
        .route("/api/backup/import", post(import_backup))
        .route("/api/service-key", get(get_service_key))
        .route("/api/service-key/rotate", post(rotate_service_key))
        .route("/api/v1/ai/reply", post(external_ai_reply))
        .route("/api/v1/ai/action", post(external_ai_action))
        .merge(crate::erp::build_erp_router())
        .merge(crate::auto_publish::build_auto_publish_router())
        .fallback_service(static_dir)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(build_cors_layer(port))
        .with_state(state)
}

// ==================== Validation Helpers ====================

fn validate_account_fields(
    name: &str,
    remark: &str,
    slot_index: i32,
    proxy_url: &str,
    cookie: &str,
) -> ApiResult<()> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err(ApiError::bad_request("账号名称不能为空"));
    }
    if trimmed_name.chars().count() > 64 {
        return Err(ApiError::bad_request("账号名称不能超过 64 个字符"));
    }
    if remark.trim().chars().count() > 300 {
        return Err(ApiError::bad_request("账号备注不能超过 300 个字符"));
    }
    if !(1..=50).contains(&slot_index) {
        return Err(ApiError::bad_request("窗口编号 slot_index 必须在 1~50 之间"));
    }
    if let Err(err) = validate_proxy_url(proxy_url) {
        return Err(ApiError::bad_request(err));
    }
    if cookie.len() > 32 * 1024 {
        return Err(ApiError::bad_request("Cookie 内容过长"));
    }
    Ok(())
}

fn validate_product_fields(
    title: &str,
    price: f64,
    min_price: f64,
    stock: i32,
    status: &str,
) -> ApiResult<()> {
    let trimmed_title = title.trim();
    if trimmed_title.is_empty() {
        return Err(ApiError::bad_request("商品标题不能为空"));
    }
    if trimmed_title.chars().count() > 120 {
        return Err(ApiError::bad_request("商品标题不能超过 120 个字符"));
    }
    if !price.is_finite() || price < 0.0 {
        return Err(ApiError::bad_request(
            "商品标价 price 必须为大于等于 0 的有效数值",
        ));
    }
    if !min_price.is_finite() || min_price < 0.0 {
        return Err(ApiError::bad_request(
            "商品底价 min_price 必须为大于等于 0 的有效数值",
        ));
    }
    if min_price > price + 1e-6 {
        return Err(ApiError::bad_request("商品底价 min_price 不能高于标价 price"));
    }
    if stock < 0 {
        return Err(ApiError::bad_request("商品库存 stock 不能为负数"));
    }
    let st = status.trim();
    if !matches!(st, "active" | "paused") {
        return Err(ApiError::bad_request("商品状态 status 仅支持 active 或 paused"));
    }
    Ok(())
}

fn validate_http_url(raw: &str, field_label: &str) -> ApiResult<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request(format!("{field_label} 不能为空")));
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(ApiError::bad_request(format!(
            "{field_label} 不能包含空白或控制字符"
        )));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ApiError::bad_request(format!(
            "{field_label} 仅支持 http:// 或 https:// 协议"
        )));
    }
    let after_scheme = trimmed.split_once("://").map(|(_, r)| r).unwrap_or("");
    if after_scheme.is_empty() || after_scheme.starts_with('/') {
        return Err(ApiError::bad_request(format!(
            "{field_label} 缺少有效主机地址"
        )));
    }
    Ok(())
}

fn validate_ai_config(cfg: &AIConfig) -> ApiResult<()> {
    validate_http_url(&cfg.base_url, "AI 接口地址 base_url")?;
    if cfg.model.trim().is_empty() {
        return Err(ApiError::bad_request("模型名称 model 不能为空"));
    }
    if !cfg.min_delay_sec.is_finite() || cfg.min_delay_sec < 0.0 || cfg.min_delay_sec > 60.0 {
        return Err(ApiError::bad_request(
            "最小回复延迟 min_delay_sec 必须在 0~60 秒之间",
        ));
    }
    if !cfg.max_delay_sec.is_finite()
        || cfg.max_delay_sec < cfg.min_delay_sec
        || cfg.max_delay_sec > 60.0
    {
        return Err(ApiError::bad_request(
            "最大回复延迟 max_delay_sec 必须大于等于 min_delay_sec 且不超过 60 秒",
        ));
    }
    if !(3..=120).contains(&cfg.timeout_secs) {
        return Err(ApiError::bad_request(
            "大模型请求超时 timeout_secs 必须在 3~120 秒之间",
        ));
    }
    Ok(())
}

fn validate_message_text(text: &str, field_name: &str) -> ApiResult<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request(format!("{field_name} 不能为空")));
    }
    if trimmed.chars().count() > 4000 {
        return Err(ApiError::bad_request(format!(
            "{field_name} 不能超过 4000 个字符"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_price_value(price: f64, field_label: &str) -> ApiResult<()> {
    if !price.is_finite() || price < 0.0 || price > 10_000_000.0 {
        return Err(ApiError::bad_request(format!(
            "{field_label} 必须为 0 ~ 10000000 之间的有效数值"
        )));
    }
    Ok(())
}

fn validate_auto_reply_rule_fields(
    rule_type: &str,
    name: &str,
    match_mode: &str,
    keywords: &[String],
    reply_content: &str,
    active_hours: &str,
) -> ApiResult<()> {
    let rt = rule_type.trim();
    if !is_valid_rule_type(rt) {
        return Err(ApiError::bad_request(
            "规则类型 rule_type 仅支持 welcome / keyword / night_duty / timeout / post_order / after_sale",
        ));
    }
    if name.trim().is_empty() {
        return Err(ApiError::bad_request("规则名称 name 不能为空"));
    }
    if name.trim().chars().count() > 80 {
        return Err(ApiError::bad_request("规则名称不能超过 80 个字符"));
    }
    let mm = match_mode.trim();
    if !is_valid_match_mode(mm) {
        return Err(ApiError::bad_request(
            "匹配模式 match_mode 仅支持 contains / exact / regex",
        ));
    }
    if reply_content.trim().is_empty() {
        return Err(ApiError::bad_request("自动回复内容 reply_content 不能为空"));
    }
    if reply_content.trim().chars().count() > 2000 {
        return Err(ApiError::bad_request("自动回复内容不能超过 2000 个字符"));
    }
    if let Err(err) = validate_active_hours(active_hours) {
        return Err(ApiError::bad_request(err));
    }
    if matches!(rt, "keyword" | "after_sale") {
        let non_empty: Vec<&str> = keywords
            .iter()
            .map(|k| k.trim())
            .filter(|k| !k.is_empty())
            .collect();
        if non_empty.is_empty() {
            return Err(ApiError::bad_request(
                "关键词/售后规则必须至少配置 1 个触发关键词",
            ));
        }
        if non_empty.len() > 50 {
            return Err(ApiError::bad_request("单条规则最多配置 50 个关键词"));
        }
        if mm == "regex" {
            for kw in non_empty {
                if let Err(e) = Regex::new(kw) {
                    return Err(ApiError::bad_request(format!(
                        "正则表达式 '{kw}' 语法非法：{e}"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn is_masked_placeholder(val: &str) -> bool {
    let trimmed = val.trim();
    trimmed.is_empty() || trimmed.contains("***")
}

fn build_ai_message_meta(res: &AIReplyResult) -> String {
    json!({
        "error": res.error,
        "model_used": res.model_used,
        "prompt_tokens": res.prompt_tokens,
        "completion_tokens": res.completion_tokens,
        "compliance_filtered": res.compliance_filtered,
        "sensitive_hits": res.sensitive_hits,
        "delivery_skipped_reason": res.delivery_skipped_reason,
    })
    .to_string()
}

fn record_ai_audit_events(
    state: &AppState,
    account_id: i64,
    conv_id: i64,
    buyer_name: &str,
    res: &AIReplyResult,
) {
    if res.compliance_filtered {
        state.record_audit(
            "compliance",
            "warn",
            Some(account_id),
            &format!(
                "会话 #{conv_id}（{buyer_name}）AI 回复命中闲鱼防封敏感词并已过滤：[{}]",
                res.sensitive_hits.join(", ")
            ),
            Some(json!({
                "conversation_id": conv_id,
                "sensitive_hits": res.sensitive_hits,
                "engine_mode": res.engine_mode,
                "latency_ms": res.latency_ms,
            })),
        );
    }

    if let Some(ref reason) = res.delivery_skipped_reason {
        state.record_audit(
            "delivery",
            "info",
            Some(account_id),
            &format!("会话 #{conv_id}（{buyer_name}）{reason}"),
            Some(json!({
                "conversation_id": conv_id,
                "reason": reason,
            })),
        );
    }

    if let Some(ref err) = res.error {
        state.record_audit(
            "ai",
            "warn",
            Some(account_id),
            &format!("会话 #{conv_id} 大模型调用降级为规则引擎：{err}"),
            Some(json!({
                "conversation_id": conv_id,
                "latency_ms": res.latency_ms,
                "intent": res.intent,
            })),
        );
    } else {
        state.record_audit(
            "ai",
            "info",
            Some(account_id),
            &format!(
                "会话 #{conv_id}（{buyer_name}）生成 AI 回复（{}，意图：{}，耗时 {}ms）",
                res.engine_mode, res.intent, res.latency_ms
            ),
            Some(json!({
                "conversation_id": conv_id,
                "engine_mode": res.engine_mode,
                "intent": res.intent,
                "latency_ms": res.latency_ms,
                "total_tokens": res.total_tokens,
                "model_used": res.model_used,
            })),
        );
    }
}

/// 为订单操作解析或自动创建关联会话，并向该会话发送结构化订单系统卡片
fn push_order_card_to_conversation(
    state: &AppState,
    order: &Order,
    content: &str,
    intent: &str,
    card_meta: Value,
) -> ApiResult<(Option<Message>, Option<Conversation>)> {
    let conv_opt = match order.conversation_id {
        Some(cid) => match state.db.get_conversation(cid)? {
            Some(c) => Some(c),
            None => Some(state.db.find_or_create_conversation(
                order.account_id,
                &order.buyer_name,
                order.product_id,
            )?),
        },
        None => Some(state.db.find_or_create_conversation(
            order.account_id,
            &order.buyer_name,
            order.product_id,
        )?),
    };

    let Some(conv) = conv_opt else {
        return Ok((None, None));
    };

    // 若订单尚未绑定 conversation_id，自动补齐关联
    if order.conversation_id != Some(conv.id) {
        let _ = state.db.update_order(
            order.id,
            &UpdateOrderReq {
                conversation_id: Some(conv.id),
                ..Default::default()
            },
        );
    }

    let meta_str = card_meta.to_string();
    let msg = state.db.add_message_full(
        conv.id,
        "system",
        "order_card",
        content,
        intent,
        "order_action",
        false,
        None,
        None,
        Some(&meta_str),
    )?;
    state.broadcast(
        "message_created",
        json!({ "conversation_id": conv.id, "message": &msg }),
    );
    let latest_conv = state.db.get_conversation(conv.id)?.unwrap_or(conv);
    state.broadcast(
        "conversation_updated",
        json!({ "conversation": &latest_conv }),
    );

    Ok((Some(msg), Some(latest_conv)))
}

// ==================== Static / WS / Health / Stats / Analytics ====================

async fn serve_index(State(state): State<Arc<AppState>>) -> Response {
    let index_path = state.web_dir.join("index.html");
    match tokio::fs::read_to_string(&index_path).await {
        Ok(html) => Html(html).into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            Html("<h1>index.html not found</h1>".to_string()),
        )
            .into_response(),
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.ws_tx.subscribe();

    let connected = WsEvent {
        event: "connected".to_string(),
        data: json!({ "engine": "rust-axum", "version": "3.0.0" }),
    };
    if let Ok(text) = serde_json::to_string(&connected) {
        let _ = sender.send(WsMessage::Text(text)).await;
    }

    loop {
        tokio::select! {
            broadcast_res = rx.recv() => {
                match broadcast_res {
                    Ok(msg) => {
                        if sender.send(WsMessage::Text(msg)).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(WsMessage::Ping(payload))) => {
                        if sender.send(WsMessage::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Text(txt))) if txt.trim().eq_ignore_ascii_case("ping") => {
                        if sender.send(WsMessage::Text("pong".to_string())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
}

async fn health_check() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "engine": "rust-axum",
        "version": "3.0.0"
    }))
}

async fn get_stats(State(state): State<Arc<AppState>>) -> ApiResult<Json<DashboardStats>> {
    let db_stats = state.db.get_db_stats()?;
    Ok(Json(DashboardStats {
        total_accounts: db_stats.total_accounts,
        ai_enabled_accounts: db_stats.ai_enabled_accounts,
        running_browsers: state.browser.count_running(),
        running_listeners: state.listener.count_running(),
        total_conversations: db_stats.total_conversations,
        unread_messages: db_stats.unread_messages,
        total_messages: db_stats.total_messages,
        ai_replies: db_stats.ai_replies,
    }))
}

async fn get_analytics(State(state): State<Arc<AppState>>) -> ApiResult<Json<AnalyticsReport>> {
    let report = state.db.get_analytics()?;
    Ok(Json(report))
}

// ==================== Accounts Handlers ====================

async fn list_accounts(State(state): State<Arc<AppState>>) -> ApiResult<Json<Vec<AccountView>>> {
    let rows = state.db.list_accounts()?;
    let views = rows
        .into_iter()
        .map(|row| state.to_account_view(row))
        .collect();
    Ok(Json(views))
}

async fn create_account(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<CreateAccountReq>,
) -> ApiResult<(StatusCode, Json<AccountView>)> {
    let slot_check = req.slot_index.unwrap_or(1);
    validate_account_fields(
        &req.name,
        req.remark.as_deref().unwrap_or(""),
        slot_check,
        req.proxy_url.as_deref().unwrap_or(""),
        req.cookie.as_deref().unwrap_or(""),
    )?;

    let row = state.db.create_account(&req)?;
    let view = state.to_account_view(row);
    state.record_audit(
        "account",
        "info",
        Some(view.id),
        &format!("新增闲鱼账号「{}」（槽位 #{}）", view.name, view.slot_index),
        None,
    );
    state.broadcast("account_updated", json!({ "account": &view }));
    Ok((StatusCode::CREATED, Json(view)))
}

async fn update_account(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(mut req): AppJson<UpdateAccountReq>,
) -> ApiResult<Json<AccountView>> {
    let existing = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    if let Some(ref new_name) = req.name {
        if new_name.trim().is_empty() {
            return Err(ApiError::bad_request("账号名称不能为空"));
        }
    }

    // 若前端提交了未修改的脱敏代理值（含 `***@`），保留原代理账密
    if let Some(ref p) = req.proxy_url {
        if p.contains("***@") {
            req.proxy_url = None;
        }
    }

    let eff_name = req.name.as_deref().unwrap_or(&existing.name);
    let eff_remark = req.remark.as_deref().unwrap_or(&existing.remark);
    let eff_slot = req.slot_index.unwrap_or(existing.slot_index);
    let eff_proxy = req.proxy_url.as_deref().unwrap_or(&existing.proxy_url);
    let eff_cookie = req.cookie.as_deref().unwrap_or(&existing.cookie);
    validate_account_fields(eff_name, eff_remark, eff_slot, eff_proxy, eff_cookie)?;

    let cookie_changed = req
        .cookie
        .as_deref()
        .map(|c| c.trim() != existing.cookie.trim())
        .unwrap_or(false);

    let row = state
        .db
        .update_account(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    // 更新 Cookie 后若监听正在运行则热重载
    if cookie_changed {
        if let Some(reloaded) = state.listener.reload_if_running(&row) {
            state.record_audit(
                "listener",
                "info",
                Some(id),
                &format!(
                    "账号「{}」Cookie 更新后已热重载监听（模式：{}）",
                    row.name, reloaded.mode
                ),
                None,
            );
        }
    }

    let view = state.to_account_view(row);
    state.broadcast("account_updated", json!({ "account": &view }));
    Ok(Json(view))
}

async fn delete_account(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let _ = state.browser.stop_account(id);
    let _ = state.listener.stop_listener(id);
    let deleted = state.db.delete_account(id)?;
    if !deleted {
        return Err(ApiError::not_found(format!("账号 {id} 不存在")));
    }
    state.record_audit("account", "warn", Some(id), &format!("删除账号 #{id}"), None);
    state.broadcast("account_updated", json!({ "deleted_id": id }));
    state.sync_window_unread_title();
    Ok(Json(json!({ "deleted": true, "id": id })))
}

async fn start_account_browser(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<OpenAccountWindowReq>,
) -> ApiResult<Json<BrowserStatus>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    if let Some(ref raw_url) = req.url {
        if !raw_url.trim().is_empty() {
            validate_http_url(raw_url, "内置窗口地址 url")?;
        }
    }

    let status = state.browser.launch_account_window(
        account.id,
        &account.name,
        account.slot_index,
        &account.proxy_url,
        req.url.as_deref(),
    );
    state.record_audit(
        "browser",
        if status.running { "info" } else { "warn" },
        Some(id),
        &format!("账号「{}」打开内置原生小窗：{}", account.name, status.message),
        Some(json!({
            "window_mode": status.window_mode,
            "data_store_hex": status.data_store_hex,
            "active_url": status.active_url,
        })),
    );
    state.broadcast(
        "account_updated",
        json!({ "account_id": id, "browser_status": &status }),
    );
    Ok(Json(status))
}

async fn stop_account_browser(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<BrowserStatus>> {
    if state.db.get_account(id)?.is_none() {
        return Err(ApiError::not_found(format!("账号 {id} 不存在")));
    }
    let status = state.browser.stop_account(id);
    state.record_audit(
        "browser",
        "info",
        Some(id),
        &format!("账号 #{id} 关闭内置原生小窗：{}", status.message),
        Some(json!({
            "window_mode": status.window_mode,
            "data_store_hex": status.data_store_hex,
        })),
    );
    state.broadcast(
        "account_updated",
        json!({ "account_id": id, "browser_status": &status }),
    );
    Ok(Json(status))
}

async fn sync_account_browser_cookie(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<CdpSyncResult>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    match state.browser.sync_window_cookie(id).await {
        Ok((cookie_header, cookie_count, cookie_login_detected, active_url)) => {
            let bridge_online =
                state.listener.is_bridge_live(id) || state.browser.get_status(id).bridge_connected;
            let login_detected = cookie_login_detected || bridge_online;
            let mut msg = if bridge_online {
                format!(
                    "内置小窗实时桥接在线（已登录），已同步 {cookie_count} 项可见 Cookie（HttpOnly 凭据由原生沙箱自动携带）"
                )
            } else if cookie_count == 0 {
                "未从内置小窗中读取到 goofish.com/taobao.com Cookie，请先在内置窗口完成闲鱼扫码登录"
                    .to_string()
            } else if login_detected {
                format!("成功从内置小窗同步 {cookie_count} 项 Cookie，已检测到闲鱼完整登录态")
            } else {
                format!(
                    "已从内置小窗读取 {cookie_count} 项 Cookie，但尚未检测到完整登录态（缺少 unb/cookie2/_tb_token_），请确认已在窗口中登录闲鱼"
                )
            };

            if cookie_count > 0 && !cookie_header.is_empty() {
                if let Some(updated) = state.db.update_account(
                    id,
                    &UpdateAccountReq {
                        cookie: Some(cookie_header),
                        ..Default::default()
                    },
                )? {
                    if let Some(reloaded) = state.listener.reload_if_running(&updated) {
                        msg.push_str(&format!("；监听通道已自动刷新（{}）", reloaded.mode));
                    }
                    let view = state.to_account_view(updated);
                    state.broadcast("account_updated", json!({ "account": &view }));
                }
            }

            state.record_audit(
                "browser",
                if login_detected { "info" } else { "warn" },
                Some(id),
                &format!("账号「{}」内置小窗登录态同步：{}", account.name, msg),
                Some(json!({
                    "cookie_count": cookie_count,
                    "login_detected": login_detected,
                    "active_url": active_url,
                })),
            );

            Ok(Json(CdpSyncResult {
                account_id: id,
                ok: cookie_count > 0,
                login_detected,
                cookie_count,
                active_url,
                message: msg,
            }))
        }
        Err(err_msg) => {
            state.record_audit(
                "browser",
                "warn",
                Some(id),
                &format!("账号「{}」内置小窗登录态同步未完成：{}", account.name, err_msg),
                None,
            );
            Ok(Json(CdpSyncResult {
                account_id: id,
                ok: false,
                login_detected: false,
                cookie_count: 0,
                active_url: None,
                message: err_msg,
            }))
        }
    }
}

async fn start_all_browsers(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Vec<BrowserStatus>>> {
    let accounts = state.db.list_accounts()?;
    let batch: Vec<(i64, String, i32, String)> = accounts
        .into_iter()
        .map(|a| (a.id, a.name, a.slot_index, a.proxy_url))
        .collect();
    let statuses = state.browser.launch_batch_named(&batch);
    state.record_audit(
        "browser",
        "info",
        None,
        &format!("一键打开全部账号内置原生小窗（共 {} 个）", statuses.len()),
        None,
    );
    state.broadcast("account_updated", json!({ "action": "browser_start_all" }));
    Ok(Json(statuses))
}

async fn stop_all_browsers(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Vec<BrowserStatus>>> {
    let statuses = state.browser.stop_all();
    state.record_audit(
        "browser",
        "info",
        None,
        &format!("一键关闭全部内置原生小窗（共 {} 个）", statuses.len()),
        None,
    );
    state.broadcast("account_updated", json!({ "action": "browser_stop_all" }));
    Ok(Json(statuses))
}

async fn start_account_listener(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<ListenerStatus>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;
    let status = state.listener.start_listener(&account);
    state.record_audit(
        "listener",
        if status.mode == "cookie_incomplete" {
            "warn"
        } else {
            "info"
        },
        Some(id),
        &format!(
            "账号「{}」启动监听（{}）：{}",
            account.name, status.mode, status.message
        ),
        None,
    );
    state.broadcast(
        "account_updated",
        json!({ "account_id": id, "listener_status": &status }),
    );
    Ok(Json(status))
}

async fn stop_account_listener(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<ListenerStatus>> {
    if state.db.get_account(id)?.is_none() {
        return Err(ApiError::not_found(format!("账号 {id} 不存在")));
    }
    let status = state.listener.stop_listener(id);
    state.broadcast(
        "account_updated",
        json!({ "account_id": id, "listener_status": &status }),
    );
    Ok(Json(status))
}

// ==================== Products Handlers ====================

async fn list_products(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AccountFilterQuery>,
) -> ApiResult<Json<Vec<Product>>> {
    let items = state.db.list_products(q.account_id)?;
    Ok(Json(items))
}

async fn create_product(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<CreateProductReq>,
) -> ApiResult<(StatusCode, Json<Product>)> {
    let eff_min_price = req.min_price.unwrap_or(req.price);
    let eff_stock = req.stock.unwrap_or(99);
    let eff_status = req
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("active");
    validate_product_fields(&req.title, req.price, eff_min_price, eff_stock, eff_status)?;
    if let Some(coin) = req.xianyu_coin_discount {
        if !(0..=30).contains(&coin) {
            return Err(ApiError::bad_request(
                "闲鱼币抵扣比例 xianyu_coin_discount 必须在 0~30 之间",
            ));
        }
    }

    if state.db.get_account(req.account_id)?.is_none() {
        return Err(ApiError::not_found(format!(
            "绑定账号 {} 不存在",
            req.account_id
        )));
    }
    let product = state.db.create_product(&req)?;
    state.broadcast("product_updated", json!({ "product": &product }));
    Ok((StatusCode::CREATED, Json(product)))
}

async fn update_product(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<UpdateProductReq>,
) -> ApiResult<Json<Product>> {
    let existing = state
        .db
        .get_product(id)?
        .ok_or_else(|| ApiError::not_found(format!("商品 {id} 不存在")))?;

    if let Some(new_acc_id) = req.account_id {
        if state.db.get_account(new_acc_id)?.is_none() {
            return Err(ApiError::not_found(format!(
                "绑定账号 {new_acc_id} 不存在"
            )));
        }
    }

    if let Some(ref t) = req.title {
        if t.trim().is_empty() {
            return Err(ApiError::bad_request("商品标题不能为空"));
        }
    }
    if let Some(coin) = req.xianyu_coin_discount {
        if !(0..=30).contains(&coin) {
            return Err(ApiError::bad_request(
                "闲鱼币抵扣比例 xianyu_coin_discount 必须在 0~30 之间",
            ));
        }
    }

    let eff_title = req.title.as_deref().unwrap_or(&existing.title);
    let eff_price = req.price.unwrap_or(existing.price);
    let eff_min_price = req.min_price.unwrap_or(existing.min_price);
    let eff_stock = req.stock.unwrap_or(existing.stock);
    let eff_status = req.status.as_deref().unwrap_or(&existing.status);
    validate_product_fields(eff_title, eff_price, eff_min_price, eff_stock, eff_status)?;

    let product = state
        .db
        .update_product(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("商品 {id} 不存在")))?;
    state.broadcast("product_updated", json!({ "product": &product }));
    Ok(Json(product))
}

async fn delete_product(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let deleted = state.db.delete_product(id)?;
    if !deleted {
        return Err(ApiError::not_found(format!("商品 {id} 不存在")));
    }
    state.broadcast("product_updated", json!({ "deleted_id": id }));
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// ==================== Product Polish & Marketing Center Handlers ====================

fn validate_marketing_config(cfg: &MarketingConfig) -> ApiResult<()> {
    if !is_valid_hhmm(&cfg.polish_time) {
        return Err(ApiError::bad_request(
            "定时擦亮时间 polish_time 格式必须为 HH:MM（00:00 ~ 23:59）",
        ));
    }
    if !(1..=168).contains(&cfg.polish_interval_hours) {
        return Err(ApiError::bad_request(
            "最小擦亮间隔 polish_interval_hours 必须在 1~168 小时之间",
        ));
    }
    if cfg.polish_random_delay_sec > 300 {
        return Err(ApiError::bad_request(
            "防风控随机延迟 polish_random_delay_sec 不能超过 300 秒",
        ));
    }
    if !(1..=500).contains(&cfg.polish_daily_limit) {
        return Err(ApiError::bad_request(
            "单店每日擦亮上限 polish_daily_limit 必须在 1~500 之间",
        ));
    }
    if !(1..=30).contains(&cfg.remind_receipt_days) {
        return Err(ApiError::bad_request(
            "发货后提醒收货天数 remind_receipt_days 必须在 1~30 之间",
        ));
    }
    if !(0..=30).contains(&cfg.default_coin_discount) {
        return Err(ApiError::bad_request(
            "默认闲鱼币抵扣比例 default_coin_discount 必须在 0~30 之间",
        ));
    }
    if cfg.remind_receipt_template.chars().count() > 1000 {
        return Err(ApiError::bad_request("提醒收货话术模板不能超过 1000 字符"));
    }
    if cfg.request_flower_template.chars().count() > 1000 {
        return Err(ApiError::bad_request("求小红花话术模板不能超过 1000 字符"));
    }
    Ok(())
}

fn render_order_marketing_template(template: &str, order: &Order) -> String {
    template
        .replace("{buyer_name}", &order.buyer_name)
        .replace("{product_title}", &order.product_title)
        .replace("{order_no}", &order.order_no)
        .replace("{final_price}", &format!("{:.2}", order.final_price))
}

async fn polish_single_product(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    Query(q): Query<PolishSingleQuery>,
    OptionalAppJson(req): OptionalAppJson<PolishSingleReq>,
) -> ApiResult<Json<PolishLog>> {
    if state.db.get_product(id)?.is_none() {
        return Err(ApiError::not_found(format!("商品 {id} 不存在")));
    }

    let force = req.force.or(q.force).unwrap_or(false);
    let cfg = state.db.get_marketing_config()?;
    let log = match state
        .db
        .polish_product(id, "manual", force, cfg.polish_interval_hours)
    {
        Ok(l) => l,
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            return Err(ApiError::not_found(format!("商品 {id} 不存在")));
        }
        Err(e) => return Err(ApiError::from(e)),
    };

    let updated_product = state.db.get_product(id)?;
    let mut real_polish_dispatched = false;
    if log.status == "success" {
        if let Some(ref prod) = updated_product {
            if let Some(ext_id) = prod
                .external_item_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if state.is_account_bridge_online(prod.account_id) || is_native_gui_attached() {
                    real_polish_dispatched =
                        dispatch_window_command(WindowCommand::PolishRealProduct {
                            account_id: prod.account_id,
                            product_id: prod.id,
                            external_item_id: ext_id.to_string(),
                        });
                }
            }
        }
    }
    state.record_audit(
        "marketing",
        if log.status == "success" { "info" } else { "warn" },
        Some(log.account_id),
        &format!(
            "单品擦亮「{}」（#{}）：[{}] {}{}",
            log.product_title,
            log.product_id,
            log.status,
            log.message,
            if real_polish_dispatched {
                "（已下发内置小窗真实擦亮）"
            } else {
                ""
            }
        ),
        Some(json!({
            "product_id": log.product_id,
            "force": force,
            "status": log.status,
            "bridge_dispatched": real_polish_dispatched,
        })),
    );
    state.broadcast(
        "product_updated",
        json!({ "product_id": id, "product": updated_product }),
    );
    state.broadcast(
        "marketing_updated",
        json!({ "action": "polish_single", "log": &log }),
    );
    Ok(Json(log))
}

async fn polish_all_products(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<PolishAllReq>,
) -> ApiResult<Json<PolishBatchResult>> {
    if let Some(aid) = req.account_id {
        if state.db.get_account(aid)?.is_none() {
            return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
        }
    }

    let force = req.force.unwrap_or(false);
    let cfg = state.db.get_marketing_config()?;
    let result = state.db.polish_products_batch(
        req.account_id,
        "batch",
        force,
        cfg.polish_interval_hours,
        cfg.polish_daily_limit,
    )?;

    let mut real_polish_dispatched_count = 0usize;
    for log in &result.logs {
        if log.status == "success" {
            if let Ok(Some(prod)) = state.db.get_product(log.product_id) {
                if let Some(ext_id) = prod
                    .external_item_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if (state.is_account_bridge_online(prod.account_id) || is_native_gui_attached())
                        && dispatch_window_command(WindowCommand::PolishRealProduct {
                            account_id: prod.account_id,
                            product_id: prod.id,
                            external_item_id: ext_id.to_string(),
                        })
                    {
                        real_polish_dispatched_count += 1;
                    }
                }
            }
        }
    }

    state.record_audit(
        "marketing",
        "info",
        req.account_id,
        &format!(
            "一键批量擦亮（force={force}）：{}{}",
            result.message,
            if real_polish_dispatched_count > 0 {
                format!("（已下发 {real_polish_dispatched_count} 件至内置小窗真实擦亮）")
            } else {
                String::new()
            }
        ),
        Some(json!({
            "account_id": req.account_id,
            "force": force,
            "polished_count": result.polished_count,
            "skipped_count": result.skipped_count,
            "bridge_dispatched_count": real_polish_dispatched_count,
        })),
    );
    state.broadcast(
        "product_updated",
        json!({
            "action": "polish_all",
            "account_id": req.account_id,
            "polished_count": result.polished_count,
        }),
    );
    state.broadcast(
        "marketing_updated",
        json!({
            "action": "polish_all",
            "account_id": req.account_id,
            "polished_count": result.polished_count,
            "skipped_count": result.skipped_count,
        }),
    );
    Ok(Json(result))
}

async fn get_marketing_config(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<MarketingConfig>> {
    let cfg = state.db.get_marketing_config()?;
    Ok(Json(cfg))
}

async fn put_marketing_config(
    State(state): State<Arc<AppState>>,
    AppJson(mut cfg): AppJson<MarketingConfig>,
) -> ApiResult<Json<MarketingConfig>> {
    cfg.polish_time = cfg.polish_time.trim().to_string();
    cfg.remind_receipt_template = cfg.remind_receipt_template.trim().to_string();
    cfg.request_flower_template = cfg.request_flower_template.trim().to_string();
    if cfg.remind_receipt_template.is_empty() {
        cfg.remind_receipt_template = MarketingConfig::default().remind_receipt_template;
    }
    if cfg.request_flower_template.is_empty() {
        cfg.request_flower_template = MarketingConfig::default().request_flower_template;
    }

    validate_marketing_config(&cfg)?;

    let prev = state.db.get_marketing_config()?;
    if cfg.last_auto_polish_at.is_none() {
        cfg.last_auto_polish_at = prev.last_auto_polish_at;
    }

    let saved = state.db.save_marketing_config(&cfg)?;
    state.record_audit(
        "marketing",
        "info",
        None,
        &format!(
            "更新营销中心配置（自动擦亮：{}，时间：{}，间隔：{}h，每日上限：{}，默认闲鱼币：{}%）",
            saved.auto_polish_enabled,
            saved.polish_time,
            saved.polish_interval_hours,
            saved.polish_daily_limit,
            saved.default_coin_discount
        ),
        None,
    );
    state.broadcast(
        "marketing_updated",
        json!({ "action": "config_updated", "config": &saved }),
    );
    Ok(Json(saved))
}

async fn get_marketing_stats(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<MarketingStats>> {
    let stats = state.db.get_marketing_stats()?;
    Ok(Json(stats))
}

async fn list_polish_logs(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PolishLogQuery>,
) -> ApiResult<Json<Vec<PolishLog>>> {
    let limit = q.limit.unwrap_or(100);
    let logs = state.db.list_polish_logs(q.account_id, limit)?;
    Ok(Json(logs))
}

async fn clear_polish_logs(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    let cleared = state.db.clear_polish_logs()?;
    state.record_audit(
        "marketing",
        "warn",
        None,
        &format!("已清空商品擦亮执行日志（共 {cleared} 条）"),
        None,
    );
    state.broadcast(
        "marketing_updated",
        json!({ "action": "polish_logs_cleared", "cleared": cleared }),
    );
    Ok(Json(json!({ "ok": true, "cleared": cleared })))
}

async fn batch_adjust_prices(
    State(state): State<Arc<AppState>>,
    AppJson(mut req): AppJson<BatchPriceReq>,
) -> ApiResult<Json<BatchPriceResult>> {
    req.mode = req.mode.trim().to_string();
    if !is_valid_batch_price_mode(&req.mode) {
        return Err(ApiError::bad_request(
            "调价模式 mode 仅支持 percent / fixed_delta / set_coin_discount",
        ));
    }
    if !req.value.is_finite() {
        return Err(ApiError::bad_request("调价参数 value 必须为有效数值"));
    }
    match req.mode.as_str() {
        "percent" => {
            if !(-90.0..=500.0).contains(&req.value) {
                return Err(ApiError::bad_request(
                    "百分比调价幅度必须在 -90% ~ +500% 之间",
                ));
            }
        }
        "fixed_delta" => {
            if !(-1_000_000.0..=1_000_000.0).contains(&req.value) {
                return Err(ApiError::bad_request(
                    "固定金额调价幅度必须在 -1000000 ~ +1000000 之间",
                ));
            }
        }
        "set_coin_discount" => {
            if !(0.0..=30.0).contains(&req.value) {
                return Err(ApiError::bad_request(
                    "闲鱼币抵扣比例必须在 0 ~ 30 之间",
                ));
            }
        }
        _ => unreachable!(),
    }

    if let Some(aid) = req.account_id {
        if state.db.get_account(aid)?.is_none() {
            return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
        }
    }
    if let Some(ref ids) = req.product_ids {
        if ids.is_empty() {
            return Err(ApiError::bad_request("指定的商品列表 product_ids 不能为空"));
        }
    }

    let result = state.db.batch_adjust_prices(&req)?;
    state.record_audit(
        "marketing",
        "info",
        req.account_id,
        &format!(
            "批量调价/闲鱼币操作（mode={}, value={}）：已更新 {} 件商品",
            req.mode, req.value, result.updated_count
        ),
        Some(json!({
            "account_id": req.account_id,
            "mode": req.mode,
            "value": req.value,
            "updated_count": result.updated_count,
        })),
    );
    state.broadcast(
        "product_updated",
        json!({
            "action": "batch_price",
            "mode": req.mode,
            "updated_count": result.updated_count,
        }),
    );
    state.broadcast(
        "marketing_updated",
        json!({
            "action": "batch_price",
            "mode": req.mode,
            "updated_count": result.updated_count,
        }),
    );
    Ok(Json(result))
}

async fn remind_receipt_marketing(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<OrderMarketingActionReq>,
) -> ApiResult<Json<Value>> {
    let orders: Vec<Order> = if let Some(oid) = req.order_id {
        let order = state
            .db
            .get_order(oid)?
            .ok_or_else(|| ApiError::not_found(format!("订单 {oid} 不存在")))?;
        if order.status != "shipped" {
            return Err(ApiError::bad_request(
                "仅已发货（shipped）状态的订单可发送提醒确认收货",
            ));
        }
        vec![order]
    } else {
        if let Some(aid) = req.account_id {
            if state.db.get_account(aid)?.is_none() {
                return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
            }
        }
        state.db.list_orders_for_receipt_remind(req.account_id)?
    };

    let cfg = state.db.get_marketing_config()?;
    let template = req
        .custom_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.remind_receipt_template);
    if template.chars().count() > 1000 {
        return Err(ApiError::bad_request("自定义提醒话术不能超过 1000 字符"));
    }

    let mut order_ids = Vec::with_capacity(orders.len());
    for order in &orders {
        let body = render_order_marketing_template(template, order);
        let card_content = format!("【提醒确认收货】{body}");
        let _ = push_order_card_to_conversation(
            &state,
            order,
            &card_content,
            "marketing_remind_receipt",
            json!({
                "action": "remind_receipt",
                "order_id": order.id,
                "order_no": order.order_no,
                "product_title": order.product_title,
                "final_price": order.final_price,
                "status": order.status,
            }),
        )?;
        order_ids.push(order.id);
    }

    let sent_count = order_ids.len();
    let msg = if sent_count == 0 {
        "当前没有待确认收货的已发货订单".to_string()
    } else {
        format!("已向 {sent_count} 笔已发货订单的买家发送「提醒确认收货」卡片")
    };

    state.record_audit(
        "marketing",
        "info",
        req.account_id.or_else(|| orders.first().map(|o| o.account_id)),
        &msg,
        Some(json!({ "sent_count": sent_count, "order_ids": &order_ids })),
    );
    state.broadcast(
        "marketing_updated",
        json!({
            "action": "remind_receipt",
            "sent_count": sent_count,
            "order_ids": &order_ids,
        }),
    );

    Ok(Json(json!({
        "ok": true,
        "sent_count": sent_count,
        "order_ids": order_ids,
        "message": msg,
    })))
}

async fn request_flower_marketing(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<OrderMarketingActionReq>,
) -> ApiResult<Json<Value>> {
    let orders: Vec<Order> = if let Some(oid) = req.order_id {
        let order = state
            .db
            .get_order(oid)?
            .ok_or_else(|| ApiError::not_found(format!("订单 {oid} 不存在")))?;
        if !matches!(order.status.as_str(), "shipped" | "completed") {
            return Err(ApiError::bad_request(
                "仅已发货或已完成状态的订单可发送求小红花/好评提醒",
            ));
        }
        vec![order]
    } else {
        if let Some(aid) = req.account_id {
            if state.db.get_account(aid)?.is_none() {
                return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
            }
        }
        state.db.list_orders_for_flower_request(req.account_id)?
    };

    let cfg = state.db.get_marketing_config()?;
    let template = req
        .custom_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.request_flower_template);
    if template.chars().count() > 1000 {
        return Err(ApiError::bad_request("自定义求好评话术不能超过 1000 字符"));
    }

    let mut order_ids = Vec::with_capacity(orders.len());
    for order in &orders {
        let body = render_order_marketing_template(template, order);
        let card_content = format!("【求小红花好评】{body}");
        let _ = push_order_card_to_conversation(
            &state,
            order,
            &card_content,
            "marketing_request_flower",
            json!({
                "action": "request_flower",
                "order_id": order.id,
                "order_no": order.order_no,
                "product_title": order.product_title,
                "final_price": order.final_price,
                "status": order.status,
            }),
        )?;
        order_ids.push(order.id);
    }

    let sent_count = order_ids.len();
    let msg = if sent_count == 0 {
        "当前没有待求小红花/好评的订单".to_string()
    } else {
        format!("已向 {sent_count} 笔订单的买家发送「求小红花 / 好评提醒」话术")
    };

    state.record_audit(
        "marketing",
        "info",
        req.account_id.or_else(|| orders.first().map(|o| o.account_id)),
        &msg,
        Some(json!({ "sent_count": sent_count, "order_ids": &order_ids })),
    );
    state.broadcast(
        "marketing_updated",
        json!({
            "action": "request_flower",
            "sent_count": sent_count,
            "order_ids": &order_ids,
        }),
    );

    Ok(Json(json!({
        "ok": true,
        "sent_count": sent_count,
        "order_ids": order_ids,
        "message": msg,
    })))
}

// ==================== Conversations & Messages Handlers (1:1 Enhanced) ====================

async fn list_conversations(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ConversationQuery>,
) -> ApiResult<Json<Vec<Conversation>>> {
    let filter = ConversationFilter {
        account_id: q.account_id,
        status: q.status,
        is_pinned: q.is_pinned,
        is_starred: q.is_starred,
        needs_reply: q.needs_reply,
        unread_only: q.unread_only,
        assigned_agent: q.assigned_agent,
        keyword: q.keyword,
    };
    let items = state.db.list_conversations_filtered(&filter)?;
    Ok(Json(items))
}

async fn clear_all_unread(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<ClearUnreadReq>,
) -> ApiResult<Json<Value>> {
    let cleared = state.db.clear_all_unread(req.account_id)?;
    state.broadcast(
        "conversations_unread_cleared",
        json!({ "account_id": req.account_id, "cleared": cleared }),
    );
    state.sync_window_unread_title();
    Ok(Json(json!({ "ok": true, "cleared": cleared })))
}

async fn update_conversation(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<UpdateConversationReq>,
) -> ApiResult<Json<Conversation>> {
    if let Some(ref st) = req.status {
        let trimmed = st.trim();
        if !matches!(trimmed, "open" | "handoff" | "resolved" | "closed") {
            return Err(ApiError::bad_request(
                "会话状态 status 仅支持 open / handoff / resolved / closed",
            ));
        }
    }
    if let Some(unread) = req.unread_count {
        if unread < 0 {
            return Err(ApiError::bad_request("未读数 unread_count 不能为负数"));
        }
    }
    if let Some(ref agent) = req.assigned_agent {
        if agent.trim().chars().count() > 64 {
            return Err(ApiError::bad_request("客服坐席名称不能超过 64 个字符"));
        }
    }

    let prev = state
        .db
        .get_conversation(id)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {id} 不存在")))?;

    let conv = state
        .db
        .update_conversation(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {id} 不存在")))?;

    if let Some(ref agent) = req.assigned_agent {
        let trimmed = agent.trim();
        if trimmed != prev.assigned_agent {
            state.record_audit(
                "handoff",
                "info",
                Some(conv.account_id),
                &format!(
                    "会话 #{id}（{}）已转接至客服「{}」",
                    conv.buyer_name,
                    if trimmed.is_empty() { "未分配" } else { trimmed }
                ),
                Some(json!({ "conversation_id": id, "assigned_agent": trimmed })),
            );
        }
    }

    state.broadcast("conversation_updated", json!({ "conversation": &conv }));
    if req.unread_count.is_some() {
        state.sync_window_unread_title();
    }
    Ok(Json(conv))
}

async fn list_messages(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Vec<Message>>> {
    if state.db.get_conversation(id)?.is_none() {
        return Err(ApiError::not_found(format!("会话 {id} 不存在")));
    }
    let msgs = state.db.list_messages(id)?;
    Ok(Json(msgs))
}

async fn send_human_message(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<SendHumanMessageReq>,
) -> ApiResult<Json<SendMessageResp>> {
    let existing_conv = state
        .db
        .get_conversation(id)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {id} 不存在")))?;

    let msg_type = req
        .msg_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("text");
    if !is_valid_msg_type(msg_type) || msg_type == "recalled" {
        return Err(ApiError::bad_request(
            "消息类型 msg_type 仅支持 text / image / product_card / order_card / system",
        ));
    }

    let content = if msg_type == "image" {
        let trimmed = req.content.trim();
        if trimmed.is_empty() {
            return Err(ApiError::bad_request("图片消息内容（URL 或 DataURL）不能为空"));
        }
        if trimmed.len() > MAX_IMAGE_DATA_BYTES {
            return Err(ApiError::bad_request("图片消息大小不能超过 2MB"));
        }
        trimmed.to_string()
    } else {
        validate_message_text(&req.content, "回复内容")?
    };

    if let Some(ref meta) = req.meta_json {
        if meta.len() > 64 * 1024 {
            return Err(ApiError::bad_request("消息元数据 meta_json 过长"));
        }
    }

    let sender_type = if msg_type == "system" {
        "system"
    } else {
        "human"
    };
    let msg = state.db.add_message_full(
        id,
        sender_type,
        msg_type,
        &content,
        "manual",
        "human",
        false,
        None,
        None,
        req.meta_json.as_deref(),
    )?;

    let pause_ai = req.pause_ai.unwrap_or(true);
    let update_req = UpdateConversationReq {
        ai_enabled: if pause_ai { Some(false) } else { None },
        status: Some("open".to_string()),
        unread_count: Some(0),
        needs_reply: Some(false),
        ..Default::default()
    };
    let conv = state.db.update_conversation(id, &update_req)?;

    let is_real_conv = existing_conv.source == "real_sync"
        || existing_conv
            .external_session_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
    let mut bridge_dispatched = false;
    if is_real_conv
        && msg_type != "system"
        && (state.is_account_bridge_online(existing_conv.account_id) || is_native_gui_attached())
    {
        bridge_dispatched = dispatch_window_command(WindowCommand::SendRealMessage {
            account_id: existing_conv.account_id,
            session_id: existing_conv.external_session_id.clone(),
            buyer_name: existing_conv.buyer_name.clone(),
            content: content.clone(),
        });
        if bridge_dispatched {
            state.record_audit(
                "bridge",
                "info",
                Some(existing_conv.account_id),
                &format!(
                    "人工回复会话 #{id}（{}）已下发至内置小窗发送",
                    existing_conv.buyer_name
                ),
                Some(json!({
                    "conversation_id": id,
                    "session_id": existing_conv.external_session_id,
                })),
            );
        }
    }

    state.broadcast(
        "message_created",
        json!({
            "conversation_id": id,
            "message": &msg,
            "bridge_dispatched": bridge_dispatched,
        }),
    );
    if let Some(c) = conv {
        state.broadcast("conversation_updated", json!({ "conversation": c }));
    }
    state.sync_window_unread_title();

    Ok(Json(SendMessageResp {
        message: msg,
        bridge_dispatched,
    }))
}

async fn recall_message(
    State(state): State<Arc<AppState>>,
    AppPath((conv_id, msg_id)): AppPath<(i64, i64)>,
) -> ApiResult<Json<Value>> {
    let conv = state
        .db
        .get_conversation(conv_id)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {conv_id} 不存在")))?;

    let recalled = state
        .db
        .recall_message(conv_id, msg_id)?
        .ok_or_else(|| ApiError::not_found(format!("消息 {msg_id} 不存在或不属于会话 {conv_id}")))?;

    let latest_conv = state.db.get_conversation(conv_id)?.unwrap_or(conv);
    state.broadcast(
        "message_recalled",
        json!({ "conversation_id": conv_id, "message": &recalled }),
    );
    state.broadcast(
        "conversation_updated",
        json!({ "conversation": &latest_conv }),
    );
    state.record_audit(
        "message",
        "info",
        Some(latest_conv.account_id),
        &format!(
            "会话 #{conv_id}（{}）已撤回消息 #{msg_id}",
            latest_conv.buyer_name
        ),
        Some(json!({ "conversation_id": conv_id, "message_id": msg_id })),
    );

    Ok(Json(json!({
        "ok": true,
        "message": recalled,
        "conversation": latest_conv,
    })))
}

async fn redeliver_conversation(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let conv = state
        .db
        .get_conversation(id)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {id} 不存在")))?;

    let product = match conv.product_id {
        Some(pid) => state.db.get_product(pid)?,
        None => None,
    };
    let Some(prod) = product else {
        return Err(ApiError::bad_request(
            "当前会话未关联商品，无法执行手动补发",
        ));
    };
    let delivery_text = prod.delivery_content.trim();
    if delivery_text.is_empty() {
        return Err(ApiError::bad_request(
            "关联商品未配置自动发货内容，无法补发",
        ));
    }

    let meta = json!({
        "product_id": prod.id,
        "manual": true,
    })
    .to_string();

    let saved = state.db.add_message_with_meta(
        conv.id,
        "system",
        delivery_text,
        "manual_redeliver",
        "manual",
        false,
        None,
        None,
        Some(&meta),
    )?;

    state.broadcast(
        "message_created",
        json!({ "conversation_id": conv.id, "message": &saved }),
    );
    let latest_conv = state.db.get_conversation(conv.id)?.unwrap_or(conv);
    state.broadcast(
        "conversation_updated",
        json!({ "conversation": &latest_conv }),
    );

    state.record_audit(
        "delivery",
        "info",
        Some(latest_conv.account_id),
        &format!(
            "会话 #{}（{}）已手动补发商品「{}」发货内容",
            latest_conv.id, latest_conv.buyer_name, prod.title
        ),
        Some(json!({ "conversation_id": latest_conv.id, "product_id": prod.id })),
    );

    Ok(Json(json!({
        "ok": true,
        "message": saved,
        "conversation": latest_conv,
    })))
}

async fn export_conversation(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let conv = state
        .db
        .get_conversation(id)?
        .ok_or_else(|| ApiError::not_found(format!("会话 {id} 不存在")))?;
    let messages = state.db.list_messages(id)?;
    let product = match conv.product_id {
        Some(pid) => state.db.get_product(pid)?,
        None => None,
    };

    Ok(Json(json!({
        "exported_at": Utc::now().to_rfc3339(),
        "conversation": conv,
        "product": product,
        "messages": messages,
    })))
}

// ==================== Orders Lifecycle Handlers (1:1 XianGuanJia) ====================

async fn list_orders(
    State(state): State<Arc<AppState>>,
    Query(q): Query<OrderQuery>,
) -> ApiResult<Json<Vec<Order>>> {
    let filter = OrderFilter {
        account_id: q.account_id,
        conversation_id: q.conversation_id,
        buyer_name: q.buyer_name,
        status: q.status,
        keyword: q.keyword,
    };
    let orders = state.db.list_orders(&filter)?;
    Ok(Json(orders))
}

async fn get_order(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Order>> {
    let order = state
        .db
        .get_order(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;
    Ok(Json(order))
}

async fn create_order(
    State(state): State<Arc<AppState>>,
    AppJson(mut req): AppJson<CreateOrderReq>,
) -> ApiResult<(StatusCode, Json<Order>)> {
    if state.db.get_account(req.account_id)?.is_none() {
        return Err(ApiError::not_found(format!(
            "绑定账号 {} 不存在",
            req.account_id
        )));
    }
    if let Some(cid) = req.conversation_id {
        if state.db.get_conversation(cid)?.is_none() {
            return Err(ApiError::not_found(format!("关联会话 {cid} 不存在")));
        }
    }
    if let Some(pid) = req.product_id {
        if state.db.get_product(pid)?.is_none() {
            return Err(ApiError::not_found(format!("关联商品 {pid} 不存在")));
        }
    }
    if req.buyer_name.trim().is_empty() {
        return Err(ApiError::bad_request("买家昵称 buyer_name 不能为空"));
    }
    if req.product_title.trim().is_empty() {
        return Err(ApiError::bad_request("商品标题 product_title 不能为空"));
    }
    validate_price_value(req.original_price, "订单原价 original_price")?;
    if let Some(fp) = req.final_price {
        validate_price_value(fp, "订单实付价 final_price")?;
    }
    if let Some(ref st) = req.status {
        if !st.trim().is_empty() && !is_valid_order_status(st) {
            return Err(ApiError::bad_request(
                "订单状态 status 仅支持 pending_payment / pending_shipment / shipped / refunding / completed / closed",
            ));
        }
    }

    // 若未传 conversation_id，尝试自动匹配已有的同店铺同买家会话
    if req.conversation_id.is_none() {
        let existing_convs = state.db.list_conversations_filtered(&ConversationFilter {
            account_id: Some(req.account_id),
            ..Default::default()
        })?;
        if let Some(found) = existing_convs
            .into_iter()
            .find(|c| c.buyer_name == req.buyer_name.trim())
        {
            req.conversation_id = Some(found.id);
        }
    }

    let order = state.db.create_order(&req)?;
    state.record_audit(
        "order",
        "info",
        Some(order.account_id),
        &format!(
            "创建订单 {}（买家：{}，实付 ¥{:.2}，状态：{}）",
            order.order_no, order.buyer_name, order.final_price, order.status
        ),
        Some(json!({ "order_id": order.id, "order_no": order.order_no })),
    );
    state.broadcast("order_updated", json!({ "order": &order }));
    Ok((StatusCode::CREATED, Json(order)))
}

async fn update_order(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<UpdateOrderReq>,
) -> ApiResult<Json<Order>> {
    if state.db.get_order(id)?.is_none() {
        return Err(ApiError::not_found(format!("订单 {id} 不存在")));
    }
    if let Some(cid) = req.conversation_id {
        if state.db.get_conversation(cid)?.is_none() {
            return Err(ApiError::not_found(format!("关联会话 {cid} 不存在")));
        }
    }
    if let Some(pid) = req.product_id {
        if state.db.get_product(pid)?.is_none() {
            return Err(ApiError::not_found(format!("关联商品 {pid} 不存在")));
        }
    }
    if let Some(op) = req.original_price {
        validate_price_value(op, "订单原价 original_price")?;
    }
    if let Some(fp) = req.final_price {
        validate_price_value(fp, "订单实付价 final_price")?;
    }
    if let Some(ref st) = req.status {
        if !st.trim().is_empty() && !is_valid_order_status(st) {
            return Err(ApiError::bad_request("非法的订单状态 status"));
        }
    }

    let updated = state
        .db
        .update_order(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;
    state.broadcast("order_updated", json!({ "order": &updated }));
    Ok(Json(updated))
}

async fn delete_order(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let existing = state
        .db
        .get_order(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;
    let deleted = state.db.delete_order(id)?;
    if !deleted {
        return Err(ApiError::not_found(format!("订单 {id} 不存在")));
    }
    state.record_audit(
        "order",
        "warn",
        Some(existing.account_id),
        &format!("删除订单 {}（买家：{}）", existing.order_no, existing.buyer_name),
        Some(json!({ "order_id": id, "order_no": existing.order_no })),
    );
    state.broadcast("order_updated", json!({ "deleted_id": id }));
    Ok(Json(json!({ "deleted": true, "id": id })))
}

async fn change_order_price(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<ChangeOrderPriceReq>,
) -> ApiResult<Json<Value>> {
    validate_price_value(req.final_price, "改后价格 final_price")?;
    let prev = state
        .db
        .get_order(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;
    let old_price = prev.final_price;

    let updated = state
        .db
        .change_order_price(id, req.final_price, req.reason.as_deref())?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let reason_text = req.reason.as_deref().map(str::trim).unwrap_or("");
    let card_content = if reason_text.is_empty() {
        format!(
            "【订单改价通知】订单 {} 已将实付金额由 ¥{:.2} 调整为 ¥{:.2}，请亲前往订单页确认付款~",
            updated.order_no, old_price, updated.final_price
        )
    } else {
        format!(
            "【订单改价通知】订单 {} 已将实付金额由 ¥{:.2} 调整为 ¥{:.2}（{}），请亲前往订单页确认付款~",
            updated.order_no, old_price, updated.final_price, reason_text
        )
    };

    let (card_msg, conv) = push_order_card_to_conversation(
        &state,
        &updated,
        &card_content,
        "order_change_price",
        json!({
            "action": "change_price",
            "order_id": updated.id,
            "order_no": updated.order_no,
            "product_title": updated.product_title,
            "old_price": old_price,
            "new_price": updated.final_price,
            "reason": reason_text,
            "status": updated.status,
        }),
    )?;

    let latest_order = state.db.get_order(id)?.unwrap_or(updated);
    state.record_audit(
        "order",
        "info",
        Some(latest_order.account_id),
        &format!(
            "订单 {}（{}）一键改价：¥{:.2} -> ¥{:.2}",
            latest_order.order_no, latest_order.buyer_name, old_price, latest_order.final_price
        ),
        Some(json!({
            "order_id": latest_order.id,
            "old_price": old_price,
            "new_price": latest_order.final_price,
            "reason": reason_text,
        })),
    );
    state.broadcast("order_updated", json!({ "order": &latest_order }));

    Ok(Json(json!({
        "ok": true,
        "order": latest_order,
        "message": card_msg,
        "conversation": conv,
    })))
}

async fn ship_order(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<ShipOrderReq>,
) -> ApiResult<Json<Value>> {
    let existing = state
        .db
        .get_order(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let is_virtual = req.is_virtual.unwrap_or(false);
    let express_company = req
        .express_company
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if is_virtual {
                "虚拟自动发货".to_string()
            } else {
                String::new()
            }
        });
    let tracking_no = req
        .tracking_no
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if is_virtual {
                format!("VIRTUAL-{}", existing.order_no)
            } else {
                String::new()
            }
        });

    if !is_virtual && (express_company.is_empty() || tracking_no.is_empty()) {
        return Err(ApiError::bad_request(
            "物流发货必须填写快递公司 express_company 与运单号 tracking_no（或设置 is_virtual=true 执行虚拟发货）",
        ));
    }

    let mut delivery_note = req
        .delivery_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if is_virtual && delivery_note.is_none() {
        if let Some(pid) = existing.product_id {
            if let Ok(Some(prod)) = state.db.get_product(pid) {
                let d = prod.delivery_content.trim();
                if !d.is_empty() {
                    delivery_note = Some(d.to_string());
                }
            }
        }
    }

    let updated = state
        .db
        .ship_order(
            id,
            &express_company,
            &tracking_no,
            delivery_note.as_deref(),
        )?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let card_content = if is_virtual {
        let extra = delivery_note
            .as_deref()
            .map(|n| format!("\n发货内容：{n}"))
            .unwrap_or_default();
        format!(
            "【订单发货通知】订单 {}（{}）已虚拟发货完成（单号：{}）{}，请亲查收~",
            updated.order_no, updated.product_title, updated.tracking_no, extra
        )
    } else {
        format!(
            "【订单发货通知】订单 {} 已通过「{}」寄出，运单号：{}，请亲留意物流动态并及时确认收货~",
            updated.order_no, updated.express_company, updated.tracking_no
        )
    };

    let (card_msg, conv) = push_order_card_to_conversation(
        &state,
        &updated,
        &card_content,
        "order_shipped",
        json!({
            "action": "ship",
            "order_id": updated.id,
            "order_no": updated.order_no,
            "product_title": updated.product_title,
            "is_virtual": is_virtual,
            "express_company": updated.express_company,
            "tracking_no": updated.tracking_no,
            "delivery_note": delivery_note,
            "status": updated.status,
        }),
    )?;

    let latest_order = state.db.get_order(id)?.unwrap_or(updated);
    state.record_audit(
        "order",
        "info",
        Some(latest_order.account_id),
        &format!(
            "订单 {}（{}）已发货：{} / {}",
            latest_order.order_no,
            latest_order.buyer_name,
            latest_order.express_company,
            latest_order.tracking_no
        ),
        Some(json!({
            "order_id": latest_order.id,
            "express_company": latest_order.express_company,
            "tracking_no": latest_order.tracking_no,
            "is_virtual": is_virtual,
        })),
    );
    state.broadcast("order_updated", json!({ "order": &latest_order }));

    Ok(Json(json!({
        "ok": true,
        "order": latest_order,
        "message": card_msg,
        "conversation": conv,
    })))
}

async fn remind_order_pay(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<RemindPayReq>,
) -> ApiResult<Json<Value>> {
    let existing = state
        .db
        .get_order(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    if existing.status != "pending_payment" {
        return Err(ApiError::bad_request(
            "仅待付款（pending_payment）状态的订单可发送一键催付提醒",
        ));
    }

    let updated = state
        .db
        .mark_order_reminded_pay(id)?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let custom_msg = req
        .custom_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let card_content = match custom_msg {
        Some(m) => format!("【订单催付提醒】{m}"),
        None => format!(
            "【订单催付提醒】亲您好，您的订单 {}（「{}」，¥{:.2}）尚未付款，现在完成支付马上为您优先安排发货哦~",
            updated.order_no, updated.product_title, updated.final_price
        ),
    };

    let (card_msg, conv) = push_order_card_to_conversation(
        &state,
        &updated,
        &card_content,
        "order_remind_pay",
        json!({
            "action": "remind_pay",
            "order_id": updated.id,
            "order_no": updated.order_no,
            "product_title": updated.product_title,
            "final_price": updated.final_price,
            "status": updated.status,
        }),
    )?;

    let latest_order = state.db.get_order(id)?.unwrap_or(updated);
    state.record_audit(
        "order",
        "info",
        Some(latest_order.account_id),
        &format!(
            "订单 {}（{}）已发送一键催付消息",
            latest_order.order_no, latest_order.buyer_name
        ),
        Some(json!({ "order_id": latest_order.id })),
    );
    state.broadcast("order_updated", json!({ "order": &latest_order }));

    Ok(Json(json!({
        "ok": true,
        "order": latest_order,
        "message": card_msg,
        "conversation": conv,
    })))
}

async fn handle_order_refund(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<RefundActionReq>,
) -> ApiResult<Json<Value>> {
    let action = req.action.trim();
    if !matches!(action, "agree" | "reject" | "request") {
        return Err(ApiError::bad_request(
            "退款处理动作 action 仅支持 agree / reject / request",
        ));
    }

    if state.db.get_order(id)?.is_none() {
        return Err(ApiError::not_found(format!("订单 {id} 不存在")));
    }

    let updated = state
        .db
        .handle_order_refund(id, action, req.reason.as_deref())?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let reason_text = req.reason.as_deref().map(str::trim).unwrap_or("");
    let card_content = match action {
        "agree" => format!(
            "【退款处理通知】订单 {} 已同意退款，款项将原路退回您的账户{}",
            updated.order_no,
            if reason_text.is_empty() {
                String::new()
            } else {
                format!("（说明：{reason_text}）")
            }
        ),
        "reject" => format!(
            "【退款处理通知】订单 {} 退款申请已驳回{}",
            updated.order_no,
            if reason_text.is_empty() {
                "，如有疑问请随时联系人工客服核实".to_string()
            } else {
                format!("（原因：{reason_text}）")
            }
        ),
        _ => format!(
            "【售后退款申请】订单 {} 已进入退款审核流程{}",
            updated.order_no,
            if reason_text.is_empty() {
                String::new()
            } else {
                format!("（说明：{reason_text}）")
            }
        ),
    };

    let (card_msg, conv) = push_order_card_to_conversation(
        &state,
        &updated,
        &card_content,
        "order_refund",
        json!({
            "action": format!("refund_{action}"),
            "refund_action": action,
            "order_id": updated.id,
            "order_no": updated.order_no,
            "product_title": updated.product_title,
            "final_price": updated.final_price,
            "reason": reason_text,
            "status": updated.status,
        }),
    )?;

    let latest_order = state.db.get_order(id)?.unwrap_or(updated);
    state.record_audit(
        "order",
        if action == "reject" { "warn" } else { "info" },
        Some(latest_order.account_id),
        &format!(
            "订单 {}（{}）退款处理：{} -> 状态 {}",
            latest_order.order_no, latest_order.buyer_name, action, latest_order.status
        ),
        Some(json!({
            "order_id": latest_order.id,
            "refund_action": action,
            "reason": reason_text,
        })),
    );
    state.broadcast("order_updated", json!({ "order": &latest_order }));

    Ok(Json(json!({
        "ok": true,
        "order": latest_order,
        "message": card_msg,
        "conversation": conv,
    })))
}

async fn rate_order(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<RateOrderReq>,
) -> ApiResult<Json<Value>> {
    if state.db.get_order(id)?.is_none() {
        return Err(ApiError::not_found(format!("订单 {id} 不存在")));
    }

    let rating = req
        .rating
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("good");
    let comment = req
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("感谢惠顾，合作非常愉快，五星好评送给您，欢迎常来！");

    let updated = state
        .db
        .rate_order(id, Some(comment))?
        .ok_or_else(|| ApiError::not_found(format!("订单 {id} 不存在")))?;

    let card_content = format!(
        "【自动评价完成】订单 {} 已送出好评：「{}」",
        updated.order_no, comment
    );
    let (card_msg, conv) = push_order_card_to_conversation(
        &state,
        &updated,
        &card_content,
        "order_rated",
        json!({
            "action": "rate",
            "order_id": updated.id,
            "order_no": updated.order_no,
            "rating": rating,
            "comment": comment,
            "status": updated.status,
        }),
    )?;

    let latest_order = state.db.get_order(id)?.unwrap_or(updated);
    state.record_audit(
        "order",
        "info",
        Some(latest_order.account_id),
        &format!(
            "订单 {}（{}）已完成一键评价（{}）",
            latest_order.order_no, latest_order.buyer_name, rating
        ),
        Some(json!({ "order_id": latest_order.id, "rating": rating })),
    );
    state.broadcast("order_updated", json!({ "order": &latest_order }));

    Ok(Json(json!({
        "ok": true,
        "order": latest_order,
        "message": card_msg,
        "conversation": conv,
    })))
}

// ==================== Quick Replies Handlers ====================

async fn list_quick_replies(
    State(state): State<Arc<AppState>>,
    Query(q): Query<QuickReplyQuery>,
) -> ApiResult<Json<Vec<QuickReply>>> {
    let group = q.group_name.as_deref().or(q.group.as_deref());
    let items = state.db.list_quick_replies(group, q.keyword.as_deref())?;
    Ok(Json(items))
}

async fn list_quick_reply_groups(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<Vec<String>>> {
    let groups = state.db.list_quick_reply_groups()?;
    Ok(Json(groups))
}

async fn create_quick_reply(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<CreateQuickReplyReq>,
) -> ApiResult<(StatusCode, Json<QuickReply>)> {
    if req.title.trim().is_empty() {
        return Err(ApiError::bad_request("话术标题 title 不能为空"));
    }
    if req.title.trim().chars().count() > 80 {
        return Err(ApiError::bad_request("话术标题不能超过 80 个字符"));
    }
    let _ = validate_message_text(&req.content, "话术内容 content")?;

    let item = state.db.create_quick_reply(&req)?;
    state.broadcast("quick_replies_updated", json!({ "item": &item }));
    Ok((StatusCode::CREATED, Json(item)))
}

async fn update_quick_reply(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<UpdateQuickReplyReq>,
) -> ApiResult<Json<QuickReply>> {
    if let Some(ref t) = req.title {
        if t.trim().is_empty() {
            return Err(ApiError::bad_request("话术标题 title 不能为空"));
        }
    }
    if let Some(ref c) = req.content {
        let _ = validate_message_text(c, "话术内容 content")?;
    }
    let item = state
        .db
        .update_quick_reply(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("快捷话术 {id} 不存在")))?;
    state.broadcast("quick_replies_updated", json!({ "item": &item }));
    Ok(Json(item))
}

async fn delete_quick_reply(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let deleted = state.db.delete_quick_reply(id)?;
    if !deleted {
        return Err(ApiError::not_found(format!("快捷话术 {id} 不存在")));
    }
    state.broadcast("quick_replies_updated", json!({ "deleted_id": id }));
    Ok(Json(json!({ "deleted": true, "id": id })))
}

async fn use_quick_reply(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<QuickReply>> {
    let item = state
        .db
        .increment_quick_reply_use(id)?
        .ok_or_else(|| ApiError::not_found(format!("快捷话术 {id} 不存在")))?;
    Ok(Json(item))
}

async fn export_quick_replies(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    let items = state.db.list_quick_replies(None, None)?;
    Ok(Json(json!({
        "exported_at": Utc::now().to_rfc3339(),
        "count": items.len(),
        "items": items,
    })))
}

async fn import_quick_replies(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<QuickReplyImportReq>,
) -> ApiResult<Json<Value>> {
    if req.items.is_empty() {
        return Err(ApiError::bad_request("导入列表 items 不能为空"));
    }
    if req.items.len() > 1000 {
        return Err(ApiError::bad_request("单次最多导入 1000 条快捷话术"));
    }
    let replace_existing = req.replace_existing.unwrap_or(false);
    let imported = state
        .db
        .import_quick_replies(&req.items, replace_existing)?;
    state.record_audit(
        "config",
        "info",
        None,
        &format!("导入快捷话术 {imported} 条（覆盖原库：{replace_existing}）"),
        None,
    );
    state.broadcast(
        "quick_replies_updated",
        json!({ "imported": imported, "replace_existing": replace_existing }),
    );
    Ok(Json(json!({
        "ok": true,
        "imported": imported,
        "replace_existing": replace_existing,
    })))
}

// ==================== Auto Reply Rules Handlers ====================

async fn list_auto_reply_rules(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AutoReplyRuleQuery>,
) -> ApiResult<Json<Vec<AutoReplyRule>>> {
    let rules = state
        .db
        .list_auto_reply_rules(q.rule_type.as_deref(), q.enabled_only.unwrap_or(false))?;
    Ok(Json(rules))
}

async fn create_auto_reply_rule(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<CreateAutoReplyRuleReq>,
) -> ApiResult<(StatusCode, Json<AutoReplyRule>)> {
    let eff_match_mode = req
        .match_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("contains");
    let eff_hours = req.active_hours.as_deref().unwrap_or("");
    validate_auto_reply_rule_fields(
        &req.rule_type,
        &req.name,
        eff_match_mode,
        &req.keywords,
        &req.reply_content,
        eff_hours,
    )?;

    let rule = state.db.create_auto_reply_rule(&req)?;
    state.record_audit(
        "auto_reply",
        "info",
        None,
        &format!(
            "新增自动回复规则「{}」（类型：{}，模式：{}，优先级：{}）",
            rule.name, rule.rule_type, rule.match_mode, rule.priority
        ),
        Some(json!({ "rule_id": rule.id, "rule_type": rule.rule_type })),
    );
    state.broadcast("auto_reply_rules_updated", json!({ "rule": &rule }));
    Ok((StatusCode::CREATED, Json(rule)))
}

async fn update_auto_reply_rule(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<UpdateAutoReplyRuleReq>,
) -> ApiResult<Json<AutoReplyRule>> {
    let existing = state
        .db
        .get_auto_reply_rule(id)?
        .ok_or_else(|| ApiError::not_found(format!("自动回复规则 {id} 不存在")))?;

    let eff_type = req.rule_type.as_deref().unwrap_or(&existing.rule_type);
    let eff_name = req.name.as_deref().unwrap_or(&existing.name);
    let eff_mode = req.match_mode.as_deref().unwrap_or(&existing.match_mode);
    let eff_keywords = req.keywords.as_deref().unwrap_or(&existing.keywords);
    let eff_reply = req
        .reply_content
        .as_deref()
        .unwrap_or(&existing.reply_content);
    let eff_hours = req
        .active_hours
        .as_deref()
        .unwrap_or(&existing.active_hours);

    validate_auto_reply_rule_fields(
        eff_type,
        eff_name,
        eff_mode,
        eff_keywords,
        eff_reply,
        eff_hours,
    )?;

    let updated = state
        .db
        .update_auto_reply_rule(id, &req)?
        .ok_or_else(|| ApiError::not_found(format!("自动回复规则 {id} 不存在")))?;
    state.broadcast("auto_reply_rules_updated", json!({ "rule": &updated }));
    Ok(Json(updated))
}

async fn delete_auto_reply_rule(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
) -> ApiResult<Json<Value>> {
    let deleted = state.db.delete_auto_reply_rule(id)?;
    if !deleted {
        return Err(ApiError::not_found(format!("自动回复规则 {id} 不存在")));
    }
    state.broadcast("auto_reply_rules_updated", json!({ "deleted_id": id }));
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// ==================== Buyer Profiles & Blacklist Handlers ====================

async fn list_buyers(
    State(state): State<Arc<AppState>>,
    Query(q): Query<BuyerListQuery>,
) -> ApiResult<Json<Vec<BuyerProfile>>> {
    let list = state.db.list_buyer_profiles(
        q.account_id,
        q.blacklisted_only.unwrap_or(false),
        q.keyword.as_deref(),
    )?;
    Ok(Json(list))
}

async fn get_buyer_detail(
    State(state): State<Arc<AppState>>,
    AppPath((account_id, buyer_name)): AppPath<(i64, String)>,
) -> ApiResult<Json<BuyerDetailResp>> {
    let account = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {account_id} 不存在")))?;
    let trimmed_buyer = buyer_name.trim();
    if trimmed_buyer.is_empty() {
        return Err(ApiError::bad_request("买家昵称不能为空"));
    }

    let orders = state.db.list_orders(&OrderFilter {
        account_id: Some(account_id),
        buyer_name: Some(trimmed_buyer.to_string()),
        ..Default::default()
    })?;
    let conversations: Vec<Conversation> = state
        .db
        .list_conversations_filtered(&ConversationFilter {
            account_id: Some(account_id),
            ..Default::default()
        })?
        .into_iter()
        .filter(|c| c.buyer_name == trimmed_buyer)
        .collect();

    let profile = match state.db.get_buyer_profile(account_id, trimmed_buyer)? {
        Some(p) => p,
        None => {
            let order_count = orders.len() as i64;
            let total_spent: f64 = orders
                .iter()
                .filter(|o| o.status != "closed")
                .map(|o| o.final_price)
                .sum();
            BuyerProfile {
                id: 0,
                account_id,
                account_name: account.name,
                buyer_name: trimmed_buyer.to_string(),
                tags: Vec::new(),
                notes: String::new(),
                is_blacklisted: false,
                order_count,
                total_spent,
                updated_at: String::new(),
            }
        }
    };

    Ok(Json(BuyerDetailResp {
        profile,
        orders,
        conversations,
    }))
}

async fn put_buyer_profile(
    State(state): State<Arc<AppState>>,
    AppPath((account_id, buyer_name)): AppPath<(i64, String)>,
    AppJson(req): AppJson<UpsertBuyerProfileReq>,
) -> ApiResult<Json<BuyerDetailResp>> {
    if state.db.get_account(account_id)?.is_none() {
        return Err(ApiError::not_found(format!("账号 {account_id} 不存在")));
    }
    let trimmed_buyer = buyer_name.trim();
    if trimmed_buyer.is_empty() {
        return Err(ApiError::bad_request("买家昵称不能为空"));
    }
    if let Some(ref notes) = req.notes {
        if notes.trim().chars().count() > 500 {
            return Err(ApiError::bad_request("买家备注不能超过 500 个字符"));
        }
    }
    if let Some(ref tags) = req.tags {
        if tags.len() > 20 {
            return Err(ApiError::bad_request("单个买家最多设置 20 个标签"));
        }
        for t in tags {
            if t.trim().chars().count() > 30 {
                return Err(ApiError::bad_request("单条买家标签不能超过 30 个字符"));
            }
        }
    }

    let prev_blacklisted = state.db.is_buyer_blacklisted(account_id, trimmed_buyer)?;
    let profile = state
        .db
        .upsert_buyer_profile(account_id, trimmed_buyer, &req)?;

    if profile.is_blacklisted != prev_blacklisted {
        state.record_audit(
            "compliance",
            if profile.is_blacklisted {
                "warn"
            } else {
                "info"
            },
            Some(account_id),
            &format!(
                "买家「{}」已{}",
                trimmed_buyer,
                if profile.is_blacklisted {
                    "加入黑名单（将自动拦截自动回复与 AI）"
                } else {
                    "移出黑名单"
                }
            ),
            Some(json!({
                "account_id": account_id,
                "buyer_name": trimmed_buyer,
                "is_blacklisted": profile.is_blacklisted,
            })),
        );
    }

    let orders = state.db.list_orders(&OrderFilter {
        account_id: Some(account_id),
        buyer_name: Some(trimmed_buyer.to_string()),
        ..Default::default()
    })?;
    let conversations: Vec<Conversation> = state
        .db
        .list_conversations_filtered(&ConversationFilter {
            account_id: Some(account_id),
            ..Default::default()
        })?
        .into_iter()
        .filter(|c| c.buyer_name == trimmed_buyer)
        .collect();

    state.broadcast("buyer_profile_updated", json!({ "profile": &profile }));
    for c in &conversations {
        state.broadcast("conversation_updated", json!({ "conversation": c }));
    }

    Ok(Json(BuyerDetailResp {
        profile,
        orders,
        conversations,
    }))
}

// ==================== Client Settings & Native Window Control ====================

async fn get_client_settings(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<ClientSettings>> {
    let settings = state.db.get_client_settings()?;
    Ok(Json(settings))
}

async fn put_client_settings(
    State(state): State<Arc<AppState>>,
    AppJson(mut req): AppJson<ClientSettings>,
) -> ApiResult<Json<ClientSettings>> {
    if !req.sound_volume.is_finite() || !(0.0..=1.0).contains(&req.sound_volume) {
        return Err(ApiError::bad_request(
            "提示音音量 sound_volume 必须在 0.0~1.0 之间",
        ));
    }
    req.send_hotkey = req.send_hotkey.trim().to_ascii_lowercase();
    if !is_valid_send_hotkey(&req.send_hotkey) {
        return Err(ApiError::bad_request(
            "发送快捷键 send_hotkey 仅支持 enter 或 ctrl_enter",
        ));
    }
    req.night_duty_range = req.night_duty_range.trim().to_string();
    if let Err(err) = validate_active_hours(&req.night_duty_range) {
        return Err(ApiError::bad_request(err));
    }

    let saved = state.db.save_client_settings(&req)?;
    let _ = dispatch_window_command(WindowCommand::SetAlwaysOnTop(saved.always_on_top));
    state.record_audit(
        "config",
        "info",
        None,
        &format!(
            "更新客户端设置（提示音：{}，桌面通知：{}，发送键：{}，置顶：{}）",
            saved.sound_enabled, saved.desktop_notify, saved.send_hotkey, saved.always_on_top
        ),
        None,
    );
    state.broadcast("client_settings_updated", json!({ "settings": &saved }));
    Ok(Json(saved))
}

async fn set_window_always_on_top(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<AlwaysOnTopReq>,
) -> ApiResult<Json<Value>> {
    let mut settings = state.db.get_client_settings()?;
    settings.always_on_top = req.always_on_top;
    let _ = state.db.save_client_settings(&settings)?;

    let native_window_applied =
        dispatch_window_command(WindowCommand::SetAlwaysOnTop(req.always_on_top));

    state.broadcast(
        "window_state_updated",
        json!({
            "always_on_top": req.always_on_top,
            "native_window_applied": native_window_applied,
        }),
    );

    Ok(Json(json!({
        "ok": true,
        "always_on_top": req.always_on_top,
        "native_window_applied": native_window_applied,
    })))
}

async fn open_mini_chat_window(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<OpenMiniChatReq>,
) -> ApiResult<Json<Value>> {
    let title = if let Some(aid) = req.account_id {
        let acc = state
            .db
            .get_account(aid)?
            .ok_or_else(|| ApiError::not_found(format!("账号 {aid} 不存在")))?;
        format!("锈鱼引擎 · 迷你聊单（{}）", acc.name)
    } else {
        "锈鱼引擎 · 迷你聊单小窗".to_string()
    };

    let always_on_top = req.always_on_top.unwrap_or(true);
    let port = get_local_server_port();
    let url = build_mini_chat_url(port, req.account_id);
    let (native_window_applied, message) =
        state
            .browser
            .open_mini_chat(req.account_id, title, url.clone(), always_on_top);

    state.record_audit(
        "browser",
        "info",
        req.account_id,
        &format!("请求打开应用内置迷你聊单小窗：{message}"),
        Some(json!({
            "native_window_applied": native_window_applied,
            "always_on_top": always_on_top,
            "url": &url,
        })),
    );
    state.broadcast(
        "window_state_updated",
        json!({
            "mini_chat": true,
            "account_id": req.account_id,
            "always_on_top": always_on_top,
            "native_window_applied": native_window_applied,
            "url": &url,
        }),
    );

    Ok(Json(json!({
        "ok": true,
        "native_window_applied": native_window_applied,
        "url": url,
        "always_on_top": always_on_top,
        "account_id": req.account_id,
        "message": message,
    })))
}

// ==================== Real Goofish Bridge Sync & Clear Demo Handlers ====================

async fn sync_account_products(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<SyncRequest>,
) -> ApiResult<Json<SyncActionResp>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    if let Some(items) = req.items {
        let synced = state.db.upsert_real_products(id, &items, req.clear_demo)?;
        let count = synced.len();
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」通过接口同步 {} 件真实闲鱼商品（clear_demo={}）",
                account.name, count, req.clear_demo
            ),
            Some(json!({ "synced_count": count, "clear_demo": req.clear_demo })),
        );
        state.broadcast(
            "product_updated",
            json!({
                "action": "real_sync",
                "source": "real_sync",
                "account_id": id,
                "synced_count": count,
                "count": count,
                "clear_demo": req.clear_demo,
            }),
        );
        return Ok(Json(SyncActionResp {
            ok: true,
            dispatched: false,
            message: format!("已同步 {count} 件真实商品"),
            synced_count: Some(count),
        }));
    }

    let win_running = state.browser.get_status(id).running;
    let dispatched = dispatch_window_command(WindowCommand::SyncRealProducts {
        account_id: id,
        clear_demo: req.clear_demo,
    });

    if dispatched {
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」已向内置小窗下发真实商品抓取指令（clear_demo={}）",
                account.name, req.clear_demo
            ),
            None,
        );
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: true,
            message: "已向内置小窗下发真实商品同步指令，抓取完成后将自动刷新列表".to_string(),
            synced_count: None,
        }))
    } else if win_running {
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: false,
            message: "内置小窗处于无头/模拟模式，已登记真实商品同步请求".to_string(),
            synced_count: None,
        }))
    } else {
        Ok(Json(SyncActionResp {
            ok: false,
            dispatched: false,
            message: "该账号内置小窗尚未打开，请先点击「打开内置小窗」并登录闲鱼".to_string(),
            synced_count: None,
        }))
    }
}

async fn sync_account_chats(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<SyncRequest>,
) -> ApiResult<Json<SyncActionResp>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    if let Some(convs) = req.conversations {
        let synced = state
            .db
            .upsert_real_conversations(id, &convs, req.clear_demo)?;
        let count = synced.len();
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」通过接口同步 {} 条真实闲鱼会话（clear_demo={}）",
                account.name, count, req.clear_demo
            ),
            Some(json!({ "synced_count": count, "clear_demo": req.clear_demo })),
        );
        state.broadcast(
            "conversation_updated",
            json!({
                "action": "real_sync",
                "source": "real_sync",
                "account_id": id,
                "synced_count": count,
                "count": count,
                "clear_demo": req.clear_demo,
            }),
        );
        state.sync_window_unread_title();
        return Ok(Json(SyncActionResp {
            ok: true,
            dispatched: false,
            message: format!("已同步 {count} 条真实会话"),
            synced_count: Some(count),
        }));
    }

    let win_running = state.browser.get_status(id).running;
    let dispatched = dispatch_window_command(WindowCommand::SyncRealChats {
        account_id: id,
        clear_demo: req.clear_demo,
    });

    if dispatched {
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」已向内置小窗下发真实聊天同步指令（clear_demo={}）",
                account.name, req.clear_demo
            ),
            None,
        );
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: true,
            message: "已向内置小窗下发真实聊天同步指令，抓取完成后将自动刷新会话列表".to_string(),
            synced_count: None,
        }))
    } else if win_running {
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: false,
            message: "内置小窗处于无头/模拟模式，已登记真实聊天同步请求".to_string(),
            synced_count: None,
        }))
    } else {
        Ok(Json(SyncActionResp {
            ok: false,
            dispatched: false,
            message: "该账号内置小窗尚未打开，请先点击「打开内置小窗」并登录闲鱼".to_string(),
            synced_count: None,
        }))
    }
}

async fn sync_account_all(
    State(state): State<Arc<AppState>>,
    AppPath(id): AppPath<i64>,
    OptionalAppJson(req): OptionalAppJson<SyncRequest>,
) -> ApiResult<Json<SyncActionResp>> {
    let account = state
        .db
        .get_account(id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {id} 不存在")))?;

    let mut direct_synced = 0usize;
    let mut had_direct_payload = false;

    if let Some(items) = req.items {
        had_direct_payload = true;
        let synced = state.db.upsert_real_products(id, &items, req.clear_demo)?;
        direct_synced += synced.len();
        state.broadcast(
            "product_updated",
            json!({
                "action": "real_sync",
                "source": "real_sync",
                "account_id": id,
                "synced_count": synced.len(),
                "count": synced.len(),
                "clear_demo": req.clear_demo,
            }),
        );
    }

    if let Some(convs) = req.conversations {
        had_direct_payload = true;
        let synced = state
            .db
            .upsert_real_conversations(id, &convs, req.clear_demo)?;
        direct_synced += synced.len();
        state.broadcast(
            "conversation_updated",
            json!({
                "action": "real_sync",
                "source": "real_sync",
                "account_id": id,
                "synced_count": synced.len(),
                "count": synced.len(),
                "clear_demo": req.clear_demo,
            }),
        );
        state.sync_window_unread_title();
    }

    let win_running = state.browser.get_status(id).running;
    let dispatched = dispatch_window_command(WindowCommand::SyncAllRealData {
        account_id: id,
        clear_demo: req.clear_demo,
    });

    if had_direct_payload {
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」全量同步落地 {direct_synced} 条真实记录（dispatched={dispatched}）",
                account.name
            ),
            None,
        );
        return Ok(Json(SyncActionResp {
            ok: true,
            dispatched,
            message: format!("已同步 {direct_synced} 条真实商品/会话数据"),
            synced_count: Some(direct_synced),
        }));
    }

    if dispatched {
        state.record_audit(
            "bridge",
            "info",
            Some(id),
            &format!(
                "账号「{}」已下发全量真实同步指令（登录态 + 商品 + 聊天，clear_demo={}）",
                account.name, req.clear_demo
            ),
            None,
        );
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: true,
            message: "已向内置小窗下发全量同步指令（登录态 + 真实商品 + 真实聊天），同步完成后将自动刷新"
                .to_string(),
            synced_count: None,
        }))
    } else if win_running {
        Ok(Json(SyncActionResp {
            ok: true,
            dispatched: false,
            message: "内置小窗处于无头/模拟模式，已登记全量同步请求".to_string(),
            synced_count: None,
        }))
    } else {
        Ok(Json(SyncActionResp {
            ok: false,
            dispatched: false,
            message: "该账号内置小窗尚未打开，请先点击「打开内置小窗」并扫码登录闲鱼".to_string(),
            synced_count: None,
        }))
    }
}

async fn clear_demo_data(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<ClearDemoReq>,
) -> ApiResult<Json<Value>> {
    if let Some(aid) = req.account_id {
        if state.db.get_account(aid)?.is_none() {
            return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
        }
    }

    let (products_deleted, conversations_deleted) =
        state.db.clear_demo_seed_data(req.account_id)?;
    let msg = format!(
        "已清理 {products_deleted} 件演示商品与 {conversations_deleted} 条演示会话（真实同步与手动创建数据已完整保留）"
    );

    state.record_audit(
        "bridge",
        "info",
        req.account_id,
        &msg,
        Some(json!({
            "products_deleted": products_deleted,
            "conversations_deleted": conversations_deleted,
            "account_id": req.account_id,
        })),
    );
    state.broadcast(
        "product_updated",
        json!({
            "action": "clear_demo",
            "account_id": req.account_id,
            "products_deleted": products_deleted,
        }),
    );
    state.broadcast(
        "conversation_updated",
        json!({
            "action": "clear_demo",
            "account_id": req.account_id,
            "conversations_deleted": conversations_deleted,
        }),
    );
    state.sync_window_unread_title();

    Ok(Json(json!({
        "ok": true,
        "products_deleted": products_deleted,
        "conversations_deleted": conversations_deleted,
        "message": msg,
    })))
}

// ==================== Multi-Layer Incoming Pipeline (Blacklist -> Rules -> AI -> Compliance) ====================

struct IncomingPipelineOutcome {
    conversation: Conversation,
    buyer_message: Message,
    ai_message: Option<Message>,
    delivery_message: Option<Message>,
    ai_result: Option<AIReplyResult>,
    blocked_by_blacklist: bool,
    matched_rule: Option<Value>,
}

async fn run_incoming_reply_pipeline(
    state: &AppState,
    account: &AccountRow,
    conv: Conversation,
    buyer_name: &str,
    buyer_content: &str,
    skip_delay: bool,
    from_live_bridge: bool,
) -> ApiResult<IncomingPipelineOutcome> {
    let buyer_msg = state.db.add_message(
        conv.id,
        "buyer",
        buyer_content,
        "buyer_input",
        "",
        true,
    )?;
    state.broadcast(
        "message_created",
        json!({ "conversation_id": conv.id, "message": &buyer_msg }),
    );

    let is_real_conv = conv.source == "real_sync"
        || conv
            .external_session_id
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
    let should_dispatch_real_send =
        from_live_bridge || (is_real_conv && state.is_account_bridge_online(account.id));

    let mut ai_msg: Option<Message> = None;
    let mut delivery_msg: Option<Message> = None;
    let mut ai_result: Option<AIReplyResult> = None;
    let mut matched_rule_json: Option<Value> = None;

    // 阶段 1：黑名单检查（命中则拦截一切自动回复与 AI）
    let blocked_by_blacklist = state.db.is_buyer_blacklisted(account.id, buyer_name)?;
    if blocked_by_blacklist {
        state.record_audit(
            "compliance",
            "warn",
            Some(account.id),
            &format!(
                "会话 #{}（{}）命中黑名单拦截，已跳过全部自动回复与 AI 接待",
                conv.id, buyer_name
            ),
            Some(json!({ "conversation_id": conv.id, "buyer_name": buyer_name })),
        );
    } else if account.ai_enabled && conv.ai_enabled {
        let compliance_cfg = state.db.get_compliance_config()?;
        let product = match conv.product_id {
            Some(pid) => state.db.get_product(pid)?,
            None => None,
        };

        // 阶段 2~4：首次进线欢迎语 -> 夜间值守时段规则 -> 自定义关键词/正则规则
        let rules = state.db.list_auto_reply_rules(None, true)?;
        let client_settings = state.db.get_client_settings()?;
        let buyer_msg_count = state.db.count_buyer_messages(conv.id)?;
        let is_first_buyer_msg = buyer_msg_count <= 1;
        let now_minutes = current_local_minutes();

        let rule_started = Instant::now();
        if let Some(rule_hit) = match_auto_reply_rules(
            &rules,
            account.id,
            buyer_content,
            is_first_buyer_msg,
            now_minutes,
            &client_settings.night_duty_range,
        ) {
            let rendered = render_rule_reply(
                &rule_hit.reply,
                buyer_name,
                &account.name,
                product.as_ref().map(|p| p.title.as_str()),
            );
            // 阶段 6：闲鱼合规敏感词过滤
            let (clean_reply, compliance_filtered, sensitive_hits) =
                apply_compliance_filter(&rendered, &compliance_cfg);
            let latency_ms = rule_started.elapsed().as_millis() as u64;
            let engine_mode = format!("auto_rule:{}", rule_hit.rule_type);

            let res = AIReplyResult {
                reply: clean_reply,
                intent: rule_hit.rule_type.clone(),
                should_handoff: false,
                should_deliver: false,
                delivery_text: None,
                engine_mode: engine_mode.clone(),
                error: None,
                latency_ms,
                prompt_tokens: None,
                completion_tokens: None,
                total_tokens: None,
                model_used: Some(rule_hit.rule_name.clone()),
                compliance_filtered,
                sensitive_hits: sensitive_hits.clone(),
                delivery_skipped_reason: None,
            };

            let meta_val = json!({
                "rule_id": rule_hit.rule_id,
                "rule_name": rule_hit.rule_name,
                "rule_type": rule_hit.rule_type,
                "matched_keyword": rule_hit.matched_keyword,
                "compliance_filtered": compliance_filtered,
                "sensitive_hits": sensitive_hits,
            });
            let meta_str = meta_val.to_string();

            let saved_rule_msg = state.db.add_message_with_meta(
                conv.id,
                "ai",
                &res.reply,
                &res.intent,
                &res.engine_mode,
                false,
                Some(latency_ms),
                None,
                Some(&meta_str),
            )?;
            let mut bridge_dispatched = false;
            if should_dispatch_real_send && !res.reply.trim().is_empty() {
                bridge_dispatched = dispatch_window_command(WindowCommand::SendRealMessage {
                    account_id: account.id,
                    session_id: conv.external_session_id.clone(),
                    buyer_name: buyer_name.to_string(),
                    content: res.reply.clone(),
                });
            }
            state.broadcast(
                "message_created",
                json!({
                    "conversation_id": conv.id,
                    "message": &saved_rule_msg,
                    "bridge_dispatched": bridge_dispatched,
                }),
            );

            if compliance_filtered {
                state.record_audit(
                    "compliance",
                    "warn",
                    Some(account.id),
                    &format!(
                        "会话 #{}（{}）自动规则「{}」回复命中敏感词并已过滤：[{}]",
                        conv.id,
                        buyer_name,
                        rule_hit.rule_name,
                        res.sensitive_hits.join(", ")
                    ),
                    Some(meta_val.clone()),
                );
            }
            state.record_audit(
                "auto_reply",
                "info",
                Some(account.id),
                &format!(
                    "会话 #{}（{}）命中自动回复规则「{}」（类型：{}）",
                    conv.id, buyer_name, rule_hit.rule_name, rule_hit.rule_type
                ),
                Some(meta_val.clone()),
            );

            matched_rule_json = Some(meta_val);
            ai_msg = Some(saved_rule_msg);
            ai_result = Some(res);
        } else {
            // 阶段 5：AI 大模型智能接待（含底价议价、防重发与阶段 6 闲鱼合规敏感词过滤）
            let ai_config = state.db.get_ai_config()?;
            let history = state.db.list_messages(conv.id)?;
            let already_delivered = state
                .db
                .has_delivered_in_conversation(conv.id, conv.product_id)?;

            let res = state
                .ai
                .generate_reply_with_context(
                    &ai_config,
                    buyer_content,
                    &history,
                    product.as_ref(),
                    &account.name,
                    &account.remark,
                    already_delivered,
                    Some(&compliance_cfg),
                    skip_delay,
                )
                .await;

            let meta_str = build_ai_message_meta(&res);
            let saved_ai = state.db.add_message_with_meta(
                conv.id,
                "ai",
                &res.reply,
                &res.intent,
                &res.engine_mode,
                false,
                Some(res.latency_ms),
                res.total_tokens,
                Some(&meta_str),
            )?;
            let mut bridge_dispatched = false;
            if should_dispatch_real_send && !res.reply.trim().is_empty() {
                bridge_dispatched = dispatch_window_command(WindowCommand::SendRealMessage {
                    account_id: account.id,
                    session_id: conv.external_session_id.clone(),
                    buyer_name: buyer_name.to_string(),
                    content: res.reply.clone(),
                });
            }
            state.broadcast(
                "message_created",
                json!({
                    "conversation_id": conv.id,
                    "message": &saved_ai,
                    "bridge_dispatched": bridge_dispatched,
                }),
            );
            ai_msg = Some(saved_ai);

            record_ai_audit_events(state, account.id, conv.id, buyer_name, &res);

            if !already_delivered
                && res.should_deliver
                && account.auto_deliver
                && ai_config.auto_deliver_enabled
            {
                let delivery_text = res
                    .delivery_text
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        product
                            .as_ref()
                            .map(|p| p.delivery_content.trim().to_string())
                            .filter(|s| !s.is_empty())
                    });

                if let Some(text) = delivery_text {
                    let deliv_meta = json!({ "product_id": conv.product_id }).to_string();
                    let saved_delivery = state.db.add_message_with_meta(
                        conv.id,
                        "system",
                        &text,
                        "auto_delivery",
                        &res.engine_mode,
                        false,
                        None,
                        None,
                        Some(&deliv_meta),
                    )?;
                    if should_dispatch_real_send {
                        let _ = dispatch_window_command(WindowCommand::SendRealMessage {
                            account_id: account.id,
                            session_id: conv.external_session_id.clone(),
                            buyer_name: buyer_name.to_string(),
                            content: text.clone(),
                        });
                    }
                    state.broadcast(
                        "message_created",
                        json!({ "conversation_id": conv.id, "message": &saved_delivery }),
                    );
                    state.record_audit(
                        "delivery",
                        "info",
                        Some(account.id),
                        &format!("会话 #{}（{}）已触发自动发货", conv.id, buyer_name),
                        Some(json!({ "conversation_id": conv.id, "product_id": conv.product_id })),
                    );
                    delivery_msg = Some(saved_delivery);
                }
            }

            if res.should_handoff {
                let _ = state.db.update_conversation(
                    conv.id,
                    &UpdateConversationReq {
                        status: Some("handoff".to_string()),
                        needs_reply: Some(true),
                        ..Default::default()
                    },
                )?;
                state.record_audit(
                    "handoff",
                    "warn",
                    Some(account.id),
                    &format!("会话 #{}（{}）已自动标记转人工处理", conv.id, buyer_name),
                    Some(json!({ "conversation_id": conv.id })),
                );
            }

            ai_result = Some(res);
        }
    }

    let latest_conv = state.db.get_conversation(conv.id)?.unwrap_or(conv);
    state.broadcast(
        "conversation_updated",
        json!({ "conversation": &latest_conv }),
    );
    state.sync_window_unread_title();

    Ok(IncomingPipelineOutcome {
        conversation: latest_conv,
        buyer_message: buyer_msg,
        ai_message: ai_msg,
        delivery_message: delivery_msg,
        ai_result,
        blocked_by_blacklist,
        matched_rule: matched_rule_json,
    })
}

async fn simulate_incoming(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<SimulateIncomingReq>,
) -> ApiResult<Json<Value>> {
    let buyer_content = validate_message_text(&req.content, "买家消息内容")?;
    let account = state
        .db
        .get_account(req.account_id)?
        .ok_or_else(|| ApiError::not_found(format!("账号 {} 不存在", req.account_id)))?;

    if let Some(pid) = req.product_id {
        if state.db.get_product(pid)?.is_none() {
            return Err(ApiError::not_found(format!("商品 {pid} 不存在")));
        }
    }

    let buyer_name = if req.buyer_name.trim().is_empty() {
        "闲鱼买家".to_string()
    } else {
        req.buyer_name.trim().to_string()
    };

    let conv =
        state
            .db
            .find_or_create_conversation(account.id, &buyer_name, req.product_id)?;

    let out = run_incoming_reply_pipeline(
        &state,
        &account,
        conv,
        &buyer_name,
        &buyer_content,
        req.skip_delay.unwrap_or(false),
        false,
    )
    .await?;

    Ok(Json(json!({
        "conversation": out.conversation,
        "buyer_message": out.buyer_message,
        "ai_message": out.ai_message,
        "delivery_message": out.delivery_message,
        "ai_result": out.ai_result,
        "blocked_by_blacklist": out.blocked_by_blacklist,
        "matched_rule": out.matched_rule,
    })))
}

// ==================== Public Bridge Event Processor (IPC & Integration Tests) ====================

fn parse_flexible_f64(val: Option<&Value>) -> f64 {
    let Some(v) = val else {
        return 0.0;
    };
    if let Some(n) = v.as_f64() {
        return if n.is_finite() { n } else { 0.0 };
    }
    if let Some(i) = v.as_i64() {
        return i as f64;
    }
    if let Some(s) = v.as_str() {
        let cleaned: String = s
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(parsed) = cleaned.parse::<f64>() {
            return if parsed.is_finite() { parsed } else { 0.0 };
        }
    }
    0.0
}

fn parse_flexible_string(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    } else if let Some(i) = v.as_i64() {
        return Some(i.to_string());
    } else if let Some(u) = v.as_u64() {
        return Some(u.to_string());
    }
    None
}

fn parse_synced_products(payload: &Value) -> Vec<SyncedRealProduct> {
    let Some(arr) = payload.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        if let Ok(item) = serde_json::from_value::<SyncedRealProduct>(entry.clone()) {
            if !item.external_item_id.trim().is_empty() || !item.title.trim().is_empty() {
                out.push(item);
                continue;
            }
        }
        let ext_id = parse_flexible_string(
            entry
                .get("external_item_id")
                .or_else(|| entry.get("itemId"))
                .or_else(|| entry.get("item_id"))
                .or_else(|| entry.get("id")),
        )
        .unwrap_or_default();
        let title = parse_flexible_string(entry.get("title").or_else(|| entry.get("itemTitle")))
            .unwrap_or_default();
        if ext_id.is_empty() && title.is_empty() {
            continue;
        }
        let price = parse_flexible_f64(
            entry
                .get("price")
                .or_else(|| entry.get("soldPrice"))
                .or_else(|| entry.get("priceText")),
        );
        let stock = entry
            .get("stock")
            .and_then(Value::as_i64)
            .map(|n| n as i32);
        let description = parse_flexible_string(
            entry
                .get("description")
                .or_else(|| entry.get("desc")),
        );
        let pic_url = parse_flexible_string(
            entry
                .get("pic_url")
                .or_else(|| entry.get("picUrl"))
                .or_else(|| entry.get("image")),
        );
        let status = parse_flexible_string(
            entry
                .get("status")
                .or_else(|| entry.get("itemStatus")),
        );
        out.push(SyncedRealProduct {
            external_item_id: ext_id,
            title,
            price,
            stock,
            description,
            pic_url,
            status,
        });
    }
    out
}

fn parse_synced_conversations(payload: &Value) -> Vec<SyncedRealConversation> {
    let Some(arr) = payload.get("conversations").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        if let Ok(conv) = serde_json::from_value::<SyncedRealConversation>(entry.clone()) {
            if !conv.external_session_id.trim().is_empty() || !conv.buyer_name.trim().is_empty() {
                out.push(conv);
                continue;
            }
        }
        let external_session_id = parse_flexible_string(
            entry
                .get("external_session_id")
                .or_else(|| entry.get("session_id"))
                .or_else(|| entry.get("sessionId"))
                .or_else(|| entry.get("cid")),
        )
        .unwrap_or_default();
        let buyer_name = parse_flexible_string(
            entry
                .get("buyer_name")
                .or_else(|| entry.get("buyerName"))
                .or_else(|| entry.get("nick")),
        )
        .unwrap_or_default();
        if external_session_id.is_empty() && buyer_name.is_empty() {
            continue;
        }
        let messages = entry
            .get("messages")
            .and_then(Value::as_array)
            .map(|msgs| {
                msgs.iter()
                    .filter_map(|m| {
                        let content = parse_flexible_string(m.get("content"))?;
                        let sender_type = parse_flexible_string(m.get("sender_type"))
                            .unwrap_or_else(|| "buyer".to_string());
                        let msg_type = parse_flexible_string(m.get("msg_type"));
                        let created_at = parse_flexible_string(m.get("created_at"));
                        Some(SyncedRealMessage {
                            sender_type,
                            content,
                            msg_type,
                            created_at,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        out.push(SyncedRealConversation {
            external_session_id,
            buyer_name,
            item_id: parse_flexible_string(
                entry.get("item_id").or_else(|| entry.get("itemId")),
            ),
            item_title: parse_flexible_string(
                entry.get("item_title").or_else(|| entry.get("itemTitle")),
            ),
            last_message: parse_flexible_string(
                entry
                    .get("last_message")
                    .or_else(|| entry.get("lastMessage")),
            ),
            unread_count: entry
                .get("unread_count")
                .or_else(|| entry.get("unreadCount"))
                .and_then(Value::as_i64)
                .map(|n| n as i32),
            messages,
        });
    }
    out
}

/// 供 `main.rs` 内置 WKWebView IPC 回调与集成测试直接调用的实时桥接事件统一处理器：
/// 完整闭环处理 `login_state`、`sync_products_result`、`sync_conversations_result`、
/// `incoming_live_message`、`send_message_result`、`polish_result`（以及兼容 `cookie_sync`）。
pub async fn process_bridge_event(state: Arc<AppState>, account_id: i64, payload: Value) {
    let event_type = payload
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();

    match event_type {
        "login_state" => {
            let logged_in = payload
                .get("logged_in")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let nick = parse_flexible_string(payload.get("nick"));
            let uid = parse_flexible_string(
                payload.get("uid").or_else(|| payload.get("userId")),
            );
            let url = parse_flexible_string(payload.get("url"));

            if logged_in {
                if nick.is_some() || uid.is_some() {
                    let _ = state.db.update_account_goofish_identity(
                        account_id,
                        nick.as_deref(),
                        uid.as_deref(),
                    );
                }
                if let Some(cookie) = parse_flexible_string(payload.get("cookie")) {
                    if let Ok(Some(curr)) = state.db.get_account(account_id) {
                        if curr.cookie.trim().is_empty() {
                            let _ = state.db.update_account(
                                account_id,
                                &UpdateAccountReq {
                                    cookie: Some(cookie),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                }
                state.browser.set_bridge_state(
                    account_id,
                    true,
                    Some(true),
                    url.clone(),
                );
                let listener_status =
                    state
                        .listener
                        .mark_bridge_connected(account_id, nick.as_deref(), true);

                if let Ok(Some(acc)) = state.db.get_account(account_id) {
                    let view = state.to_account_view(acc);
                    state.broadcast(
                        "account_updated",
                        json!({
                            "account_id": account_id,
                            "account": &view,
                            "listener_status": &listener_status,
                        }),
                    );
                }
                state.record_audit(
                    "bridge",
                    "info",
                    Some(account_id),
                    &format!(
                        "内置小窗桥接已确认闲鱼登录态（昵称：{}，UID：{}，模式：{}）",
                        nick.as_deref().unwrap_or("已登录账号"),
                        uid.as_deref().unwrap_or("-"),
                        listener_status.mode
                    ),
                    Some(json!({ "url": url, "nick": nick, "uid": uid })),
                );
            } else {
                state
                    .browser
                    .set_bridge_state(account_id, false, Some(false), url.clone());
                let listener_status = state.listener.mark_bridge_connected(account_id, None, false);
                if let Ok(Some(acc)) = state.db.get_account(account_id) {
                    let view = state.to_account_view(acc);
                    state.broadcast(
                        "account_updated",
                        json!({
                            "account_id": account_id,
                            "account": &view,
                            "listener_status": &listener_status,
                        }),
                    );
                }
            }
        }
        "sync_products_result" => {
            let clear_demo = payload
                .get("clear_demo")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let items = parse_synced_products(&payload);
            match state.db.upsert_real_products(account_id, &items, clear_demo) {
                Ok(synced) => {
                    let count = synced.len();
                    state.record_audit(
                        "bridge",
                        "info",
                        Some(account_id),
                        &format!(
                            "内置小窗成功同步 {count} 件真实闲鱼商品（clear_demo={clear_demo}）"
                        ),
                        Some(json!({
                            "synced_count": count,
                            "clear_demo": clear_demo,
                        })),
                    );
                    state.broadcast(
                        "product_updated",
                        json!({
                            "action": "real_sync",
                            "source": "real_sync",
                            "account_id": account_id,
                            "synced_count": count,
                            "count": count,
                            "clear_demo": clear_demo,
                        }),
                    );
                }
                Err(err) => {
                    state.record_audit(
                        "bridge",
                        "warn",
                        Some(account_id),
                        &format!("同步真实闲鱼商品入库失败：{err}"),
                        None,
                    );
                }
            }
        }
        "sync_conversations_result" => {
            let clear_demo = payload
                .get("clear_demo")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let convs = parse_synced_conversations(&payload);
            match state
                .db
                .upsert_real_conversations(account_id, &convs, clear_demo)
            {
                Ok(synced) => {
                    let count = synced.len();
                    state.record_audit(
                        "bridge",
                        "info",
                        Some(account_id),
                        &format!(
                            "内置小窗成功同步 {count} 条真实闲鱼会话（clear_demo={clear_demo}）"
                        ),
                        Some(json!({
                            "synced_count": count,
                            "clear_demo": clear_demo,
                        })),
                    );
                    state.broadcast(
                        "conversation_updated",
                        json!({
                            "action": "real_sync",
                            "source": "real_sync",
                            "account_id": account_id,
                            "synced_count": count,
                            "count": count,
                            "clear_demo": clear_demo,
                        }),
                    );
                    state.sync_window_unread_title();
                }
                Err(err) => {
                    state.record_audit(
                        "bridge",
                        "warn",
                        Some(account_id),
                        &format!("同步真实闲鱼聊天入库失败：{err}"),
                        None,
                    );
                }
            }
        }
        "incoming_live_message" => {
            let Some(content) = parse_flexible_string(payload.get("content")) else {
                return;
            };
            let session_id = parse_flexible_string(
                payload
                    .get("session_id")
                    .or_else(|| payload.get("external_session_id"))
                    .or_else(|| payload.get("sessionId")),
            );
            let buyer_name = parse_flexible_string(
                payload
                    .get("buyer_name")
                    .or_else(|| payload.get("buyerName")),
            )
            .unwrap_or_else(|| "闲鱼买家".to_string());
            let item_id = parse_flexible_string(
                payload.get("item_id").or_else(|| payload.get("itemId")),
            );
            let item_title = parse_flexible_string(
                payload
                    .get("item_title")
                    .or_else(|| payload.get("itemTitle")),
            );
            let skip_delay = payload
                .get("skip_delay")
                .and_then(Value::as_bool)
                .unwrap_or(true);

            let Ok(Some(account)) = state.db.get_account(account_id) else {
                return;
            };
            let Ok(conv) = state.db.find_or_create_real_conversation(
                account_id,
                session_id.as_deref(),
                &buyer_name,
                item_id.as_deref(),
                item_title.as_deref(),
            ) else {
                return;
            };

            if state
                .db
                .has_recent_duplicate_buyer_message(conv.id, &content, 3)
                .unwrap_or(false)
            {
                return;
            }

            let _ = run_incoming_reply_pipeline(
                &state,
                &account,
                conv,
                &buyer_name,
                &content,
                skip_delay,
                true,
            )
            .await;
        }
        "send_message_result" => {
            let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let detail = parse_flexible_string(
                payload.get("detail").or_else(|| payload.get("message")),
            )
            .unwrap_or_else(|| {
                if ok {
                    "内置小窗发送成功".to_string()
                } else {
                    "内置小窗发送失败".to_string()
                }
            });
            let buyer_name = parse_flexible_string(payload.get("buyer_name"));
            let session_id = parse_flexible_string(payload.get("session_id"));
            state.record_audit(
                "bridge",
                if ok { "info" } else { "warn" },
                Some(account_id),
                &format!(
                    "内置小窗真实发送结果（买家：{}）：[{}] {}",
                    buyer_name.as_deref().unwrap_or("-"),
                    if ok { "成功" } else { "失败" },
                    detail
                ),
                Some(json!({
                    "ok": ok,
                    "session_id": session_id,
                    "buyer_name": buyer_name,
                    "detail": detail,
                })),
            );
            state.broadcast(
                "bridge_send_result",
                json!({
                    "account_id": account_id,
                    "ok": ok,
                    "session_id": session_id,
                    "buyer_name": buyer_name,
                    "detail": detail,
                }),
            );
        }
        "polish_result" => {
            let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let product_id = payload.get("product_id").and_then(Value::as_i64);
            let external_item_id = parse_flexible_string(payload.get("external_item_id"));
            let message = parse_flexible_string(payload.get("message")).unwrap_or_else(|| {
                if ok {
                    "内置小窗真实擦亮成功".to_string()
                } else {
                    "内置小窗真实擦亮未完成".to_string()
                }
            });
            state.record_audit(
                "marketing",
                if ok { "info" } else { "warn" },
                Some(account_id),
                &format!(
                    "内置小窗真实擦亮回调（item={}）：[{}] {}",
                    external_item_id.as_deref().unwrap_or("-"),
                    if ok { "成功" } else { "失败" },
                    message
                ),
                Some(json!({
                    "ok": ok,
                    "product_id": product_id,
                    "external_item_id": external_item_id,
                    "message": message,
                })),
            );
            state.broadcast(
                "marketing_updated",
                json!({
                    "action": "real_polish_result",
                    "account_id": account_id,
                    "ok": ok,
                    "product_id": product_id,
                    "external_item_id": external_item_id,
                    "message": message,
                }),
            );
        }
        "publish_result" => {
            crate::auto_publish::handle_publish_result_event(state.as_ref(), account_id, &payload);
        }
        "cookie_sync" => {
            let url = parse_flexible_string(payload.get("url")).unwrap_or_default();
            let cookie = parse_flexible_string(payload.get("cookie")).unwrap_or_default();
            let (cookie_count, login_detected) =
                state
                    .browser
                    .on_ipc_cookie_report(account_id, url.clone(), cookie.clone());
            if cookie_count > 0 && !cookie.is_empty() {
                if let Ok(Some(updated)) = state.db.update_account(
                    account_id,
                    &UpdateAccountReq {
                        cookie: Some(cookie),
                        ..Default::default()
                    },
                ) {
                    let _ = state.listener.reload_if_running(&updated);
                    let view = state.to_account_view(updated);
                    state.broadcast("account_updated", json!({ "account": &view }));
                    state.record_audit(
                        "browser",
                        if login_detected { "info" } else { "warn" },
                        Some(account_id),
                        &format!(
                            "内置小窗实时回传 {} 项 Cookie（登录态：{}）",
                            cookie_count,
                            if login_detected { "已登录" } else { "待完善" }
                        ),
                        Some(json!({ "active_url": url, "cookie_count": cookie_count })),
                    );
                }
            }
        }
        _ => {}
    }
}

// ==================== AI Config Handlers ====================

async fn get_ai_config(State(state): State<Arc<AppState>>) -> ApiResult<Json<AIConfigView>> {
    let cfg = state.db.get_ai_config()?;
    Ok(Json(cfg.to_view()))
}

async fn put_ai_config(
    State(state): State<Arc<AppState>>,
    AppJson(mut cfg): AppJson<AIConfig>,
) -> ApiResult<Json<AIConfigView>> {
    let stored = state.db.get_stored_ai_config()?;

    // 脱敏留空/掩码保护：前端留空或提交含 `***` 的掩码时保留库中原 API Key
    let submitted_key = cfg.api_key.trim();
    if submitted_key == "__CLEAR__" {
        cfg.api_key = String::new();
    } else if is_masked_placeholder(submitted_key) {
        cfg.api_key = stored.api_key;
    } else {
        cfg.api_key = submitted_key.to_string();
    }

    cfg.provider = cfg.provider.trim().to_string();
    cfg.base_url = cfg.base_url.trim().to_string();
    cfg.model = cfg.model.trim().to_string();

    validate_ai_config(&cfg)?;

    let saved = state.db.save_ai_config(&cfg)?;
    let effective = saved.apply_env_overrides();
    state.record_audit(
        "config",
        "info",
        None,
        &format!(
            "更新 AI 配置（provider: {}, model: {}, timeout: {}s）",
            effective.provider, effective.model, effective.timeout_secs
        ),
        None,
    );
    Ok(Json(effective.to_view()))
}

async fn test_ai(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<AITestReq>,
) -> ApiResult<Json<AIReplyResult>> {
    let buyer_message = validate_message_text(&req.buyer_message, "测试消息")?;
    if let Some(ref u) = req.base_url {
        if !u.trim().is_empty() {
            validate_http_url(u, "测试 base_url")?;
        }
    }
    if let Some(pid) = req.product_id {
        if state.db.get_product(pid)?.is_none() {
            return Err(ApiError::not_found(format!("商品 {pid} 不存在")));
        }
    }

    let base_cfg = state.db.get_ai_config()?;
    let override_key = req
        .api_key
        .as_deref()
        .filter(|k| !is_masked_placeholder(k));
    let cfg = base_cfg.with_overrides(
        None,
        req.base_url.as_deref(),
        override_key,
        req.model.as_deref(),
    );
    let compliance_cfg = state.db.get_compliance_config()?;
    let product = match req.product_id {
        Some(pid) => state.db.get_product(pid)?,
        None => None,
    };
    let account_name = req.account_name.as_deref().unwrap_or("闲鱼1号-主力接单");
    let res = state
        .ai
        .generate_reply_with_context(
            &cfg,
            &buyer_message,
            &[],
            product.as_ref(),
            account_name,
            "",
            false,
            Some(&compliance_cfg),
            true,
        )
        .await;
    Ok(Json(res))
}

// ==================== Audit Logs / Compliance / Backup Handlers ====================

async fn list_audit_logs(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AuditLogFilterQuery>,
) -> ApiResult<Json<Vec<AuditLogRow>>> {
    let limit = q.limit.unwrap_or(100);
    let logs = state
        .db
        .list_audit_logs(q.category.as_deref(), q.level.as_deref(), limit)?;
    Ok(Json(logs))
}

async fn clear_audit_logs(State(state): State<Arc<AppState>>) -> ApiResult<Json<Value>> {
    let cleared = state.db.clear_audit_logs()?;
    Ok(Json(json!({ "cleared": cleared })))
}

async fn get_compliance_rules(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<ComplianceConfig>> {
    let cfg = state.db.get_compliance_config()?;
    Ok(Json(cfg))
}

async fn put_compliance_rules(
    State(state): State<Arc<AppState>>,
    AppJson(mut cfg): AppJson<ComplianceConfig>,
) -> ApiResult<Json<ComplianceConfig>> {
    let mode = cfg.mode.trim().to_ascii_lowercase();
    if !matches!(mode.as_str(), "replace" | "block") {
        return Err(ApiError::bad_request(
            "敏感词处理模式 mode 仅支持 replace 或 block",
        ));
    }
    cfg.mode = mode;
    if cfg.replacement.trim().is_empty() {
        cfg.replacement = "***".to_string();
    }
    cfg.custom_words = cfg
        .custom_words
        .into_iter()
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .collect();
    cfg.builtin_words = cfg
        .builtin_words
        .into_iter()
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .collect();

    let saved = state.db.save_compliance_config(&cfg)?;
    state.record_audit(
        "compliance",
        "info",
        None,
        &format!(
            "更新闲鱼防封敏感词规则（启用：{}，模式：{}，自定义词 {} 条）",
            saved.enabled,
            saved.mode,
            saved.custom_words.len()
        ),
        None,
    );
    Ok(Json(saved))
}

async fn check_compliance(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<ComplianceCheckReq>,
) -> ApiResult<Json<ComplianceCheckResp>> {
    if req.text.chars().count() > 8000 {
        return Err(ApiError::bad_request("待检测文本不能超过 8000 字符"));
    }
    let cfg = state.db.get_compliance_config()?;
    let (clean_text, filtered, hits) = apply_compliance_filter(&req.text, &cfg);
    Ok(Json(ComplianceCheckResp {
        clean_text,
        filtered,
        hits,
    }))
}

async fn export_backup(State(state): State<Arc<AppState>>) -> ApiResult<Json<BackupPayload>> {
    let payload = state.db.export_backup()?;
    state.record_audit(
        "backup",
        "info",
        None,
        &format!(
            "导出系统配置备份（账号 {} 个，商品 {} 个，订单 {} 条，话术 {} 条，规则 {} 条）",
            payload.accounts.len(),
            payload.products.len(),
            payload.orders.len(),
            payload.quick_replies.len(),
            payload.auto_reply_rules.len(),
        ),
        None,
    );
    Ok(Json(payload))
}

async fn import_backup(
    State(state): State<Arc<AppState>>,
    AppJson(payload): AppJson<BackupPayload>,
) -> ApiResult<Json<Value>> {
    for acc in &payload.accounts {
        validate_account_fields(
            &acc.name,
            &acc.remark,
            acc.slot_index.clamp(1, 50),
            &acc.proxy_url,
            &acc.cookie,
        )?;
    }
    for prod in &payload.products {
        let st = if prod.status.trim().is_empty() {
            "active"
        } else {
            prod.status.trim()
        };
        validate_product_fields(&prod.title, prod.price, prod.min_price, prod.stock, st)?;
    }
    validate_ai_config(&payload.ai_config)?;
    if let Some(ref mc) = payload.marketing_config {
        validate_marketing_config(mc)?;
    }

    let (accounts_imported, products_imported) = state.db.import_backup(&payload)?;
    state.record_audit(
        "backup",
        "warn",
        None,
        &format!(
            "导入恢复系统备份（账号 {accounts_imported} 个，商品 {products_imported} 个）"
        ),
        None,
    );
    state.broadcast("account_updated", json!({ "action": "backup_imported" }));
    state.sync_window_unread_title();
    Ok(Json(json!({
        "ok": true,
        "accounts_imported": accounts_imported,
        "products_imported": products_imported,
    })))
}

// ==================== Service Key & External v1 API ====================

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_provided_key(headers: &HeaderMap) -> Option<String> {
    if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        let trimmed = auth.trim();
        if let Some(rest) = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
        {
            let token = rest.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    None
}

pub(crate) fn verify_service_key(state: &AppState, headers: &HeaderMap) -> ApiResult<()> {
    let expected = state.db.get_or_init_service_api_key()?.api_key;
    match extract_provided_key(headers) {
        Some(provided) if constant_time_eq(provided.as_bytes(), expected.as_bytes()) => Ok(()),
        other => {
            let reason = if other.is_some() {
                "提供的密钥不匹配"
            } else {
                "未提供认证密钥头"
            };
            state.record_audit(
                "security",
                "warn",
                None,
                &format!("外部 v1 API 鉴权失败：{reason}"),
                None,
            );
            Err(ApiError::unauthorized(
                "鉴权失败：请在请求头携带有效的 X-API-Key 或 Authorization: Bearer <key>",
            ))
        }
    }
}

async fn get_service_key(State(state): State<Arc<AppState>>) -> ApiResult<Json<ServiceKeyInfo>> {
    let info = state.db.get_or_init_service_api_key()?;
    Ok(Json(info))
}

async fn rotate_service_key(State(state): State<Arc<AppState>>) -> ApiResult<Json<ServiceKeyInfo>> {
    if Database::is_service_api_key_env_overridden() {
        return Err(ApiError::conflict(
            "当前正在使用环境变量 XIANYU_SERVICE_API_KEY，无法在线轮换；请修改环境变量后重启服务",
        ));
    }
    let info = state
        .db
        .rotate_service_api_key()
        .map_err(ApiError::internal)?;
    state.record_audit("security", "warn", None, "已轮换外部后台服务 API Key", None);
    Ok(Json(info))
}

async fn run_external_reply(state: &AppState, req: &ExternalAIReplyReq) -> ApiResult<Value> {
    let buyer_msg_text = validate_message_text(&req.buyer_message, "buyer_message")?;

    if let Some(ref u) = req.base_url {
        if !u.trim().is_empty() {
            validate_http_url(u, "base_url")?;
        }
    }
    if let Some(pid) = req.product_id {
        if state.db.get_product(pid)?.is_none() {
            return Err(ApiError::not_found(format!("商品 {pid} 不存在")));
        }
    }

    let base_cfg = state.db.get_ai_config()?;
    let override_key = req
        .api_key
        .as_deref()
        .filter(|k| !is_masked_placeholder(k));
    let effective_cfg = base_cfg.with_overrides(
        req.provider.as_deref(),
        req.base_url.as_deref(),
        override_key,
        req.model.as_deref(),
    );
    let compliance_cfg = state.db.get_compliance_config()?;

    let save_to_conv = req.save_to_conversation.unwrap_or(true);
    let skip_delay = req.skip_delay.unwrap_or(true);

    if save_to_conv {
        if let Some(acc_id) = req.account_id {
            let account = state
                .db
                .get_account(acc_id)?
                .ok_or_else(|| ApiError::not_found(format!("账号 {acc_id} 不存在")))?;

            let buyer_name = req
                .buyer_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("API外部买家");

            let conv = state
                .db
                .find_or_create_conversation(account.id, buyer_name, req.product_id)?;

            let mut created_messages: Vec<Message> = Vec::new();

            let buyer_msg = state.db.add_message(
                conv.id,
                "buyer",
                &buyer_msg_text,
                "buyer_input",
                "",
                true,
            )?;
            state.broadcast(
                "message_created",
                json!({ "conversation_id": conv.id, "message": &buyer_msg }),
            );
            created_messages.push(buyer_msg);

            let history = state.db.list_messages(conv.id)?;
            let product = match conv.product_id {
                Some(pid) => state.db.get_product(pid)?,
                None => None,
            };
            let already_delivered = state
                .db
                .has_delivered_in_conversation(conv.id, conv.product_id)?;

            let ai_res = state
                .ai
                .generate_reply_with_context(
                    &effective_cfg,
                    &buyer_msg_text,
                    &history,
                    product.as_ref(),
                    &account.name,
                    &account.remark,
                    already_delivered,
                    Some(&compliance_cfg),
                    skip_delay,
                )
                .await;

            let meta_str = build_ai_message_meta(&ai_res);
            let saved_ai = state.db.add_message_with_meta(
                conv.id,
                "ai",
                &ai_res.reply,
                &ai_res.intent,
                &ai_res.engine_mode,
                false,
                Some(ai_res.latency_ms),
                ai_res.total_tokens,
                Some(&meta_str),
            )?;
            state.broadcast(
                "message_created",
                json!({ "conversation_id": conv.id, "message": &saved_ai }),
            );
            created_messages.push(saved_ai);

            record_ai_audit_events(state, account.id, conv.id, buyer_name, &ai_res);

            if !already_delivered
                && ai_res.should_deliver
                && account.auto_deliver
                && effective_cfg.auto_deliver_enabled
            {
                let delivery_text = ai_res
                    .delivery_text
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        product
                            .as_ref()
                            .map(|p| p.delivery_content.trim().to_string())
                            .filter(|s| !s.is_empty())
                    });

                if let Some(text) = delivery_text {
                    let deliv_meta = json!({ "product_id": conv.product_id }).to_string();
                    let saved_delivery = state.db.add_message_with_meta(
                        conv.id,
                        "system",
                        &text,
                        "auto_delivery",
                        &ai_res.engine_mode,
                        false,
                        None,
                        None,
                        Some(&deliv_meta),
                    )?;
                    state.broadcast(
                        "message_created",
                        json!({ "conversation_id": conv.id, "message": &saved_delivery }),
                    );
                    created_messages.push(saved_delivery);
                }
            }

            if ai_res.should_handoff {
                let _ = state.db.update_conversation(
                    conv.id,
                    &UpdateConversationReq {
                        status: Some("handoff".to_string()),
                        needs_reply: Some(true),
                        ..Default::default()
                    },
                )?;
            }

            let latest_conv = state.db.get_conversation(conv.id)?.unwrap_or(conv);
            state.broadcast(
                "conversation_updated",
                json!({ "conversation": &latest_conv }),
            );
            state.sync_window_unread_title();

            return Ok(json!({
                "ok": true,
                "conversation_id": latest_conv.id,
                "conversation": latest_conv,
                "ai_result": ai_res,
                "messages": created_messages,
            }));
        }
    }

    let (account_name, account_remark) = match req.account_id {
        Some(acc_id) => state
            .db
            .get_account(acc_id)?
            .map(|a| (a.name, a.remark))
            .unwrap_or_else(|| ("API外部调用".to_string(), String::new())),
        None => ("API外部调用".to_string(), String::new()),
    };
    let product = match req.product_id {
        Some(pid) => state.db.get_product(pid)?,
        None => None,
    };

    let ai_res = state
        .ai
        .generate_reply_with_context(
            &effective_cfg,
            &buyer_msg_text,
            &[],
            product.as_ref(),
            &account_name,
            &account_remark,
            false,
            Some(&compliance_cfg),
            skip_delay,
        )
        .await;

    Ok(json!({
        "ok": true,
        "conversation_id": Value::Null,
        "ai_result": ai_res,
        "messages": [],
    }))
}

async fn external_ai_reply(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    AppJson(req): AppJson<ExternalAIReplyReq>,
) -> ApiResult<Json<Value>> {
    verify_service_key(&state, &headers)?;
    let body = run_external_reply(&state, &req).await?;
    Ok(Json(body))
}

async fn external_ai_action(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    AppJson(req): AppJson<ExternalAIActionReq>,
) -> ApiResult<Json<Value>> {
    verify_service_key(&state, &headers)?;

    match req.action.trim() {
        "reply_and_deliver" => {
            let buyer_message = req
                .buyer_message
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| ApiError::bad_request("reply_and_deliver 需要提供 buyer_message"))?;
            let reply_req = ExternalAIReplyReq {
                account_id: req.account_id,
                buyer_name: req.buyer_name.clone(),
                buyer_message,
                product_id: req.product_id,
                save_to_conversation: Some(true),
                skip_delay: Some(true),
                base_url: req.base_url.clone(),
                api_key: req.api_key.clone(),
                model: req.model.clone(),
                provider: req.provider.clone(),
            };
            let mut val = run_external_reply(&state, &reply_req).await?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert("action".to_string(), json!("reply_and_deliver"));
            }
            Ok(Json(val))
        }
        "toggle_account_ai" => {
            let acc_id = req
                .account_id
                .ok_or_else(|| ApiError::bad_request("toggle_account_ai 需要提供 account_id"))?;
            let ai_enabled = req
                .ai_enabled
                .ok_or_else(|| ApiError::bad_request("toggle_account_ai 需要提供 ai_enabled"))?;
            let row = state
                .db
                .update_account(
                    acc_id,
                    &UpdateAccountReq {
                        ai_enabled: Some(ai_enabled),
                        ..Default::default()
                    },
                )?
                .ok_or_else(|| ApiError::not_found(format!("账号 {acc_id} 不存在")))?;
            let view = state.to_account_view(row);
            state.broadcast("account_updated", json!({ "account": &view }));
            Ok(Json(json!({
                "ok": true,
                "action": "toggle_account_ai",
                "account": view,
            })))
        }
        "update_llm_credentials" => {
            let mut cfg = state.db.get_stored_ai_config()?;
            if let Some(p) = req
                .provider
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cfg.provider = p.to_string();
            }
            if let Some(u) = req
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                validate_http_url(u, "base_url")?;
                cfg.base_url = u.to_string();
            }
            if let Some(k) = req.api_key.as_deref() {
                let trimmed = k.trim();
                if trimmed == "__CLEAR__" {
                    cfg.api_key = String::new();
                } else if !is_masked_placeholder(trimmed) {
                    cfg.api_key = trimmed.to_string();
                }
            }
            if let Some(m) = req
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cfg.model = m.to_string();
            }
            validate_ai_config(&cfg)?;
            let saved = state.db.save_ai_config(&cfg)?;
            let view = saved.apply_env_overrides().to_view();
            state.record_audit(
                "config",
                "info",
                None,
                &format!("通过外部 v1 API 更新 LLM 凭据（model: {}）", view.model),
                None,
            );
            Ok(Json(json!({
                "ok": true,
                "action": "update_llm_credentials",
                "ai_config": view,
            })))
        }
        "get_status" => {
            let db_stats = state.db.get_db_stats()?;
            let stats = DashboardStats {
                total_accounts: db_stats.total_accounts,
                ai_enabled_accounts: db_stats.ai_enabled_accounts,
                running_browsers: state.browser.count_running(),
                running_listeners: state.listener.count_running(),
                total_conversations: db_stats.total_conversations,
                unread_messages: db_stats.unread_messages,
                total_messages: db_stats.total_messages,
                ai_replies: db_stats.ai_replies,
            };
            let accounts: Vec<AccountView> = state
                .db
                .list_accounts()?
                .into_iter()
                .map(|r| state.to_account_view(r))
                .collect();
            let cfg_view = state.db.get_ai_config()?.to_view();
            Ok(Json(json!({
                "ok": true,
                "action": "get_status",
                "stats": stats,
                "accounts": accounts,
                "ai_config": cfg_view,
            })))
        }
        "polish_all" => {
            if let Some(aid) = req.account_id {
                if state.db.get_account(aid)?.is_none() {
                    return Err(ApiError::not_found(format!("账号 {aid} 不存在")));
                }
            }
            let cfg = state.db.get_marketing_config()?;
            let force = req
                .buyer_message
                .as_deref()
                .map(|s| s.trim().eq_ignore_ascii_case("force"))
                .unwrap_or(false);
            let result = state.db.polish_products_batch(
                req.account_id,
                "batch",
                force,
                cfg.polish_interval_hours,
                cfg.polish_daily_limit,
            )?;
            for log in &result.logs {
                if log.status == "success" {
                    if let Ok(Some(prod)) = state.db.get_product(log.product_id) {
                        if let Some(ext_id) = prod
                            .external_item_id
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            if state.is_account_bridge_online(prod.account_id)
                                || is_native_gui_attached()
                            {
                                let _ = dispatch_window_command(WindowCommand::PolishRealProduct {
                                    account_id: prod.account_id,
                                    product_id: prod.id,
                                    external_item_id: ext_id.to_string(),
                                });
                            }
                        }
                    }
                }
            }
            state.record_audit(
                "external_api",
                "info",
                req.account_id,
                &format!("通过外部 v1 API 触发全店一键擦亮：{}", result.message),
                Some(json!({
                    "account_id": req.account_id,
                    "force": force,
                    "polished_count": result.polished_count,
                    "skipped_count": result.skipped_count,
                })),
            );
            state.broadcast(
                "product_updated",
                json!({
                    "action": "polish_all",
                    "account_id": req.account_id,
                    "polished_count": result.polished_count,
                }),
            );
            state.broadcast(
                "marketing_updated",
                json!({
                    "action": "polish_all",
                    "source": "external_v1",
                    "account_id": req.account_id,
                    "polished_count": result.polished_count,
                    "skipped_count": result.skipped_count,
                }),
            );
            Ok(Json(json!({
                "ok": result.ok,
                "action": "polish_all",
                "polished_count": result.polished_count,
                "skipped_count": result.skipped_count,
                "logs": &result.logs,
                "message": &result.message,
                "result": &result,
            })))
        }
        other => Err(ApiError::bad_request(format!(
            "不支持的 action: '{other}'（可选: reply_and_deliver | toggle_account_ai | update_llm_credentials | get_status | polish_all）"
        ))),
    }
}
