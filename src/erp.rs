use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Arc;

use axum::async_trait;
use axum::body::Bytes;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path as AxumPath, Query, Request, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use chrono::{Days, Utc};
use rand::Rng;
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::AppState;
use crate::db::Database;

// ==================== Constants & Error / Extractors ====================

const VALID_REFUND_TYPES: &[&str] = &["refund_only", "return_refund"];
const VALID_REFUND_STATUSES: &[&str] = &[
    "pending",
    "return_requested",
    "agreed",
    "rejected",
    "closed",
];
const VALID_MIGRATE_PRICE_MODES: &[&str] = &["keep", "percent", "delta"];
const VALID_WORRY_FREE_STRATEGIES: &[&str] =
    &["fixed", "follow_market", "step_down", "margin_guard"];
const VALID_FLASH_SALE_STATUSES: &[&str] = &["scheduled", "active", "ended", "paused"];
const VALID_CARD_CODE_STATUSES: &[&str] = &["available", "used", "trashed"];
const VALID_WEBHOOK_EVENTS: &[&str] = &[
    "order.created",
    "order.paid",
    "order.shipped",
    "order.completed",
    "refund.created",
    "refund.updated",
    "card.dispatched",
    "product.updated",
    "message.received",
];

const SETTING_OPEN_WEBHOOK: &str = "erp_open_webhook";
const SETTING_OPEN_IP_WHITELIST: &str = "erp_open_ip_whitelist";

const DEFAULT_CARD_TEMPLATE_CONTENT: &str =
    "亲爱的 {buyer_name}，感谢拍下【{product_title}】（订单号：{order_no}）！\n您的专属激活码如下：\n{card_code}\n请妥善保存，如遇兑换问题随时联系在线客服~";

#[derive(Debug)]
struct ErpError {
    status: StatusCode,
    message: String,
}

impl ErpError {
    fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }

    fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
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

impl IntoResponse for ErpError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

type ErpResult<T> = Result<T, ErpError>;

struct ErpJson<T>(T);

#[async_trait]
impl<S, T> FromRequest<S> for ErpJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = ErpError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(val)) => Ok(ErpJson(val)),
            Err(rej) => Err(ErpError::bad_request(format!(
                "请求 JSON 格式或参数无效：{}",
                rej.body_text()
            ))),
        }
    }
}

struct OptionalErpJson<T>(T);

#[async_trait]
impl<S, T> FromRequest<S> for OptionalErpJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Default,
{
    type Rejection = ErpError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|e| ErpError::bad_request(format!("读取请求体失败：{e}")))?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(OptionalErpJson(T::default()));
        }
        let val = serde_json::from_slice::<T>(&bytes)
            .map_err(|e| ErpError::bad_request(format!("请求 JSON 格式或参数无效：{e}")))?;
        Ok(OptionalErpJson(val))
    }
}

struct ErpPath<T>(T);

#[async_trait]
impl<S, T> FromRequestParts<S> for ErpPath<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
    AxumPath<T>: FromRequestParts<S, Rejection = PathRejection>,
{
    type Rejection = ErpError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match AxumPath::<T>::from_request_parts(parts, state).await {
            Ok(AxumPath(val)) => Ok(ErpPath(val)),
            Err(rej) => Err(ErpError::bad_request(format!(
                "路径参数无效：{}",
                rej.body_text()
            ))),
        }
    }
}

struct ErpQuery<T>(T);

#[async_trait]
impl<S, T> FromRequestParts<S> for ErpQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned + Send,
    Query<T>: FromRequestParts<S, Rejection = QueryRejection>,
{
    type Rejection = ErpError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(val)) => Ok(ErpQuery(val)),
            Err(rej) => Err(ErpError::bad_request(format!(
                "查询参数无效：{}",
                rej.body_text()
            ))),
        }
    }
}

fn db_exec<T, F>(db: &Database, f: F) -> ErpResult<T>
where
    F: FnOnce(&Connection) -> rusqlite::Result<ErpResult<T>>,
{
    match db.with_conn(f) {
        Ok(inner) => inner,
        Err(err) => Err(ErpError::internal(format!("database error: {err}"))),
    }
}

// ==================== Pure-Rust Utilities & Crypto (SHA-256 / HMAC-SHA256) ====================

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn random_hex(hex_len: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut rng = rand::thread_rng();
    let mut out = String::with_capacity(hex_len);
    for _ in 0..hex_len {
        let idx = rng.gen_range(0..16);
        out.push(HEX[idx] as char);
    }
    out
}

fn generate_code_no(prefix: &str) -> String {
    let ts = Utc::now().format("%Y%m%d%H%M%S");
    let suffix: u32 = rand::thread_rng().gen_range(1000..=9999);
    format!("{prefix}{ts}{suffix}")
}

fn mask_secret(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 10 {
        "***".to_string()
    } else {
        let head: String = chars.iter().take(8).collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}****{tail}")
    }
}

fn validate_http_url(raw: &str, label: &str) -> ErpResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ErpError::bad_request(format!("{label} 不能为空")));
    }
    if trimmed.len() > 1024 {
        return Err(ErpError::bad_request(format!(
            "{label} 长度不能超过 1024 字符"
        )));
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ErpError::bad_request(format!(
            "{label} 不能包含空白或控制字符"
        )));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ErpError::bad_request(format!(
            "{label} 仅支持 http:// 或 https:// 协议"
        )));
    }
    let after_scheme = trimmed.split_once("://").map(|(_, r)| r).unwrap_or("");
    let host_part = after_scheme.split('/').next().unwrap_or("");
    if host_part.is_empty() || host_part.starts_with(':') || host_part.ends_with('@') {
        return Err(ErpError::bad_request(format!("{label} 缺少有效主机地址")));
    }
    Ok(trimmed.to_string())
}

