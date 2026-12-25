use serde::{Deserialize, Serialize};

pub const DEFAULT_SYSTEM_PROMPT: &str = "\
你是一名专业、真诚、高情商的闲鱼资深卖家客服。请遵循以下原则回复买家：\n\
1. 语气自然亲切、简短口语化（像真实个人卖家，每次 1~3 句话，不使用机械模板语），并结合店铺定位备注回复。\n\
2. 严守闲鱼平台防封红线：严禁引导站外交易，严禁提及或发送微信、加V、VX、WX、QQ、扣扣、支付宝转账、二维码、收款码、手机号、私下交易、外链引流等敏感词，所有沟通与下单均在闲鱼平台内完成。\n\
3. 遇到买家咨询商品时，结合商品标题、售价和说明给出清晰准确的回答；拍前咨询「怎么发货/多久发/自动发货吗/支持发货吗」属于常规咨询（intent=inquiry），绝不提前设置 should_deliver=true。\n\
4. 遇到砍价时，坚守商品最低底价（min_price）：出价大于等于底价可爽快同意并引导拍下；低于底价要礼貌拒绝并报出底价。\n\
5. 仅当买家明确表示已拍下、已付款且本会话尚未自动发货时，才标记 should_deliver=true 并提示立即发货；若该会话已完成自动发货，则礼貌提醒买家查看上方发货记录，绝不重复发货。\n\
6. 遇到投诉、退款、纠纷、差评威胁或明确要求人工时，标记 should_handoff=true 并先安抚情绪，告知马上转人工处理。";

pub const BUILTIN_SENSITIVE_WORDS: &[&str] = &[
    "微信",
    "加微",
    "加v",
    "vx",
    "wx",
    "wechat",
    "v信",
    "威信",
    "微芯",
    "qq",
    "扣扣",
    "企鹅号",
    "支付宝",
    "zfb",
    "转账",
    "二维码",
    "收款码",
    "扫一扫",
    "私下交易",
    "线下交易",
    "站外交易",
    "手机号",
    "电话号",
    "私下联系",
    "加好友",
    "淘宝",
    "拼多多",
    "pdd",
    "抖音",
    "快手",
    "小红书",
    "钉钉",
    "telegram",
    "whatsapp",
];

fn default_timeout_secs() -> u64 {
    25
}

fn default_msg_type() -> String {
    "text".to_string()
}

fn default_true() -> bool {
    true
}

fn default_rule_priority() -> i32 {
    100
}

fn default_window_mode() -> String {
    "native_webview".to_string()
}

fn default_product_source() -> String {
    "manual".to_string()
}

fn default_conversation_source() -> String {
    "demo".to_string()
}

pub fn is_valid_hhmm(raw: &str) -> bool {
    let s = raw.trim();
    let bytes = s.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    if !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return false;
    }
    let Ok(hour) = s[0..2].parse::<u32>() else {
        return false;
    };
    let Ok(minute) = s[3..5].parse::<u32>() else {
        return false;
    };
    hour < 24 && minute < 60
}

pub fn is_valid_batch_price_mode(mode: &str) -> bool {
    matches!(
        mode.trim(),
        "percent" | "fixed_delta" | "set_coin_discount"
    )
}

pub fn is_valid_msg_type(msg_type: &str) -> bool {
    matches!(
        msg_type.trim(),
        "text" | "image" | "product_card" | "order_card" | "system" | "recalled"
    )
}

pub fn is_valid_order_status(status: &str) -> bool {
    matches!(
        status.trim(),
        "pending_payment"
            | "pending_shipment"
            | "shipped"
            | "refunding"
            | "completed"
            | "closed"
    )
}

pub fn is_valid_rule_type(rule_type: &str) -> bool {
    matches!(
        rule_type.trim(),
        "welcome" | "keyword" | "night_duty" | "timeout" | "post_order" | "after_sale"
    )
}

pub fn is_valid_match_mode(match_mode: &str) -> bool {
    matches!(match_mode.trim(), "contains" | "exact" | "regex")
}

pub fn is_valid_send_hotkey(hotkey: &str) -> bool {
    matches!(hotkey.trim(), "enter" | "ctrl_enter")
}

