use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::{AppJson, AppState, OptionalAppJson};
use crate::native_webview::{
    deterministic_data_store_id, dispatch_window_command, PublishPayload, WindowCommand,
};

pub const DEFAULT_PUBLISH_URL: &str = "https://www.goofish.com/publish";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoPublishConfig {
    pub account_id: i64,
    pub interval_min_sec: u64,
    pub interval_max_sec: u64,
    pub auto_submit: bool,
    pub publish_url: String,
    pub open_window_if_closed: bool,
}

impl Default for AutoPublishConfig {
    fn default() -> Self {
        Self {
            account_id: 1,
            interval_min_sec: 180,
            interval_max_sec: 360,
            auto_submit: true,
            publish_url: DEFAULT_PUBLISH_URL.to_string(),
            open_window_if_closed: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublishTaskItem {
    pub id: u64,
    pub product_id: i64,
    pub title: String,
    pub description: String,
    pub price: f64,
    pub image_path: Option<String>,
    pub status: String, // queued | publishing | published | needs_manual | failed | cancelled
    pub message: String,
    pub dispatched_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoPublishStatus {
    pub running: bool,
    pub paused: bool,
    pub config: AutoPublishConfig,
    pub items: Vec<PublishTaskItem>,
    pub current_index: Option<usize>,
    pub next_run_at: Option<String>,
    pub next_wait_secs: Option<u64>,
    pub published_count: usize,
    pub queued_count: usize,
    pub needs_manual_count: usize,
    pub failed_count: usize,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct StartPublishQueueReq {
    pub account_id: Option<i64>,
    pub product_ids: Option<Vec<i64>>,
    pub interval_min_sec: Option<u64>,
    pub interval_max_sec: Option<u64>,
    pub auto_submit: Option<bool>,
    pub start_immediately: Option<bool>,
    pub publish_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct UpdatePublishConfigReq {
    pub account_id: Option<i64>,
    pub interval_min_sec: Option<u64>,
    pub interval_max_sec: Option<u64>,
    pub auto_submit: Option<bool>,
    pub publish_url: Option<String>,
    pub open_window_if_closed: Option<bool>,
}

#[derive(Debug, Default)]
struct InternalQueueState {
    running: bool,
    paused: bool,
    config: AutoPublishConfig,
    items: Vec<PublishTaskItem>,
    next_task_id: u64,
    next_run_at: Option<DateTime<Utc>>,
}

static PUBLISH_QUEUE: OnceLock<Arc<Mutex<InternalQueueState>>> = OnceLock::new();

fn queue_store() -> &'static Arc<Mutex<InternalQueueState>> {
    PUBLISH_QUEUE.get_or_init(|| {
        Arc::new(Mutex::new(InternalQueueState {
            running: false,
            paused: false,
            config: AutoPublishConfig::default(),
            items: Vec::new(),
            next_task_id: 1,
            next_run_at: None,
        }))
    })
}

fn lock_queue() -> std::sync::MutexGuard<'static, InternalQueueState> {
    queue_store()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn snapshot_locked(q: &InternalQueueState) -> AutoPublishStatus {
    let now = Utc::now();
    let current_index = q
        .items
        .iter()
        .position(|it| it.status == "publishing" || it.status == "queued");
    let published_count = q.items.iter().filter(|it| it.status == "published").count();
    let queued_count = q.items.iter().filter(|it| it.status == "queued").count();
    let needs_manual_count = q
        .items
        .iter()
        .filter(|it| it.status == "needs_manual")
        .count();
    let failed_count = q.items.iter().filter(|it| it.status == "failed").count();

    let next_wait_secs = if q.running && !q.paused && queued_count > 0 {
        q.next_run_at.map(|ts| {
            let diff = (ts - now).num_seconds();
            if diff > 0 {
                diff as u64
            } else {
                0
            }
        })
    } else {
        None
    };

    AutoPublishStatus {
        running: q.running,
        paused: q.paused,
        config: q.config.clone(),
        items: q.items.clone(),
        current_index,
        next_run_at: q.next_run_at.map(|ts| ts.to_rfc3339()),
        next_wait_secs,
        published_count,
        queued_count,
        needs_manual_count,
        failed_count,
    }
}

pub fn get_queue_status() -> AutoPublishStatus {
    let q = lock_queue();
    snapshot_locked(&q)
}

fn validate_interval(min_sec: u64, max_sec: u64) -> Result<(), String> {
    if !(5..=86_400).contains(&min_sec) {
        return Err("最小发送间隔必须在 5~86400 秒之间".to_string());
    }
    if !(5..=86_400).contains(&max_sec) {
        return Err("最大发送间隔必须在 5~86400 秒之间".to_string());
    }
    if max_sec < min_sec {
        return Err("最大发送间隔不能小于最小发送间隔".to_string());
    }
    Ok(())
}

fn validate_publish_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_PUBLISH_URL.to_string());
    }
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("发布页 URL 必须以 http:// 或 https:// 开头".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn resolve_product_image_bytes(
    state: &AppState,
    pic_url: Option<&str>,
) -> Option<(String, String)> {
    let raw = pic_url?.trim();
    if raw.is_empty() || raw.starts_with("http://") || raw.starts_with("https://") {
        return None;
    }
    let candidate = if let Some(rel) = raw.strip_prefix('/') {
        state.web_dir.join(rel)
    } else {
        PathBuf::from(raw)
    };
    let bytes = std::fs::read(&candidate).ok()?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let name = candidate
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cover.png")
        .to_string();
    Some((name, encode_base64(&bytes)))
}

fn sample_next_wait_secs(min_sec: u64, max_sec: u64) -> u64 {
    if max_sec <= min_sec {
        return min_sec;
    }
    rand::thread_rng().gen_range(min_sec..=max_sec)
}

fn broadcast_queue(state: &AppState, status: &AutoPublishStatus) {
    state.broadcast("publish_queue_updated", json!(status));
}

/// 供 `api.rs::process_bridge_event` 处理来自内置 WKWebView 的 `publish_result` 回执
pub fn handle_publish_result_event(state: &AppState, account_id: i64, payload: &Value) {
    let task_id = payload.get("task_id").and_then(Value::as_u64);
    let product_id = payload.get("product_id").and_then(Value::as_i64);
    let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(false);
    let needs_manual = payload
        .get("needs_manual")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pause_queue = payload
        .get("pause_queue")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let message = payload
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if ok {
            "内置小窗已自动填入并提交发布"
        } else if needs_manual {
            "主图、文案与价格已自动填入，请在内置小窗核对类目/滑块并点击发布"
        } else {
            "内置小窗自动发布未完成"
        })
        .to_string();

    let status_snapshot = {
        let mut q = lock_queue();
        let target_idx = q.items.iter().position(|it| {
            task_id.map(|tid| it.id == tid).unwrap_or(false)
                || (task_id.is_none()
                    && product_id.map(|pid| it.product_id == pid).unwrap_or(false)
                    && it.status == "publishing")
        });
        if let Some(idx) = target_idx {
            let item = &mut q.items[idx];
            item.status = if ok {
                "published".to_string()
            } else if needs_manual {
                "needs_manual".to_string()
            } else {
                "failed".to_string()
            };
            item.message = message.clone();
            item.finished_at = Some(Utc::now().to_rfc3339());
        }
        if pause_queue {
            q.paused = true;
        }
        let remaining = q.items.iter().any(|it| it.status == "queued");
        if !remaining {
            q.running = false;
            q.next_run_at = None;
        }
        snapshot_locked(&q)
    };

    state.record_audit(
        "publish",
        if ok { "info" } else { "warn" },
        Some(account_id),
        &format!(
            "定时上架任务回执 (task={:?}, product={:?}): {}",
            task_id, product_id, message
        ),
        Some(json!({
            "task_id": task_id,
            "product_id": product_id,
            "ok": ok,
            "needs_manual": needs_manual,
            "message": message,
        })),
    );
    broadcast_queue(state, &status_snapshot);
}

/// 后台 Tokio 间隔自动上架调度器（每秒巡检一次队列并按随机安全间隔依次派发至内置小窗）
pub fn spawn_auto_publish_scheduler(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            ticker.tick().await;

            // 检查是否到达下一次发送时间
            let due_task: Option<(AutoPublishConfig, PublishTaskItem, AutoPublishStatus)> = {
                let mut q = lock_queue();
                if !q.running || q.paused {
                    None
                } else {
                    let now = Utc::now();
                    let is_due = q.next_run_at.map(|ts| now >= ts).unwrap_or(true);
                    if !is_due {
                        None
                    } else if let Some(idx) = q.items.iter().position(|it| it.status == "queued") {
                        q.items[idx].status = "publishing".to_string();
                        q.items[idx].dispatched_at = Some(now.to_rfc3339());
                        q.items[idx].message =
                            "已下发至内置小窗，正在自动填充主图、文案与价格...".to_string();
                        let picked = q.items[idx].clone();
                        let cfg = q.config.clone();

                        // 规划下一条任务的随机防风控等待时间
                        let has_more = q.items.iter().any(|it| it.status == "queued");
                        if has_more {
                            let wait_secs =
                                sample_next_wait_secs(cfg.interval_min_sec, cfg.interval_max_sec);
                            q.next_run_at = Some(now + ChronoDuration::seconds(wait_secs as i64));
                        } else {
                            q.next_run_at = None;
                        }
                        Some((cfg, picked, snapshot_locked(&q)))
                    } else {
                        q.running = false;
                        q.next_run_at = None;
                        None
                    }
                }
            };

            let Some((cfg, task, snap)) = due_task else {
                continue;
            };

            broadcast_queue(&state, &snap);

            // 若内置小窗未开且允许自动拉起，则先打开该账号的内置闲鱼小窗（直接进发布页）
            let account_id = cfg.account_id;
            let was_running = state.browser.is_window_running(account_id);
            if !was_running && cfg.open_window_if_closed {
                if let Ok(Some(acc)) = state.db.get_account(account_id) {
                    let _ = state.browser.launch_account_window(
                        acc.id,
                        &acc.name,
                        acc.slot_index,
                        &acc.proxy_url,
                        Some(&cfg.publish_url),
                    );
                    let _ = dispatch_window_command(WindowCommand::OpenAccountWindow {
                        account_id: acc.id,
                        account_name: acc.name.clone(),
                        slot_index: acc.slot_index,
                        proxy_url: acc.proxy_url.clone(),
                        url: cfg.publish_url.clone(),
                        data_store_id: deterministic_data_store_id(acc.id),
                    });
                    // 给内置 WKWebView 几秒加载发布页 DOM
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
            }

            let image_bundle = resolve_product_image_bytes(&state, task.image_path.as_deref());
            let (image_name, image_base64) = match image_bundle {
                Some((n, b)) => (Some(n), Some(b)),
                None => (None, None),
            };

            let dispatched = dispatch_window_command(WindowCommand::PublishRealProduct(
                Box::new(PublishPayload {
                    account_id,
                    task_id: task.id,
                    product_id: task.product_id,
                    title: task.title.clone(),
                    description: task.description.clone(),
                    price: task.price,
                    image_name,
                    image_base64,
                    auto_submit: cfg.auto_submit,
                    publish_url: cfg.publish_url.clone(),
                }),
            ));

            state.record_audit(
                "publish",
                "info",
                Some(account_id),
                &format!(
                    "间隔自动上架已派发第 #{} 条「{}」（¥{:.2}，下发状态: {}）",
                    task.id,
                    task.title,
                    task.price,
                    if dispatched {
                        "已送达内置小窗"
                    } else {
                        "无头/测试模式已记录"
                    }
                ),
                Some(json!({
                    "task_id": task.id,
                    "product_id": task.product_id,
                    "dispatched": dispatched,
                    "interval_range": [cfg.interval_min_sec, cfg.interval_max_sec],
                })),
            );

            // 若无 GUI 窗口挂载（例如 headless 测试），标记状态说明避免永久停留在 publishing
            if !dispatched {
                let updated_snap = {
                    let mut q = lock_queue();
                    if let Some(it) = q.items.iter_mut().find(|x| x.id == task.id) {
                        it.status = "needs_manual".to_string();
                        it.message =
                            "当前处于 Headless 模式，未挂载原生桌面小窗；桌面窗口模式下将自动填图发品"
                                .to_string();
                        it.finished_at = Some(Utc::now().to_rfc3339());
                    }
                    if !q.items.iter().any(|x| x.status == "queued") {
                        q.running = false;
                        q.next_run_at = None;
                    }
                    snapshot_locked(&q)
                };
                broadcast_queue(&state, &updated_snap);
            }
        }
    })
}

// ==================== REST Handlers ====================

async fn api_get_queue() -> Json<AutoPublishStatus> {
    Json(get_queue_status())
}

async fn api_update_config(
    State(state): State<Arc<AppState>>,
    AppJson(req): AppJson<UpdatePublishConfigReq>,
) -> Result<Json<AutoPublishStatus>, (StatusCode, Json<Value>)> {
    let status = {
        let mut q = lock_queue();
        let next_min = req.interval_min_sec.unwrap_or(q.config.interval_min_sec);
        let next_max = req.interval_max_sec.unwrap_or(q.config.interval_max_sec);
        if let Err(err) = validate_interval(next_min, next_max) {
            return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": err }))));
        }
        if let Some(ref url) = req.publish_url {
            match validate_publish_url(url) {
                Ok(valid) => q.config.publish_url = valid,
                Err(err) => return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": err })))),
            }
        }
        if let Some(acc_id) = req.account_id {
            q.config.account_id = acc_id;
        }
        q.config.interval_min_sec = next_min;
        q.config.interval_max_sec = next_max;
        if let Some(auto_submit) = req.auto_submit {
            q.config.auto_submit = auto_submit;
        }
        if let Some(open_win) = req.open_window_if_closed {
            q.config.open_window_if_closed = open_win;
        }
        snapshot_locked(&q)
    };
    broadcast_queue(&state, &status);
    Ok(Json(status))
}

async fn api_start_queue(
    State(state): State<Arc<AppState>>,
    OptionalAppJson(req): OptionalAppJson<StartPublishQueueReq>,
) -> Result<Json<AutoPublishStatus>, (StatusCode, Json<Value>)> {
    let account_id = req.account_id.unwrap_or(1);
    let account = state
        .db
        .get_account(account_id)
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("database error: {e}") })),
            )
        })?
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("账号 {account_id} 不存在") })),
            )
        })?;

    let all_products = state.db.list_products(None).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("database error: {e}") })),
        )
    })?;

    let selected: Vec<_> = if let Some(ref ids) = req.product_ids {
        if ids.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "product_ids 不能为空" })),
            ));
        }
        all_products
            .into_iter()
            .filter(|p| ids.contains(&p.id))
            .collect()
    } else {
        // 默认选中该店铺所有手工/待上架商品（未绑定真实 external_item_id 且在售）
        all_products
            .into_iter()
            .filter(|p| {
                p.account_id == account.id
                    && p.status == "active"
                    && p.source == "manual"
                    && p.external_item_id
                        .as_deref()
                        .map(|s| s.trim().is_empty())
                        .unwrap_or(true)
            })
            .collect()
    };

    if selected.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "没有找到可上架的待发布商品（请先新增商品或勾选目标商品）" })),
        ));
    }

    let status = {
        let mut q = lock_queue();
        let next_min = req.interval_min_sec.unwrap_or(q.config.interval_min_sec);
        let next_max = req.interval_max_sec.unwrap_or(q.config.interval_max_sec);
        if let Err(err) = validate_interval(next_min, next_max) {
            return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": err }))));
        }
        let publish_url = match req.publish_url.as_deref() {
            Some(u) => validate_publish_url(u)
                .map_err(|err| (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))))?,
            None => q.config.publish_url.clone(),
        };

        q.config.account_id = account.id;
        q.config.interval_min_sec = next_min;
        q.config.interval_max_sec = next_max;
        if let Some(auto_submit) = req.auto_submit {
            q.config.auto_submit = auto_submit;
        }
        q.config.publish_url = publish_url;

        q.items.clear();
        for prod in selected {
            let tid = q.next_task_id;
            q.next_task_id += 1;
            q.items.push(PublishTaskItem {
                id: tid,
                product_id: prod.id,
                title: prod.title,
                description: prod.description,
                price: prod.price,
                image_path: prod.pic_url,
                status: "queued".to_string(),
                message: "等待按安全间隔自动发送".to_string(),
                dispatched_at: None,
                finished_at: None,
            });
        }

        q.running = true;
        q.paused = false;
        let now = Utc::now();
        if req.start_immediately.unwrap_or(true) {
            q.next_run_at = Some(now);
        } else {
            let wait = sample_next_wait_secs(next_min, next_max);
            q.next_run_at = Some(now + ChronoDuration::seconds(wait as i64));
        }
        snapshot_locked(&q)
    };

    state.record_audit(
        "publish",
        "info",
        Some(account.id),
        &format!(
            "已启动定时/间隔自动上架队列：共 {} 件商品，间隔 {}~{} 秒",
            status.items.len(),
            status.config.interval_min_sec,
            status.config.interval_max_sec
        ),
        None,
    );
    broadcast_queue(&state, &status);
    Ok(Json(status))
}