fn validate_ip_or_cidr(raw: &str) -> ErpResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ErpError::bad_request("IP 地址项不能为空"));
    }
    if let Some((ip_part, prefix_part)) = trimmed.split_once('/') {
        let ip = IpAddr::from_str(ip_part)
            .map_err(|_| ErpError::bad_request(format!("非法 IP 地址：{trimmed}")))?;
        let prefix: u8 = prefix_part
            .parse()
            .map_err(|_| ErpError::bad_request(format!("非法 CIDR 前缀：{trimmed}")))?;
        let max_prefix = match ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if prefix > max_prefix {
            return Err(ErpError::bad_request(format!(
                "CIDR 前缀越界（0~{max_prefix}）：{trimmed}"
            )));
        }
        Ok(format!("{ip}/{prefix}"))
    } else {
        let ip = IpAddr::from_str(trimmed)
            .map_err(|_| ErpError::bad_request(format!("非法 IP 地址：{trimmed}")))?;
        Ok(ip.to_string())
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// FIPS 180-4 SHA-256 (纯 Rust 零额外依赖实现)
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().take(16).zip(chunk.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for (&k_val, &w_val) in K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k_val)
                .wrapping_add(w_val);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (idx, word) in h.iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// RFC 2104 HMAC-SHA256 hex digest
fn hmac_sha256_hex(secret: &[u8], message: &[u8]) -> String {
    let mut key_block = [0u8; 64];
    if secret.len() > 64 {
        let hashed = sha256(secret);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for ((ip, op), &kb) in ipad.iter_mut().zip(opad.iter_mut()).zip(key_block.iter()) {
        *ip ^= kb;
        *op ^= kb;
    }

    let mut inner_input = Vec::with_capacity(64 + message.len());
    inner_input.extend_from_slice(&ipad);
    inner_input.extend_from_slice(message);
    let inner_hash = sha256(&inner_input);

    let mut outer_input = Vec::with_capacity(64 + 32);
    outer_input.extend_from_slice(&opad);
    outer_input.extend_from_slice(&inner_hash);
    let digest = sha256(&outer_input);

    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn account_exists(conn: &Connection, account_id: i64) -> rusqlite::Result<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM accounts WHERE id = ?1",
            params![account_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

fn product_exists(conn: &Connection, product_id: i64) -> rusqlite::Result<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM products WHERE id = ?1",
            params![product_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(exists.is_some())
}

// ==================== Models ====================

// --- 1. Refunds & Migrate ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefundOrder {
    pub id: i64,
    pub refund_no: String,
    pub order_id: Option<i64>,
    pub order_no: String,
    pub account_id: i64,
    pub account_name: String,
    pub buyer_name: String,
    pub product_title: String,
    pub refund_type: String,
    pub refund_amount: f64,
    pub reason: String,
    pub status: String,
    pub return_address: String,
    pub seller_note: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RefundListQuery {
    status: Option<String>,
    refund_type: Option<String>,
    account_id: Option<i64>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateRefundReq {
    #[serde(default)]
    order_id: Option<i64>,
    #[serde(default)]
    order_no: Option<String>,
    #[serde(default)]
    account_id: Option<i64>,
    #[serde(default)]
    buyer_name: Option<String>,
    #[serde(default)]
    product_title: Option<String>,
    #[serde(default)]
    refund_type: Option<String>,
    #[serde(default)]
    refund_amount: Option<f64>,
    reason: String,
    #[serde(default)]
    return_address: Option<String>,
    #[serde(default)]
    seller_note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RefundProcessReq {
    action: String,
    #[serde(default)]
    return_address: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    seller_note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MigrateProductsReq {
    source_account_id: i64,
    target_account_ids: Vec<i64>,
    #[serde(default)]
    product_ids: Option<Vec<i64>>,
    #[serde(default)]
    title_prefix: Option<String>,
    #[serde(default)]
    title_suffix: Option<String>,
    #[serde(default)]
    price_mode: Option<String>,
    #[serde(default)]
    price_value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrateItemResult {
    pub source_product_id: i64,
    pub target_account_id: i64,
    pub target_account_name: String,
    pub new_product_id: Option<i64>,
    pub title: String,
    pub price: f64,
    pub status: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrateLog {
    pub id: i64,
    pub source_account_id: i64,
    pub source_account_name: String,
    pub target_account_ids: Vec<i64>,
    pub total_requested: i64,
    pub copied_count: i64,
    pub skipped_count: i64,
    pub title_prefix: String,
    pub title_suffix: String,
    pub price_mode: String,
    pub price_value: f64,
    pub items: Vec<MigrateItemResult>,
    pub created_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct LimitQuery {
    limit: Option<usize>,
}

// --- 2. Purchase Limits / Finance Reports / Worry-Free / Flash Sales ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchaseLimitRule {
    pub id: i64,
    pub name: String,
    pub account_id: Option<i64>,
    pub account_name: String,
    pub product_id: Option<i64>,
    pub product_title: String,
    pub max_per_buyer: i32,
    pub daily_limit: i32,
    pub block_blacklisted: bool,
    pub enabled: bool,
    pub note: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct AccountEnabledQuery {
    account_id: Option<i64>,
    enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CreatePurchaseLimitReq {
    name: String,
    #[serde(default)]
    account_id: Option<i64>,
    #[serde(default)]
    product_id: Option<i64>,
    max_per_buyer: i32,
    #[serde(default)]
    daily_limit: Option<i32>,
    #[serde(default)]
    block_blacklisted: Option<bool>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdatePurchaseLimitReq {
    name: Option<String>,
    account_id: Option<Option<i64>>,
    product_id: Option<Option<i64>>,
    max_per_buyer: Option<i32>,
    daily_limit: Option<i32>,
    block_blacklisted: Option<bool>,
    enabled: Option<bool>,
    note: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct FinanceReportQuery {
    account_id: Option<i64>,
    days: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinanceDailyPoint {
    pub date: String,
    pub order_count: i64,
    pub paid_order_count: i64,
    pub refund_count: i64,
    pub gmv: f64,
    pub refund_amount: f64,
    pub net_revenue: f64,
    pub avg_order_value: f64,
    pub conversion_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinanceShopRow {
    pub account_id: i64,
    pub account_name: String,
    pub order_count: i64,
    pub paid_order_count: i64,
    pub refund_count: i64,
    pub gmv: f64,
    pub refund_amount: f64,
    pub net_revenue: f64,
    pub avg_order_value: f64,
    pub conversation_count: i64,
    pub conversion_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinanceReport {
    pub days: i64,
    pub account_id: Option<i64>,
    pub generated_at: String,
    pub total_orders: i64,
    pub paid_orders: i64,
    pub completed_orders: i64,
    pub refund_orders: i64,
    pub gmv: f64,
    pub refund_amount: f64,
    pub net_revenue: f64,
    pub avg_order_value: f64,
    pub total_conversations: i64,
    pub conversion_rate: f64,
    pub daily: Vec<FinanceDailyPoint>,
    pub by_shop: Vec<FinanceShopRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorryFreeRule {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub product_id: Option<i64>,
    pub product_title: String,
    pub target_stock: i32,
    pub low_stock_threshold: i32,
    pub auto_restock: bool,
    pub auto_relist: bool,
    pub price_strategy: String,
    pub min_price_floor: f64,
    pub max_price_ceiling: f64,
    pub enabled: bool,
    pub last_triggered_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct CreateWorryFreeReq {
    account_id: i64,
    #[serde(default)]
    product_id: Option<i64>,
    target_stock: i32,
    low_stock_threshold: i32,
    #[serde(default)]
    auto_restock: Option<bool>,
    #[serde(default)]
    auto_relist: Option<bool>,
    #[serde(default)]
    price_strategy: Option<String>,
    #[serde(default)]
    min_price_floor: Option<f64>,
    #[serde(default)]
    max_price_ceiling: Option<f64>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdateWorryFreeReq {
    account_id: Option<i64>,
    product_id: Option<Option<i64>>,
    target_stock: Option<i32>,
    low_stock_threshold: Option<i32>,
    auto_restock: Option<bool>,
    auto_relist: Option<bool>,
    price_strategy: Option<String>,
    min_price_floor: Option<f64>,
    max_price_ceiling: Option<f64>,
    enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlashSaleRule {
    pub id: i64,
    pub title: String,
    pub account_id: i64,
    pub account_name: String,
    pub product_id: i64,
    pub product_title: String,
    pub original_price: f64,
    pub flash_price: f64,
    pub start_time: String,
    pub end_time: String,
    pub quota: i32,
    pub sold_count: i32,
    pub auto_schedule: bool,
    pub status: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct FlashSaleListQuery {
    account_id: Option<i64>,
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateFlashSaleReq {
    #[serde(default)]
    title: Option<String>,
    account_id: i64,
    product_id: i64,
    #[serde(default)]
    original_price: Option<f64>,
    flash_price: f64,
    start_time: String,
    end_time: String,
    quota: i32,
    #[serde(default)]
    auto_schedule: Option<bool>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdateFlashSaleReq {
    title: Option<String>,
    flash_price: Option<f64>,
    start_time: Option<String>,
    end_time: Option<String>,
    quota: Option<i32>,
    sold_count: Option<i32>,
    auto_schedule: Option<bool>,
    status: Option<String>,
    enabled: Option<bool>,
}

// --- 3. Card Warehouse (6 Sub-Modules) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardTypeView {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub product_id: Option<i64>,
    pub product_title: String,
    pub price: f64,
    pub description: String,
    pub total_count: i64,
    pub available: i64,
    pub used: i64,
    pub trashed: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct CreateCardTypeReq {
    name: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    product_id: Option<i64>,
    #[serde(default)]
    price: Option<f64>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdateCardTypeReq {
    name: Option<String>,
    category: Option<String>,
    product_id: Option<Option<i64>>,
    price: Option<f64>,
    description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardCodeRow {
    pub id: i64,
    pub card_type_id: i64,
    pub card_type_name: String,
    pub code: String,
    pub batch_no: String,
    pub status: String,
    pub buyer_name: String,
    pub order_no: String,
    pub dispatched_at: Option<String>,
    pub trashed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CardCodeListQuery {
    card_type_id: Option<i64>,
    status: Option<String>,
    keyword: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct BatchImportCardsReq {
    card_type_id: i64,
    #[serde(default)]
    raw_lines: String,
    #[serde(default)]
    codes: Option<Vec<String>>,
    #[serde(default)]
    batch_no: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchImportCardsResp {
    pub card_type_id: i64,
    pub batch_no: String,
    pub total_lines: usize,
    pub imported_count: usize,
    pub duplicate_count: usize,
}

#[derive(Debug, Deserialize)]
struct DispatchCardReq {
    #[serde(default)]
    card_type_id: Option<i64>,
    #[serde(default)]
    bundle_id: Option<i64>,
    #[serde(default)]
    quantity: Option<i32>,
    buyer_name: String,
    #[serde(default)]
    order_no: Option<String>,
    #[serde(default)]
    product_title: Option<String>,
    #[serde(default)]
    template_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleItemSpec {
    pub card_type_id: i64,
    #[serde(default = "default_one")]
    pub quantity: i32,
}

fn default_one() -> i32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleItemView {
    pub card_type_id: i64,
    pub card_type_name: String,
    pub quantity: i32,
    pub available: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardBundleView {
    pub id: i64,
    pub name: String,
    pub product_id: Option<i64>,
    pub product_title: String,
    pub items: Vec<BundleItemView>,
    pub description: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct CreateCardBundleReq {
    name: String,
    #[serde(default)]
    product_id: Option<i64>,
    #[serde(default)]
    items: Vec<BundleItemSpec>,
    #[serde(default)]
    card_type_ids: Option<Vec<i64>>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardTemplate {
    pub id: i64,
    pub name: String,
    pub content: String,
    pub is_default: bool,
    pub placeholders: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
struct CreateCardTemplateReq {
    name: String,
    content: String,
    #[serde(default)]
    is_default: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdateCardTemplateReq {
    name: Option<String>,
    content: Option<String>,
    is_default: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardDispatchLog {
    pub id: i64,
    pub card_type_id: Option<i64>,
    pub bundle_id: Option<i64>,
    pub card_type_name: String,
    pub product_title: String,
    pub buyer_name: String,
    pub order_no: String,
    pub card_codes: Vec<String>,
    pub template_id: Option<i64>,
    pub rendered_text: String,
    pub resend_count: i64,
    pub last_resent_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct CardLogListQuery {
    card_type_id: Option<i64>,
    keyword: Option<String>,
    limit: Option<usize>,
}

// --- 4. Distribution ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistSource {
    pub id: i64,
    pub title: String,
    pub category: String,
    pub supplier_name: String,
    pub supply_price: f64,
    pub suggested_price: f64,
    pub stock: i32,
    pub commission_rate: f64,
    pub delivery_content: String,
    pub description: String,
    pub image_badge: String,
    pub picked_count: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct DistSourceQuery {
    category: Option<String>,
    keyword: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateDistSourceReq {
    title: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    supplier_name: Option<String>,
    supply_price: f64,
    #[serde(default)]
    suggested_price: Option<f64>,
    #[serde(default)]
    stock: Option<i32>,
    #[serde(default)]
    commission_rate: Option<f64>,
    #[serde(default)]
    delivery_content: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    image_badge: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PickDistSourceReq {
    source_id: i64,
    target_account_id: i64,
    #[serde(default)]
    markup_percent: Option<f64>,
    #[serde(default)]
    sale_price: Option<f64>,
    #[serde(default)]
    custom_title: Option<String>,
    #[serde(default)]
    stock: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickedProductView {
    pub id: i64,
    pub account_id: i64,
    pub title: String,
    pub price: f64,
    pub min_price: f64,
    pub stock: i32,
    pub description: String,
    pub delivery_content: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PickDistResult {
    pub ok: bool,
    pub source_id: i64,
    pub target_account_id: i64,
    pub product: PickedProductView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistSupply {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub product_id: i64,
    pub product_title: String,
    pub retail_price: f64,
    pub supply_price: f64,
    pub commission_rate: f64,
    pub stock: i32,
    pub description: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct AccountOnlyQuery {
    account_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct CreateDistSupplyReq {
    product_id: i64,
    supply_price: f64,
    #[serde(default)]
    commission_rate: Option<f64>,
    #[serde(default)]
    stock: Option<i32>,
    #[serde(default)]
    description: Option<String>,
}

// --- 5. Open Platform ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAppView {
    pub id: i64,
    pub name: String,
    pub app_id: String,
    pub app_secret_masked: String,
    pub scopes: Vec<String>,
    pub remark: String,
    pub enabled: bool,
    pub call_count: i64,
    pub last_called_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAppCreatedResp {
    #[serde(flatten)]
    pub app: OpenAppView,
    pub app_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAppUpdatedResp {
    #[serde(flatten)]
    pub app: OpenAppView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_app_secret: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateOpenAppReq {
    name: String,
    #[serde(default)]
    scopes: Option<Vec<String>>,
    #[serde(default)]
    remark: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct UpdateOpenAppReq {
    name: Option<String>,
    scopes: Option<Vec<String>>,
    remark: Option<String>,
    enabled: Option<bool>,
    rotate_secret: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredWebhookConfig {
    enabled: bool,
    url: String,
    signing_secret: String,
    events: Vec<String>,
    timeout_ms: u64,
    retry_count: u32,
    updated_at: String,
}

impl Default for StoredWebhookConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: "https://callback.example.com/xianyu/webhook".to_string(),
            signing_secret: format!("whsec_{}", random_hex(24)),
            events: vec![
                "order.paid".to_string(),
                "refund.created".to_string(),
                "card.dispatched".to_string(),
            ],
            timeout_ms: 5000,
            retry_count: 3,
            updated_at: now_iso(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookConfigView {
    pub enabled: bool,
    pub url: String,
    pub signing_secret_masked: String,
    pub has_secret: bool,
    pub events: Vec<String>,
    pub available_events: Vec<String>,
    pub timeout_ms: u64,
    pub retry_count: u32,
    pub updated_at: String,
}

impl StoredWebhookConfig {
    fn to_view(&self) -> WebhookConfigView {
        WebhookConfigView {
            enabled: self.enabled,
            url: self.url.clone(),
            signing_secret_masked: mask_secret(&self.signing_secret),
            has_secret: !self.signing_secret.trim().is_empty(),
            events: self.events.clone(),
            available_events: VALID_WEBHOOK_EVENTS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            timeout_ms: self.timeout_ms,
            retry_count: self.retry_count,
            updated_at: self.updated_at.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct UpdateWebhookReq {
    enabled: bool,
    url: String,
    #[serde(default)]
    signing_secret: Option<String>,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    retry_count: Option<u32>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct TestWebhookReq {
    event: Option<String>,
    url: Option<String>,
    signing_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpWhitelistConfig {
    pub enabled: bool,
    pub ips: Vec<String>,
    pub updated_at: String,
}

impl Default for IpWhitelistConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ips: vec!["127.0.0.1".to_string(), "::1".to_string()],
            updated_at: now_iso(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct UpdateIpWhitelistReq {
    enabled: bool,
    ips: Vec<String>,
}

// ==================== Schema Initialization & Seed Data ====================

pub fn init_erp_tables(db: &Database) -> Result<(), String> {
    db.with_conn(|conn| {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS erp_refunds (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                refund_no TEXT NOT NULL UNIQUE,
                order_id INTEGER,
                order_no TEXT NOT NULL DEFAULT '',
                account_id INTEGER NOT NULL,
                buyer_name TEXT NOT NULL,
                product_title TEXT NOT NULL,
                refund_type TEXT NOT NULL DEFAULT 'refund_only',
                refund_amount REAL NOT NULL DEFAULT 0.0,
                reason TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'pending',
                return_address TEXT NOT NULL DEFAULT '',
                seller_note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(order_id) REFERENCES orders(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS erp_migrate_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_account_id INTEGER NOT NULL,
                source_account_name TEXT NOT NULL DEFAULT '',
                target_account_ids_json TEXT NOT NULL DEFAULT '[]',
                total_requested INTEGER NOT NULL DEFAULT 0,
                copied_count INTEGER NOT NULL DEFAULT 0,
                skipped_count INTEGER NOT NULL DEFAULT 0,
                title_prefix TEXT NOT NULL DEFAULT '',
                title_suffix TEXT NOT NULL DEFAULT '',
                price_mode TEXT NOT NULL DEFAULT 'keep',
                price_value REAL NOT NULL DEFAULT 0.0,
                detail_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS erp_purchase_limits (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                account_id INTEGER,
                product_id INTEGER,
                max_per_buyer INTEGER NOT NULL DEFAULT 1,
                daily_limit INTEGER NOT NULL DEFAULT 0,
                block_blacklisted INTEGER NOT NULL DEFAULT 1,
                enabled INTEGER NOT NULL DEFAULT 1,
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS erp_worry_free_rules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                product_id INTEGER,
                target_stock INTEGER NOT NULL DEFAULT 100,
                low_stock_threshold INTEGER NOT NULL DEFAULT 10,
                auto_restock INTEGER NOT NULL DEFAULT 1,
                auto_relist INTEGER NOT NULL DEFAULT 1,
                price_strategy TEXT NOT NULL DEFAULT 'fixed',
                min_price_floor REAL NOT NULL DEFAULT 0.0,
                max_price_ceiling REAL NOT NULL DEFAULT 0.0,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_triggered_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS erp_flash_sales (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                account_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                original_price REAL NOT NULL DEFAULT 0.0,
                flash_price REAL NOT NULL DEFAULT 0.0,
                start_time TEXT NOT NULL,
                end_time TEXT NOT NULL,
                quota INTEGER NOT NULL DEFAULT 10,
                sold_count INTEGER NOT NULL DEFAULT 0,
                auto_schedule INTEGER NOT NULL DEFAULT 1,
                status TEXT NOT NULL DEFAULT 'scheduled',
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS erp_card_types (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT '通用卡密',
                product_id INTEGER,
                price REAL NOT NULL DEFAULT 0.0,
                description TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS erp_card_codes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                card_type_id INTEGER NOT NULL,
                code TEXT NOT NULL,
                batch_no TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'available',
                buyer_name TEXT NOT NULL DEFAULT '',
                order_no TEXT NOT NULL DEFAULT '',
                dispatched_at TEXT,
                trashed_at TEXT,
                created_at TEXT NOT NULL,
                UNIQUE(card_type_id, code),
                FOREIGN KEY(card_type_id) REFERENCES erp_card_types(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS erp_card_bundles (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                product_id INTEGER,
                items_json TEXT NOT NULL DEFAULT '[]',
                description TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS erp_card_templates (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                content TEXT NOT NULL,
                is_default INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS erp_card_dispatch_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                card_type_id INTEGER,
                bundle_id INTEGER,
                card_type_name TEXT NOT NULL DEFAULT '',
                product_title TEXT NOT NULL DEFAULT '',
                buyer_name TEXT NOT NULL DEFAULT '',
                order_no TEXT NOT NULL DEFAULT '',
                card_codes_json TEXT NOT NULL DEFAULT '[]',
                template_id INTEGER,
                rendered_text TEXT NOT NULL DEFAULT '',
                resend_count INTEGER NOT NULL DEFAULT 0,
                last_resent_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS erp_dist_sources (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT '虚拟资源',
                supplier_name TEXT NOT NULL DEFAULT '优选供应链',
                supply_price REAL NOT NULL DEFAULT 0.0,
                suggested_price REAL NOT NULL DEFAULT 0.0,
                stock INTEGER NOT NULL DEFAULT 999,
                commission_rate REAL NOT NULL DEFAULT 12.0,
                delivery_content TEXT NOT NULL DEFAULT '',
                description TEXT NOT NULL DEFAULT '',
                image_badge TEXT NOT NULL DEFAULT '热销',
                picked_count INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS erp_dist_supplies (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                product_title TEXT NOT NULL,
                supply_price REAL NOT NULL DEFAULT 0.0,
                commission_rate REAL NOT NULL DEFAULT 10.0,
                stock INTEGER NOT NULL DEFAULT 100,
                description TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS erp_open_apps (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                app_id TEXT NOT NULL UNIQUE,
                app_secret TEXT NOT NULL,
                scopes_json TEXT NOT NULL DEFAULT '[]',
                remark TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                call_count INTEGER NOT NULL DEFAULT 0,
                last_called_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_erp_refunds_status ON erp_refunds(status, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_erp_refunds_account ON erp_refunds(account_id);
            CREATE INDEX IF NOT EXISTS idx_erp_migrate_logs_created ON erp_migrate_logs(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_erp_card_codes_type_status ON erp_card_codes(card_type_id, status);
            CREATE INDEX IF NOT EXISTS idx_erp_card_logs_created ON erp_card_dispatch_logs(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_erp_dist_sources_cat ON erp_dist_sources(category);
            ",
        )?;

        seed_erp_demo_data(conn)?;
        Ok(())
    })
}

fn seed_erp_demo_data(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let now = now_iso();

    // 查询现有示例账号与商品 ID，保证外键有效
    let account_ids: Vec<(i64, String)> = {
        let mut stmt = tx.prepare("SELECT id, name FROM accounts ORDER BY id ASC LIMIT 5")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let product_rows: Vec<(i64, i64, String, f64)> = {
        let mut stmt = tx
            .prepare("SELECT id, account_id, title, price FROM products ORDER BY id ASC LIMIT 5")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let acc1 = account_ids.first().map(|a| a.0);
    let acc2 = account_ids.get(1).or(account_ids.first()).map(|a| a.0);
    let acc3 = account_ids.get(2).or(account_ids.first()).map(|a| a.0);
    let acc4 = account_ids.get(3).or(account_ids.first()).map(|a| a.0);

    let prod1 = product_rows.first().cloned();
    let prod2 = product_rows.get(1).or(product_rows.first()).cloned();
    let prod3 = product_rows.get(2).or(product_rows.first()).cloned();
    let prod4 = product_rows.get(3).or(product_rows.first()).cloned();

    // 1. 售后单种子
    let refund_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_refunds", [], |r| r.get(0))?;
    if refund_count == 0 {
        if let Some(a2) = acc2 {
            let order4: Option<(i64, String, String, String, f64)> = tx
                .query_row(
                    "SELECT id, order_no, buyer_name, product_title, final_price FROM orders WHERE status = 'refunding' ORDER BY id ASC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            let (oid, ono, buyer, title, amt) = order4.unwrap_or((
                0,
                "XY202612250004".to_string(),
                "运营小陈".to_string(),
                "闲鱼多号运营SOP+选品爆款模板资料包".to_string(),
                35.0,
            ));
            let order_id_opt = if oid > 0 { Some(oid) } else { None };
            tx.execute(
                "INSERT INTO erp_refunds (refund_no, order_id, order_no, account_id, buyer_name, product_title, refund_type, refund_amount, reason, status, return_address, seller_note, created_at, updated_at)
                 VALUES ('RF202612250001', ?1, ?2, ?3, ?4, ?5, 'refund_only', ?6, '网盘解压密码提示错误，申请仅退款或协助核实', 'pending', '', '已转售后专员跟进', ?7, ?7)",
                params![order_id_opt, ono, a2, buyer, title, amt, now],
            )?;
        }
        if let Some(a4) = acc4 {
            tx.execute(
                "INSERT INTO erp_refunds (refund_no, order_id, order_no, account_id, buyer_name, product_title, refund_type, refund_amount, reason, status, return_address, seller_note, created_at, updated_at)
                 VALUES ('RF202612250002', NULL, 'XY202612240088', ?1, '外设玩家小周', '99新 Keychron K3 Pro 矮轴机械键盘（茶轴/Mac双模/箱说全）', 'return_refund', 350.0, '茶轴手感偏轻，想换青轴申请退货退款', 'return_requested', '上海市浦东新区张江高科技园区博云路2号 极客仓 138****8899', '已发送退货地址，等待买家回寄单号', ?2, ?2)",
                params![a4, now],
            )?;
        }
    }

    // 2. 限购规则种子
    let limit_count: i64 =
        tx.query_row("SELECT COUNT(*) FROM erp_purchase_limits", [], |r| r.get(0))?;
    if limit_count == 0 {
        tx.execute(
            "INSERT INTO erp_purchase_limits (name, account_id, product_id, max_per_buyer, daily_limit, block_blacklisted, enabled, note, created_at, updated_at)
             VALUES ('全店虚拟资料防恶意刷单限购', NULL, NULL, 2, 10, 1, 1, '防止同行批量拍单恶意退款，黑名单买家自动拦截', ?1, ?1)",
            params![now],
        )?;
        if let (Some(a4), Some((p4_id, _, _, _))) = (acc4, prod4.as_ref()) {
            tx.execute(
                "INSERT INTO erp_purchase_limits (name, account_id, product_id, max_per_buyer, daily_limit, block_blacklisted, enabled, note, created_at, updated_at)
                 VALUES ('高价二手数码单客限购', ?1, ?2, 1, 2, 1, 1, '高客单价实物每人限购 1 件', ?3, ?3)",
                params![a4, p4_id, now],
            )?;
        }
    }

    // 3. 无忧卖规则种子
    let wf_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_worry_free_rules", [], |r| {
        r.get(0)
    })?;
    if wf_count == 0 {
        if let (Some(a1), Some((p1_id, _, _, _))) = (acc1, prod1.as_ref()) {
            tx.execute(
                "INSERT INTO erp_worry_free_rules (account_id, product_id, target_stock, low_stock_threshold, auto_restock, auto_relist, price_strategy, min_price_floor, max_price_ceiling, enabled, last_triggered_at, created_at, updated_at)
                 VALUES (?1, ?2, 999, 50, 1, 1, 'margin_guard', 22.0, 35.0, 1, ?3, ?3, ?3)",
                params![a1, p1_id, now],
            )?;
        }
        if let (Some(a2), Some((p2_id, _, _, _))) = (acc2, prod2.as_ref()) {
            tx.execute(
                "INSERT INTO erp_worry_free_rules (account_id, product_id, target_stock, low_stock_threshold, auto_restock, auto_relist, price_strategy, min_price_floor, max_price_ceiling, enabled, last_triggered_at, created_at, updated_at)
                 VALUES (?1, ?2, 500, 30, 1, 1, 'fixed', 28.0, 45.0, 1, NULL, ?3, ?3)",
                params![a2, p2_id, now],
            )?;
        }
    }

    // 4. 限时售种子
    let fs_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_flash_sales", [], |r| r.get(0))?;
    if fs_count == 0 {
        let start1 = Utc::now().format("%Y-%m-%d 09:00").to_string();
        let end1 = Utc::now()
            .date_naive()
            .checked_add_days(Days::new(3))
            .map(|d| format!("{d} 23:59"))
            .unwrap_or_else(|| "2026-12-31 23:59".to_string());
        let start2 = Utc::now()
            .date_naive()
            .checked_add_days(Days::new(1))
            .map(|d| format!("{d} 10:00"))
            .unwrap_or_else(|| "2026-12-27 10:00".to_string());
        let end2 = Utc::now()
            .date_naive()
            .checked_add_days(Days::new(5))
            .map(|d| format!("{d} 22:00"))
            .unwrap_or_else(|| "2026-12-31 22:00".to_string());

        if let (Some(a1), Some((p1_id, _, _, p1_price))) = (acc1, prod1.as_ref()) {
            tx.execute(
                "INSERT INTO erp_flash_sales (title, account_id, product_id, original_price, flash_price, start_time, end_time, quota, sold_count, auto_schedule, status, enabled, created_at, updated_at)
                 VALUES ('年末 Mac 效率合集限时秒杀', ?1, ?2, ?3, 24.9, ?4, ?5, 50, 12, 1, 'active', 1, ?6, ?6)",
                params![a1, p1_id, p1_price, start1, end1, now],
            )?;
        }
        if let (Some(a3), Some((p3_id, _, _, p3_price))) = (acc3, prod3.as_ref()) {
            tx.execute(
                "INSERT INTO erp_flash_sales (title, account_id, product_id, original_price, flash_price, start_time, end_time, quota, sold_count, auto_schedule, status, enabled, created_at, updated_at)
                 VALUES ('工作流插件包早鸟特惠', ?1, ?2, ?3, 15.9, ?4, ?5, 30, 5, 1, 'scheduled', 1, ?6, ?6)",
                params![a3, p3_id, p3_price, start2, end2, now],
            )?;
        }
    }

    // 5. 激活码仓库种子（卡种 + 卡密池 + 组合 + 模板 + 发卡记录 + 回收站）
    let ct_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_card_types", [], |r| r.get(0))?;
    if ct_count == 0 {
        let p1_id = prod1.as_ref().map(|p| p.0);
        let p2_id = prod2.as_ref().map(|p| p.0);
        let p3_id = prod3.as_ref().map(|p| p.0);

        tx.execute(
            "INSERT INTO erp_card_types (name, category, product_id, price, description, created_at, updated_at)
             VALUES ('Mac效率神器 VIP 永久激活码', '软件激活码', ?1, 29.9, '拍下自动发放唯一激活序列号，支持 M1~M4 全系', ?2, ?2)",
            params![p1_id, now],
        )?;
        let ct1_id = tx.last_insert_rowid();

        tx.execute(
            "INSERT INTO erp_card_types (name, category, product_id, price, description, created_at, updated_at)
             VALUES ('闲鱼SOP资料库网盘提取卡', '网盘兑换卡', ?1, 39.0, '含网盘私密口令与运营模板解压密钥', ?2, ?2)",
            params![p2_id, now],
        )?;
        let ct2_id = tx.last_insert_rowid();

        tx.execute(
            "INSERT INTO erp_card_types (name, category, product_id, price, description, created_at, updated_at)
             VALUES ('Raycast/Alfred 效率插件兑换码', '插件卡密', ?1, 19.9, '一次性插件包授权码，支持 40+ 工作流', ?2, ?2)",
            params![p3_id, now],
        )?;
        let ct3_id = tx.last_insert_rowid();

        let seed_codes: &[(i64, &str, &str, &str, &str, &str)] = &[
            (
                ct1_id,
                "MACAI-2026-VIP-A101",
                "BATCH-INIT-01",
                "available",
                "",
                "",
            ),
            (
                ct1_id,
                "MACAI-2026-VIP-A102",
                "BATCH-INIT-01",
                "available",
                "",
                "",
            ),
            (
                ct1_id,
                "MACAI-2026-VIP-A103",
                "BATCH-INIT-01",
                "available",
                "",
                "",
            ),
            (
                ct1_id,
                "MACAI-2026-VIP-A104",
                "BATCH-INIT-01",
                "available",
                "",
                "",
            ),
            (
                ct1_id,
                "MACAI-2026-VIP-U001",
                "BATCH-INIT-01",
                "used",
                "数码控阿杰",
                "XY202612250001",
            ),
            (
                ct1_id,
                "MACAI-2026-VIP-T009",
                "BATCH-INIT-01",
                "trashed",
                "",
                "",
            ),
            (
                ct2_id,
                "XYSOP-2026-KEY-B201",
                "BATCH-INIT-02",
                "available",
                "",
                "",
            ),
            (
                ct2_id,
                "XYSOP-2026-KEY-B202",
                "BATCH-INIT-02",
                "available",
                "",
                "",
            ),
            (
                ct2_id,
                "XYSOP-2026-KEY-B203",
                "BATCH-INIT-02",
                "available",
                "",
                "",
            ),
            (
                ct2_id,
                "XYSOP-2026-KEY-U002",
                "BATCH-INIT-02",
                "used",
                "运营小陈",
                "XY202612250004",
            ),
            (
                ct3_id,
                "MFLOW-2026-PLG-C301",
                "BATCH-INIT-03",
                "available",
                "",
                "",
            ),
            (
                ct3_id,
                "MFLOW-2026-PLG-C302",
                "BATCH-INIT-03",
                "available",
                "",
                "",
            ),
            (
                ct3_id,
                "MFLOW-2026-PLG-C303",
                "BATCH-INIT-03",
                "available",
                "",
                "",
            ),
            (
                ct3_id,
                "MFLOW-2026-PLG-T008",
                "BATCH-INIT-03",
                "trashed",
                "",
                "",
            ),
        ];
        for (ct_id, code, batch, status, buyer, order_no) in seed_codes {
            let dispatched_at = if *status == "used" {
                Some(now.as_str())
            } else {
                None
            };
            let trashed_at = if *status == "trashed" {
                Some(now.as_str())
            } else {
                None
            };
            tx.execute(
                "INSERT INTO erp_card_codes (card_type_id, code, batch_no, status, buyer_name, order_no, dispatched_at, trashed_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![ct_id, code, batch, status, buyer, order_no, dispatched_at, trashed_at, now],
            )?;
        }

        // 组合套餐
        let bundle_items = serde_json::to_string(&vec![
            BundleItemSpec {
                card_type_id: ct1_id,
                quantity: 1,
            },
            BundleItemSpec {
                card_type_id: ct3_id,
                quantity: 1,
            },
        ])
        .unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "INSERT INTO erp_card_bundles (name, product_id, items_json, description, enabled, created_at, updated_at)
             VALUES ('Mac 全栈效率 + 插件大满贯组合卡', ?1, ?2, '拍下一次原子扣发 Mac 效率激活码与插件兑换码各 1 枚', 1, ?3, ?3)",
            params![p1_id, bundle_items, now],
        )?;

        // 模板
        tx.execute(
            "INSERT INTO erp_card_templates (name, content, is_default, created_at, updated_at)
             VALUES ('标准自动发卡模板', ?1, 1, ?2, ?2)",
            params![DEFAULT_CARD_TEMPLATE_CONTENT, now],
        )?;
        let tpl1_id = tx.last_insert_rowid();

        tx.execute(
            "INSERT INTO erp_card_templates (name, content, is_default, created_at, updated_at)
             VALUES ('极简网盘提取模板', '【{product_title}】自动发货成功！\n买家：{buyer_name}\n订单：{order_no}\n卡密/提取码：{card_code}', 0, ?1, ?1)",
            params![now],
        )?;

        // 发卡记录种子
        let rendered1 = render_card_template(
            DEFAULT_CARD_TEMPLATE_CONTENT,
            "Mac效率神器+AI自动化实战教程合集（拍下秒发）",
            "MACAI-2026-VIP-U001",
            "数码控阿杰",
            "XY202612250001",
        );
        tx.execute(
            "INSERT INTO erp_card_dispatch_logs (card_type_id, bundle_id, card_type_name, product_title, buyer_name, order_no, card_codes_json, template_id, rendered_text, resend_count, last_resent_at, created_at)
             VALUES (?1, NULL, 'Mac效率神器 VIP 永久激活码', 'Mac效率神器+AI自动化实战教程合集（拍下秒发）', '数码控阿杰', 'XY202612250001', '[\"MACAI-2026-VIP-U001\"]', ?2, ?3, 0, NULL, ?4)",
            params![ct1_id, tpl1_id, rendered1, now],
        )?;
    }

    // 6. 分销货源池 & 供货种子
    let src_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_dist_sources", [], |r| r.get(0))?;
    if src_count == 0 {
        let sources = [
            (
                "Notion 终极个人知识库+副业财务看板模板（2026新版）",
                "效率模板",
                "云端效率工坊",
                8.5_f64,
                19.9_f64,
                999_i32,
                15.0_f64,
                "感谢拍下！Notion 模板复制链接：https://notion.so/demo-template-2026 提取码：8888",
                "内含 18 套高频中文工作流模板、视频导入指南与永久更新权限，零售后自动秒发。",
                "高利润",
                128_i64,
            ),
            (
                "AI 提示词工程 5000+ 行业实战词库（DeepSeek/Claude/GPT 通用）",
                "教程资料",
                "星辰数字供应链",
                6.0_f64,
                16.8_f64,
                999_i32,
                18.0_f64,
                "AI 词库合集网盘链接：https://pan.baidu.com/s/1demoPrompts2026 提取码：6688",
                "覆盖小红书爆文、电商详情页、程序员排错与办公自动化 12 大行业场景，闲鱼热销爆款。",
                "爆款",
                264_i64,
            ),
            (
                "剪映/PR 热门电影感 LUT 调色包 + 无版权转场音效 3000 首",
                "影音素材",
                "帧率素材中心",
                9.9_f64,
                25.0_f64,
                800_i32,
                12.0_f64,
                "素材包链接：https://pan.baidu.com/s/1demoVideoLut 提取码：2026",
                "支持 Mac/Win 剪映专业版与 Premiere，附详细安装教程，拍下秒发。",
                "稳出单",
                91_i64,
            ),
            (
                "Type-C 65W 氮化镓三口快充头（全新国行工厂直发）",
                "数码配件",
                "深圳华强北源头仓",
                36.0_f64,
                59.0_f64,
                350_i32,
                10.0_f64,
                "源头仓 24 小时内发出，自动回传中通/圆通物流单号。",
                "支持 PD3.0/QC4.0 笔记本与手机快充，3C 认证现货一件代发，支持 7 天无理由。",
                "一件代发",
                73_i64,
            ),
        ];
        for (
            title,
            category,
            supplier,
            supply_price,
            suggested_price,
            stock,
            commission,
            delivery,
            desc,
            badge,
            picked,
        ) in sources
        {
            tx.execute(
                "INSERT INTO erp_dist_sources (title, category, supplier_name, supply_price, suggested_price, stock, commission_rate, delivery_content, description, image_badge, picked_count, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'active', ?12, ?12)",
                params![
                    title,
                    category,
                    supplier,
                    supply_price,
                    suggested_price,
                    stock,
                    commission,
                    delivery,
                    desc,
                    badge,
                    picked,
                    now
                ],
            )?;
        }
    }

    let sup_count: i64 =
        tx.query_row("SELECT COUNT(*) FROM erp_dist_supplies", [], |r| r.get(0))?;
    if sup_count == 0 {
        if let Some((p1_id, p1_acc, p1_title, p1_price)) = prod1.as_ref() {
            let supply_price = round2(p1_price * 0.6);
            tx.execute(
                "INSERT INTO erp_dist_supplies (account_id, product_id, product_title, supply_price, commission_rate, stock, description, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 15.0, 500, '本店明星虚拟教程开放分销，拍下自动发卡密/网盘，零人工售后', 'active', ?5, ?5)",
                params![p1_acc, p1_id, p1_title, supply_price, now],
            )?;
        }
    }

    // 7. 开放平台默认应用、Webhook 与 IP 白名单
    let app_count: i64 = tx.query_row("SELECT COUNT(*) FROM erp_open_apps", [], |r| r.get(0))?;
    if app_count == 0 {
        let app_id = format!("xyapp_{}", random_hex(16));
        let app_secret = format!("xysec_{}", random_hex(32));
        tx.execute(
            "INSERT INTO erp_open_apps (name, app_id, app_secret, scopes_json, remark, enabled, call_count, last_called_at, created_at, updated_at)
             VALUES ('默认 ERP 订单同步应用', ?1, ?2, '[\"orders:read\",\"orders:write\",\"products:read\",\"cards:dispatch\"]', '系统初始化预置开放应用，可用于对接外部 ERP 或 Webhook 自动化', 1, 18, ?3, ?3, ?3)",
            params![app_id, app_secret, now],
        )?;
    }

    let wh_exists: Option<String> = tx
        .query_row(
            "SELECT key FROM settings WHERE key = ?1",
            params![SETTING_OPEN_WEBHOOK],
            |r| r.get(0),
        )
        .optional()?;
    if wh_exists.is_none() {
        let def_wh = StoredWebhookConfig::default();
        if let Ok(json_str) = serde_json::to_string(&def_wh) {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![SETTING_OPEN_WEBHOOK, json_str, now],
            )?;
        }
    }

    let ip_exists: Option<String> = tx
        .query_row(
            "SELECT key FROM settings WHERE key = ?1",
            params![SETTING_OPEN_IP_WHITELIST],
            |r| r.get(0),
        )
        .optional()?;
    if ip_exists.is_none() {
        let def_ip = IpWhitelistConfig::default();
        if let Ok(json_str) = serde_json::to_string(&def_ip) {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![SETTING_OPEN_IP_WHITELIST, json_str, now],
            )?;
        }
    }

    tx.commit()?;
    Ok(())
}

// ==================== Router ====================

pub fn build_erp_router() -> Router<Arc<AppState>> {
    Router::new()
        // 1. 销售管理 — 售后中心 & 跨店商品搬家
        .route("/api/erp/refunds", get(list_refunds).post(create_refund))
        .route("/api/erp/refunds/:id/action", post(handle_refund_action))
        .route("/api/erp/migrate/products", post(migrate_products))
        .route("/api/erp/migrate/logs", get(list_migrate_logs))
        // 2. 常用功能 — 限购 / 经营财务报表(CSV) / 无忧卖 / 限时售
        .route(
            "/api/erp/purchase-limits",
            get(list_purchase_limits).post(create_purchase_limit),
        )
        .route(
            "/api/erp/purchase-limits/:id",
            patch(update_purchase_limit).delete(delete_purchase_limit),
        )
        .route("/api/erp/reports/finance", get(get_finance_report))
        .route("/api/erp/reports/finance.csv", get(export_finance_csv))
        .route(
            "/api/erp/worry-free",
            get(list_worry_free).post(create_worry_free),
        )
        .route(
            "/api/erp/worry-free/:id",
            patch(update_worry_free).delete(delete_worry_free),
        )
        .route(
            "/api/erp/flash-sales",
            get(list_flash_sales).post(create_flash_sale),
        )
        .route(
            "/api/erp/flash-sales/:id",
            patch(update_flash_sale).delete(delete_flash_sale),
        )
        // 3. 激活码仓库（6 大子功能完整闭环）
        .route(
            "/api/erp/cards/types",
            get(list_card_types).post(create_card_type),
        )
        .route(
            "/api/erp/cards/types/:id",
            patch(update_card_type).delete(delete_card_type),
        )
        .route("/api/erp/cards/codes", get(list_card_codes))
        .route(
            "/api/erp/cards/codes/batch-import",
            post(batch_import_card_codes),
        )
        .route("/api/erp/cards/codes/:id", delete(soft_delete_card_code))
        .route("/api/erp/cards/dispatch", post(dispatch_cards))
        .route(
            "/api/erp/cards/bundles",
            get(list_card_bundles).post(create_card_bundle),
        )
        .route("/api/erp/cards/bundles/:id", delete(delete_card_bundle))
        .route(
            "/api/erp/cards/templates",
            get(list_card_templates).post(create_card_template),
        )
        .route(
            "/api/erp/cards/templates/:id",
            patch(update_card_template).delete(delete_card_template),
        )
        .route("/api/erp/cards/logs", get(list_card_logs))
        .route("/api/erp/cards/logs/:id/resend", post(resend_card_log))
        .route(
            "/api/erp/cards/recycle/empty",
            delete(empty_card_recycle_bin),
        )
        .route(
            "/api/erp/cards/recycle/:id/restore",
            post(restore_card_code),
        )
        .route("/api/erp/cards/recycle/:id", delete(hard_delete_card_code))
        // 4. 闲鱼分销 — 找货 & 供货
        .route(
            "/api/erp/distribution/sources",
            get(list_dist_sources).post(create_dist_source),
        )
        .route("/api/erp/distribution/pick", post(pick_dist_source))
        .route(
            "/api/erp/distribution/supplies",
            get(list_dist_supplies).post(create_dist_supply),
        )
        .route(
            "/api/erp/distribution/supplies/:id",
            delete(delete_dist_supply),
        )
        // 5. 开放平台 — 应用 / 文档 / 设置(Webhook) / IP 白名单
        .route(
            "/api/erp/open/apps",
            get(list_open_apps).post(create_open_app),
        )
        .route(
            "/api/erp/open/apps/:id",
            patch(update_open_app).delete(delete_open_app),
        )
        .route(
            "/api/erp/open/webhook",
            get(get_open_webhook).put(put_open_webhook),
        )
        .route("/api/erp/open/webhook/test", post(test_open_webhook))
        .route(
            "/api/erp/open/ip-whitelist",
            get(get_open_ip_whitelist).put(put_open_ip_whitelist),
        )
        .route("/api/erp/open/docs", get(get_open_docs))
}

// ==================== 1. Sales: Refunds & Product Migration ====================

fn load_refund_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<RefundOrder>> {
    conn.query_row(
        "SELECT r.id, r.refund_no, r.order_id, r.order_no, r.account_id,
                COALESCE(a.name, '') AS account_name, r.buyer_name, r.product_title,
                r.refund_type, r.refund_amount, r.reason, r.status,
                r.return_address, r.seller_note, r.created_at, r.updated_at
         FROM erp_refunds r
         LEFT JOIN accounts a ON a.id = r.account_id
         WHERE r.id = ?1",
        params![id],
        |row| {
            Ok(RefundOrder {
                id: row.get(0)?,
                refund_no: row.get(1)?,
                order_id: row.get(2)?,
                order_no: row.get(3)?,
                account_id: row.get(4)?,
                account_name: row.get(5)?,
                buyer_name: row.get(6)?,
                product_title: row.get(7)?,
                refund_type: row.get(8)?,
                refund_amount: row.get(9)?,
                reason: row.get(10)?,
                status: row.get(11)?,
                return_address: row.get(12)?,
                seller_note: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
            })
        },
    )
    .optional()
}

async fn list_refunds(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<RefundListQuery>,
) -> ErpResult<Json<Vec<RefundOrder>>> {
    let status_filter = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref st) = status_filter {
        if !VALID_REFUND_STATUSES.contains(&st.as_str()) {
            return Err(ErpError::bad_request(format!(
                "无效的售后状态 status='{st}'，仅支持：{}",
                VALID_REFUND_STATUSES.join("/")
            )));
        }
    }
    let type_filter = q
        .refund_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref rt) = type_filter {
        if !VALID_REFUND_TYPES.contains(&rt.as_str()) {
            return Err(ErpError::bad_request(
                "无效的售后类型 refund_type，仅支持 refund_only / return_refund",
            ));
        }
    }
    let keyword_lower = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());

    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT r.id, r.refund_no, r.order_id, r.order_no, r.account_id,
                    COALESCE(a.name, '') AS account_name, r.buyer_name, r.product_title,
                    r.refund_type, r.refund_amount, r.reason, r.status,
                    r.return_address, r.seller_note, r.created_at, r.updated_at
             FROM erp_refunds r
             LEFT JOIN accounts a ON a.id = r.account_id
             ORDER BY r.updated_at DESC, r.id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RefundOrder {
                id: row.get(0)?,
                refund_no: row.get(1)?,
                order_id: row.get(2)?,
                order_no: row.get(3)?,
                account_id: row.get(4)?,
                account_name: row.get(5)?,
                buyer_name: row.get(6)?,
                product_title: row.get(7)?,
                refund_type: row.get(8)?,
                refund_amount: row.get(9)?,
                reason: row.get(10)?,
                status: row.get(11)?,
                return_address: row.get(12)?,
                seller_note: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            let item = r?;
            if let Some(aid) = q.account_id {
                if item.account_id != aid {
                    continue;
                }
            }
            if let Some(ref st) = status_filter {
                if &item.status != st {
                    continue;
                }
            }
            if let Some(ref rt) = type_filter {
                if &item.refund_type != rt {
                    continue;
                }
            }
            if let Some(ref kw) = keyword_lower {
                let matched = item.refund_no.to_lowercase().contains(kw)
                    || item.order_no.to_lowercase().contains(kw)
                    || item.buyer_name.to_lowercase().contains(kw)
                    || item.product_title.to_lowercase().contains(kw)
                    || item.reason.to_lowercase().contains(kw);
                if !matched {
                    continue;
                }
            }
            out.push(item);
        }
        Ok(Ok(out))
    })?;

    Ok(Json(items))
}

async fn create_refund(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateRefundReq>,
) -> ErpResult<(StatusCode, Json<RefundOrder>)> {
    let reason = req.reason.trim().to_string();
    if reason.is_empty() {
        return Err(ErpError::bad_request("售后原因 reason 不能为空"));
    }
    if reason.chars().count() > 500 {
        return Err(ErpError::bad_request("售后原因不能超过 500 个字符"));
    }
    let refund_type = req
        .refund_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("refund_only")
        .to_string();
    if !VALID_REFUND_TYPES.contains(&refund_type.as_str()) {
        return Err(ErpError::bad_request(
            "售后类型 refund_type 仅支持 refund_only 或 return_refund",
        ));
    }
    if let Some(amt) = req.refund_amount {
        if !amt.is_finite() || amt < 0.0 || amt > 10_000_000.0 {
            return Err(ErpError::bad_request(
                "退款金额 refund_amount 必须为 0 ~ 10000000 之间的有效数值",
            ));
        }
    }

    let created = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let now = now_iso();

        let (order_id, order_no, account_id, buyer_name, product_title, refund_amount) =
            if let Some(oid) = req.order_id {
                let order_info: Option<(i64, String, String, String, f64)> = tx
                    .query_row(
                        "SELECT account_id, order_no, buyer_name, product_title, final_price FROM orders WHERE id = ?1",
                        params![oid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    )
                    .optional()?;
                let Some((o_acc, o_no, o_buyer, o_title, o_price)) = order_info else {
                    return Ok(Err(ErpError::not_found(format!("关联订单 #{oid} 不存在"))));
                };
                let eff_acc = req.account_id.unwrap_or(o_acc);
                if !account_exists(&tx, eff_acc)? {
                    return Ok(Err(ErpError::not_found(format!(
                        "店铺账号 #{eff_acc} 不存在"
                    ))));
                }
                let eff_amt = round2(req.refund_amount.unwrap_or(o_price));
                tx.execute(
                    "UPDATE orders SET status = 'refunding', updated_at = ?1 WHERE id = ?2",
                    params![now, oid],
                )?;
                (
                    Some(oid),
                    req.order_no
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&o_no)
                        .to_string(),
                    eff_acc,
                    req.buyer_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&o_buyer)
                        .to_string(),
                    req.product_title
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&o_title)
                        .to_string(),
                    eff_amt,
                )
            } else {
                let Some(aid) = req.account_id else {
                    return Ok(Err(ErpError::bad_request(
                        "未指定关联订单 order_id 时必须传入 account_id",
                    )));
                };
                if !account_exists(&tx, aid)? {
                    return Ok(Err(ErpError::not_found(format!("店铺账号 #{aid} 不存在"))));
                }
                let buyer = req
                    .buyer_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| ErpError::bad_request("买家名称 buyer_name 不能为空"));
                let buyer = match buyer {
                    Ok(v) => v.to_string(),
                    Err(e) => return Ok(Err(e)),
                };
                let title = req
                    .product_title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| ErpError::bad_request("商品标题 product_title 不能为空"));
                let title = match title {
                    Ok(v) => v.to_string(),
                    Err(e) => return Ok(Err(e)),
                };
                let amt = round2(req.refund_amount.unwrap_or(0.0));
                let ono = req
                    .order_no
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| generate_code_no("XY"));
                (None, ono, aid, buyer, title, amt)
            };

        let refund_no = generate_code_no("RF");
        let return_address = req
            .return_address
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        let seller_note = req.seller_note.as_deref().unwrap_or("").trim().to_string();

        tx.execute(
            "INSERT INTO erp_refunds (refund_no, order_id, order_no, account_id, buyer_name, product_title, refund_type, refund_amount, reason, status, return_address, seller_note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'pending', ?10, ?11, ?12, ?12)",
            params![
                refund_no,
                order_id,
                order_no,
                account_id,
                buyer_name,
                product_title,
                refund_type,
                refund_amount,
                reason,
                return_address,
                seller_note,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let row = load_refund_by_id(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(Ok(row))
    })?;

    state.record_audit(
        "refund",
        "warn",
        Some(created.account_id),
        &format!(
            "新建售后工单 {}（买家：{}，类型：{}，金额：¥{:.2}）",
            created.refund_no, created.buyer_name, created.refund_type, created.refund_amount
        ),
        Some(json!({ "refund_id": created.id, "order_id": created.order_id })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "refunds", "action": "created", "refund": &created }),
    );
    if let Some(oid) = created.order_id {
        if let Ok(Some(order)) = state.db.get_order(oid) {
            state.broadcast("order_updated", json!({ "order": order }));
        }
    }

    Ok((StatusCode::CREATED, Json(created)))
}

async fn handle_refund_action(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<RefundProcessReq>,
) -> ErpResult<Json<RefundOrder>> {
    let action = req.action.trim().to_ascii_lowercase();
    if !matches!(
        action.as_str(),
        "agree" | "reject" | "set_return_address" | "close"
    ) {
        return Err(ErpError::bad_request(
            "不支持的售后动作 action，仅支持 agree / reject / set_return_address / close",
        ));
    }

    let return_addr = req
        .return_address
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let reject_reason = req.reason.as_deref().unwrap_or("").trim().to_string();
    let note_input = req
        .note
        .as_deref()
        .or(req.seller_note.as_deref())
        .unwrap_or("")
        .trim()
        .to_string();

    if action == "set_return_address" && return_addr.is_empty() {
        return Err(ErpError::bad_request(
            "设置退货地址时 return_address 不能为空",
        ));
    }
    if return_addr.chars().count() > 300 {
        return Err(ErpError::bad_request("退货地址不能超过 300 个字符"));
    }
    if action == "reject" && reject_reason.is_empty() && note_input.is_empty() {
        return Err(ErpError::bad_request("拒绝售后时必须填写拒绝原因 reason"));
    }

    let (updated, order_touched) = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let Some(existing) = load_refund_by_id(&tx, id)? else {
            return Ok(Err(ErpError::not_found(format!("售后工单 #{id} 不存在"))));
        };

        let now = now_iso();
        let (new_status, new_addr, note_line, target_order_status) = match action.as_str() {
            "agree" => {
                let note = if note_input.is_empty() {
                    "卖家同意退款".to_string()
                } else {
                    format!("卖家同意退款：{note_input}")
                };
                (
                    "agreed",
                    existing.return_address.clone(),
                    note,
                    Some("closed"),
                )
            }
            "reject" => {
                let why = if !reject_reason.is_empty() {
                    reject_reason.clone()
                } else {
                    note_input.clone()
                };
                let note = format!("卖家拒绝退款：{why}");
                (
                    "rejected",
                    existing.return_address.clone(),
                    note,
                    Some("restore"),
                )
            }
            "set_return_address" => {
                let note = if note_input.is_empty() {
                    format!("已下发退货地址：{return_addr}")
                } else {
                    format!("已下发退货地址：{return_addr}（{note_input}）")
                };
                ("return_requested", return_addr.clone(), note, None)
            }
            "close" => {
                let note = if note_input.is_empty() {
                    "售后工单已手动关闭".to_string()
                } else {
                    format!("售后工单已关闭：{note_input}")
                };
                ("closed", existing.return_address.clone(), note, None)
            }
            _ => unreachable!(),
        };

        let merged_note = if existing.seller_note.trim().is_empty() {
            note_line.clone()
        } else {
            format!("{} | {}", existing.seller_note.trim(), note_line)
        };

        tx.execute(
            "UPDATE erp_refunds
             SET status = ?1, return_address = ?2, seller_note = ?3, updated_at = ?4
             WHERE id = ?5",
            params![new_status, new_addr, merged_note, now, id],
        )?;

        let mut synced_order_id = None;
        if let (Some(oid), Some(order_act)) = (existing.order_id, target_order_status) {
            let order_row: Option<(String, String, String)> = tx
                .query_row(
                    "SELECT express_company, tracking_no, remark FROM orders WHERE id = ?1",
                    params![oid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((express, tracking, old_remark)) = order_row {
                let next_status = if order_act == "restore" {
                    if !tracking.trim().is_empty() || !express.trim().is_empty() {
                        "shipped"
                    } else {
                        "pending_shipment"
                    }
                } else {
                    order_act
                };
                let next_remark = if old_remark.trim().is_empty() {
                    format!("[售后中心] {note_line}")
                } else {
                    format!("{} | [售后中心] {note_line}", old_remark.trim())
                };
                tx.execute(
                    "UPDATE orders SET status = ?1, remark = ?2, updated_at = ?3 WHERE id = ?4",
                    params![next_status, next_remark, now, oid],
                )?;
                synced_order_id = Some(oid);
            }
        }

        let updated_row =
            load_refund_by_id(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(Ok((updated_row, synced_order_id)))
    })?;

    state.record_audit(
        "refund",
        if action == "reject" { "warn" } else { "info" },
        Some(updated.account_id),
        &format!(
            "处理售后工单 {}：动作={}，新状态={}",
            updated.refund_no, action, updated.status
        ),
        Some(json!({
            "refund_id": updated.id,
            "action": action,
            "status": updated.status,
            "order_id": updated.order_id
        })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "refunds", "action": action, "refund": &updated }),
    );
    if let Some(oid) = order_touched {
        if let Ok(Some(order)) = state.db.get_order(oid) {
            state.broadcast("order_updated", json!({ "order": order }));
        }
    }

    Ok(Json(updated))
}

async fn migrate_products(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<MigrateProductsReq>,
) -> ErpResult<Json<MigrateLog>> {
    if req.target_account_ids.is_empty() {
        return Err(ErpError::bad_request(
            "目标店铺 target_account_ids 不能为空",
        ));
    }

    let mut target_ids: Vec<i64> = Vec::new();
    let mut seen_targets: HashSet<i64> = HashSet::new();
    for tid in req.target_account_ids {
        if tid != req.source_account_id && seen_targets.insert(tid) {
            target_ids.push(tid);
        }
    }
    if target_ids.is_empty() {
        return Err(ErpError::bad_request(
            "目标店铺不能与源店铺相同，请至少选择一个其他目标店铺",
        ));
    }

    let title_prefix = req.title_prefix.as_deref().unwrap_or("").trim().to_string();
    let title_suffix = req.title_suffix.as_deref().unwrap_or("").trim().to_string();
    if title_prefix.chars().count() > 40 || title_suffix.chars().count() > 40 {
        return Err(ErpError::bad_request("标题前缀或后缀不能超过 40 个字符"));
    }

    let price_mode = req
        .price_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("keep")
        .to_string();
    if !VALID_MIGRATE_PRICE_MODES.contains(&price_mode.as_str()) {
        return Err(ErpError::bad_request(
            "价格策略 price_mode 仅支持 keep / percent / delta",
        ));
    }
    let price_value = req.price_value.unwrap_or(0.0);
    if !price_value.is_finite() {
        return Err(ErpError::bad_request("调价参数 price_value 必须为有效数值"));
    }
    if price_mode == "percent" && !(-90.0..=500.0).contains(&price_value) {
        return Err(ErpError::bad_request(
            "百分比调价 price_value 必须在 -90 ~ 500 之间",
        ));
    }
    if price_mode == "delta" && !(-1_000_000.0..=1_000_000.0).contains(&price_value) {
        return Err(ErpError::bad_request("固定加减价 price_value 超出允许范围"));
    }

    if let Some(ref pids) = req.product_ids {
        if pids.is_empty() {
            return Err(ErpError::bad_request("请至少选择一个需要搬家的商品"));
        }
    }

    let log = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let now = now_iso();

        let source_name: Option<String> = tx
            .query_row(
                "SELECT name FROM accounts WHERE id = ?1",
                params![req.source_account_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(source_account_name) = source_name else {
            return Ok(Err(ErpError::not_found(format!(
                "源店铺账号 #{} 不存在",
                req.source_account_id
            ))));
        };

        let mut target_names: HashMap<i64, String> = HashMap::new();
        for &tid in &target_ids {
            let name: Option<String> = tx
                .query_row(
                    "SELECT name FROM accounts WHERE id = ?1",
                    params![tid],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(tname) = name else {
                return Ok(Err(ErpError::not_found(format!(
                    "目标店铺账号 #{tid} 不存在"
                ))));
            };
            target_names.insert(tid, tname);
        }

        #[allow(clippy::type_complexity)]
        let mut src_products: Vec<(i64, String, f64, f64, i32, String, String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, title, price, min_price, stock, description, delivery_content, status
                 FROM products WHERE account_id = ?1 ORDER BY id ASC",
            )?;
            let rows = stmt.query_map(params![req.source_account_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        if let Some(ref pids) = req.product_ids {
            let allowed: HashSet<i64> = pids.iter().copied().collect();
            src_products.retain(|p| allowed.contains(&p.0));
        }

        if src_products.is_empty() {
            return Ok(Err(ErpError::bad_request("源店铺下没有可搬家的匹配商品")));
        }

        let mut items = Vec::new();
        let mut copied_count: i64 = 0;
        let mut skipped_count: i64 = 0;

        for (src_id, title, price, min_price, stock, desc, delivery, status) in &src_products {
            let new_title_raw = format!("{title_prefix}{title}{title_suffix}");
            let new_title = truncate_chars(new_title_raw.trim(), 120);
            let calc_price = |base: f64| -> f64 {
                let adjusted = match price_mode.as_str() {
                    "percent" => base * (1.0 + price_value / 100.0),
                    "delta" => base + price_value,
                    _ => base,
                };
                round2(adjusted.max(0.01))
            };
            let new_price = calc_price(*price);
            let new_min_price = if *min_price > 0.0 {
                calc_price(*min_price).min(new_price)
            } else {
                0.0
            };

            for &tid in &target_ids {
                let tname = target_names.get(&tid).cloned().unwrap_or_default();
                let dup: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM products WHERE account_id = ?1 AND title = ?2 LIMIT 1",
                        params![tid, new_title],
                        |r| r.get(0),
                    )
                    .optional()?;
                if dup.is_some() {
                    skipped_count += 1;
                    items.push(MigrateItemResult {
                        source_product_id: *src_id,
                        target_account_id: tid,
                        target_account_name: tname,
                        new_product_id: None,
                        title: new_title.clone(),
                        price: new_price,
                        status: "skipped".to_string(),
                        reason: "目标店铺已存在同名商品，已自动去重跳过".to_string(),
                    });
                    continue;
                }

                tx.execute(
                    "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        tid,
                        new_title,
                        new_price,
                        new_min_price,
                        stock,
                        desc,
                        delivery,
                        status,
                        now
                    ],
                )?;
                let new_pid = tx.last_insert_rowid();
                copied_count += 1;
                items.push(MigrateItemResult {
                    source_product_id: *src_id,
                    target_account_id: tid,
                    target_account_name: tname,
                    new_product_id: Some(new_pid),
                    title: new_title.clone(),
                    price: new_price,
                    status: "copied".to_string(),
                    reason: "复制成功".to_string(),
                });
            }
        }

        let total_requested = copied_count + skipped_count;
        let target_ids_json = serde_json::to_string(&target_ids).unwrap_or_else(|_| "[]".into());
        let detail_json = serde_json::to_string(&items).unwrap_or_else(|_| "[]".into());

        tx.execute(
            "INSERT INTO erp_migrate_logs (source_account_id, source_account_name, target_account_ids_json, total_requested, copied_count, skipped_count, title_prefix, title_suffix, price_mode, price_value, detail_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                req.source_account_id,
                source_account_name,
                target_ids_json,
                total_requested,
                copied_count,
                skipped_count,
                title_prefix,
                title_suffix,
                price_mode,
                price_value,
                detail_json,
                now
            ],
        )?;
        let log_id = tx.last_insert_rowid();
        tx.commit()?;

        Ok(Ok(MigrateLog {
            id: log_id,
            source_account_id: req.source_account_id,
            source_account_name,
            target_account_ids: target_ids,
            total_requested,
            copied_count,
            skipped_count,
            title_prefix,
            title_suffix,
            price_mode,
            price_value,
            items,
            created_at: now,
        }))
    })?;

    state.record_audit(
        "product",
        "info",
        Some(log.source_account_id),
        &format!(
            "跨店商品搬家完成：源店铺「{}」成功复制 {} 件、去重跳过 {} 件",
            log.source_account_name, log.copied_count, log.skipped_count
        ),
        Some(json!({ "migrate_log_id": log.id, "targets": log.target_account_ids })),
    );
    if log.copied_count > 0 {
        state.broadcast(
            "product_updated",
            json!({ "action": "migrated", "copied_count": log.copied_count }),
        );
    }
    state.broadcast("erp_updated", json!({ "module": "migrate", "log": &log }));

    Ok(Json(log))
}

async fn list_migrate_logs(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<LimitQuery>,
) -> ErpResult<Json<Vec<MigrateLog>>> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200) as i64;
    let logs = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, source_account_id, source_account_name, target_account_ids_json,
                    total_requested, copied_count, skipped_count, title_prefix, title_suffix,
                    price_mode, price_value, detail_json, created_at
             FROM erp_migrate_logs
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| {
            let targets_raw: String = r.get(3)?;
            let items_raw: String = r.get(11)?;
            Ok(MigrateLog {
                id: r.get(0)?,
                source_account_id: r.get(1)?,
                source_account_name: r.get(2)?,
                target_account_ids: serde_json::from_str(&targets_raw).unwrap_or_default(),
                total_requested: r.get(4)?,
                copied_count: r.get(5)?,
                skipped_count: r.get(6)?,
                title_prefix: r.get(7)?,
                title_suffix: r.get(8)?,
                price_mode: r.get(9)?,
                price_value: r.get(10)?,
                items: serde_json::from_str(&items_raw).unwrap_or_default(),
                created_at: r.get(12)?,
            })
        })?;
        Ok(Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    })?;
    Ok(Json(logs))
}

// ==================== 2. Common: Purchase Limits / Finance / Worry-Free / Flash Sales ====================

fn load_purchase_limit_by_id(
    conn: &Connection,
    id: i64,
) -> rusqlite::Result<Option<PurchaseLimitRule>> {
    conn.query_row(
        "SELECT l.id, l.name, l.account_id, COALESCE(a.name, '全部店铺'),
                l.product_id, COALESCE(p.title, '全部商品'),
                l.max_per_buyer, l.daily_limit, l.block_blacklisted, l.enabled,
                l.note, l.created_at, l.updated_at
         FROM erp_purchase_limits l
         LEFT JOIN accounts a ON a.id = l.account_id
         LEFT JOIN products p ON p.id = l.product_id
         WHERE l.id = ?1",
        params![id],
        |r| {
            Ok(PurchaseLimitRule {
                id: r.get(0)?,
                name: r.get(1)?,
                account_id: r.get(2)?,
                account_name: r.get(3)?,
                product_id: r.get(4)?,
                product_title: r.get(5)?,
                max_per_buyer: r.get(6)?,
                daily_limit: r.get(7)?,
                block_blacklisted: r.get::<_, i64>(8)? != 0,
                enabled: r.get::<_, i64>(9)? != 0,
                note: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        },
    )
    .optional()
}

fn validate_purchase_limit_values(
    name: &str,
    max_per_buyer: i32,
    daily_limit: i32,
) -> ErpResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ErpError::bad_request("限购规则名称 name 不能为空"));
    }
    if trimmed.chars().count() > 80 {
        return Err(ErpError::bad_request("限购规则名称不能超过 80 个字符"));
    }
    if !(1..=9999).contains(&max_per_buyer) {
        return Err(ErpError::bad_request(
            "每人限购件数 max_per_buyer 必须在 1~9999 之间",
        ));
    }
    if !(0..=99999).contains(&daily_limit) {
        return Err(ErpError::bad_request(
            "单日限购件数 daily_limit 必须在 0~99999 之间",
        ));
    }
    Ok(())
}

async fn list_purchase_limits(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<AccountEnabledQuery>,
) -> ErpResult<Json<Vec<PurchaseLimitRule>>> {
    let list = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT l.id, l.name, l.account_id, COALESCE(a.name, '全部店铺'),
                    l.product_id, COALESCE(p.title, '全部商品'),
                    l.max_per_buyer, l.daily_limit, l.block_blacklisted, l.enabled,
                    l.note, l.created_at, l.updated_at
             FROM erp_purchase_limits l
             LEFT JOIN accounts a ON a.id = l.account_id
             LEFT JOIN products p ON p.id = l.product_id
             ORDER BY l.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PurchaseLimitRule {
                id: r.get(0)?,
                name: r.get(1)?,
                account_id: r.get(2)?,
                account_name: r.get(3)?,
                product_id: r.get(4)?,
                product_title: r.get(5)?,
                max_per_buyer: r.get(6)?,
                daily_limit: r.get(7)?,
                block_blacklisted: r.get::<_, i64>(8)? != 0,
                enabled: r.get::<_, i64>(9)? != 0,
                note: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let rule = item?;
            if let Some(aid) = q.account_id {
                if rule.account_id != Some(aid) {
                    continue;
                }
            }
            if let Some(en) = q.enabled {
                if rule.enabled != en {
                    continue;
                }
            }
            out.push(rule);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(list))
}

async fn create_purchase_limit(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreatePurchaseLimitReq>,
) -> ErpResult<(StatusCode, Json<PurchaseLimitRule>)> {
    let daily = req.daily_limit.unwrap_or(0);
    validate_purchase_limit_values(&req.name, req.max_per_buyer, daily)?;

    let created = db_exec(&state.db, |conn| {
        if let Some(aid) = req.account_id {
            if !account_exists(conn, aid)? {
                return Ok(Err(ErpError::not_found(format!("店铺账号 #{aid} 不存在"))));
            }
        }
        if let Some(pid) = req.product_id {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("商品 #{pid} 不存在"))));
            }
        }
        let now = now_iso();
        conn.execute(
            "INSERT INTO erp_purchase_limits (name, account_id, product_id, max_per_buyer, daily_limit, block_blacklisted, enabled, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                req.name.trim(),
                req.account_id,
                req.product_id,
                req.max_per_buyer,
                daily,
                i64::from(req.block_blacklisted.unwrap_or(true)),
                i64::from(req.enabled.unwrap_or(true)),
                req.note.as_deref().unwrap_or("").trim(),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row =
            load_purchase_limit_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "purchase_limits", "action": "created", "rule": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_purchase_limit(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdatePurchaseLimitReq>,
) -> ErpResult<Json<PurchaseLimitRule>> {
    let updated = db_exec(&state.db, |conn| {
        let Some(existing) = load_purchase_limit_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("限购规则 #{id} 不存在"))));
        };
        let eff_name = req
            .name
            .as_deref()
            .unwrap_or(&existing.name)
            .trim()
            .to_string();
        let eff_acc = req.account_id.unwrap_or(existing.account_id);
        let eff_prod = req.product_id.unwrap_or(existing.product_id);
        let eff_max = req.max_per_buyer.unwrap_or(existing.max_per_buyer);
        let eff_daily = req.daily_limit.unwrap_or(existing.daily_limit);
        let eff_block = req.block_blacklisted.unwrap_or(existing.block_blacklisted);
        let eff_enabled = req.enabled.unwrap_or(existing.enabled);
        let eff_note = req
            .note
            .as_deref()
            .unwrap_or(&existing.note)
            .trim()
            .to_string();

        if let Err(e) = validate_purchase_limit_values(&eff_name, eff_max, eff_daily) {
            return Ok(Err(e));
        }
        if let Some(aid) = eff_acc {
            if !account_exists(conn, aid)? {
                return Ok(Err(ErpError::not_found(format!("店铺账号 #{aid} 不存在"))));
            }
        }
        if let Some(pid) = eff_prod {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("商品 #{pid} 不存在"))));
            }
        }

        let now = now_iso();
        conn.execute(
            "UPDATE erp_purchase_limits
             SET name = ?1, account_id = ?2, product_id = ?3, max_per_buyer = ?4,
                 daily_limit = ?5, block_blacklisted = ?6, enabled = ?7, note = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                eff_name,
                eff_acc,
                eff_prod,
                eff_max,
                eff_daily,
                i64::from(eff_block),
                i64::from(eff_enabled),
                eff_note,
                now,
                id
            ],
        )?;
        let row =
            load_purchase_limit_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "purchase_limits", "action": "updated", "rule": &updated }),
    );
    Ok(Json(updated))
}

async fn delete_purchase_limit(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_purchase_limits WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("限购规则 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "purchase_limits", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// --- 2.2 Finance Reports & CSV ---

fn build_finance_report(
    db: &Database,
    account_id: Option<i64>,
    days: i64,
) -> ErpResult<FinanceReport> {
    if !(1..=365).contains(&days) {
        return Err(ErpError::bad_request("统计天数 days 必须在 1~365 之间"));
    }

    db_exec(db, |conn| {
        if let Some(aid) = account_id {
            if !account_exists(conn, aid)? {
                return Ok(Err(ErpError::not_found(format!("店铺账号 #{aid} 不存在"))));
            }
        }

        let today = Utc::now().date_naive();
        let mut date_list = Vec::with_capacity(days as usize);
        for offset in (0..days).rev() {
            if let Some(d) = today.checked_sub_days(Days::new(offset as u64)) {
                date_list.push(d.format("%Y-%m-%d").to_string());
            }
        }
        let start_date = date_list
            .first()
            .cloned()
            .unwrap_or_else(|| today.format("%Y-%m-%d").to_string());

        let accounts: Vec<(i64, String)> = {
            let mut stmt = conn.prepare("SELECT id, name FROM accounts ORDER BY id ASC")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut shop_map: HashMap<i64, FinanceShopRow> = HashMap::new();
        let mut shop_order_ids: Vec<i64> = Vec::new();
        for (aid, aname) in accounts {
            if let Some(filter_id) = account_id {
                if aid != filter_id {
                    continue;
                }
            }
            shop_order_ids.push(aid);
            shop_map.insert(
                aid,
                FinanceShopRow {
                    account_id: aid,
                    account_name: aname,
                    order_count: 0,
                    paid_order_count: 0,
                    refund_count: 0,
                    gmv: 0.0,
                    refund_amount: 0.0,
                    net_revenue: 0.0,
                    avg_order_value: 0.0,
                    conversation_count: 0,
                    conversion_rate: 0.0,
                },
            );
        }

        #[derive(Default)]
        struct DailyAcc {
            order_count: i64,
            paid_order_count: i64,
            refund_count: i64,
            gmv: f64,
            refund_amount: f64,
            conversations: i64,
        }
        let mut daily_map: HashMap<String, DailyAcc> = date_list
            .iter()
            .map(|d| (d.clone(), DailyAcc::default()))
            .collect();

        // 统计订单
        let mut total_orders: i64 = 0;
        let mut paid_orders: i64 = 0;
        let mut completed_orders: i64 = 0;
        let mut total_gmv: f64 = 0.0;

        {
            let mut stmt = conn.prepare(
                "SELECT account_id, final_price, status, substr(created_at, 1, 10)
                 FROM orders
                 WHERE substr(created_at, 1, 10) >= ?1",
            )?;
            let rows = stmt.query_map(params![start_date], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for r in rows {
                let (aid, price, status, day) = r?;
                if let Some(filter_id) = account_id {
                    if aid != filter_id {
                        continue;
                    }
                }
                total_orders += 1;
                let is_paid = matches!(
                    status.as_str(),
                    "pending_shipment" | "shipped" | "completed" | "refunding"
                );
                if status == "completed" {
                    completed_orders += 1;
                }
                if is_paid {
                    paid_orders += 1;
                    total_gmv += price;
                }
                if let Some(shop) = shop_map.get_mut(&aid) {
                    shop.order_count += 1;
                    if is_paid {
                        shop.paid_order_count += 1;
                        shop.gmv += price;
                    }
                }
                if let Some(d_acc) = daily_map.get_mut(&day) {
                    d_acc.order_count += 1;
                    if is_paid {
                        d_acc.paid_order_count += 1;
                        d_acc.gmv += price;
                    }
                }
            }
        }

        // 统计售后退款
        let mut refund_orders: i64 = 0;
        let mut total_refund_amount: f64 = 0.0;
        {
            let mut stmt = conn.prepare(
                "SELECT account_id, refund_amount, status, substr(created_at, 1, 10)
                 FROM erp_refunds
                 WHERE substr(created_at, 1, 10) >= ?1",
            )?;
            let rows = stmt.query_map(params![start_date], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for r in rows {
                let (aid, amount, status, day) = r?;
                if let Some(filter_id) = account_id {
                    if aid != filter_id {
                        continue;
                    }
                }
                if matches!(status.as_str(), "rejected" | "closed") {
                    continue;
                }
                refund_orders += 1;
                total_refund_amount += amount;
                if let Some(shop) = shop_map.get_mut(&aid) {
                    shop.refund_count += 1;
                    shop.refund_amount += amount;
                }
                if let Some(d_acc) = daily_map.get_mut(&day) {
                    d_acc.refund_count += 1;
                    d_acc.refund_amount += amount;
                }
            }
        }

        // 统计会话数以计算转化率
        let mut total_conversations: i64 = 0;
        {
            let mut stmt = conn.prepare(
                "SELECT account_id, substr(updated_at, 1, 10)
                 FROM conversations
                 WHERE substr(updated_at, 1, 10) >= ?1",
            )?;
            let rows = stmt.query_map(params![start_date], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for r in rows {
                let (aid, day) = r?;
                if let Some(filter_id) = account_id {
                    if aid != filter_id {
                        continue;
                    }
                }
                total_conversations += 1;
                if let Some(shop) = shop_map.get_mut(&aid) {
                    shop.conversation_count += 1;
                }
                if let Some(d_acc) = daily_map.get_mut(&day) {
                    d_acc.conversations += 1;
                }
            }
        }

        let by_shop: Vec<FinanceShopRow> = shop_order_ids
            .into_iter()
            .filter_map(|aid| shop_map.remove(&aid))
            .map(|mut s| {
                s.gmv = round2(s.gmv);
                s.refund_amount = round2(s.refund_amount);
                s.net_revenue = round2((s.gmv - s.refund_amount).max(0.0));
                s.avg_order_value = if s.paid_order_count > 0 {
                    round2(s.gmv / s.paid_order_count as f64)
                } else {
                    0.0
                };
                s.conversion_rate = if s.conversation_count > 0 {
                    round2(
                        ((s.paid_order_count as f64 / s.conversation_count as f64) * 100.0)
                            .min(100.0),
                    )
                } else if s.paid_order_count > 0 {
                    100.0
                } else {
                    0.0
                };
                s
            })
            .collect();

        let daily: Vec<FinanceDailyPoint> = date_list
            .into_iter()
            .map(|date| {
                let acc = daily_map.remove(&date).unwrap_or_default();
                let gmv = round2(acc.gmv);
                let refund_amt = round2(acc.refund_amount);
                let net = round2((gmv - refund_amt).max(0.0));
                let aov = if acc.paid_order_count > 0 {
                    round2(gmv / acc.paid_order_count as f64)
                } else {
                    0.0
                };
                let conv = if acc.conversations > 0 {
                    round2(
                        ((acc.paid_order_count as f64 / acc.conversations as f64) * 100.0)
                            .min(100.0),
                    )
                } else if acc.paid_order_count > 0 {
                    100.0
                } else {
                    0.0
                };
                FinanceDailyPoint {
                    date,
                    order_count: acc.order_count,
                    paid_order_count: acc.paid_order_count,
                    refund_count: acc.refund_count,
                    gmv,
                    refund_amount: refund_amt,
                    net_revenue: net,
                    avg_order_value: aov,
                    conversion_rate: conv,
                }
            })
            .collect();

        let gmv = round2(total_gmv);
        let refund_amount = round2(total_refund_amount);
        let net_revenue = round2((gmv - refund_amount).max(0.0));
        let avg_order_value = if paid_orders > 0 {
            round2(gmv / paid_orders as f64)
        } else {
            0.0
        };
        let conversion_rate = if total_conversations > 0 {
            round2(((paid_orders as f64 / total_conversations as f64) * 100.0).min(100.0))
        } else if paid_orders > 0 {
            100.0
        } else {
            0.0
        };

        Ok(Ok(FinanceReport {
            days,
            account_id,
            generated_at: now_iso(),
            total_orders,
            paid_orders,
            completed_orders,
            refund_orders,
            gmv,
            refund_amount,
            net_revenue,
            avg_order_value,
            total_conversations,
            conversion_rate,
            daily,
            by_shop,
        }))
    })
}

async fn get_finance_report(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<FinanceReportQuery>,
) -> ErpResult<Json<FinanceReport>> {
    let days = q.days.unwrap_or(30);
    let report = build_finance_report(&state.db, q.account_id, days)?;
    Ok(Json(report))
}

async fn export_finance_csv(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<FinanceReportQuery>,
) -> ErpResult<Response> {
    let days = q.days.unwrap_or(30);
    let report = build_finance_report(&state.db, q.account_id, days)?;

    let mut csv = String::from("\u{FEFF}");
    csv.push_str("维度,名称/日期,订单总数,成交单数,退款单数,GMV(元),退款额(元),净收入(元),客单价(元),转化率(%)\r\n");
    csv.push_str(&format!(
        "总计,近{}天,{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2}\r\n",
        report.days,
        report.total_orders,
        report.paid_orders,
        report.refund_orders,
        report.gmv,
        report.refund_amount,
        report.net_revenue,
        report.avg_order_value,
        report.conversion_rate
    ));
    for shop in &report.by_shop {
        csv.push_str(&format!(
            "按店铺,{},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2}\r\n",
            csv_escape(&shop.account_name),
            shop.order_count,
            shop.paid_order_count,
            shop.refund_count,
            shop.gmv,
            shop.refund_amount,
            shop.net_revenue,
            shop.avg_order_value,
            shop.conversion_rate
        ));
    }
    for day in &report.daily {
        csv.push_str(&format!(
            "按日,{},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2}\r\n",
            csv_escape(&day.date),
            day.order_count,
            day.paid_order_count,
            day.refund_count,
            day.gmv,
            day.refund_amount,
            day.net_revenue,
            day.avg_order_value,
            day.conversion_rate
        ));
    }

    let mut resp = Response::new(axum::body::Body::from(csv));
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    resp.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"xianyu_finance_report.csv\""),
    );
    Ok(resp)
}

// --- 2.3 Worry-Free Selling ---

fn load_worry_free_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<WorryFreeRule>> {
    conn.query_row(
        "SELECT w.id, w.account_id, COALESCE(a.name, ''),
                w.product_id, COALESCE(p.title, '店铺全部商品'),
                w.target_stock, w.low_stock_threshold, w.auto_restock, w.auto_relist,
                w.price_strategy, w.min_price_floor, w.max_price_ceiling,
                w.enabled, w.last_triggered_at, w.created_at, w.updated_at
         FROM erp_worry_free_rules w
         LEFT JOIN accounts a ON a.id = w.account_id
         LEFT JOIN products p ON p.id = w.product_id
         WHERE w.id = ?1",
        params![id],
        |r| {
            Ok(WorryFreeRule {
                id: r.get(0)?,
                account_id: r.get(1)?,
                account_name: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                target_stock: r.get(5)?,
                low_stock_threshold: r.get(6)?,
                auto_restock: r.get::<_, i64>(7)? != 0,
                auto_relist: r.get::<_, i64>(8)? != 0,
                price_strategy: r.get(9)?,
                min_price_floor: r.get(10)?,
                max_price_ceiling: r.get(11)?,
                enabled: r.get::<_, i64>(12)? != 0,
                last_triggered_at: r.get(13)?,
                created_at: r.get(14)?,
                updated_at: r.get(15)?,
            })
        },
    )
    .optional()
}

fn validate_worry_free_values(
    target_stock: i32,
    low_stock_threshold: i32,
    strategy: &str,
    min_floor: f64,
    max_ceiling: f64,
) -> ErpResult<()> {
    if !(1..=999_999).contains(&target_stock) {
        return Err(ErpError::bad_request(
            "目标库存 target_stock 必须在 1~999999 之间",
        ));
    }
    if low_stock_threshold < 0 || low_stock_threshold > target_stock {
        return Err(ErpError::bad_request(
            "低库存阈值 low_stock_threshold 必须在 0 ~ target_stock 之间",
        ));
    }
    if !VALID_WORRY_FREE_STRATEGIES.contains(&strategy) {
        return Err(ErpError::bad_request(format!(
            "托管调价策略 price_strategy 仅支持：{}",
            VALID_WORRY_FREE_STRATEGIES.join("/")
        )));
    }
    if !min_floor.is_finite() || min_floor < 0.0 {
        return Err(ErpError::bad_request(
            "最低保底价 min_price_floor 必须 >= 0",
        ));
    }
    if !max_ceiling.is_finite() || max_ceiling < 0.0 {
        return Err(ErpError::bad_request(
            "最高上限价 max_price_ceiling 必须 >= 0",
        ));
    }
    if max_ceiling > 0.0 && max_ceiling < min_floor {
        return Err(ErpError::bad_request(
            "最高上限价 max_price_ceiling 不能低于最低保底价 min_price_floor",
        ));
    }
    Ok(())
}

async fn list_worry_free(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<AccountEnabledQuery>,
) -> ErpResult<Json<Vec<WorryFreeRule>>> {
    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT w.id, w.account_id, COALESCE(a.name, ''),
                    w.product_id, COALESCE(p.title, '店铺全部商品'),
                    w.target_stock, w.low_stock_threshold, w.auto_restock, w.auto_relist,
                    w.price_strategy, w.min_price_floor, w.max_price_ceiling,
                    w.enabled, w.last_triggered_at, w.created_at, w.updated_at
             FROM erp_worry_free_rules w
             LEFT JOIN accounts a ON a.id = w.account_id
             LEFT JOIN products p ON p.id = w.product_id
             ORDER BY w.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(WorryFreeRule {
                id: r.get(0)?,
                account_id: r.get(1)?,
                account_name: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                target_stock: r.get(5)?,
                low_stock_threshold: r.get(6)?,
                auto_restock: r.get::<_, i64>(7)? != 0,
                auto_relist: r.get::<_, i64>(8)? != 0,
                price_strategy: r.get(9)?,
                min_price_floor: r.get(10)?,
                max_price_ceiling: r.get(11)?,
                enabled: r.get::<_, i64>(12)? != 0,
                last_triggered_at: r.get(13)?,
                created_at: r.get(14)?,
                updated_at: r.get(15)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let rule = item?;
            if let Some(aid) = q.account_id {
                if rule.account_id != aid {
                    continue;
                }
            }
            if let Some(en) = q.enabled {
                if rule.enabled != en {
                    continue;
                }
            }
            out.push(rule);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn create_worry_free(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateWorryFreeReq>,
) -> ErpResult<(StatusCode, Json<WorryFreeRule>)> {
    let strategy = req
        .price_strategy
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("fixed")
        .to_string();
    let min_floor = round2(req.min_price_floor.unwrap_or(0.0));
    let max_ceiling = round2(req.max_price_ceiling.unwrap_or(0.0));
    validate_worry_free_values(
        req.target_stock,
        req.low_stock_threshold,
        &strategy,
        min_floor,
        max_ceiling,
    )?;

    let created = db_exec(&state.db, |conn| {
        if !account_exists(conn, req.account_id)? {
            return Ok(Err(ErpError::not_found(format!(
                "店铺账号 #{} 不存在",
                req.account_id
            ))));
        }
        if let Some(pid) = req.product_id {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("商品 #{pid} 不存在"))));
            }
        }
        let now = now_iso();
        conn.execute(
            "INSERT INTO erp_worry_free_rules (account_id, product_id, target_stock, low_stock_threshold, auto_restock, auto_relist, price_strategy, min_price_floor, max_price_ceiling, enabled, last_triggered_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, ?11)",
            params![
                req.account_id,
                req.product_id,
                req.target_stock,
                req.low_stock_threshold,
                i64::from(req.auto_restock.unwrap_or(true)),
                i64::from(req.auto_relist.unwrap_or(true)),
                strategy,
                min_floor,
                max_ceiling,
                i64::from(req.enabled.unwrap_or(true)),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_worry_free_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "worry_free", "action": "created", "rule": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_worry_free(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdateWorryFreeReq>,
) -> ErpResult<Json<WorryFreeRule>> {
    let updated = db_exec(&state.db, |conn| {
        let Some(existing) = load_worry_free_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("无忧卖规则 #{id} 不存在"))));
        };
        let eff_acc = req.account_id.unwrap_or(existing.account_id);
        let eff_prod = req.product_id.unwrap_or(existing.product_id);
        let eff_target = req.target_stock.unwrap_or(existing.target_stock);
        let eff_low = req
            .low_stock_threshold
            .unwrap_or(existing.low_stock_threshold);
        let eff_restock = req.auto_restock.unwrap_or(existing.auto_restock);
        let eff_relist = req.auto_relist.unwrap_or(existing.auto_relist);
        let eff_strategy = req
            .price_strategy
            .as_deref()
            .unwrap_or(&existing.price_strategy)
            .trim()
            .to_string();
        let eff_min = round2(req.min_price_floor.unwrap_or(existing.min_price_floor));
        let eff_max = round2(req.max_price_ceiling.unwrap_or(existing.max_price_ceiling));
        let eff_enabled = req.enabled.unwrap_or(existing.enabled);

        if let Err(e) =
            validate_worry_free_values(eff_target, eff_low, &eff_strategy, eff_min, eff_max)
        {
            return Ok(Err(e));
        }
        if !account_exists(conn, eff_acc)? {
            return Ok(Err(ErpError::not_found(format!(
                "店铺账号 #{eff_acc} 不存在"
            ))));
        }
        if let Some(pid) = eff_prod {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("商品 #{pid} 不存在"))));
            }
        }

        let now = now_iso();
        conn.execute(
            "UPDATE erp_worry_free_rules
             SET account_id = ?1, product_id = ?2, target_stock = ?3, low_stock_threshold = ?4,
                 auto_restock = ?5, auto_relist = ?6, price_strategy = ?7,
                 min_price_floor = ?8, max_price_ceiling = ?9, enabled = ?10, updated_at = ?11
             WHERE id = ?12",
            params![
                eff_acc,
                eff_prod,
                eff_target,
                eff_low,
                i64::from(eff_restock),
                i64::from(eff_relist),
                eff_strategy,
                eff_min,
                eff_max,
                i64::from(eff_enabled),
                now,
                id
            ],
        )?;
        let row = load_worry_free_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "worry_free", "action": "updated", "rule": &updated }),
    );
    Ok(Json(updated))
}

async fn delete_worry_free(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute(
            "DELETE FROM erp_worry_free_rules WHERE id = ?1",
            params![id],
        )?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("无忧卖规则 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "worry_free", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// --- 2.4 Flash Sales ---

fn load_flash_sale_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<FlashSaleRule>> {
    conn.query_row(
        "SELECT f.id, f.title, f.account_id, COALESCE(a.name, ''),
                f.product_id, COALESCE(p.title, ''),
                f.original_price, f.flash_price, f.start_time, f.end_time,
                f.quota, f.sold_count, f.auto_schedule, f.status, f.enabled,
                f.created_at, f.updated_at
         FROM erp_flash_sales f
         LEFT JOIN accounts a ON a.id = f.account_id
         LEFT JOIN products p ON p.id = f.product_id
         WHERE f.id = ?1",
        params![id],
        |r| {
            Ok(FlashSaleRule {
                id: r.get(0)?,
                title: r.get(1)?,
                account_id: r.get(2)?,
                account_name: r.get(3)?,
                product_id: r.get(4)?,
                product_title: r.get(5)?,
                original_price: r.get(6)?,
                flash_price: r.get(7)?,
                start_time: r.get(8)?,
                end_time: r.get(9)?,
                quota: r.get(10)?,
                sold_count: r.get(11)?,
                auto_schedule: r.get::<_, i64>(12)? != 0,
                status: r.get(13)?,
                enabled: r.get::<_, i64>(14)? != 0,
                created_at: r.get(15)?,
                updated_at: r.get(16)?,
            })
        },
    )
    .optional()
}

fn validate_flash_sale_values(
    flash_price: f64,
    start_time: &str,
    end_time: &str,
    quota: i32,
    status: &str,
) -> ErpResult<()> {
    if !flash_price.is_finite() || flash_price <= 0.0 || flash_price > 10_000_000.0 {
        return Err(ErpError::bad_request(
            "限时特惠价 flash_price 必须为大于 0 的有效数值",
        ));
    }
    let st = start_time.trim();
    let et = end_time.trim();
    if st.is_empty() || et.is_empty() {
        return Err(ErpError::bad_request(
            "开始时间 start_time 与结束时间 end_time 不能为空",
        ));
    }
    if et <= st {
        return Err(ErpError::bad_request(
            "结束时间 end_time 必须晚于开始时间 start_time",
        ));
    }
    if !(1..=999_999).contains(&quota) {
        return Err(ErpError::bad_request("限量份数 quota 必须在 1~999999 之间"));
    }
    if !VALID_FLASH_SALE_STATUSES.contains(&status) {
        return Err(ErpError::bad_request(format!(
            "活动状态 status 仅支持：{}",
            VALID_FLASH_SALE_STATUSES.join("/")
        )));
    }
    Ok(())
}

async fn list_flash_sales(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<FlashSaleListQuery>,
) -> ErpResult<Json<Vec<FlashSaleRule>>> {
    let status_filter = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref st) = status_filter {
        if !VALID_FLASH_SALE_STATUSES.contains(&st.as_str()) {
            return Err(ErpError::bad_request(format!(
                "无效的活动状态 status='{st}'"
            )));
        }
    }

    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT f.id, f.title, f.account_id, COALESCE(a.name, ''),
                    f.product_id, COALESCE(p.title, ''),
                    f.original_price, f.flash_price, f.start_time, f.end_time,
                    f.quota, f.sold_count, f.auto_schedule, f.status, f.enabled,
                    f.created_at, f.updated_at
             FROM erp_flash_sales f
             LEFT JOIN accounts a ON a.id = f.account_id
             LEFT JOIN products p ON p.id = f.product_id
             ORDER BY f.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FlashSaleRule {
                id: r.get(0)?,
                title: r.get(1)?,
                account_id: r.get(2)?,
                account_name: r.get(3)?,
                product_id: r.get(4)?,
                product_title: r.get(5)?,
                original_price: r.get(6)?,
                flash_price: r.get(7)?,
                start_time: r.get(8)?,
                end_time: r.get(9)?,
                quota: r.get(10)?,
                sold_count: r.get(11)?,
                auto_schedule: r.get::<_, i64>(12)? != 0,
                status: r.get(13)?,
                enabled: r.get::<_, i64>(14)? != 0,
                created_at: r.get(15)?,
                updated_at: r.get(16)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let row = item?;
            if let Some(aid) = q.account_id {
                if row.account_id != aid {
                    continue;
                }
            }
            if let Some(ref st) = status_filter {
                if &row.status != st {
                    continue;
                }
            }
            out.push(row);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn create_flash_sale(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateFlashSaleReq>,
) -> ErpResult<(StatusCode, Json<FlashSaleRule>)> {
    let status = req
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("scheduled")
        .to_string();
    let flash_price = round2(req.flash_price);
    validate_flash_sale_values(
        flash_price,
        &req.start_time,
        &req.end_time,
        req.quota,
        &status,
    )?;

    let created = db_exec(&state.db, |conn| {
        if !account_exists(conn, req.account_id)? {
            return Ok(Err(ErpError::not_found(format!(
                "店铺账号 #{} 不存在",
                req.account_id
            ))));
        }
        let prod_info: Option<(String, f64)> = conn
            .query_row(
                "SELECT title, price FROM products WHERE id = ?1",
                params![req.product_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((prod_title, prod_price)) = prod_info else {
            return Ok(Err(ErpError::not_found(format!(
                "商品 #{} 不存在",
                req.product_id
            ))));
        };

        let original_price = round2(req.original_price.unwrap_or(prod_price));
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("限时特惠 - {}", truncate_chars(&prod_title, 30)));
        let now = now_iso();

        conn.execute(
            "INSERT INTO erp_flash_sales (title, account_id, product_id, original_price, flash_price, start_time, end_time, quota, sold_count, auto_schedule, status, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?12, ?12)",
            params![
                title,
                req.account_id,
                req.product_id,
                original_price,
                flash_price,
                req.start_time.trim(),
                req.end_time.trim(),
                req.quota,
                i64::from(req.auto_schedule.unwrap_or(true)),
                status,
                i64::from(req.enabled.unwrap_or(true)),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_flash_sale_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "flash_sales", "action": "created", "rule": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_flash_sale(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdateFlashSaleReq>,
) -> ErpResult<Json<FlashSaleRule>> {
    let updated = db_exec(&state.db, |conn| {
        let Some(existing) = load_flash_sale_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("限时售活动 #{id} 不存在"))));
        };
        let eff_title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&existing.title)
            .to_string();
        let eff_price = round2(req.flash_price.unwrap_or(existing.flash_price));
        let eff_start = req
            .start_time
            .as_deref()
            .unwrap_or(&existing.start_time)
            .trim()
            .to_string();
        let eff_end = req
            .end_time
            .as_deref()
            .unwrap_or(&existing.end_time)
            .trim()
            .to_string();
        let eff_quota = req.quota.unwrap_or(existing.quota);
        let eff_sold = req.sold_count.unwrap_or(existing.sold_count).max(0);
        let eff_auto = req.auto_schedule.unwrap_or(existing.auto_schedule);
        let eff_status = req
            .status
            .as_deref()
            .unwrap_or(&existing.status)
            .trim()
            .to_string();
        let eff_enabled = req.enabled.unwrap_or(existing.enabled);

        if let Err(e) =
            validate_flash_sale_values(eff_price, &eff_start, &eff_end, eff_quota, &eff_status)
        {
            return Ok(Err(e));
        }

        let now = now_iso();
        conn.execute(
            "UPDATE erp_flash_sales
             SET title = ?1, flash_price = ?2, start_time = ?3, end_time = ?4,
                 quota = ?5, sold_count = ?6, auto_schedule = ?7, status = ?8, enabled = ?9, updated_at = ?10
             WHERE id = ?11",
            params![
                eff_title,
                eff_price,
                eff_start,
                eff_end,
                eff_quota,
                eff_sold,
                i64::from(eff_auto),
                eff_status,
                i64::from(eff_enabled),
                now,
                id
            ],
        )?;
        let row = load_flash_sale_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "flash_sales", "action": "updated", "rule": &updated }),
    );
    Ok(Json(updated))
}

async fn delete_flash_sale(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_flash_sales WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("限时售活动 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "flash_sales", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// ==================== 3. Card / Activation Code Warehouse ====================

fn render_card_template(
    template: &str,
    product_title: &str,
    card_code: &str,
    buyer_name: &str,
    order_no: &str,
) -> String {
    template
        .replace("{product_title}", product_title)
        .replace("{card_code}", card_code)
        .replace("{buyer_name}", buyer_name)
        .replace("{order_no}", order_no)
}

fn load_card_type_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<CardTypeView>> {
    conn.query_row(
        "SELECT ct.id, ct.name, ct.category, ct.product_id, COALESCE(p.title, ''),
                ct.price, ct.description,
                COUNT(c.id) AS total_count,
                COALESCE(SUM(CASE WHEN c.status = 'available' THEN 1 ELSE 0 END), 0) AS available,
                COALESCE(SUM(CASE WHEN c.status = 'used' THEN 1 ELSE 0 END), 0) AS used,
                COALESCE(SUM(CASE WHEN c.status = 'trashed' THEN 1 ELSE 0 END), 0) AS trashed,
                ct.created_at, ct.updated_at
         FROM erp_card_types ct
         LEFT JOIN products p ON p.id = ct.product_id
         LEFT JOIN erp_card_codes c ON c.card_type_id = ct.id
         WHERE ct.id = ?1
         GROUP BY ct.id",
        params![id],
        |r| {
            Ok(CardTypeView {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                price: r.get(5)?,
                description: r.get(6)?,
                total_count: r.get(7)?,
                available: r.get(8)?,
                used: r.get(9)?,
                trashed: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        },
    )
    .optional()
}

async fn list_card_types(State(state): State<Arc<AppState>>) -> ErpResult<Json<Vec<CardTypeView>>> {
    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT ct.id, ct.name, ct.category, ct.product_id, COALESCE(p.title, ''),
                    ct.price, ct.description,
                    COUNT(c.id) AS total_count,
                    COALESCE(SUM(CASE WHEN c.status = 'available' THEN 1 ELSE 0 END), 0) AS available,
                    COALESCE(SUM(CASE WHEN c.status = 'used' THEN 1 ELSE 0 END), 0) AS used,
                    COALESCE(SUM(CASE WHEN c.status = 'trashed' THEN 1 ELSE 0 END), 0) AS trashed,
                    ct.created_at, ct.updated_at
             FROM erp_card_types ct
             LEFT JOIN products p ON p.id = ct.product_id
             LEFT JOIN erp_card_codes c ON c.card_type_id = ct.id
             GROUP BY ct.id
             ORDER BY ct.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CardTypeView {
                id: r.get(0)?,
                name: r.get(1)?,
                category: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                price: r.get(5)?,
                description: r.get(6)?,
                total_count: r.get(7)?,
                available: r.get(8)?,
                used: r.get(9)?,
                trashed: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        })?;
        Ok(Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    })?;
    Ok(Json(items))
}

async fn create_card_type(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateCardTypeReq>,
) -> ErpResult<(StatusCode, Json<CardTypeView>)> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(ErpError::bad_request("卡种名称 name 不能为空"));
    }
    if name.chars().count() > 80 {
        return Err(ErpError::bad_request("卡种名称不能超过 80 个字符"));
    }
    let price = round2(req.price.unwrap_or(0.0));
    if !price.is_finite() || price < 0.0 {
        return Err(ErpError::bad_request("卡种面额/售价 price 必须 >= 0"));
    }

    let created = db_exec(&state.db, |conn| {
        if let Some(pid) = req.product_id {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("关联商品 #{pid} 不存在"))));
            }
        }
        let now = now_iso();
        let category = req
            .category
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("通用卡密");
        conn.execute(
            "INSERT INTO erp_card_types (name, category, product_id, price, description, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                name,
                category,
                req.product_id,
                price,
                req.description.as_deref().unwrap_or("").trim(),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_card_type_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "type_created", "card_type": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_card_type(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdateCardTypeReq>,
) -> ErpResult<Json<CardTypeView>> {
    let updated = db_exec(&state.db, |conn| {
        let Some(existing) = load_card_type_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("卡种 #{id} 不存在"))));
        };
        let eff_name = req
            .name
            .as_deref()
            .unwrap_or(&existing.name)
            .trim()
            .to_string();
        if eff_name.is_empty() || eff_name.chars().count() > 80 {
            return Ok(Err(ErpError::bad_request(
                "卡种名称不能为空且不能超过 80 字符",
            )));
        }
        let eff_cat = req
            .category
            .as_deref()
            .unwrap_or(&existing.category)
            .trim()
            .to_string();
        let eff_prod = req.product_id.unwrap_or(existing.product_id);
        if let Some(pid) = eff_prod {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("关联商品 #{pid} 不存在"))));
            }
        }
        let eff_price = round2(req.price.unwrap_or(existing.price));
        if !eff_price.is_finite() || eff_price < 0.0 {
            return Ok(Err(ErpError::bad_request("卡种价格 price 必须 >= 0")));
        }
        let eff_desc = req
            .description
            .as_deref()
            .unwrap_or(&existing.description)
            .trim()
            .to_string();
        let now = now_iso();
        conn.execute(
            "UPDATE erp_card_types
             SET name = ?1, category = ?2, product_id = ?3, price = ?4, description = ?5, updated_at = ?6
             WHERE id = ?7",
            params![eff_name, eff_cat, eff_prod, eff_price, eff_desc, now, id],
        )?;
        let row = load_card_type_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "type_updated", "card_type": &updated }),
    );
    Ok(Json(updated))
}

async fn delete_card_type(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_card_types WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("卡种 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "type_deleted", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

fn load_card_code_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<CardCodeRow>> {
    conn.query_row(
        "SELECT c.id, c.card_type_id, COALESCE(ct.name, ''), c.code, c.batch_no,
                c.status, c.buyer_name, c.order_no, c.dispatched_at, c.trashed_at, c.created_at
         FROM erp_card_codes c
         LEFT JOIN erp_card_types ct ON ct.id = c.card_type_id
         WHERE c.id = ?1",
        params![id],
        |r| {
            Ok(CardCodeRow {
                id: r.get(0)?,
                card_type_id: r.get(1)?,
                card_type_name: r.get(2)?,
                code: r.get(3)?,
                batch_no: r.get(4)?,
                status: r.get(5)?,
                buyer_name: r.get(6)?,
                order_no: r.get(7)?,
                dispatched_at: r.get(8)?,
                trashed_at: r.get(9)?,
                created_at: r.get(10)?,
            })
        },
    )
    .optional()
}

async fn list_card_codes(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<CardCodeListQuery>,
) -> ErpResult<Json<Vec<CardCodeRow>>> {
    let status_filter = q
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref st) = status_filter {
        if !VALID_CARD_CODE_STATUSES.contains(&st.as_str()) {
            return Err(ErpError::bad_request(
                "卡密状态 status 仅支持 available / used / trashed",
            ));
        }
    }
    let kw_lower = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);

    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT c.id, c.card_type_id, COALESCE(ct.name, ''), c.code, c.batch_no,
                    c.status, c.buyer_name, c.order_no, c.dispatched_at, c.trashed_at, c.created_at
             FROM erp_card_codes c
             LEFT JOIN erp_card_types ct ON ct.id = c.card_type_id
             ORDER BY c.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CardCodeRow {
                id: r.get(0)?,
                card_type_id: r.get(1)?,
                card_type_name: r.get(2)?,
                code: r.get(3)?,
                batch_no: r.get(4)?,
                status: r.get(5)?,
                buyer_name: r.get(6)?,
                order_no: r.get(7)?,
                dispatched_at: r.get(8)?,
                trashed_at: r.get(9)?,
                created_at: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let row = item?;
            if let Some(ct_id) = q.card_type_id {
                if row.card_type_id != ct_id {
                    continue;
                }
            }
            if let Some(ref st) = status_filter {
                if &row.status != st {
                    continue;
                }
            }
            if let Some(ref kw) = kw_lower {
                let matched = row.code.to_lowercase().contains(kw)
                    || row.batch_no.to_lowercase().contains(kw)
                    || row.buyer_name.to_lowercase().contains(kw)
                    || row.order_no.to_lowercase().contains(kw)
                    || row.card_type_name.to_lowercase().contains(kw);
                if !matched {
                    continue;
                }
            }
            out.push(row);
            if out.len() >= limit {
                break;
            }
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn batch_import_card_codes(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<BatchImportCardsReq>,
) -> ErpResult<Json<BatchImportCardsResp>> {
    let mut lines: Vec<String> = Vec::new();
    for line in req.raw_lines.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    if let Some(extra) = req.codes {
        for code in extra {
            let trimmed = code.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }
    }
    if lines.is_empty() {
        return Err(ErpError::bad_request(
            "导入内容不能为空，请至少提供 1 行激活码",
        ));
    }
    if lines.len() > 5000 {
        return Err(ErpError::bad_request("单次批量导入最多支持 5000 条激活码"));
    }
    if lines.iter().any(|l| l.chars().count() > 256) {
        return Err(ErpError::bad_request("单条激活码长度不能超过 256 个字符"));
    }

    let batch_no = req
        .batch_no
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generate_code_no("BATCH-"));

    let resp = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM erp_card_types WHERE id = ?1",
                params![req.card_type_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(Err(ErpError::not_found(format!(
                "卡种 #{} 不存在",
                req.card_type_id
            ))));
        }

        let now = now_iso();
        let total_lines = lines.len();
        let mut imported_count = 0usize;
        let mut duplicate_count = 0usize;

        for code in &lines {
            let changed = tx.execute(
                "INSERT OR IGNORE INTO erp_card_codes (card_type_id, code, batch_no, status, buyer_name, order_no, dispatched_at, trashed_at, created_at)
                 VALUES (?1, ?2, ?3, 'available', '', '', NULL, NULL, ?4)",
                params![req.card_type_id, code, batch_no, now],
            )?;
            if changed > 0 {
                imported_count += 1;
            } else {
                duplicate_count += 1;
            }
        }

        tx.commit()?;
        Ok(Ok(BatchImportCardsResp {
            card_type_id: req.card_type_id,
            batch_no,
            total_lines,
            imported_count,
            duplicate_count,
        }))
    })?;

    state.record_audit(
        "cards",
        "info",
        None,
        &format!(
            "卡种 #{} 批量导入激活码：成功 {} 条，重复跳过 {} 条（批次 {}）",
            resp.card_type_id, resp.imported_count, resp.duplicate_count, resp.batch_no
        ),
        None,
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "batch_import", "result": &resp }),
    );
    Ok(Json(resp))
}

async fn soft_delete_card_code(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM erp_card_codes WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(st) = status else {
            return Ok(Err(ErpError::not_found(format!("激活码 #{id} 不存在"))));
        };
        if st == "trashed" {
            return Ok(Err(ErpError::bad_request("该激活码已在回收站中")));
        }
        let now = now_iso();
        conn.execute(
            "UPDATE erp_card_codes SET status = 'trashed', trashed_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(Ok(()))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "code_trashed", "id": id }),
    );
    Ok(Json(
        json!({ "trashed": true, "id": id, "status": "trashed" }),
    ))
}

async fn dispatch_cards(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<DispatchCardReq>,
) -> ErpResult<(StatusCode, Json<CardDispatchLog>)> {
    let buyer_name = req.buyer_name.trim().to_string();
    if buyer_name.is_empty() {
        return Err(ErpError::bad_request("买家名称 buyer_name 不能为空"));
    }
    if req.card_type_id.is_none() && req.bundle_id.is_none() {
        return Err(ErpError::bad_request(
            "必须指定 card_type_id 或 bundle_id 之一进行发卡",
        ));
    }
    let single_qty = req.quantity.unwrap_or(1);
    if !(1..=20).contains(&single_qty) {
        return Err(ErpError::bad_request(
            "单次发卡数量 quantity 必须在 1~20 之间",
        ));
    }
    let order_no = req
        .order_no
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generate_code_no("CD"));

    let log = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let now = now_iso();

        // 解析需要扣发的 (card_type_id, card_type_name, quantity) 列表
        let (requirements, label_name, default_prod_title): (
            Vec<(i64, String, i32)>,
            String,
            String,
        ) = if let Some(bid) = req.bundle_id {
            let bundle_row: Option<(String, Option<i64>, String, bool)> = tx
                    .query_row(
                        "SELECT name, product_id, items_json, enabled FROM erp_card_bundles WHERE id = ?1",
                        params![bid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
                    )
                    .optional()?;
            let Some((b_name, b_prod_id, items_json, enabled)) = bundle_row else {
                return Ok(Err(ErpError::not_found(format!("卡密组合 #{bid} 不存在"))));
            };
            if !enabled {
                return Ok(Err(ErpError::bad_request(format!(
                    "卡密组合「{b_name}」已停用"
                ))));
            }
            let specs: Vec<BundleItemSpec> = serde_json::from_str(&items_json).unwrap_or_default();
            if specs.is_empty() {
                return Ok(Err(ErpError::bad_request("该卡密组合未绑定任何卡种")));
            }
            let mut reqs = Vec::with_capacity(specs.len());
            for sp in specs {
                let ct_name: Option<String> = tx
                    .query_row(
                        "SELECT name FROM erp_card_types WHERE id = ?1",
                        params![sp.card_type_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                let Some(ct_name) = ct_name else {
                    return Ok(Err(ErpError::not_found(format!(
                        "组合内卡种 #{} 不存在",
                        sp.card_type_id
                    ))));
                };
                reqs.push((sp.card_type_id, ct_name, sp.quantity.max(1)));
            }
            let prod_title = if let Some(pid) = b_prod_id {
                tx.query_row(
                    "SELECT title FROM products WHERE id = ?1",
                    params![pid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| b_name.clone())
            } else {
                b_name.clone()
            };
            (reqs, b_name, prod_title)
        } else if let Some(ct_id) = req.card_type_id {
            let ct_row: Option<(String, Option<i64>)> = tx
                .query_row(
                    "SELECT name, product_id FROM erp_card_types WHERE id = ?1",
                    params![ct_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((ct_name, ct_prod_id)) = ct_row else {
                return Ok(Err(ErpError::not_found(format!("卡种 #{ct_id} 不存在"))));
            };
            let prod_title = if let Some(pid) = ct_prod_id {
                tx.query_row(
                    "SELECT title FROM products WHERE id = ?1",
                    params![pid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| ct_name.clone())
            } else {
                ct_name.clone()
            };
            (
                vec![(ct_id, ct_name.clone(), single_qty)],
                ct_name,
                prod_title,
            )
        } else {
            return Ok(Err(ErpError::bad_request(
                "必须指定 card_type_id 或 bundle_id 之一进行发卡",
            )));
        };

        // 原子校验并锁定所有待发放卡密（任一卡种库存不足即整体回滚！）
        let mut selected_ids: Vec<i64> = Vec::new();
        let mut selected_codes: Vec<String> = Vec::new();
        let mut formatted_lines: Vec<String> = Vec::new();
        let multi_types = requirements.len() > 1;

        for (ct_id, ct_name, qty) in &requirements {
            let picked: Vec<(i64, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, code FROM erp_card_codes
                     WHERE card_type_id = ?1 AND status = 'available'
                     ORDER BY id ASC
                     LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![ct_id, qty], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            if (picked.len() as i32) < *qty {
                return Ok(Err(ErpError::bad_request(format!(
                    "卡种「{ct_name}」可用库存不足（需要 {qty}，当前仅剩 {}）",
                    picked.len()
                ))));
            }
            for (cid, code) in picked {
                selected_ids.push(cid);
                if multi_types {
                    formatted_lines.push(format!("[{ct_name}] {code}"));
                } else {
                    formatted_lines.push(code.clone());
                }
                selected_codes.push(code);
            }
        }

        // 标记所有选中卡密为 used
        for cid in &selected_ids {
            tx.execute(
                "UPDATE erp_card_codes
                 SET status = 'used', buyer_name = ?1, order_no = ?2, dispatched_at = ?3
                 WHERE id = ?4 AND status = 'available'",
                params![buyer_name, order_no, now, cid],
            )?;
        }

        // 查找发货模板
        let (tpl_id_used, tpl_content): (Option<i64>, String) = if let Some(tid) = req.template_id {
            let tpl: Option<String> = tx
                .query_row(
                    "SELECT content FROM erp_card_templates WHERE id = ?1",
                    params![tid],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(content) = tpl else {
                return Ok(Err(ErpError::not_found(format!("发货模板 #{tid} 不存在"))));
            };
            (Some(tid), content)
        } else {
            let def_tpl: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, content FROM erp_card_templates ORDER BY is_default DESC, id ASC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match def_tpl {
                Some((tid, content)) => (Some(tid), content),
                None => (None, DEFAULT_CARD_TEMPLATE_CONTENT.to_string()),
            }
        };

        let eff_product_title = req
            .product_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_prod_title)
            .to_string();
        let codes_block = formatted_lines.join("\n");
        let rendered_text = render_card_template(
            &tpl_content,
            &eff_product_title,
            &codes_block,
            &buyer_name,
            &order_no,
        );
        let codes_json = serde_json::to_string(&selected_codes).unwrap_or_else(|_| "[]".into());

        tx.execute(
            "INSERT INTO erp_card_dispatch_logs (card_type_id, bundle_id, card_type_name, product_title, buyer_name, order_no, card_codes_json, template_id, rendered_text, resend_count, last_resent_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, ?10)",
            params![
                req.card_type_id,
                req.bundle_id,
                label_name,
                eff_product_title,
                buyer_name,
                order_no,
                codes_json,
                tpl_id_used,
                rendered_text,
                now
            ],
        )?;
        let log_id = tx.last_insert_rowid();
        tx.commit()?;

        Ok(Ok(CardDispatchLog {
            id: log_id,
            card_type_id: req.card_type_id,
            bundle_id: req.bundle_id,
            card_type_name: label_name,
            product_title: eff_product_title,
            buyer_name,
            order_no,
            card_codes: selected_codes,
            template_id: tpl_id_used,
            rendered_text,
            resend_count: 0,
            last_resent_at: None,
            created_at: now,
        }))
    })?;

    state.record_audit(
        "cards",
        "info",
        None,
        &format!(
            "发卡成功：向买家「{}」发放「{}」共 {} 枚激活码（订单：{}）",
            log.buyer_name,
            log.card_type_name,
            log.card_codes.len(),
            log.order_no
        ),
        Some(json!({ "dispatch_log_id": log.id, "count": log.card_codes.len() })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "dispatched", "log": &log }),
    );
    Ok((StatusCode::CREATED, Json(log)))
}

struct RawBundleRow {
    id: i64,
    name: String,
    product_id: Option<i64>,
    product_title: String,
    items_json: String,
    description: String,
    enabled: bool,
    created_at: String,
    updated_at: String,
}

fn hydrate_bundle_view(conn: &Connection, row: RawBundleRow) -> rusqlite::Result<CardBundleView> {
    let specs: Vec<BundleItemSpec> = serde_json::from_str(&row.items_json).unwrap_or_default();
    let mut items = Vec::with_capacity(specs.len());
    for sp in specs {
        let info: Option<(String, i64)> = conn
            .query_row(
                "SELECT ct.name,
                        COALESCE(SUM(CASE WHEN c.status = 'available' THEN 1 ELSE 0 END), 0)
                 FROM erp_card_types ct
                 LEFT JOIN erp_card_codes c ON c.card_type_id = ct.id
                 WHERE ct.id = ?1
                 GROUP BY ct.id",
                params![sp.card_type_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (ct_name, avail) =
            info.unwrap_or_else(|| (format!("已删除卡种#{}", sp.card_type_id), 0));
        items.push(BundleItemView {
            card_type_id: sp.card_type_id,
            card_type_name: ct_name,
            quantity: sp.quantity,
            available: avail,
        });
    }
    Ok(CardBundleView {
        id: row.id,
        name: row.name,
        product_id: row.product_id,
        product_title: row.product_title,
        items,
        description: row.description,
        enabled: row.enabled,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn list_card_bundles(
    State(state): State<Arc<AppState>>,
) -> ErpResult<Json<Vec<CardBundleView>>> {
    let list = db_exec(&state.db, |conn| {
        let raw_rows: Vec<RawBundleRow> = {
            let mut stmt = conn.prepare(
                "SELECT b.id, b.name, b.product_id, COALESCE(p.title, ''),
                        b.items_json, b.description, b.enabled, b.created_at, b.updated_at
                 FROM erp_card_bundles b
                 LEFT JOIN products p ON p.id = b.product_id
                 ORDER BY b.id DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(RawBundleRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    product_id: r.get(2)?,
                    product_title: r.get(3)?,
                    items_json: r.get(4)?,
                    description: r.get(5)?,
                    enabled: r.get::<_, i64>(6)? != 0,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut out = Vec::with_capacity(raw_rows.len());
        for row in raw_rows {
            out.push(hydrate_bundle_view(conn, row)?);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(list))
}

async fn create_card_bundle(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateCardBundleReq>,
) -> ErpResult<(StatusCode, Json<CardBundleView>)> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ErpError::bad_request(
            "组合名称不能为空且不能超过 80 个字符",
        ));
    }

    let mut specs = req.items;
    if specs.is_empty() {
        if let Some(ids) = req.card_type_ids {
            specs = ids
                .into_iter()
                .map(|card_type_id| BundleItemSpec {
                    card_type_id,
                    quantity: 1,
                })
                .collect();
        }
    }
    if specs.is_empty() {
        return Err(ErpError::bad_request("卡密组合至少需要包含 1 个卡种"));
    }
    for sp in &specs {
        if !(1..=20).contains(&sp.quantity) {
            return Err(ErpError::bad_request("单个卡种组合数量必须在 1~20 之间"));
        }
    }

    let created = db_exec(&state.db, |conn| {
        if let Some(pid) = req.product_id {
            if !product_exists(conn, pid)? {
                return Ok(Err(ErpError::not_found(format!("关联商品 #{pid} 不存在"))));
            }
        }
        for sp in &specs {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT id FROM erp_card_types WHERE id = ?1",
                    params![sp.card_type_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Ok(Err(ErpError::not_found(format!(
                    "卡种 #{} 不存在",
                    sp.card_type_id
                ))));
            }
        }

        let now = now_iso();
        let items_json = serde_json::to_string(&specs).unwrap_or_else(|_| "[]".into());
        let enabled = req.enabled.unwrap_or(true);
        let desc = req.description.as_deref().unwrap_or("").trim().to_string();
        conn.execute(
            "INSERT INTO erp_card_bundles (name, product_id, items_json, description, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![name, req.product_id, items_json, desc, i64::from(enabled), now],
        )?;
        let id = conn.last_insert_rowid();
        let ptitle = if let Some(pid) = req.product_id {
            conn.query_row(
                "SELECT title FROM products WHERE id = ?1",
                params![pid],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_default()
        } else {
            String::new()
        };
        let view = hydrate_bundle_view(
            conn,
            RawBundleRow {
                id,
                name: name.to_string(),
                product_id: req.product_id,
                product_title: ptitle,
                items_json,
                description: desc,
                enabled,
                created_at: now.clone(),
                updated_at: now,
            },
        )?;
        Ok(Ok(view))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "bundle_created", "bundle": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn delete_card_bundle(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_card_bundles WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("卡密组合 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "bundle_deleted", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

fn template_placeholders() -> Vec<String> {
    vec![
        "{product_title}".to_string(),
        "{card_code}".to_string(),
        "{buyer_name}".to_string(),
        "{order_no}".to_string(),
    ]
}

fn load_card_template_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<CardTemplate>> {
    conn.query_row(
        "SELECT id, name, content, is_default, created_at, updated_at
         FROM erp_card_templates WHERE id = ?1",
        params![id],
        |r| {
            Ok(CardTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                content: r.get(2)?,
                is_default: r.get::<_, i64>(3)? != 0,
                placeholders: template_placeholders(),
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        },
    )
    .optional()
}

async fn list_card_templates(
    State(state): State<Arc<AppState>>,
) -> ErpResult<Json<Vec<CardTemplate>>> {
    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, content, is_default, created_at, updated_at
             FROM erp_card_templates
             ORDER BY is_default DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CardTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                content: r.get(2)?,
                is_default: r.get::<_, i64>(3)? != 0,
                placeholders: template_placeholders(),
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        Ok(Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    })?;
    Ok(Json(items))
}

async fn create_card_template(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateCardTemplateReq>,
) -> ErpResult<(StatusCode, Json<CardTemplate>)> {
    let name = req.name.trim();
    let content = req.content.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ErpError::bad_request(
            "模板名称不能为空且不能超过 80 个字符",
        ));
    }
    if content.is_empty() || content.chars().count() > 2000 {
        return Err(ErpError::bad_request(
            "模板内容不能为空且不能超过 2000 个字符",
        ));
    }

    let created = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let is_default = req.is_default.unwrap_or(false);
        if is_default {
            tx.execute("UPDATE erp_card_templates SET is_default = 0", [])?;
        }
        let now = now_iso();
        tx.execute(
            "INSERT INTO erp_card_templates (name, content, is_default, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![name, content, i64::from(is_default), now],
        )?;
        let id = tx.last_insert_rowid();
        let row = load_card_template_by_id(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "template_created", "template": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn update_card_template(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdateCardTemplateReq>,
) -> ErpResult<Json<CardTemplate>> {
    let updated = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let Some(existing) = load_card_template_by_id(&tx, id)? else {
            return Ok(Err(ErpError::not_found(format!("发货模板 #{id} 不存在"))));
        };
        let eff_name = req
            .name
            .as_deref()
            .unwrap_or(&existing.name)
            .trim()
            .to_string();
        let eff_content = req
            .content
            .as_deref()
            .unwrap_or(&existing.content)
            .trim()
            .to_string();
        if eff_name.is_empty() || eff_name.chars().count() > 80 {
            return Ok(Err(ErpError::bad_request(
                "模板名称不能为空且不能超过 80 字符",
            )));
        }
        if eff_content.is_empty() || eff_content.chars().count() > 2000 {
            return Ok(Err(ErpError::bad_request(
                "模板内容不能为空且不能超过 2000 字符",
            )));
        }
        let eff_default = req.is_default.unwrap_or(existing.is_default);
        if eff_default {
            tx.execute("UPDATE erp_card_templates SET is_default = 0", [])?;
        }
        let now = now_iso();
        tx.execute(
            "UPDATE erp_card_templates
             SET name = ?1, content = ?2, is_default = ?3, updated_at = ?4
             WHERE id = ?5",
            params![eff_name, eff_content, i64::from(eff_default), now, id],
        )?;
        let row = load_card_template_by_id(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "template_updated", "template": &updated }),
    );
    Ok(Json(updated))
}

async fn delete_card_template(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_card_templates WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("发货模板 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "template_deleted", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

fn load_card_log_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<CardDispatchLog>> {
    conn.query_row(
        "SELECT id, card_type_id, bundle_id, card_type_name, product_title,
                buyer_name, order_no, card_codes_json, template_id, rendered_text,
                resend_count, last_resent_at, created_at
         FROM erp_card_dispatch_logs WHERE id = ?1",
        params![id],
        |r| {
            let codes_raw: String = r.get(7)?;
            Ok(CardDispatchLog {
                id: r.get(0)?,
                card_type_id: r.get(1)?,
                bundle_id: r.get(2)?,
                card_type_name: r.get(3)?,
                product_title: r.get(4)?,
                buyer_name: r.get(5)?,
                order_no: r.get(6)?,
                card_codes: serde_json::from_str(&codes_raw).unwrap_or_default(),
                template_id: r.get(8)?,
                rendered_text: r.get(9)?,
                resend_count: r.get(10)?,
                last_resent_at: r.get(11)?,
                created_at: r.get(12)?,
            })
        },
    )
    .optional()
}

async fn list_card_logs(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<CardLogListQuery>,
) -> ErpResult<Json<Vec<CardDispatchLog>>> {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let kw_lower = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());

    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, card_type_id, bundle_id, card_type_name, product_title,
                    buyer_name, order_no, card_codes_json, template_id, rendered_text,
                    resend_count, last_resent_at, created_at
             FROM erp_card_dispatch_logs
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let codes_raw: String = r.get(7)?;
            Ok(CardDispatchLog {
                id: r.get(0)?,
                card_type_id: r.get(1)?,
                bundle_id: r.get(2)?,
                card_type_name: r.get(3)?,
                product_title: r.get(4)?,
                buyer_name: r.get(5)?,
                order_no: r.get(6)?,
                card_codes: serde_json::from_str(&codes_raw).unwrap_or_default(),
                template_id: r.get(8)?,
                rendered_text: r.get(9)?,
                resend_count: r.get(10)?,
                last_resent_at: r.get(11)?,
                created_at: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let log = item?;
            if let Some(ct_id) = q.card_type_id {
                if log.card_type_id != Some(ct_id) {
                    continue;
                }
            }
            if let Some(ref kw) = kw_lower {
                let matched = log.buyer_name.to_lowercase().contains(kw)
                    || log.order_no.to_lowercase().contains(kw)
                    || log.card_type_name.to_lowercase().contains(kw)
                    || log.product_title.to_lowercase().contains(kw)
                    || log.card_codes.iter().any(|c| c.to_lowercase().contains(kw));
                if !matched {
                    continue;
                }
            }
            out.push(log);
            if out.len() >= limit {
                break;
            }
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn resend_card_log(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<CardDispatchLog>> {
    let updated = db_exec(&state.db, |conn| {
        if load_card_log_by_id(conn, id)?.is_none() {
            return Ok(Err(ErpError::not_found(format!("发卡记录 #{id} 不存在"))));
        }
        let now = now_iso();
        conn.execute(
            "UPDATE erp_card_dispatch_logs
             SET resend_count = resend_count + 1, last_resent_at = ?1
             WHERE id = ?2",
            params![now, id],
        )?;
        let row = load_card_log_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.record_audit(
        "cards",
        "info",
        None,
        &format!(
            "重发卡密记录 #{} 给买家「{}」（累计重发 {} 次）",
            updated.id, updated.buyer_name, updated.resend_count
        ),
        None,
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "resent", "log": &updated }),
    );
    Ok(Json(updated))
}

async fn restore_card_code(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<CardCodeRow>> {
    let restored = db_exec(&state.db, |conn| {
        let Some(existing) = load_card_code_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("回收站卡密 #{id} 不存在"))));
        };
        if existing.status != "trashed" {
            return Ok(Err(ErpError::bad_request(
                "仅回收站（trashed）状态的激活码支持恢复",
            )));
        }
        conn.execute(
            "UPDATE erp_card_codes
             SET status = 'available', trashed_at = NULL, buyer_name = '', order_no = '', dispatched_at = NULL
             WHERE id = ?1",
            params![id],
        )?;
        let row = load_card_code_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "code_restored", "code": &restored }),
    );
    Ok(Json(restored))
}

async fn hard_delete_card_code(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM erp_card_codes WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(st) = status else {
            return Ok(Err(ErpError::not_found(format!("激活码 #{id} 不存在"))));
        };
        if st != "trashed" {
            return Ok(Err(ErpError::bad_request(
                "请先将激活码移入回收站再执行彻底删除",
            )));
        }
        conn.execute("DELETE FROM erp_card_codes WHERE id = ?1", params![id])?;
        Ok(Ok(()))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "code_purged", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

async fn empty_card_recycle_bin(State(state): State<Arc<AppState>>) -> ErpResult<Json<Value>> {
    let deleted_count = db_exec(&state.db, |conn| {
        let count = conn.execute("DELETE FROM erp_card_codes WHERE status = 'trashed'", [])?;
        Ok(Ok(count))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "cards", "action": "recycle_emptied", "deleted_count": deleted_count }),
    );
    Ok(Json(json!({
        "emptied": true,
        "deleted_count": deleted_count
    })))
}

// ==================== 4. Distribution: Sources & Supplies ====================

fn load_dist_source_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<DistSource>> {
    conn.query_row(
        "SELECT id, title, category, supplier_name, supply_price, suggested_price,
                stock, commission_rate, delivery_content, description, image_badge,
                picked_count, status, created_at, updated_at
         FROM erp_dist_sources WHERE id = ?1",
        params![id],
        |r| {
            Ok(DistSource {
                id: r.get(0)?,
                title: r.get(1)?,
                category: r.get(2)?,
                supplier_name: r.get(3)?,
                supply_price: r.get(4)?,
                suggested_price: r.get(5)?,
                stock: r.get(6)?,
                commission_rate: r.get(7)?,
                delivery_content: r.get(8)?,
                description: r.get(9)?,
                image_badge: r.get(10)?,
                picked_count: r.get(11)?,
                status: r.get(12)?,
                created_at: r.get(13)?,
                updated_at: r.get(14)?,
            })
        },
    )
    .optional()
}

async fn list_dist_sources(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<DistSourceQuery>,
) -> ErpResult<Json<Vec<DistSource>>> {
    let cat_filter = q
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let kw_lower = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());

    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, title, category, supplier_name, supply_price, suggested_price,
                    stock, commission_rate, delivery_content, description, image_badge,
                    picked_count, status, created_at, updated_at
             FROM erp_dist_sources
             ORDER BY picked_count DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DistSource {
                id: r.get(0)?,
                title: r.get(1)?,
                category: r.get(2)?,
                supplier_name: r.get(3)?,
                supply_price: r.get(4)?,
                suggested_price: r.get(5)?,
                stock: r.get(6)?,
                commission_rate: r.get(7)?,
                delivery_content: r.get(8)?,
                description: r.get(9)?,
                image_badge: r.get(10)?,
                picked_count: r.get(11)?,
                status: r.get(12)?,
                created_at: r.get(13)?,
                updated_at: r.get(14)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let src = item?;
            if let Some(ref cat) = cat_filter {
                if &src.category != cat {
                    continue;
                }
            }
            if let Some(ref kw) = kw_lower {
                let matched = src.title.to_lowercase().contains(kw)
                    || src.supplier_name.to_lowercase().contains(kw)
                    || src.category.to_lowercase().contains(kw)
                    || src.description.to_lowercase().contains(kw);
                if !matched {
                    continue;
                }
            }
            out.push(src);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn create_dist_source(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateDistSourceReq>,
) -> ErpResult<(StatusCode, Json<DistSource>)> {
    let title = req.title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(ErpError::bad_request(
            "货源标题不能为空且不能超过 120 个字符",
        ));
    }
    let supply_price = round2(req.supply_price);
    if !supply_price.is_finite() || supply_price < 0.0 {
        return Err(ErpError::bad_request("供货价 supply_price 必须 >= 0"));
    }
    let suggested_price = round2(
        req.suggested_price
            .unwrap_or_else(|| (supply_price * 1.35).max(1.0)),
    );
    if !suggested_price.is_finite() || suggested_price < supply_price {
        return Err(ErpError::bad_request(
            "建议零售价 suggested_price 不能低于供货价",
        ));
    }
    let stock = req.stock.unwrap_or(500);
    if stock < 0 {
        return Err(ErpError::bad_request("货源库存 stock 不能为负数"));
    }
    let commission_rate = round2(req.commission_rate.unwrap_or(12.0));
    if !commission_rate.is_finite() || !(0.0..=80.0).contains(&commission_rate) {
        return Err(ErpError::bad_request(
            "佣金率 commission_rate 必须在 0~80 之间",
        ));
    }

    let created = db_exec(&state.db, |conn| {
        let now = now_iso();
        conn.execute(
            "INSERT INTO erp_dist_sources (title, category, supplier_name, supply_price, suggested_price, stock, commission_rate, delivery_content, description, image_badge, picked_count, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, 'active', ?11, ?11)",
            params![
                title,
                req.category.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("虚拟资源"),
                req.supplier_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("自定义货源"),
                supply_price,
                suggested_price,
                stock,
                commission_rate,
                req.delivery_content.as_deref().unwrap_or("").trim(),
                req.description.as_deref().unwrap_or("").trim(),
                req.image_badge.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("精选"),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_dist_source_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "distribution", "action": "source_created", "source": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn pick_dist_source(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<PickDistSourceReq>,
) -> ErpResult<(StatusCode, Json<PickDistResult>)> {
    if let Some(mp) = req.markup_percent {
        if !mp.is_finite() || !(0.0..=500.0).contains(&mp) {
            return Err(ErpError::bad_request(
                "加价率 markup_percent 必须在 0~500 之间",
            ));
        }
    }
    if let Some(sp) = req.sale_price {
        if !sp.is_finite() || sp <= 0.0 || sp > 10_000_000.0 {
            return Err(ErpError::bad_request(
                "自定义售价 sale_price 必须为大于 0 的有效数值",
            ));
        }
    }
    if let Some(st) = req.stock {
        if st < 0 {
            return Err(ErpError::bad_request("铺货库存 stock 不能为负数"));
        }
    }

    let result = db_exec(&state.db, |conn| {
        let tx = conn.unchecked_transaction()?;
        let Some(src) = load_dist_source_by_id(&tx, req.source_id)? else {
            return Ok(Err(ErpError::not_found(format!(
                "分销货源 #{} 不存在",
                req.source_id
            ))));
        };
        if !account_exists(&tx, req.target_account_id)? {
            return Ok(Err(ErpError::not_found(format!(
                "目标店铺账号 #{} 不存在",
                req.target_account_id
            ))));
        }

        let sale_price = if let Some(sp) = req.sale_price {
            round2(sp)
        } else if let Some(mp) = req.markup_percent {
            round2((src.supply_price * (1.0 + mp / 100.0)).max(0.01))
        } else {
            round2(src.suggested_price.max(0.01))
        };
        let min_price = round2((src.supply_price * 1.05).min(sale_price));
        let title = req
            .custom_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| truncate_chars(s, 120))
            .unwrap_or_else(|| truncate_chars(&src.title, 120));
        let stock = req.stock.unwrap_or_else(|| src.stock.min(999));
        let now = now_iso();

        tx.execute(
            "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8)",
            params![
                req.target_account_id,
                title,
                sale_price,
                min_price,
                stock,
                src.description,
                src.delivery_content,
                now
            ],
        )?;
        let new_pid = tx.last_insert_rowid();
        tx.execute(
            "UPDATE erp_dist_sources SET picked_count = picked_count + 1, updated_at = ?1 WHERE id = ?2",
            params![now, src.id],
        )?;
        tx.commit()?;

        Ok(Ok(PickDistResult {
            ok: true,
            source_id: src.id,
            target_account_id: req.target_account_id,
            product: PickedProductView {
                id: new_pid,
                account_id: req.target_account_id,
                title,
                price: sale_price,
                min_price,
                stock,
                description: src.description,
                delivery_content: src.delivery_content,
                status: "active".to_string(),
                created_at: now,
            },
        }))
    })?;

    state.record_audit(
        "product",
        "info",
        Some(result.target_account_id),
        &format!(
            "分销一键铺货成功：货源 #{} -> 商品 #{}「{}」（售价 ¥{:.2}）",
            result.source_id, result.product.id, result.product.title, result.product.price
        ),
        None,
    );
    state.broadcast("product_updated", json!({ "product": &result.product }));
    state.broadcast(
        "erp_updated",
        json!({ "module": "distribution", "action": "picked", "result": &result }),
    );
    Ok((StatusCode::CREATED, Json(result)))
}

fn load_dist_supply_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<DistSupply>> {
    conn.query_row(
        "SELECT s.id, s.account_id, COALESCE(a.name, ''),
                s.product_id, s.product_title, COALESCE(p.price, s.supply_price),
                s.supply_price, s.commission_rate, s.stock, s.description,
                s.status, s.created_at, s.updated_at
         FROM erp_dist_supplies s
         LEFT JOIN accounts a ON a.id = s.account_id
         LEFT JOIN products p ON p.id = s.product_id
         WHERE s.id = ?1",
        params![id],
        |r| {
            Ok(DistSupply {
                id: r.get(0)?,
                account_id: r.get(1)?,
                account_name: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                retail_price: r.get(5)?,
                supply_price: r.get(6)?,
                commission_rate: r.get(7)?,
                stock: r.get(8)?,
                description: r.get(9)?,
                status: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        },
    )
    .optional()
}

async fn list_dist_supplies(
    State(state): State<Arc<AppState>>,
    ErpQuery(q): ErpQuery<AccountOnlyQuery>,
) -> ErpResult<Json<Vec<DistSupply>>> {
    let items = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT s.id, s.account_id, COALESCE(a.name, ''),
                    s.product_id, s.product_title, COALESCE(p.price, s.supply_price),
                    s.supply_price, s.commission_rate, s.stock, s.description,
                    s.status, s.created_at, s.updated_at
             FROM erp_dist_supplies s
             LEFT JOIN accounts a ON a.id = s.account_id
             LEFT JOIN products p ON p.id = s.product_id
             ORDER BY s.id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DistSupply {
                id: r.get(0)?,
                account_id: r.get(1)?,
                account_name: r.get(2)?,
                product_id: r.get(3)?,
                product_title: r.get(4)?,
                retail_price: r.get(5)?,
                supply_price: r.get(6)?,
                commission_rate: r.get(7)?,
                stock: r.get(8)?,
                description: r.get(9)?,
                status: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
            })
        })?;
        let mut out = Vec::new();
        for item in rows {
            let row = item?;
            if let Some(aid) = q.account_id {
                if row.account_id != aid {
                    continue;
                }
            }
            out.push(row);
        }
        Ok(Ok(out))
    })?;
    Ok(Json(items))
}

async fn create_dist_supply(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateDistSupplyReq>,
) -> ErpResult<(StatusCode, Json<DistSupply>)> {
    let supply_price = round2(req.supply_price);
    if !supply_price.is_finite() || supply_price < 0.0 {
        return Err(ErpError::bad_request("供货底价 supply_price 必须 >= 0"));
    }
    let commission_rate = round2(req.commission_rate.unwrap_or(10.0));
    if !commission_rate.is_finite() || !(0.0..=80.0).contains(&commission_rate) {
        return Err(ErpError::bad_request(
            "分销佣金率 commission_rate 必须在 0~80 之间",
        ));
    }
    if let Some(st) = req.stock {
        if st < 0 {
            return Err(ErpError::bad_request("供货库存 stock 不能为负数"));
        }
    }

    let created = db_exec(&state.db, |conn| {
        let prod_info: Option<(i64, String, i32, String)> = conn
            .query_row(
                "SELECT account_id, title, stock, description FROM products WHERE id = ?1",
                params![req.product_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((account_id, title, prod_stock, prod_desc)) = prod_info else {
            return Ok(Err(ErpError::not_found(format!(
                "本店商品 #{} 不存在",
                req.product_id
            ))));
        };

        let stock = req.stock.unwrap_or(prod_stock);
        let desc = req
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&prod_desc);
        let now = now_iso();
        conn.execute(
            "INSERT INTO erp_dist_supplies (account_id, product_id, product_title, supply_price, commission_rate, stock, description, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, ?8)",
            params![
                account_id,
                req.product_id,
                title,
                supply_price,
                commission_rate,
                stock,
                desc,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_dist_supply_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.broadcast(
        "erp_updated",
        json!({ "module": "distribution", "action": "supply_created", "supply": &created }),
    );
    Ok((StatusCode::CREATED, Json(created)))
}

async fn delete_dist_supply(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_dist_supplies WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("供货记录 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.broadcast(
        "erp_updated",
        json!({ "module": "distribution", "action": "supply_deleted", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

// ==================== 5. Open Platform: Apps / Webhook / IP Whitelist / Docs ====================

fn validate_scopes(scopes: &[String]) -> ErpResult<Vec<String>> {
    let mut cleaned = Vec::new();
    let mut seen = HashSet::new();
    for s in scopes {
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        if t.len() > 48
            || !t
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '*' | '.'))
        {
            return Err(ErpError::bad_request(format!("权限范围 scope 非法：{t}")));
        }
        if seen.insert(t.to_string()) {
            cleaned.push(t.to_string());
        }
    }
    if cleaned.is_empty() {
        return Err(ErpError::bad_request("至少需要配置 1 个权限范围 scope"));
    }
    Ok(cleaned)
}

fn load_open_app_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<OpenAppView>> {
    conn.query_row(
        "SELECT id, name, app_id, app_secret, scopes_json, remark, enabled,
                call_count, last_called_at, created_at, updated_at
         FROM erp_open_apps WHERE id = ?1",
        params![id],
        |r| {
            let secret: String = r.get(3)?;
            let scopes_raw: String = r.get(4)?;
            Ok(OpenAppView {
                id: r.get(0)?,
                name: r.get(1)?,
                app_id: r.get(2)?,
                app_secret_masked: mask_secret(&secret),
                scopes: serde_json::from_str(&scopes_raw).unwrap_or_default(),
                remark: r.get(5)?,
                enabled: r.get::<_, i64>(6)? != 0,
                call_count: r.get(7)?,
                last_called_at: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
            })
        },
    )
    .optional()
}

async fn list_open_apps(State(state): State<Arc<AppState>>) -> ErpResult<Json<Vec<OpenAppView>>> {
    let apps = db_exec(&state.db, |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, name, app_id, app_secret, scopes_json, remark, enabled,
                    call_count, last_called_at, created_at, updated_at
             FROM erp_open_apps
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let secret: String = r.get(3)?;
            let scopes_raw: String = r.get(4)?;
            Ok(OpenAppView {
                id: r.get(0)?,
                name: r.get(1)?,
                app_id: r.get(2)?,
                app_secret_masked: mask_secret(&secret),
                scopes: serde_json::from_str(&scopes_raw).unwrap_or_default(),
                remark: r.get(5)?,
                enabled: r.get::<_, i64>(6)? != 0,
                call_count: r.get(7)?,
                last_called_at: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
            })
        })?;
        Ok(Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?))
    })?;
    Ok(Json(apps))
}

async fn create_open_app(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<CreateOpenAppReq>,
) -> ErpResult<(StatusCode, Json<OpenAppCreatedResp>)> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ErpError::bad_request(
            "应用名称不能为空且不能超过 80 个字符",
        ));
    }
    let raw_scopes = req.scopes.unwrap_or_else(|| {
        vec![
            "orders:read".to_string(),
            "products:read".to_string(),
            "cards:dispatch".to_string(),
        ]
    });
    let scopes = validate_scopes(&raw_scopes)?;
    let app_id = format!("xyapp_{}", random_hex(16));
    let app_secret = format!("xysec_{}", random_hex(32));

    let app = db_exec(&state.db, |conn| {
        let now = now_iso();
        let scopes_json = serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO erp_open_apps (name, app_id, app_secret, scopes_json, remark, enabled, call_count, last_called_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, NULL, ?7, ?7)",
            params![
                name,
                app_id,
                app_secret,
                scopes_json,
                req.remark.as_deref().unwrap_or("").trim(),
                i64::from(req.enabled.unwrap_or(true)),
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let row = load_open_app_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(row))
    })?;

    state.record_audit(
        "external_api",
        "info",
        None,
        &format!("创建开放平台应用「{}」（{}）", app.name, app.app_id),
        Some(json!({ "app_id": app.app_id, "scopes": app.scopes })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "open_platform", "action": "app_created", "app": &app }),
    );
    Ok((
        StatusCode::CREATED,
        Json(OpenAppCreatedResp { app, app_secret }),
    ))
}

async fn update_open_app(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
    ErpJson(req): ErpJson<UpdateOpenAppReq>,
) -> ErpResult<Json<OpenAppUpdatedResp>> {
    let resp = db_exec(&state.db, |conn| {
        let Some(existing) = load_open_app_by_id(conn, id)? else {
            return Ok(Err(ErpError::not_found(format!("开放应用 #{id} 不存在"))));
        };
        let eff_name = req
            .name
            .as_deref()
            .unwrap_or(&existing.name)
            .trim()
            .to_string();
        if eff_name.is_empty() || eff_name.chars().count() > 80 {
            return Ok(Err(ErpError::bad_request(
                "应用名称不能为空且不能超过 80 字符",
            )));
        }
        let eff_scopes = match req.scopes {
            Some(ref s) => match validate_scopes(s) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            },
            None => existing.scopes.clone(),
        };
        let eff_remark = req
            .remark
            .as_deref()
            .unwrap_or(&existing.remark)
            .trim()
            .to_string();
        let eff_enabled = req.enabled.unwrap_or(existing.enabled);
        let scopes_json = serde_json::to_string(&eff_scopes).unwrap_or_else(|_| "[]".into());
        let now = now_iso();

        let new_secret = if req.rotate_secret.unwrap_or(false) {
            let sec = format!("xysec_{}", random_hex(32));
            conn.execute(
                "UPDATE erp_open_apps
                 SET name = ?1, app_secret = ?2, scopes_json = ?3, remark = ?4, enabled = ?5, updated_at = ?6
                 WHERE id = ?7",
                params![
                    eff_name,
                    sec,
                    scopes_json,
                    eff_remark,
                    i64::from(eff_enabled),
                    now,
                    id
                ],
            )?;
            Some(sec)
        } else {
            conn.execute(
                "UPDATE erp_open_apps
                 SET name = ?1, scopes_json = ?2, remark = ?3, enabled = ?4, updated_at = ?5
                 WHERE id = ?6",
                params![
                    eff_name,
                    scopes_json,
                    eff_remark,
                    i64::from(eff_enabled),
                    now,
                    id
                ],
            )?;
            None
        };

        let row = load_open_app_by_id(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(Ok(OpenAppUpdatedResp {
            app: row,
            new_app_secret: new_secret,
        }))
    })?;

    state.record_audit(
        "external_api",
        "info",
        None,
        &format!(
            "更新开放平台应用「{}」（enabled={}）",
            resp.app.name, resp.app.enabled
        ),
        None,
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "open_platform", "action": "app_updated", "app": &resp.app }),
    );
    Ok(Json(resp))
}

async fn delete_open_app(
    State(state): State<Arc<AppState>>,
    ErpPath(id): ErpPath<i64>,
) -> ErpResult<Json<Value>> {
    db_exec(&state.db, |conn| {
        let changed = conn.execute("DELETE FROM erp_open_apps WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Ok(Err(ErpError::not_found(format!("开放应用 #{id} 不存在"))));
        }
        Ok(Ok(()))
    })?;
    state.record_audit(
        "external_api",
        "warn",
        None,
        &format!("删除开放平台应用 #{id}"),
        None,
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "open_platform", "action": "app_deleted", "deleted_id": id }),
    );
    Ok(Json(json!({ "deleted": true, "id": id })))
}

fn load_stored_webhook(conn: &Connection) -> rusqlite::Result<StoredWebhookConfig> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![SETTING_OPEN_WEBHOOK],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<StoredWebhookConfig>(&s).ok())
        .unwrap_or_default())
}

async fn get_open_webhook(
    State(state): State<Arc<AppState>>,
) -> ErpResult<Json<WebhookConfigView>> {
    let cfg = db_exec(&state.db, |conn| Ok(Ok(load_stored_webhook(conn)?)))?;
    Ok(Json(cfg.to_view()))
}

async fn put_open_webhook(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<UpdateWebhookReq>,
) -> ErpResult<Json<WebhookConfigView>> {
    let trimmed_url = req.url.trim();
    if req.enabled || !trimmed_url.is_empty() {
        validate_http_url(trimmed_url, "Webhook 回调地址 url")?;
    }
    let timeout_ms = req.timeout_ms.unwrap_or(5000);
    if !(500..=30_000).contains(&timeout_ms) {
        return Err(ErpError::bad_request(
            "Webhook 超时 timeout_ms 必须在 500~30000 毫秒之间",
        ));
    }
    let retry_count = req.retry_count.unwrap_or(3);
    if retry_count > 5 {
        return Err(ErpError::bad_request(
            "Webhook 重试次数 retry_count 不能超过 5",
        ));
    }

    let mut clean_events = Vec::new();
    let mut seen = HashSet::new();
    for ev in &req.events {
        let t = ev.trim();
        if t.is_empty() {
            continue;
        }
        if !VALID_WEBHOOK_EVENTS.contains(&t) {
            return Err(ErpError::bad_request(format!(
                "不支持的订阅事件 '{t}'，可选：{}",
                VALID_WEBHOOK_EVENTS.join(", ")
            )));
        }
        if seen.insert(t.to_string()) {
            clean_events.push(t.to_string());
        }
    }
    if req.enabled && clean_events.is_empty() {
        return Err(ErpError::bad_request(
            "启用 Webhook 时至少需要订阅 1 个事件",
        ));
    }

    let saved = db_exec(&state.db, |conn| {
        let existing = load_stored_webhook(conn)?;
        let secret = match req.signing_secret.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() && !s.contains("***") => s.to_string(),
            _ => {
                if existing.signing_secret.trim().is_empty() {
                    format!("whsec_{}", random_hex(24))
                } else {
                    existing.signing_secret
                }
            }
        };
        let now = now_iso();
        let next = StoredWebhookConfig {
            enabled: req.enabled,
            url: trimmed_url.to_string(),
            signing_secret: secret,
            events: clean_events,
            timeout_ms,
            retry_count,
            updated_at: now.clone(),
        };
        let val = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![SETTING_OPEN_WEBHOOK, val, now],
        )?;
        Ok(Ok(next))
    })?;

    state.record_audit(
        "external_api",
        "info",
        None,
        &format!(
            "更新开放平台 Webhook 配置（enabled={}，事件数={}）",
            saved.enabled,
            saved.events.len()
        ),
        Some(json!({ "url": saved.url, "events": saved.events })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "open_platform", "action": "webhook_updated" }),
    );
    Ok(Json(saved.to_view()))
}

async fn test_open_webhook(
    State(state): State<Arc<AppState>>,
    OptionalErpJson(req): OptionalErpJson<TestWebhookReq>,
) -> ErpResult<Json<Value>> {
    let saved = db_exec(&state.db, |conn| Ok(Ok(load_stored_webhook(conn)?)))?;
    let target_url = req
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&saved.url);
    let validated_url = validate_http_url(target_url, "Webhook 回调地址 url")?;

    let event_name = req
        .event
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            saved
                .events
                .first()
                .map(String::as_str)
                .unwrap_or("order.paid")
        });
    if !VALID_WEBHOOK_EVENTS.contains(&event_name) {
        return Err(ErpError::bad_request(format!(
            "不支持的测试事件 '{event_name}'"
        )));
    }

    let secret = req
        .signing_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("***"))
        .unwrap_or(&saved.signing_secret);
    let eff_secret = if secret.is_empty() {
        "whsec_demo_test_secret"
    } else {
        secret
    };

    let ts = Utc::now().timestamp();
    let event_id = format!("evt_{}", random_hex(16));
    let payload = json!({
        "event_id": event_id,
        "event": event_name,
        "timestamp": ts,
        "source": "rustfish_pro_erp",
        "data": {
            "order_no": "XY202612250001",
            "buyer_name": "数码控阿杰",
            "amount": 29.90,
            "status": "paid",
            "test_mode": true
        }
    });
    let payload_str = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
    let signing_input = format!("{ts}.{payload_str}");
    let sig_hex = hmac_sha256_hex(eff_secret.as_bytes(), signing_input.as_bytes());
    let signature_header = format!("sha256={sig_hex}");

    state.record_audit(
        "external_api",
        "info",
        None,
        &format!("执行 Webhook 测试签名校验（event={event_name}，url={validated_url}）"),
        Some(json!({ "event": event_name, "signature": &signature_header })),
    );

    Ok(Json(json!({
        "ok": true,
        "delivered_mode": "dry_run_signed",
        "target_url": validated_url,
        "event": event_name,
        "timestamp": ts,
        "signature_algorithm": "HMAC-SHA256",
        "signing_input_format": "{timestamp}.{raw_json_body}",
        "signature": signature_header,
        "headers": {
            "Content-Type": "application/json",
            "X-Xianyu-Event": event_name,
            "X-Xianyu-Timestamp": ts.to_string(),
            "X-Xianyu-Signature": signature_header,
        },
        "payload": payload,
        "message": "Webhook 配置校验通过，已生成标准 HMAC-SHA256 签名样例（离线安全演练模式，不阻塞超时）"
    })))
}

fn load_ip_whitelist(conn: &Connection) -> rusqlite::Result<IpWhitelistConfig> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![SETTING_OPEN_IP_WHITELIST],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<IpWhitelistConfig>(&s).ok())
        .unwrap_or_default())
}

async fn get_open_ip_whitelist(
    State(state): State<Arc<AppState>>,
) -> ErpResult<Json<IpWhitelistConfig>> {
    let cfg = db_exec(&state.db, |conn| Ok(Ok(load_ip_whitelist(conn)?)))?;
    Ok(Json(cfg))
}

async fn put_open_ip_whitelist(
    State(state): State<Arc<AppState>>,
    ErpJson(req): ErpJson<UpdateIpWhitelistReq>,
) -> ErpResult<Json<IpWhitelistConfig>> {
    if req.ips.len() > 200 {
        return Err(ErpError::bad_request("IP 白名单最多支持配置 200 条记录"));
    }
    let mut validated = Vec::new();
    let mut seen = HashSet::new();
    for raw_ip in &req.ips {
        let normalized = validate_ip_or_cidr(raw_ip)?;
        if seen.insert(normalized.clone()) {
            validated.push(normalized);
        }
    }
    if req.enabled && validated.is_empty() {
        return Err(ErpError::bad_request(
            "启用 IP 白名单时至少需要配置 1 个合法 IP/CIDR 地址",
        ));
    }

    let saved = db_exec(&state.db, |conn| {
        let now = now_iso();
        let next = IpWhitelistConfig {
            enabled: req.enabled,
            ips: validated,
            updated_at: now.clone(),
        };
        let val = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![SETTING_OPEN_IP_WHITELIST, val, now],
        )?;
        Ok(Ok(next))
    })?;

    state.record_audit(
        "external_api",
        "info",
        None,
        &format!(
            "更新开放平台 IP 白名单（enabled={}，IP 数量={}）",
            saved.enabled,
            saved.ips.len()
        ),
        Some(json!({ "ips": saved.ips })),
    );
    state.broadcast(
        "erp_updated",
        json!({ "module": "open_platform", "action": "ip_whitelist_updated" }),
    );
    Ok(Json(saved))
}

async fn get_open_docs() -> Json<Value> {
    Json(json!({
        "title": "锈鱼引擎 · RustFish Pro ERP 开放平台 API 文档",
        "version": "v1.0",
        "base_url": "http://127.0.0.1:8765",
        "auth": {
            "scheme": "AppID + HMAC-SHA256 / Service Key",
            "headers": [
                { "name": "X-API-Key", "required": true, "description": "服务密钥或开放应用 AppID" },
                { "name": "X-Xianyu-Timestamp", "required": false, "description": "Unix 秒级时间戳（Webhook 验签必填）" },
                { "name": "X-Xianyu-Signature", "required": false, "description": "HMAC-SHA256(secret, \"{timestamp}.{body}\")，格式 sha256=<hex>" }
            ],
            "ip_whitelist_note": "开启 IP 白名单后，仅允许白名单内 IPv4/IPv6/CIDR 来源调用外部开放接口。"
        },
        "webhook_events": [
            { "event": "order.created", "description": "新订单创建通知" },
            { "event": "order.paid", "description": "买家付款完成通知（触发自动发卡/履约）" },
            { "event": "order.shipped", "description": "订单发货完成通知" },
            { "event": "order.completed", "description": "买家确认收货/交易完成" },
            { "event": "refund.created", "description": "买家发起售后退款申请" },
            { "event": "refund.updated", "description": "售后工单状态变更（同意/拒绝/填写退货地址）" },
            { "event": "card.dispatched", "description": "激活码仓库原子发卡成功通知" },
            { "event": "product.updated", "description": "商品上新、改价、搬家或分销铺货变更" },
            { "event": "message.received", "description": "买家进线消息与 AI 客服回复事件" }
        ],
        "endpoints": [
            {
                "group": "销售管理 · 售后与搬家",
                "method": "GET",
                "path": "/api/erp/refunds",
                "scope": "orders:read",
                "summary": "分页筛选售后工单（支持 status/refund_type/account_id/keyword）",
                "sample_curl": "curl -s 'http://127.0.0.1:8765/api/erp/refunds?status=pending'"
            },
            {
                "group": "销售管理 · 售后与搬家",
                "method": "POST",
                "path": "/api/erp/refunds/:id/action",
                "scope": "orders:write",
                "summary": "处理售后工单（agree/reject/set_return_address/close）",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/erp/refunds/1/action' -H 'Content-Type: application/json' -d '{\"action\":\"agree\",\"note\":\"核实无误同意退款\"}'"
            },
            {
                "group": "销售管理 · 售后与搬家",
                "method": "POST",
                "path": "/api/erp/migrate/products",
                "scope": "products:write",
                "summary": "一键跨店去重搬家商品，支持标题前后缀与调价策略",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/erp/migrate/products' -H 'Content-Type: application/json' -d '{\"source_account_id\":1,\"target_account_ids\":[2,3],\"title_prefix\":\"[热销]\",\"price_mode\":\"percent\",\"price_value\":10}'"
            },
            {
                "group": "常用功能 · 财务报表",
                "method": "GET",
                "path": "/api/erp/reports/finance",
                "scope": "reports:read",
                "summary": "获取按日与按店铺聚合经营财务报表（GMV/退款/净收入/客单价/转化率）",
                "sample_curl": "curl -s 'http://127.0.0.1:8765/api/erp/reports/finance?days=30'"
            },
            {
                "group": "常用功能 · 财务报表",
                "method": "GET",
                "path": "/api/erp/reports/finance.csv",
                "scope": "reports:read",
                "summary": "下载 UTF-8 BOM 财务 CSV 报表文件",
                "sample_curl": "curl -s -o finance.csv 'http://127.0.0.1:8765/api/erp/reports/finance.csv?days=30'"
            },
            {
                "group": "激活码仓库",
                "method": "POST",
                "path": "/api/erp/cards/codes/batch-import",
                "scope": "cards:write",
                "summary": "按行批量导入激活码并自动去重",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/erp/cards/codes/batch-import' -H 'Content-Type: application/json' -d '{\"card_type_id\":1,\"raw_lines\":\"CODE-001\\nCODE-002\"}'"
            },
            {
                "group": "激活码仓库",
                "method": "POST",
                "path": "/api/erp/cards/dispatch",
                "scope": "cards:dispatch",
                "summary": "SQLite 事务内原子扣发单卡或组合卡密并按模板渲染发货文案",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/erp/cards/dispatch' -H 'Content-Type: application/json' -d '{\"card_type_id\":1,\"buyer_name\":\"测试买家\",\"order_no\":\"XY202612259999\"}'"
            },
            {
                "group": "闲鱼分销",
                "method": "POST",
                "path": "/api/erp/distribution/pick",
                "scope": "products:write",
                "summary": "精选货源一键加价铺货到指定闲鱼店铺商品库",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/erp/distribution/pick' -H 'Content-Type: application/json' -d '{\"source_id\":1,\"target_account_id\":1,\"markup_percent\":35}'"
            },
            {
                "group": "开放平台 · AI 外部调用",
                "method": "POST",
                "path": "/api/v1/ai/reply",
                "scope": "ai:invoke",
                "summary": "外部系统通过 X-API-Key 调用锈鱼引擎 AI 客服自动回复引擎",
                "sample_curl": "curl -s -X POST 'http://127.0.0.1:8765/api/v1/ai/reply' -H 'Content-Type: application/json' -H 'X-API-Key: <SERVICE_KEY>' -d '{\"account_id\":1,\"buyer_name\":\"买家A\",\"content\":\"在吗最低多少钱\"}'"
            }
        ]
    }))
}

// ==================== Unit Tests ====================

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_sha256_and_hmac_rfc4231_vectors() {
        // SHA-256("abc")
        let digest = sha256(b"abc");
        let mut hex = String::new();
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{b:02x}");
        }
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let mac = hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            mac,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn test_init_erp_tables_is_idempotent_and_seeds_all_modules() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("erp_test.db")).unwrap();

        init_erp_tables(&db).unwrap();
        init_erp_tables(&db).unwrap(); // 幂等重复调用不重复插数据

        let counts: (i64, i64, i64, i64, i64, i64, i64, i64) = db
            .with_conn(|conn| {
                Ok((
                    conn.query_row("SELECT COUNT(*) FROM erp_refunds", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_purchase_limits", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_worry_free_rules", [], |r| {
                        r.get(0)
                    })?,
                    conn.query_row("SELECT COUNT(*) FROM erp_flash_sales", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_card_types", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_card_codes", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_dist_sources", [], |r| r.get(0))?,
                    conn.query_row("SELECT COUNT(*) FROM erp_open_apps", [], |r| r.get(0))?,
                ))
            })
            .unwrap();

        assert_eq!(counts.0, 2);
        assert_eq!(counts.1, 2);
        assert_eq!(counts.2, 2);
        assert_eq!(counts.3, 2);
        assert_eq!(counts.4, 3);
        assert_eq!(counts.5, 14);
        assert_eq!(counts.6, 4);
        assert_eq!(counts.7, 1);
    }

    #[test]
    fn test_ip_and_url_validators() {
        assert!(validate_ip_or_cidr("127.0.0.1").is_ok());
        assert!(validate_ip_or_cidr("192.168.1.0/24").is_ok());
        assert!(validate_ip_or_cidr("::1").is_ok());
        assert!(validate_ip_or_cidr("2001:db8::/32").is_ok());
        assert!(validate_ip_or_cidr("999.1.1.1").is_err());
        assert!(validate_ip_or_cidr("10.0.0.1/33").is_err());
        assert!(validate_ip_or_cidr("").is_err());

        assert!(validate_http_url("https://example.com/hook", "url").is_ok());
        assert!(validate_http_url("http://127.0.0.1:9000/cb", "url").is_ok());
        assert!(validate_http_url("ftp://example.com/a", "url").is_err());
        assert!(validate_http_url("https://", "url").is_err());
    }

    #[tokio::test]
    async fn test_erp_end_to_end_all_five_modules() {
        use std::net::SocketAddr;
        use tokio::sync::broadcast;

        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("erp_e2e.db")).unwrap();
        let browser = Arc::new(crate::browser_manager::MacChromeManager::new(
            dir.path().join("profiles"),
            None,
            true,
        ));
        let listener = Arc::new(crate::xianyu_worker::XianyuAccountManager::new());
        let ai = Arc::new(crate::ai_engine::AIEngine::new());
        let (ws_tx, _) = broadcast::channel(128);
        let state = Arc::new(AppState {
            db,
            browser,
            listener,
            ai,
            ws_tx,
            web_dir: dir.path().to_path_buf(),
        });

        let router = crate::api::build_router(state);
        let tcp = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let addr = tcp.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(tcp, router).await;
        });

        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // 1. Refunds & Migrate
        let refunds: Vec<RefundOrder> = client
            .get(format!("{base}/api/erp/refunds"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(refunds.len(), 2);

        let created_ref: RefundOrder = client
            .post(format!("{base}/api/erp/refunds"))
            .json(&json!({
                "order_id": 1,
                "refund_type": "return_refund",
                "reason": "测试退货退款"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(created_ref.status, "pending");

        let addr_resp = client
            .post(format!("{base}/api/erp/refunds/{}/action", created_ref.id))
            .json(&json!({ "action": "set_return_address", "return_address": "杭州市余杭区文一西路969号" }))
            .send()
            .await
            .unwrap();
        assert_eq!(addr_resp.status(), reqwest::StatusCode::OK);
        let addr_ref: RefundOrder = addr_resp.json().await.unwrap();
        assert_eq!(addr_ref.status, "return_requested");

        let agreed_ref: RefundOrder = client
            .post(format!("{base}/api/erp/refunds/{}/action", created_ref.id))
            .json(&json!({ "action": "agree", "note": "同意退款" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(agreed_ref.status, "agreed");

        // Migrate products + deduplication check
        let mig1: MigrateLog = client
            .post(format!("{base}/api/erp/migrate/products"))
            .json(&json!({
                "source_account_id": 1,
                "target_account_ids": [2, 3],
                "title_prefix": "[热卖]",
                "price_mode": "percent",
                "price_value": 10.0
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(mig1.copied_count, 2);
        assert_eq!(mig1.skipped_count, 0);

        let mig2: MigrateLog = client
            .post(format!("{base}/api/erp/migrate/products"))
            .json(&json!({
                "source_account_id": 1,
                "target_account_ids": [2, 3],
                "title_prefix": "[热卖]",
                "price_mode": "percent",
                "price_value": 10.0
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(mig2.copied_count, 0);
        assert_eq!(mig2.skipped_count, 2);

        // 2. Finance Report & CSV BOM + Purchase Limit / Worry-Free / Flash Sale
        let report: FinanceReport = client
            .get(format!("{base}/api/erp/reports/finance?days=30"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(report.daily.len(), 30);
        assert!(!report.by_shop.is_empty());

        let csv_resp = client
            .get(format!("{base}/api/erp/reports/finance.csv?days=7"))
            .send()
            .await
            .unwrap();
        assert_eq!(csv_resp.status(), reqwest::StatusCode::OK);
        let csv_bytes = csv_resp.bytes().await.unwrap();
        assert!(csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

        let pl: PurchaseLimitRule = client
            .post(format!("{base}/api/erp/purchase-limits"))
            .json(&json!({ "name": "单测限购", "max_per_buyer": 3, "daily_limit": 20 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(pl.max_per_buyer, 3);
        let _ = client
            .delete(format!("{base}/api/erp/purchase-limits/{}", pl.id))
            .send()
            .await
            .unwrap();

        let wf: WorryFreeRule = client
            .post(format!("{base}/api/erp/worry-free"))
            .json(&json!({ "account_id": 1, "target_stock": 200, "low_stock_threshold": 20, "price_strategy": "margin_guard" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(wf.target_stock, 200);

        let fs: FlashSaleRule = client
            .post(format!("{base}/api/erp/flash-sales"))
            .json(&json!({
                "account_id": 1,
                "product_id": 1,
                "flash_price": 19.9,
                "start_time": "2026-12-25 10:00",
                "end_time": "2026-12-28 22:00",
                "quota": 25
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fs.quota, 25);

        // 3. Card Warehouse (import dedup, atomic dispatch, bundle rollback, recycle bin)
        let ct: CardTypeView = client
            .post(format!("{base}/api/erp/cards/types"))
            .json(&json!({ "name": "单测专属卡", "price": 9.9 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let imp: BatchImportCardsResp = client
            .post(format!("{base}/api/erp/cards/codes/batch-import"))
            .json(&json!({
                "card_type_id": ct.id,
                "raw_lines": "TEST-CODE-01\nTEST-CODE-02\nTEST-CODE-01\n"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imp.imported_count, 2);
        assert_eq!(imp.duplicate_count, 1);

        let dispatched: CardDispatchLog = client
            .post(format!("{base}/api/erp/cards/dispatch"))
            .json(&json!({ "card_type_id": ct.id, "buyer_name": "测试买家A", "order_no": "ORD-001" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(dispatched.card_codes, vec!["TEST-CODE-01"]);
        assert!(dispatched.rendered_text.contains("TEST-CODE-01"));

        // Insufficient stock -> 400 rollback
        let insuff = client
            .post(format!("{base}/api/erp/cards/dispatch"))
            .json(&json!({ "card_type_id": ct.id, "quantity": 5, "buyer_name": "测试买家B" }))
            .send()
            .await
            .unwrap();
        assert_eq!(insuff.status(), reqwest::StatusCode::BAD_REQUEST);

        // Soft delete remaining code -> restore -> soft delete -> empty
        let avail_codes: Vec<CardCodeRow> = client
            .get(format!("{base}/api/erp/cards/codes?card_type_id={}&status=available", ct.id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(avail_codes.len(), 1);
        let code_id = avail_codes[0].id;
        assert_eq!(
            client
                .delete(format!("{base}/api/erp/cards/codes/{code_id}"))
                .send()
                .await
                .unwrap()
                .status(),
            reqwest::StatusCode::OK
        );
        let restored: CardCodeRow = client
            .post(format!("{base}/api/erp/cards/recycle/{code_id}/restore"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(restored.status, "available");

        let resend: CardDispatchLog = client
            .post(format!("{base}/api/erp/cards/logs/{}/resend", dispatched.id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resend.resend_count, 1);

        // 4. Distribution Pick -> creates product
        let picked: PickDistResult = client
            .post(format!("{base}/api/erp/distribution/pick"))
            .json(&json!({ "source_id": 1, "target_account_id": 1, "markup_percent": 50.0 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(picked.ok);
        assert!(picked.product.id > 0);

        // 5. Open Platform Apps / Webhook Test / IP Whitelist / Docs
        let app_created: OpenAppCreatedResp = client
            .post(format!("{base}/api/erp/open/apps"))
            .json(&json!({ "name": "单测应用", "scopes": ["orders:read", "cards:dispatch"] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(app_created.app.app_id.starts_with("xyapp_"));
        assert!(app_created.app_secret.starts_with("xysec_"));

        let wh_test: Value = client
            .post(format!("{base}/api/erp/open/webhook/test"))
            .json(&json!({ "event": "order.paid", "url": "https://example.com/hook" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(wh_test["ok"], true);
        assert!(wh_test["signature"]
            .as_str()
            .unwrap_or("")
            .starts_with("sha256="));

        let bad_ip = client
            .put(format!("{base}/api/erp/open/ip-whitelist"))
            .json(&json!({ "enabled": true, "ips": ["not-an-ip"] }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_ip.status(), reqwest::StatusCode::BAD_REQUEST);

        let good_ip: IpWhitelistConfig = client
            .put(format!("{base}/api/erp/open/ip-whitelist"))
            .json(&json!({ "enabled": true, "ips": ["127.0.0.1", "10.0.0.0/8"] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(good_ip.enabled);
        assert_eq!(good_ip.ips.len(), 2);

        let docs: Value = client
            .get(format!("{base}/api/erp/open/docs"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(docs["endpoints"].as_array().map(|a| !a.is_empty()).unwrap_or(false));

        server.abort();
    }
}