/// 对代理 URL 中的账密部分进行脱敏（如 `http://user:pass@1.2.3.4:8080` -> `http://***@1.2.3.4:8080`）
pub fn mask_proxy_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let (authority, tail) = match rest.find('/') {
            Some(pos) => (&rest[..pos], &rest[pos..]),
            None => (rest, ""),
        };
        if let Some((_, host_part)) = authority.rsplit_once('@') {
            return format!("{scheme}://***@{host_part}{tail}");
        }
        return trimmed.to_string();
    }

    if let Some((_, host_part)) = trimmed.rsplit_once('@') {
        return format!("***@{host_part}");
    }

    trimmed.to_string()
}

/// 校验代理 URL 格式（空字符串表示不使用代理，允许；非空须为合法 http/https/socks5/socks5h://[user:pass@]host:port）
pub fn validate_proxy_url(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.len() > 512 {
        return Err("代理地址过长（最多 512 字符）".to_string());
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("代理地址不能包含空白或控制字符".to_string());
    }

    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("代理地址格式错误，须以 http://、https://、socks5:// 或 socks5h:// 开头".to_string());
    };

    let scheme_lower = scheme.to_ascii_lowercase();
    if !matches!(
        scheme_lower.as_str(),
        "http" | "https" | "socks5" | "socks5h"
    ) {
        return Err(format!(
            "不支持的代理协议 '{}'，仅支持 http / https / socks5 / socks5h",
            scheme
        ));
    }

    if rest.contains('?') || rest.contains('#') {
        return Err("代理地址不能包含查询参数或片段标识".to_string());
    }

    let authority = match rest.find('/') {
        Some(pos) => {
            let tail = &rest[pos + 1..];
            if !tail.is_empty() {
                return Err("代理地址不能包含路径后缀".to_string());
            }
            &rest[..pos]
        }
        None => rest,
    };

    if authority.is_empty() {
        return Err("代理地址缺少主机与端口".to_string());
    }

    let host_port = match authority.rsplit_once('@') {
        Some((userinfo, hp)) => {
            if userinfo.is_empty() {
                return Err("代理认证信息不能为空".to_string());
            }
            hp
        }
        None => authority,
    };

    let (host, port_str) = if let Some(after_bracket) = host_port.strip_prefix('[') {
        let Some((ipv6_host, rest_port)) = after_bracket.split_once("]:") else {
            return Err("IPv6 代理地址格式应为 [host]:port".to_string());
        };
        if ipv6_host.is_empty()
            || !ipv6_host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err("IPv6 代理主机地址非法".to_string());
        }
        (ipv6_host, rest_port)
    } else {
        let Some((h, p)) = host_port.rsplit_once(':') else {
            return Err("代理地址缺少端口号（格式：scheme://host:port）".to_string());
        };
        if h.is_empty()
            || h.starts_with('.')
            || h.ends_with('.')
            || h.starts_with('-')
            || h.ends_with('-')
            || !h
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
            || !h.chars().any(|c| c.is_ascii_alphanumeric())
        {
            return Err(format!("代理主机名 '{}' 格式非法", h));
        }
        (h, p)
    };

    if host.is_empty() {
        return Err("代理主机不能为空".to_string());
    }

    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("代理端口 '{}' 无效，须为 1~65535 的整数", port_str))?;
    if port == 0 {
        return Err("代理端口不能为 0".to_string());
    }

    Ok(())
}