async fn api_pause_queue(State(state): State<Arc<AppState>>) -> Json<AutoPublishStatus> {
    let status = {
        let mut q = lock_queue();
        q.paused = true;
        snapshot_locked(&q)
    };
    broadcast_queue(&state, &status);
    Json(status)
}

async fn api_resume_queue(State(state): State<Arc<AppState>>) -> Json<AutoPublishStatus> {
    let status = {
        let mut q = lock_queue();
        if q.items.iter().any(|it| it.status == "queued") {
            q.running = true;
            q.paused = false;
            if q.next_run_at.is_none() {
                q.next_run_at = Some(Utc::now());
            }
        }
        snapshot_locked(&q)
    };
    broadcast_queue(&state, &status);
    Json(status)
}

async fn api_trigger_now(State(state): State<Arc<AppState>>) -> Json<AutoPublishStatus> {
    let status = {
        let mut q = lock_queue();
        if q.items.iter().any(|it| it.status == "queued") {
            q.running = true;
            q.paused = false;
            q.next_run_at = Some(Utc::now());
        }
        snapshot_locked(&q)
    };
    broadcast_queue(&state, &status);
    Json(status)
}

async fn api_cancel_queue(State(state): State<Arc<AppState>>) -> Json<AutoPublishStatus> {
    let status = {
        let mut q = lock_queue();
        q.running = false;
        q.paused = false;
        q.next_run_at = None;
        for it in &mut q.items {
            if it.status == "queued" {
                it.status = "cancelled".to_string();
                it.message = "已手动取消队列发送".to_string();
            }
        }
        snapshot_locked(&q)
    };
    broadcast_queue(&state, &status);
    Json(status)
}

pub fn build_auto_publish_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/publish-queue", get(api_get_queue))
        .route("/api/publish-queue/config", put(api_update_config))
        .route("/api/publish-queue/start", post(api_start_queue))
        .route("/api/publish-queue/pause", post(api_pause_queue))
        .route("/api/publish-queue/resume", post(api_resume_queue))
        .route("/api/publish-queue/trigger-now", post(api_trigger_now))
        .route("/api/publish-queue/cancel", post(api_cancel_queue))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64_and_interval_validation() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"hello rust"), "aGVsbG8gcnVzdA==");

        assert!(validate_interval(180, 360).is_ok());
        assert!(validate_interval(3, 10).is_err());
        assert!(validate_interval(300, 100).is_err());
    }
}