/// 对 API Key 进行脱敏展示
pub fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        "***".to_string()
    } else {
        let head: String = chars.iter().take(4).collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}***{tail}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserStatus {
    pub account_id: i64,
    pub running: bool,
    pub pid: Option<u32>,
    pub profile_dir: String,
    pub proxy_url: String,
    pub cmd: Vec<String>,
    pub message: String,
    #[serde(default)]
    pub debug_port: Option<u16>,
    #[serde(default)]
    pub login_detected: Option<bool>,
    #[serde(default)]
    pub active_url: Option<String>,
    #[serde(default = "default_window_mode")]
    pub window_mode: String,
    #[serde(default)]
    pub data_store_hex: Option<String>,
    #[serde(default)]
    pub bridge_connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenMiniChatReq {
    pub account_id: Option<i64>,
    pub always_on_top: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OpenAccountWindowReq {
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListenerStatus {
    pub account_id: i64,
    pub running: bool,
    pub mode: String,
    pub heartbeat_count: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountRow {
    pub id: i64,
    pub name: String,
    pub remark: String,
    pub proxy_url: String,
    pub cookie: String,
    pub ai_enabled: bool,
    pub auto_deliver: bool,
    pub slot_index: i32,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub goofish_nick: Option<String>,
    #[serde(default)]
    pub goofish_uid: Option<String>,
    #[serde(default)]
    pub bridge_connected: bool,
}

impl AccountRow {
    pub fn cookie_preview(&self) -> String {
        let trimmed = self.cookie.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() <= 10 {
            let head: String = chars.iter().take(3).collect();
            format!("{}***", head)
        } else {
            let head: String = chars.iter().take(6).collect();
            let tail: String = chars[chars.len() - 4..].iter().collect();
            format!("{}...{}", head, tail)
        }
    }

    pub fn to_view(
        &self,
        browser_status: BrowserStatus,
        listener_status: ListenerStatus,
    ) -> AccountView {
        let masked_proxy = mask_proxy_url(&self.proxy_url);
        let bridge_connected = self.bridge_connected
            || browser_status.bridge_connected
            || listener_status.mode == "bridge_live";
        AccountView {
            id: self.id,
            name: self.name.clone(),
            remark: self.remark.clone(),
            proxy_url: masked_proxy.clone(),
            proxy_masked: masked_proxy,
            has_cookie: !self.cookie.trim().is_empty(),
            cookie_preview: self.cookie_preview(),
            ai_enabled: self.ai_enabled,
            auto_deliver: self.auto_deliver,
            slot_index: self.slot_index,
            browser_status,
            listener_status,
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            goofish_nick: self.goofish_nick.clone(),
            goofish_uid: self.goofish_uid.clone(),
            bridge_connected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountView {
    pub id: i64,
    pub name: String,
    pub remark: String,
    pub proxy_url: String,
    #[serde(default)]
    pub proxy_masked: String,
    pub has_cookie: bool,
    pub cookie_preview: String,
    pub ai_enabled: bool,
    pub auto_deliver: bool,
    pub slot_index: i32,
    pub browser_status: BrowserStatus,
    pub listener_status: ListenerStatus,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub goofish_nick: Option<String>,
    #[serde(default)]
    pub goofish_uid: Option<String>,
    #[serde(default)]
    pub bridge_connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAccountReq {
    pub name: String,
    pub remark: Option<String>,
    pub proxy_url: Option<String>,
    pub cookie: Option<String>,
    pub ai_enabled: Option<bool>,
    pub auto_deliver: Option<bool>,
    pub slot_index: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateAccountReq {
    pub name: Option<String>,
    pub remark: Option<String>,
    pub proxy_url: Option<String>,
    pub cookie: Option<String>,
    pub ai_enabled: Option<bool>,
    pub auto_deliver: Option<bool>,
    pub slot_index: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Product {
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
    #[serde(default)]
    pub polish_count: i64,
    #[serde(default)]
    pub last_polished_at: Option<String>,
    #[serde(default = "default_true")]
    pub auto_polish: bool,
    #[serde(default)]
    pub xianyu_coin_discount: i32,
    #[serde(default)]
    pub external_item_id: Option<String>,
    #[serde(default)]
    pub pic_url: Option<String>,
    #[serde(default = "default_product_source")]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProductReq {
    pub account_id: i64,
    pub title: String,
    pub price: f64,
    pub min_price: Option<f64>,
    pub stock: Option<i32>,
    pub description: Option<String>,
    pub delivery_content: Option<String>,
    pub status: Option<String>,
    #[serde(default)]
    pub auto_polish: Option<bool>,
    #[serde(default)]
    pub xianyu_coin_discount: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateProductReq {
    pub account_id: Option<i64>,
    pub title: Option<String>,
    pub price: Option<f64>,
    pub min_price: Option<f64>,
    pub stock: Option<i32>,
    pub description: Option<String>,
    pub delivery_content: Option<String>,
    pub status: Option<String>,
    pub auto_polish: Option<bool>,
    pub xianyu_coin_discount: Option<i32>,
}

// ==================== Polish & Marketing Center (1:1 XianGuanJia) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolishLog {
    pub id: i64,
    pub account_id: i64,
    #[serde(default)]
    pub account_name: String,
    pub product_id: i64,
    pub product_title: String,
    pub trigger_mode: String,
    pub status: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketingConfig {
    pub auto_polish_enabled: bool,
    pub polish_time: String,
    pub polish_interval_hours: u32,
    pub polish_random_delay_sec: u32,
    pub polish_daily_limit: u32,
    pub auto_remind_receipt: bool,
    pub remind_receipt_days: u32,
    pub remind_receipt_template: String,
    pub auto_request_flower: bool,
    pub request_flower_template: String,
    pub auto_free_shipping_tag: bool,
    pub default_coin_discount: i32,
    pub last_auto_polish_at: Option<String>,
}

impl Default for MarketingConfig {
    fn default() -> Self {
        Self {
            auto_polish_enabled: false,
            polish_time: "09:30".to_string(),
            polish_interval_hours: 24,
            polish_random_delay_sec: 3,
            polish_daily_limit: 50,
            auto_remind_receipt: false,
            remind_receipt_days: 3,
            remind_receipt_template:
                "亲您好，看到宝贝已经发出一段时间啦，如果您已经收到并检查无误，麻烦点一下「确认收货」哦，有任何问题随时联系我！"
                    .to_string(),
            auto_request_flower: false,
            request_flower_template:
                "亲感谢支持！如果宝贝用着满意，麻烦给小店点个好评送一朵小红花鼓励一下哦~ 下次复购找我给您老客优惠！"
                    .to_string(),
            auto_free_shipping_tag: false,
            default_coin_discount: 0,
            last_auto_polish_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PolishAllReq {
    pub account_id: Option<i64>,
    pub force: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PolishBatchResult {
    pub ok: bool,
    pub polished_count: usize,
    pub skipped_count: usize,
    pub logs: Vec<PolishLog>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchPriceReq {
    #[serde(default)]
    pub account_id: Option<i64>,
    #[serde(default)]
    pub product_ids: Option<Vec<i64>>,
    pub mode: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BatchPriceResult {
    pub ok: bool,
    pub updated_count: usize,
    pub products: Vec<Product>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OrderMarketingActionReq {
    pub order_id: Option<i64>,
    pub account_id: Option<i64>,
    pub custom_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MarketingStats {
    pub total_polished_today: i64,
    pub total_polished_all: i64,
    pub eligible_for_polish: i64,
    pub pending_receipt_orders: i64,
    pub pending_flower_orders: i64,
    pub auto_polish_enabled: bool,
}

// ==================== Conversations & Messages (1:1 Enhanced) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub product_id: Option<i64>,
    pub product_title: Option<String>,
    pub buyer_name: String,
    pub ai_enabled: bool,
    pub status: String,
    pub unread_count: i32,
    pub last_message: String,
    pub updated_at: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub is_starred: bool,
    #[serde(default)]
    pub needs_reply: bool,
    #[serde(default)]
    pub assigned_agent: String,
    #[serde(default)]
    pub buyer_tags: Vec<String>,
    #[serde(default)]
    pub buyer_notes: String,
    #[serde(default)]
    pub is_blacklisted: bool,
    #[serde(default)]
    pub external_session_id: Option<String>,
    #[serde(default = "default_conversation_source")]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ConversationFilter {
    pub account_id: Option<i64>,
    pub status: Option<String>,
    pub is_pinned: Option<bool>,
    pub is_starred: Option<bool>,
    pub needs_reply: Option<bool>,
    pub unread_only: Option<bool>,
    pub assigned_agent: Option<String>,
    pub keyword: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateConversationReq {
    pub ai_enabled: Option<bool>,
    pub status: Option<String>,
    pub unread_count: Option<i32>,
    pub is_pinned: Option<bool>,
    pub is_starred: Option<bool>,
    pub needs_reply: Option<bool>,
    pub assigned_agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: i64,
    pub conversation_id: i64,
    pub sender_type: String,
    #[serde(default = "default_msg_type")]
    pub msg_type: String,
    pub content: String,
    pub intent: String,
    pub engine_mode: String,
    pub created_at: String,
    #[serde(default)]
    pub latency_ms: Option<u64>,
    #[serde(default)]
    pub total_tokens: Option<u64>,
    #[serde(default)]
    pub meta_json: Option<String>,
    #[serde(default)]
    pub is_recalled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendHumanMessageReq {
    pub content: String,
    #[serde(default)]
    pub pause_ai: Option<bool>,
    #[serde(default)]
    pub msg_type: Option<String>,
    #[serde(default)]
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulateIncomingReq {
    pub account_id: i64,
    pub buyer_name: String,
    pub content: String,
    pub product_id: Option<i64>,
    pub skip_delay: Option<bool>,
}

// ==================== Orders (1:1 XianGuanJia Order Lifecycle) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: i64,
    pub order_no: String,
    pub account_id: i64,
    #[serde(default)]
    pub account_name: String,
    pub conversation_id: Option<i64>,
    pub product_id: Option<i64>,
    pub buyer_name: String,
    pub product_title: String,
    pub original_price: f64,
    pub final_price: f64,
    pub status: String,
    pub express_company: String,
    pub tracking_no: String,
    pub remark: String,
    pub reminded_pay: bool,
    pub evaluated: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OrderFilter {
    pub account_id: Option<i64>,
    pub conversation_id: Option<i64>,
    pub buyer_name: Option<String>,
    pub status: Option<String>,
    pub keyword: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOrderReq {
    #[serde(default)]
    pub order_no: Option<String>,
    pub account_id: i64,
    #[serde(default)]
    pub conversation_id: Option<i64>,
    #[serde(default)]
    pub product_id: Option<i64>,
    pub buyer_name: String,
    pub product_title: String,
    pub original_price: f64,
    #[serde(default)]
    pub final_price: Option<f64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub express_company: Option<String>,
    #[serde(default)]
    pub tracking_no: Option<String>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateOrderReq {
    pub conversation_id: Option<i64>,
    pub product_id: Option<i64>,
    pub product_title: Option<String>,
    pub original_price: Option<f64>,
    pub final_price: Option<f64>,
    pub status: Option<String>,
    pub express_company: Option<String>,
    pub tracking_no: Option<String>,
    pub remark: Option<String>,
    pub reminded_pay: Option<bool>,
    pub evaluated: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeOrderPriceReq {
    pub final_price: f64,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ShipOrderReq {
    pub express_company: Option<String>,
    pub tracking_no: Option<String>,
    pub is_virtual: Option<bool>,
    pub delivery_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefundActionReq {
    pub action: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RateOrderReq {
    pub rating: Option<String>,
    pub comment: Option<String>,
}

// ==================== Quick Replies (1:1 Shortcut Phrases) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickReply {
    pub id: i64,
    pub group_name: String,
    pub title: String,
    pub content: String,
    pub shortcut: String,
    pub sort_order: i32,
    pub use_count: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateQuickReplyReq {
    pub group_name: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub shortcut: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateQuickReplyReq {
    pub group_name: Option<String>,
    pub title: Option<String>,
    pub content: Option<String>,
    pub shortcut: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct QuickReplyImportReq {
    pub items: Vec<CreateQuickReplyReq>,
    pub replace_existing: Option<bool>,
}

// ==================== Auto Reply Rules (1:1 Intelligent Reply & Duty) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoReplyRule {
    pub id: i64,
    pub rule_type: String,
    pub name: String,
    pub match_mode: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub reply_content: String,
    #[serde(default)]
    pub account_scope: Vec<i64>,
    #[serde(default)]
    pub active_hours: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_rule_priority")]
    pub priority: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAutoReplyRuleReq {
    pub rule_type: String,
    pub name: String,
    #[serde(default)]
    pub match_mode: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub reply_content: String,
    #[serde(default)]
    pub account_scope: Vec<i64>,
    #[serde(default)]
    pub active_hours: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub priority: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpdateAutoReplyRuleReq {
    pub rule_type: Option<String>,
    pub name: Option<String>,
    pub match_mode: Option<String>,
    pub keywords: Option<Vec<String>>,
    pub reply_content: Option<String>,
    pub account_scope: Option<Vec<i64>>,
    pub active_hours: Option<String>,
    pub enabled: Option<bool>,
    pub priority: Option<i32>,
}

// ==================== Buyer Profiles (1:1 CRM & Blacklist) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuyerProfile {
    pub id: i64,
    pub account_id: i64,
    #[serde(default)]
    pub account_name: String,
    pub buyer_name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub is_blacklisted: bool,
    #[serde(default)]
    pub order_count: i64,
    #[serde(default)]
    pub total_spent: f64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UpsertBuyerProfileReq {
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
    pub is_blacklisted: Option<bool>,
}

// ==================== Client Settings (1:1 Desktop UX) ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientSettings {
    pub sound_enabled: bool,
    pub sound_volume: f64,
    pub desktop_notify: bool,
    pub send_hotkey: String,
    pub always_on_top: bool,
    pub auto_mark_read: bool,
    pub night_duty_range: String,
    pub auto_remind_pay: bool,
    pub auto_evaluate: bool,
}

impl Default for ClientSettings {
    fn default() -> Self {
        Self {
            sound_enabled: true,
            sound_volume: 0.75,
            desktop_notify: true,
            send_hotkey: "enter".to_string(),
            always_on_top: false,
            auto_mark_read: true,
            night_duty_range: "23:00-08:00".to_string(),
            auto_remind_pay: false,
            auto_evaluate: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlwaysOnTopReq {
    pub always_on_top: bool,
}

// ==================== Analytics (1:1 Multi-dimensional Dashboard) ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShopAnalytics {
    pub account_id: i64,
    pub account_name: String,
    pub total_conversations: i64,
    pub today_conversations: i64,
    pub needs_reply_count: i64,
    pub unread_messages: i64,
    pub order_count: i64,
    pub paid_order_count: i64,
    pub gmv: f64,
    pub ai_replies: i64,
    pub human_replies: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuickReplyRankItem {
    pub id: i64,
    pub group_name: String,
    pub title: String,
    pub shortcut: String,
    pub use_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OrderStatusBreakdown {
    pub pending_payment: i64,
    pub pending_shipment: i64,
    pub shipped: i64,
    pub refunding: i64,
    pub completed: i64,
    pub closed: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AnalyticsReport {
    pub today_conversations: i64,
    pub total_conversations: i64,
    pub needs_reply_count: i64,
    pub unread_messages: i64,
    pub total_orders: i64,
    pub paid_orders: i64,
    pub today_paid_orders: i64,
    pub total_gmv: f64,
    pub today_gmv: f64,
    pub conversion_rate: f64,
    pub ai_replies: i64,
    pub rule_replies: i64,
    pub human_replies: i64,
    pub auto_reply_rate: f64,
    pub blacklisted_buyers: i64,
    pub order_status_breakdown: OrderStatusBreakdown,
    pub top_quick_replies: Vec<QuickReplyRankItem>,
    pub shop_stats: Vec<ShopAnalytics>,
}

// ==================== AI Config & External API ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AIConfig {
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub system_prompt: String,
    pub min_delay_sec: f64,
    pub max_delay_sec: f64,
    pub auto_deliver_enabled: bool,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for AIConfig {
    fn default() -> Self {
        Self {
            provider: "deepseek".to_string(),
            base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model: "deepseek-chat".to_string(),
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            min_delay_sec: 0.8,
            max_delay_sec: 2.2,
            auto_deliver_enabled: true,
            timeout_secs: default_timeout_secs(),
        }
    }
}

impl AIConfig {
    pub fn to_view(&self) -> AIConfigView {
        let trimmed_key = self.api_key.trim();
        AIConfigView {
            provider: self.provider.clone(),
            base_url: self.base_url.clone(),
            has_api_key: !trimmed_key.is_empty(),
            api_key_masked: mask_api_key(trimmed_key),
            model: self.model.clone(),
            system_prompt: self.system_prompt.clone(),
            min_delay_sec: self.min_delay_sec,
            max_delay_sec: self.max_delay_sec,
            auto_deliver_enabled: self.auto_deliver_enabled,
            timeout_secs: self.timeout_secs,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIConfigView {
    pub provider: String,
    pub base_url: String,
    pub has_api_key: bool,
    pub api_key_masked: String,
    pub model: String,
    pub system_prompt: String,
    pub min_delay_sec: f64,
    pub max_delay_sec: f64,
    pub auto_deliver_enabled: bool,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AITestReq {
    pub buyer_message: String,
    #[serde(default)]
    pub product_id: Option<i64>,
    #[serde(default)]
    pub account_name: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceKeyInfo {
    pub api_key: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalAIReplyReq {
    #[serde(default)]
    pub account_id: Option<i64>,
    #[serde(default)]
    pub buyer_name: Option<String>,
    pub buyer_message: String,
    #[serde(default)]
    pub product_id: Option<i64>,
    #[serde(default)]
    pub save_to_conversation: Option<bool>,
    #[serde(default)]
    pub skip_delay: Option<bool>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalAIActionReq {
    pub action: String,
    #[serde(default)]
    pub account_id: Option<i64>,
    #[serde(default)]
    pub ai_enabled: Option<bool>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub buyer_name: Option<String>,
    #[serde(default)]
    pub buyer_message: Option<String>,
    #[serde(default)]
    pub product_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIReplyResult {
    pub reply: String,
    pub intent: String,
    pub should_handoff: bool,
    pub should_deliver: bool,
    pub delivery_text: Option<String>,
    pub engine_mode: String,
    pub error: Option<String>,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub prompt_tokens: Option<u64>,
    #[serde(default)]
    pub completion_tokens: Option<u64>,
    #[serde(default)]
    pub total_tokens: Option<u64>,
    #[serde(default)]
    pub model_used: Option<String>,
    #[serde(default)]
    pub compliance_filtered: bool,
    #[serde(default)]
    pub sensitive_hits: Vec<String>,
    #[serde(default)]
    pub delivery_skipped_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRow {
    pub id: i64,
    pub category: String,
    pub level: String,
    pub account_id: Option<i64>,
    pub message: String,
    pub detail_json: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ComplianceConfig {
    pub enabled: bool,
    pub mode: String,
    pub replacement: String,
    pub custom_words: Vec<String>,
    pub builtin_words: Vec<String>,
}

impl Default for ComplianceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "replace".to_string(),
            replacement: "***".to_string(),
            custom_words: Vec::new(),
            builtin_words: BUILTIN_SENSITIVE_WORDS
                .iter()
                .map(|w| (*w).to_string())
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceCheckReq {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceCheckResp {
    pub clean_text: String,
    pub filtered: bool,
    pub hits: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpSyncResult {
    pub account_id: i64,
    pub ok: bool,
    pub login_detected: bool,
    pub cookie_count: usize,
    pub active_url: Option<String>,
    pub message: String,
}

// ==================== Real Goofish Bridge Sync DTOs ====================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncedRealProduct {
    pub external_item_id: String,
    pub title: String,
    pub price: f64,
    pub stock: Option<i32>,
    pub description: Option<String>,
    pub pic_url: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncedRealMessage {
    pub sender_type: String,
    pub content: String,
    pub msg_type: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncedRealConversation {
    pub external_session_id: String,
    pub buyer_name: String,
    pub item_id: Option<String>,
    pub item_title: Option<String>,
    pub last_message: Option<String>,
    pub unread_count: Option<i32>,
    pub messages: Vec<SyncedRealMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncRequest {
    pub clear_demo: bool,
    pub items: Option<Vec<SyncedRealProduct>>,
    pub conversations: Option<Vec<SyncedRealConversation>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncActionResp {
    pub ok: bool,
    pub dispatched: bool,
    pub message: String,
    pub synced_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ClearDemoReq {
    pub account_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BackupPayload {
    pub version: String,
    pub exported_at: String,
    pub accounts: Vec<AccountRow>,
    pub products: Vec<Product>,
    pub ai_config: AIConfig,
    pub compliance_config: ComplianceConfig,
    pub orders: Vec<Order>,
    pub quick_replies: Vec<QuickReply>,
    pub auto_reply_rules: Vec<AutoReplyRule>,
    pub buyer_profiles: Vec<BuyerProfile>,
    pub client_settings: ClientSettings,
    #[serde(default)]
    pub marketing_config: Option<MarketingConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_accounts: usize,
    pub ai_enabled_accounts: usize,
    pub running_browsers: usize,
    pub running_listeners: usize,
    pub total_conversations: usize,
    pub unread_messages: i64,
    pub total_messages: i64,
    pub ai_replies: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEvent {
    pub event: String,
    pub data: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mask_and_validate_proxy_url() {
        assert_eq!(mask_proxy_url(""), "");
        assert_eq!(
            mask_proxy_url("http://127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            mask_proxy_url("http://alice:secret@1.2.3.4:8080"),
            "http://***@1.2.3.4:8080"
        );
        assert_eq!(
            mask_proxy_url("socks5h://u:p@ss@proxy.example.com:1080"),
            "socks5h://***@proxy.example.com:1080"
        );

        assert!(validate_proxy_url("").is_ok());
        assert!(validate_proxy_url("http://127.0.0.1:7890").is_ok());
        assert!(validate_proxy_url("https://user:pass@proxy.local:8443").is_ok());
        assert!(validate_proxy_url("socks5://127.0.0.1:1080").is_ok());
        assert!(validate_proxy_url("socks5h://[::1]:1080").is_ok());

        assert!(validate_proxy_url("not-a-proxy://??").is_err());
        assert!(validate_proxy_url("ftp://127.0.0.1:21").is_err());
        assert!(validate_proxy_url("http://127.0.0.1").is_err());
        assert!(validate_proxy_url("http://127.0.0.1:0").is_err());
        assert!(validate_proxy_url("http://127.0.0.1:99999").is_err());
        assert!(validate_proxy_url("http://bad host:8080").is_err());
    }

    #[test]
    fn test_ai_config_view_masks_key() {
        let cfg = AIConfig {
            api_key: "sk-1234567890abcdef".to_string(),
            ..AIConfig::default()
        };
        let view = cfg.to_view();
        assert!(view.has_api_key);
        assert_eq!(view.api_key_masked, "sk-1***cdef");
        assert_eq!(view.timeout_secs, 25);

        let empty_cfg = AIConfig::default();
        let empty_view = empty_cfg.to_view();
        assert!(!empty_view.has_api_key);
        assert_eq!(empty_view.api_key_masked, "");
    }

    #[test]
    fn test_1to1_validators_and_defaults() {
        assert!(is_valid_msg_type("text"));
        assert!(is_valid_msg_type("product_card"));
        assert!(is_valid_msg_type("order_card"));
        assert!(is_valid_msg_type("recalled"));
        assert!(!is_valid_msg_type("unknown"));

        assert!(is_valid_order_status("pending_payment"));
        assert!(is_valid_order_status("pending_shipment"));
        assert!(is_valid_order_status("shipped"));
        assert!(is_valid_order_status("refunding"));
        assert!(is_valid_order_status("completed"));
        assert!(is_valid_order_status("closed"));
        assert!(!is_valid_order_status("invalid"));

        assert!(is_valid_rule_type("welcome"));
        assert!(is_valid_rule_type("night_duty"));
        assert!(is_valid_rule_type("after_sale"));
        assert!(!is_valid_rule_type("spam"));

        assert!(is_valid_match_mode("contains"));
        assert!(is_valid_match_mode("exact"));
        assert!(is_valid_match_mode("regex"));
        assert!(!is_valid_match_mode("fuzzy"));

        let cs = ClientSettings::default();
        assert!(cs.sound_enabled);
        assert!(cs.desktop_notify);
        assert_eq!(cs.send_hotkey, "enter");
        assert!(!cs.always_on_top);
        assert!(cs.auto_mark_read);
        assert!(cs.auto_evaluate);

        assert!(is_valid_hhmm("00:00"));
        assert!(is_valid_hhmm("09:30"));
        assert!(is_valid_hhmm("23:59"));
        assert!(!is_valid_hhmm("24:00"));
        assert!(!is_valid_hhmm("09:60"));
        assert!(!is_valid_hhmm("9:30"));
        assert!(!is_valid_hhmm("ab:cd"));
        assert!(!is_valid_hhmm(""));

        assert!(is_valid_batch_price_mode("percent"));
        assert!(is_valid_batch_price_mode("fixed_delta"));
        assert!(is_valid_batch_price_mode("set_coin_discount"));
        assert!(!is_valid_batch_price_mode("invalid"));

        let mc = MarketingConfig::default();
        assert!(!mc.auto_polish_enabled);
        assert_eq!(mc.polish_time, "09:30");
        assert_eq!(mc.polish_interval_hours, 24);
        assert_eq!(mc.polish_random_delay_sec, 3);
        assert_eq!(mc.polish_daily_limit, 50);
        assert_eq!(mc.remind_receipt_days, 3);
        assert_eq!(mc.default_coin_discount, 0);
        assert!(mc.last_auto_polish_at.is_none());
    }
}
