use std::collections::HashSet;
use std::env;
use std::time::{Duration, Instant};

use chrono::{Local, Timelike};
use rand::Rng;
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use crate::models::{AIConfig, AIReplyResult, AutoReplyRule, ComplianceConfig, Message, Product};

/// 自动回复规则命中结果
#[derive(Debug, Clone)]
pub struct AutoRuleMatch {
    pub rule_id: i64,
    pub rule_type: String,
    pub rule_name: String,
    pub reply: String,
    pub matched_keyword: Option<String>,
}

fn parse_hhmm_minutes(raw: &str, allow_24_00: bool) -> Option<u32> {
    let trimmed = raw.trim();
    let (h_str, m_str) = trimmed.split_once(':')?;
    if h_str.len() != 2 || m_str.len() != 2 {
        return None;
    }
    let h: u32 = h_str.parse().ok()?;
    let m: u32 = m_str.parse().ok()?;
    if allow_24_00 && h == 24 && m == 0 {
        return Some(24 * 60);
    }
    if h <= 23 && m <= 59 {
        Some(h * 60 + m)
    } else {
        None
    }
}

/// 校验生效时段格式：空字符串或 `HH:MM-HH:MM`（如 `23:00-08:00`、`00:00-23:59`）
pub fn validate_active_hours(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let Some((start_s, end_s)) = trimmed.split_once('-') else {
        return Err("生效时段格式须为 HH:MM-HH:MM（例如 23:00-08:00）".to_string());
    };
    if parse_hhmm_minutes(start_s, false).is_none() || parse_hhmm_minutes(end_s, true).is_none() {
        return Err("生效时段包含非法时间，请使用 24 小时制 HH:MM-HH:MM".to_string());
    }
    Ok(())
}

/// 判断给定分钟数（0..1440）是否落在 `active_hours` 内（支持跨午夜区间，如 `23:00-08:00`）
pub fn is_within_active_hours(active_hours: &str, now_minutes: u32) -> bool {
    let trimmed = active_hours.trim();
    if trimmed.is_empty() {
        return true;
    }
    let Some((start_s, end_s)) = trimmed.split_once('-') else {
        return true;
    };
    let (Some(start), Some(end)) = (
        parse_hhmm_minutes(start_s, false),
        parse_hhmm_minutes(end_s, true),
    ) else {
        return true;
    };
    if start == 0 && end >= 23 * 60 + 59 {
        return true;
    }
    if start <= end {
        now_minutes >= start && now_minutes <= end
    } else {
        // 跨午夜（例如 23:00-08:00）
        now_minutes >= start || now_minutes <= end
    }
}

/// 获取本机当前时间对应的当日分钟数（0..1439）
pub fn current_local_minutes() -> u32 {
    let now = Local::now();
    now.hour() * 60 + now.minute()
}

fn rule_applies_to_account(rule: &AutoReplyRule, account_id: i64) -> bool {
    rule.account_scope.is_empty() || rule.account_scope.contains(&account_id)
}

fn match_keywords(rule: &AutoReplyRule, buyer_message: &str) -> Option<String> {
    let msg_trimmed = buyer_message.trim();
    if msg_trimmed.is_empty() || rule.keywords.is_empty() {
        return None;
    }
    let msg_lower = msg_trimmed.to_lowercase();
    let mode = rule.match_mode.trim();

    for kw in &rule.keywords {
        let trimmed_kw = kw.trim();
        if trimmed_kw.is_empty() {
            continue;
        }
        match mode {
            "exact" => {
                if msg_lower == trimmed_kw.to_lowercase() {
                    return Some(trimmed_kw.to_string());
                }
            }
            "regex" => {
                if let Ok(re) = Regex::new(trimmed_kw) {
                    if re.is_match(msg_trimmed) {
                        return Some(trimmed_kw.to_string());
                    }
                }
            }
            _ => {
                // contains
                if msg_lower.contains(&trimmed_kw.to_lowercase()) {
                    return Some(trimmed_kw.to_string());
                }
            }
        }
    }
    None
}

/// 渲染自动回复模板中的常用占位变量
pub fn render_rule_reply(
    template: &str,
    buyer_name: &str,
    account_name: &str,
    product_title: Option<&str>,
) -> String {
    template
        .replace("{buyer_name}", buyer_name.trim())
        .replace("{account_name}", account_name.trim())
        .replace("{product_title}", product_title.unwrap_or("该商品").trim())
        .replace("{$分段符}", "\n")
}

/// 按真实闲管家优先级流水线匹配自动回复规则：
/// 1. 首次进线欢迎语 (`welcome`) — 仅在买家首条消息时触发
/// 2. 夜间值守时段规则 (`night_duty`) — 命中夜间值守时间窗口时触发
/// 3. 自定义关键词/正则规则 (`keyword` / `after_sale`) — 按 `priority ASC, id ASC` 匹配
pub fn match_auto_reply_rules(
    rules: &[AutoReplyRule],
    account_id: i64,
    buyer_message: &str,
    is_first_buyer_msg: bool,
    now_minutes: u32,
    night_duty_fallback_range: &str,
) -> Option<AutoRuleMatch> {
    let mut ordered: Vec<&AutoReplyRule> = rules.iter().filter(|r| r.enabled).collect();
    ordered.sort_by_key(|r| (r.priority, r.id));

    // 1. 首次进线欢迎语
    if is_first_buyer_msg {
        for rule in &ordered {
            if rule.rule_type != "welcome" {
                continue;
            }
            if !rule_applies_to_account(rule, account_id) {
                continue;
            }
            if !is_within_active_hours(&rule.active_hours, now_minutes) {
                continue;
            }
            if !rule.reply_content.trim().is_empty() {
                return Some(AutoRuleMatch {
                    rule_id: rule.id,
                    rule_type: rule.rule_type.clone(),
                    rule_name: rule.name.clone(),
                    reply: rule.reply_content.trim().to_string(),
                    matched_keyword: None,
                });
            }
        }
    }

    // 2. 夜间值守时段规则
    for rule in &ordered {
        if rule.rule_type != "night_duty" {
            continue;
        }
        if !rule_applies_to_account(rule, account_id) {
            continue;
        }
        let hours = if rule.active_hours.trim().is_empty() {
            night_duty_fallback_range
        } else {
            rule.active_hours.as_str()
        };
        if !hours.trim().is_empty() && !is_within_active_hours(hours, now_minutes) {
            continue;
        }
        if !rule.reply_content.trim().is_empty() {
            return Some(AutoRuleMatch {
                rule_id: rule.id,
                rule_type: rule.rule_type.clone(),
                rule_name: rule.name.clone(),
                reply: rule.reply_content.trim().to_string(),
                matched_keyword: None,
            });
        }
    }

    // 3. 自定义关键词 / 售后规则（支持 contains / exact / regex）
    for rule in &ordered {
        if !matches!(rule.rule_type.as_str(), "keyword" | "after_sale") {
            continue;
        }
        if !rule_applies_to_account(rule, account_id) {
            continue;
        }
        if !is_within_active_hours(&rule.active_hours, now_minutes) {
            continue;
        }
        if let Some(kw) = match_keywords(rule, buyer_message) {
            if !rule.reply_content.trim().is_empty() {
                return Some(AutoRuleMatch {
                    rule_id: rule.id,
                    rule_type: rule.rule_type.clone(),
                    rule_name: rule.name.clone(),
                    reply: rule.reply_content.trim().to_string(),
                    matched_keyword: Some(kw),
                });
            }
        }
    }

    None
}

impl AIConfig {
    /// 读取环境变量覆盖（仅当环境变量存在且非空时覆盖）
    pub fn apply_env_overrides(&self) -> AIConfig {
        let env_opt = |key: &str| -> Option<String> {
            env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let provider = env_opt("XIANYU_AI_PROVIDER");
        let base_url = env_opt("XIANYU_AI_BASE_URL");
        let api_key = env_opt("XIANYU_AI_API_KEY");
        let model = env_opt("XIANYU_AI_MODEL");

        self.with_overrides(
            provider.as_deref(),
            base_url.as_deref(),
            api_key.as_deref(),
            model.as_deref(),
        )
    }

    /// 按次请求或运行时动态覆写 provider / base_url / api_key / model（仅非空字符串生效）
    pub fn with_overrides(
        &self,
        provider: Option<&str>,
        base_url: Option<&str>,
        api_key: Option<&str>,
        model: Option<&str>,
    ) -> AIConfig {
        let mut cfg = self.clone();
        if let Some(v) = provider.map(str::trim).filter(|v| !v.is_empty()) {
            cfg.provider = v.to_string();
        }
        if let Some(v) = base_url.map(str::trim).filter(|v| !v.is_empty()) {
            cfg.base_url = v.to_string();
        }
        if let Some(v) = api_key.map(str::trim).filter(|v| !v.is_empty()) {
            cfg.api_key = v.to_string();
        }
        if let Some(v) = model.map(str::trim).filter(|v| !v.is_empty()) {
            cfg.model = v.to_string();
        }
        cfg
    }
}

fn normalize_char(c: char) -> char {
    match c {
        '\u{3000}' => ' ',
        '\u{FF01}'..='\u{FF5E}' => {
            char::from_u32((c as u32) - 0xFEE0)
                .unwrap_or(c)
                .to_ascii_lowercase()
        }
        _ => c.to_ascii_lowercase(),
    }
}

fn is_ignorable_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\n' | '\r' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'
    )
}

fn normalize_word(word: &str) -> Vec<char> {
    word.chars()
        .map(normalize_char)
        .filter(|c| !is_ignorable_separator(*c))
        .collect()
}

/// 闲鱼防封敏感词合规过滤器：
/// - 归一化大小写与全半角，并兼容零宽字符与中间空格干扰（如 `ＶＸ`、`微 信`）
/// - 纯 ASCII 敏感词启用字母边界检测，防止误伤网盘链接或英文单词子串
/// - 返回 `(过滤后文本, 是否命中过滤, 命中敏感词列表)`
pub fn apply_compliance_filter(text: &str, cfg: &ComplianceConfig) -> (String, bool, Vec<String>) {
    if !cfg.enabled || text.trim().is_empty() {
        return (text.to_string(), false, Vec::new());
    }

    // 合并内置词库与用户自定义词库，去重并按长度降序排列避免短词截断长词
    let mut seen_norm: HashSet<String> = HashSet::new();
    let mut terms: Vec<(String, Vec<char>, bool)> = Vec::new();
    for raw_word in cfg.builtin_words.iter().chain(cfg.custom_words.iter()) {
        let trimmed = raw_word.trim();
        if trimmed.is_empty() {
            continue;
        }
        let norm_chars = normalize_word(trimmed);
        if norm_chars.is_empty() {
            continue;
        }
        let norm_key: String = norm_chars.iter().collect();
        if seen_norm.insert(norm_key) {
            let pure_ascii_alnum = norm_chars.iter().all(|c| c.is_ascii_alphanumeric());
            terms.push((trimmed.to_string(), norm_chars, pure_ascii_alnum));
        }
    }
    terms.sort_by_key(|a| std::cmp::Reverse(a.1.len()));

    if terms.is_empty() {
        return (text.to_string(), false, Vec::new());
    }

    // 构造归一化字符序列与原字节位置映射（跳过空格与零宽干扰字符）
    let mut mapped: Vec<(usize, usize, char)> = Vec::with_capacity(text.len());
    for (byte_idx, ch) in text.char_indices() {
        let norm = normalize_char(ch);
        if is_ignorable_separator(norm) {
            continue;
        }
        mapped.push((byte_idx, byte_idx + ch.len_utf8(), norm));
    }

    if mapped.is_empty() {
        return (text.to_string(), false, Vec::new());
    }

    let mut matched_spans: Vec<(usize, usize)> = Vec::new();
    let mut hits: Vec<String> = Vec::new();
    let mut hit_set: HashSet<String> = HashSet::new();

    for (display_word, pat, pure_ascii_alnum) in &terms {
        let plen = pat.len();
        if plen == 0 || plen > mapped.len() {
            continue;
        }

        let mut i = 0;
        while i + plen <= mapped.len() {
            let mut ok = true;
            for j in 0..plen {
                if mapped[i + j].2 != pat[j] {
                    ok = false;
                    break;
                }
            }

            if ok && *pure_ascii_alnum {
                // 纯 ASCII 词（如 vx/wx/qq/pdd/zfb）要求前后在原文中不能紧贴 ASCII 字母，避免误伤 URL 或英文单词
                let start_byte = mapped[i].0;
                let end_byte = mapped[i + plen - 1].1;
                let prev_is_alpha = text[..start_byte]
                    .chars()
                    .next_back()
                    .map(|c| normalize_char(c).is_ascii_alphabetic())
                    .unwrap_or(false);
                let next_is_alpha = text[end_byte..]
                    .chars()
                    .next()
                    .map(|c| normalize_char(c).is_ascii_alphabetic())
                    .unwrap_or(false);
                if prev_is_alpha || next_is_alpha {
                    ok = false;
                }
            }

            if ok {
                let start_byte = mapped[i].0;
                let end_byte = mapped[i + plen - 1].1;
                matched_spans.push((start_byte, end_byte));
                if hit_set.insert(display_word.clone()) {
                    hits.push(display_word.clone());
                }
                i += plen;
            } else {
                i += 1;
            }
        }
    }

    if matched_spans.is_empty() {
        return (text.to_string(), false, Vec::new());
    }

    if cfg.mode.trim().eq_ignore_ascii_case("block") {
        return (
            "亲，为了保障双方交易安全，所有沟通与下单请直接在闲鱼平台内完成哦，有问题随时在这里问我~"
                .to_string(),
            true,
            hits,
        );
    }

    // 合并重叠/相邻区间并替换为 replacement
    matched_spans.sort_unstable_by_key(|&(s, e)| (s, e));
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(matched_spans.len());
    for (s, e) in matched_spans {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                if e > last.1 {
                    last.1 = e;
                }
                continue;
            }
        }
        merged.push((s, e));
    }

    let replacement = if cfg.replacement.trim().is_empty() {
        "***"
    } else {
        cfg.replacement.as_str()
    };

    let mut clean = String::with_capacity(text.len());
    let mut cursor = 0;
    for (s, e) in merged {
        if s > cursor {
            clean.push_str(&text[cursor..s]);
        }
        clean.push_str(replacement);
        cursor = e;
    }
    if cursor < text.len() {
        clean.push_str(&text[cursor..]);
    }

    (clean, true, hits)
}

pub struct AIEngine {
    http: reqwest::Client,
}

impl Default for AIEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize)]
struct OpenAIUsage {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
    #[serde(default)]
    total_tokens: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OpenAIChatResponse {
    choices: Vec<OpenAIChoice>,
    #[serde(default)]
    usage: Option<OpenAIUsage>,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAIChoice {
    message: OpenAIMessageContent,
}

#[derive(Debug, Deserialize)]
struct OpenAIMessageContent {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StructuredLLMReply {
    reply: String,
    #[serde(default = "default_intent")]
    intent: String,
    #[serde(default)]
    should_handoff: bool,
    #[serde(default)]
    should_deliver: bool,
}

fn default_intent() -> String {
    "inquiry".to_string()
}

impl AIEngine {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http }
    }

    /// 兼容原有调用签名（默认空备注、未自动发货、启用默认闲鱼防封敏感词过滤）
    pub async fn generate_reply(
        &self,
        config: &AIConfig,
        buyer_message: &str,
        history: &[Message],
        product: Option<&Product>,
        account_name: &str,
        skip_delay: bool,
    ) -> AIReplyResult {
        self.generate_reply_with_context(
            config,
            buyer_message,
            history,
            product,
            account_name,
            "",
            false,
            None,
            skip_delay,
        )
        .await
    }

    /// 完整上下文 AI 回复入口：
    /// - 传入店铺备注、历史去重、已自动发货状态（防重复发货）、自定义合规配置
    /// - 统计真实 `latency_ms` 与 Token 用量，并对所有输出强制执行闲鱼防封敏感词过滤
    #[allow(clippy::too_many_arguments)]
    pub async fn generate_reply_with_context(
        &self,
        config: &AIConfig,
        buyer_message: &str,
        history: &[Message],
        product: Option<&Product>,
        account_name: &str,
        account_remark: &str,
        already_delivered: bool,
        compliance: Option<&ComplianceConfig>,
        skip_delay: bool,
    ) -> AIReplyResult {
        if !skip_delay && config.min_delay_sec > 0.0 {
            let min_sec = config.min_delay_sec.max(0.0);
            let max_sec = config.max_delay_sec.max(min_sec);
            let delay_sec = {
                let mut rng = rand::thread_rng();
                if (max_sec - min_sec).abs() < f64::EPSILON {
                    min_sec
                } else {
                    rng.gen_range(min_sec..=max_sec)
                }
            };
            if delay_sec > 0.0 {
                tokio::time::sleep(Duration::from_secs_f64(delay_sec)).await;
            }
        }

        let started = Instant::now();
        let mut result = if Self::has_usable_api_key(&config.api_key) {
            match self
                .call_llm(
                    config,
                    buyer_message,
                    history,
                    product,
                    account_name,
                    account_remark,
                    already_delivered,
                )
                .await
            {
                Ok(res) => res,
                Err(err) => {
                    let mut fallback = Self::rule_fallback(
                        config,
                        buyer_message,
                        product,
                        account_name,
                        already_delivered,
                    );
                    fallback.error = Some(err);
                    fallback
                }
            }
        } else {
            Self::rule_fallback(
                config,
                buyer_message,
                product,
                account_name,
                already_delivered,
            )
        };

        result.latency_ms = started.elapsed().as_millis() as u64;

        // 强制资损护栏 1：若拍前仅咨询发货方式而非确认已拍/已付，绝不允许触发自动发货
        if result.should_deliver
            && Self::is_pre_sale_delivery_inquiry(buyer_message)
            && !Self::is_confirmed_delivery_request(buyer_message)
        {
            result.should_deliver = false;
            result.delivery_text = None;
            result.intent = "inquiry".to_string();
        }

        // 强制资损护栏 2：若该会话已完成自动发货，禁止重复触发自动发货
        if already_delivered && result.should_deliver {
            result.should_deliver = false;
            result.delivery_text = None;
            result.delivery_skipped_reason =
                Some("该会话已完成自动发货，已跳过重复发货".to_string());
            if result.reply.contains("已为您触发自动发货") {
                result.reply =
                    "亲，系统记录到刚才已经为您自动发过货啦，麻烦您往上翻看聊天记录里的发货卡片即可，如遇链接失效告诉我马上人工核实补发哦~"
                        .to_string();
            }
        }

        // 强制合规防封过滤（对 LLM 与规则引擎产出统一生效）
        let default_compliance;
        let effective_compliance = match compliance {
            Some(c) => c,
            None => {
                default_compliance = ComplianceConfig::default();
                &default_compliance
            }
        };
        let (clean_reply, filtered, hits) =
            apply_compliance_filter(&result.reply, effective_compliance);
        result.reply = clean_reply;
        result.compliance_filtered = filtered;
        result.sensitive_hits = hits;

        result
    }

    pub fn has_usable_api_key(api_key: &str) -> bool {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();
        let placeholders = [
            "sk-xxx",
            "sk-xxxx",
            "sk-...",
            "your-api-key",
            "your_api_key",
            "api_key_here",
            "placeholder",
            "changeme",
            "none",
            "null",
        ];
        !placeholders.contains(&lower.as_str())
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_llm(
        &self,
        config: &AIConfig,
        buyer_message: &str,
        history: &[Message],
        product: Option<&Product>,
        account_name: &str,
        account_remark: &str,
        already_delivered: bool,
    ) -> Result<AIReplyResult, String> {
        let base_url = config.base_url.trim().trim_end_matches('/');
        if base_url.is_empty() {
            return Err("AI base_url 为空，已降级为规则引擎".to_string());
        }
        let endpoint = format!("{}/chat/completions", base_url);
        let timeout_secs = config.timeout_secs.clamp(3, 120);

        let product_context = match product {
            Some(p) => format!(
                "当前关联商品：\n- 标题：{}\n- 标价：¥{:.2}\n- 最低底价（绝不低于此价）：¥{:.2}\n- 库存：{}\n- 说明：{}\n- 自动发货模板：{}",
                p.title,
                p.price,
                p.min_price,
                p.stock,
                if p.description.trim().is_empty() {
                    "暂无详细说明"
                } else {
                    p.description.trim()
                },
                if p.delivery_content.trim().is_empty() {
                    "未配置"
                } else {
                    "已配置自动发货内容"
                }
            ),
            None => "当前未关联具体商品，请基于闲鱼常见咨询礼貌沟通。".to_string(),
        };

        let remark_line = if account_remark.trim().is_empty() {
            String::new()
        } else {
            format!("\n店铺定位备注：{}", account_remark.trim())
        };

        let delivery_state_hint = if already_delivered {
            "当前会话自动发货状态：已完成过自动发货。严禁再次标记 should_deliver=true，请礼貌提示买家查看上方聊天记录中的发货内容。"
        } else {
            "当前会话自动发货状态：尚未自动发货。拍前咨询「怎么发货/多久发/自动发货吗」绝不设置 should_deliver=true；仅买家明确表示已拍下/已付款时才标记 should_deliver=true。"
        };

        let system_content = format!(
            "{}\n\n当前店铺账号：{}{}\n{}\n{}\n\n\
             你必须严格只返回一个 JSON 对象，不要包含额外文字，格式如下：\n\
             {{\"reply\":\"给买家的中文回复\",\"intent\":\"inquiry|bargain|delivery|handoff\",\"should_handoff\":false,\"should_deliver\":false}}",
            config.system_prompt,
            if account_name.trim().is_empty() {
                "闲鱼店铺"
            } else {
                account_name.trim()
            },
            remark_line,
            delivery_state_hint,
            product_context
        );

        let mut messages = vec![json!({
            "role": "system",
            "content": system_content
        })];

        // 修复 #21 严重 Bug：调用方若已先将当前买家消息落库再查 history，需剔除末尾重复的 buyer 记录
        let trimmed_buyer = buyer_message.trim();
        let mut effective_history = history;
        if let Some(last) = effective_history.last() {
            if last.sender_type == "buyer" && last.content.trim() == trimmed_buyer {
                effective_history = &effective_history[..effective_history.len() - 1];
            }
        }

        let recent_start = effective_history.len().saturating_sub(10);
        for msg in &effective_history[recent_start..] {
            let (role, content) = match msg.sender_type.as_str() {
                "buyer" => ("user", msg.content.clone()),
                "system" => ("assistant", format!("[系统自动发货记录] {}", msg.content)),
                _ => ("assistant", msg.content.clone()),
            };
            messages.push(json!({
                "role": role,
                "content": content
            }));
        }

        messages.push(json!({
            "role": "user",
            "content": trimmed_buyer
        }));

        let payload = json!({
            "model": config.model,
            "messages": messages,
            "temperature": 0.4
        });

        let max_attempts = 3_usize;
        let mut last_err = String::new();
        let mut parsed_opt: Option<OpenAIChatResponse> = None;

        for attempt in 0..max_attempts {
            let send_res = self
                .http
                .post(&endpoint)
                .timeout(Duration::from_secs(timeout_secs))
                .bearer_auth(config.api_key.trim())
                .json(&payload)
                .send()
                .await;

            match send_res {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        match response.json::<OpenAIChatResponse>().await {
                            Ok(parsed) => {
                                parsed_opt = Some(parsed);
                                break;
                            }
                            Err(e) => {
                                return Err(format!("解析大模型响应体失败：{}", e));
                            }
                        }
                    }

                    let code = status.as_u16();
                    let body = response.text().await.unwrap_or_default();
                    let snippet: String = body.chars().take(180).collect();
                    last_err = format!("大模型接口返回 HTTP {}：{}", code, snippet);

                    let retryable = matches!(code, 429 | 502 | 503 | 504);
                    if retryable && attempt + 1 < max_attempts {
                        let backoff_ms = 300_u64 * (1_u64 << attempt);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        continue;
                    }
                    return Err(last_err);
                }
                Err(e) => {
                    last_err = format!("请求大模型接口失败：{}", e);
                    let retryable = e.is_timeout() || e.is_connect() || e.is_request();
                    if retryable && attempt + 1 < max_attempts {
                        let backoff_ms = 300_u64 * (1_u64 << attempt);
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        continue;
                    }
                    return Err(last_err);
                }
            }
        }

        let parsed = parsed_opt.ok_or_else(|| {
            if last_err.is_empty() {
                "请求大模型接口失败".to_string()
            } else {
                last_err
            }
        })?;

        let raw_content = parsed
            .choices
            .first()
            .and_then(|c| c.message.content.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "大模型返回内容为空".to_string())?;

        let structured = Self::parse_structured_reply(raw_content)?;
        let mut should_deliver = structured.should_deliver;
        let mut delivery_skipped_reason = None;

        if already_delivered && should_deliver {
            should_deliver = false;
            delivery_skipped_reason = Some("该会话已完成自动发货，已跳过重复发货".to_string());
        }

        let delivery_text = if should_deliver && config.auto_deliver_enabled {
            product
                .map(|p| p.delivery_content.trim().to_string())
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        let (prompt_tokens, completion_tokens, total_tokens) = match parsed.usage {
            Some(u) => (
                u.prompt_tokens,
                u.completion_tokens,
                u.total_tokens.or_else(|| {
                    match (u.prompt_tokens, u.completion_tokens) {
                        (Some(p), Some(c)) => Some(p.saturating_add(c)),
                        _ => None,
                    }
                }),
            ),
            None => (None, None, None),
        };

        let model_used = parsed
            .model
            .filter(|m| !m.trim().is_empty())
            .or_else(|| Some(config.model.clone()));

        Ok(AIReplyResult {
            reply: structured.reply,
            intent: Self::normalize_intent(&structured.intent),
            should_handoff: structured.should_handoff,
            should_deliver,
            delivery_text,
            engine_mode: "llm".to_string(),
            error: None,
            latency_ms: 0,
            prompt_tokens,
            completion_tokens,
            total_tokens,
            model_used,
            compliance_filtered: false,
            sensitive_hits: Vec::new(),
            delivery_skipped_reason,
        })
    }

    fn strip_markdown_fences(raw: &str) -> &str {
        let trimmed = raw.trim();
        if let Some(after_open) = trimmed.strip_prefix("```") {
            let body = match after_open.find('\n') {
                Some(nl) => &after_open[nl + 1..],
                None => after_open,
            };
            if let Some(stripped) = body.trim_end().strip_suffix("```") {
                return stripped.trim();
            }
            return body.trim();
        }
        trimmed
    }

    fn parse_structured_reply(raw: &str) -> Result<StructuredLLMReply, String> {
        let cleaned = Self::strip_markdown_fences(raw);

        if let Ok(parsed) = serde_json::from_str::<StructuredLLMReply>(cleaned) {
            if !parsed.reply.trim().is_empty() {
                return Ok(parsed);
            }
        }

        if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
            if start < end {
                let slice = &cleaned[start..=end];
                if let Ok(parsed) = serde_json::from_str::<StructuredLLMReply>(slice) {
                    if !parsed.reply.trim().is_empty() {
                        return Ok(parsed);
                    }
                }
            }
        }

        // 容错纯文本回复（排除 HTML 错误页或纯括号碎片）
        let lower = cleaned.to_ascii_lowercase();
        let looks_like_html_or_broken_json = lower.contains("<!doctype")
            || lower.contains("<html")
            || (cleaned.starts_with('{') && cleaned.ends_with('}'));
        if !cleaned.is_empty() && !looks_like_html_or_broken_json {
            return Ok(StructuredLLMReply {
                reply: cleaned.to_string(),
                intent: "inquiry".to_string(),
                should_handoff: false,
                should_deliver: false,
            });
        }

        Err("大模型未返回合法 JSON 结构，已降级为规则引擎".to_string())
    }

    fn normalize_intent(intent: &str) -> String {
        match intent.trim().to_ascii_lowercase().as_str() {
            "handoff" | "complaint" | "refund" => "handoff".to_string(),
            "delivery" | "paid" | "order" => "delivery".to_string(),
            "bargain" | "price" | "negotiate" => "bargain".to_string(),
            _ => "inquiry".to_string(),
        }
    }

    /// 识别「拍前咨询发货方式」（绝不触发自动发货）
    fn is_pre_sale_delivery_inquiry(text: &str) -> bool {
        let pre_sale_keywords = [
            "怎么发货",
            "如何发货",
            "自动发货吗",
            "是自动发货",
            "支持自动发货",
            "支持发货吗",
            "多久发货",
            "多久发",
            "什么时候发货",
            "什么时候发",
            "拍下多久",
            "拍了多久",
            "拍下自动",
            "拍了就发",
            "拍下就发",
            "秒发吗",
            "能秒发吗",
            "发货方式",
            "发网盘吗",
            "发链接吗",
        ];
        Self::contains_any(text, &pre_sale_keywords)
    }

    /// 识别「买家明确已拍下/已付款/催发货」（可触发自动发货）
    fn is_confirmed_delivery_request(text: &str) -> bool {
        let confirmed_keywords = [
            "已拍下",
            "已经拍下",
            "拍下了",
            "刚拍了",
            "刚拍的",
            "刚刚拍",
            "拍好了",
            "已拍",
            "已付款",
            "已经付款",
            "付款了",
            "付完款",
            "已付",
            "付好了",
            "刚付",
            "付过了",
            "付完",
            "已下单",
            "下单了",
            "下完单",
            "请发货",
            "麻烦发货",
            "发一下货",
            "快发货",
            "发货了吗",
            "怎么还没发",
            "还没发货",
            "发我链接",
            "发链接吧",
            "发我网盘",
            "发网盘吧",
            "发我卡密",
            "发卡密吧",
        ];
        if Self::contains_any(text, &confirmed_keywords) {
            return true;
        }
        // "付款" 单独出现但不是拍前假设句（如"付款后多久发"）
        if text.contains("付款") && !text.contains("付款后") && !text.contains("多久") {
            return true;
        }
        false
    }

    fn rule_fallback(
        config: &AIConfig,
        buyer_message: &str,
        product: Option<&Product>,
        account_name: &str,
        already_delivered: bool,
    ) -> AIReplyResult {
        let text = buyer_message.trim();

        // 1. 投诉 / 退款 / 人工 / 纠纷 -> handoff
        let handoff_keywords = [
            "投诉",
            "举报",
            "退款",
            "退货",
            "纠纷",
            "人工",
            "转人工",
            "骗子",
            "假货",
            "差评",
            "小二",
            "维权",
            "客服介入",
            "找老板",
        ];
        if Self::contains_any(text, &handoff_keywords) {
            let shop_tag = if account_name.trim().is_empty() {
                "这边"
            } else {
                account_name.trim()
            };
            return AIReplyResult {
                reply: format!(
                    "亲实在抱歉给您带来不好的体验，{}已第一时间为您标记转人工客服优先跟进处理，请稍等片刻马上给您满意答复。",
                    shop_tag
                ),
                intent: "handoff".to_string(),
                should_handoff: true,
                should_deliver: false,
                delivery_text: None,
                engine_mode: "rule_fallback".to_string(),
                error: None,
                latency_ms: 0,
                prompt_tokens: None,
                completion_tokens: None,
                total_tokens: None,
                model_used: None,
                compliance_filtered: false,
                sensitive_hits: Vec::new(),
                delivery_skipped_reason: None,
            };
        }

        // 2. 明确已拍下 / 已付款 / 催发货 -> delivery（严格区分拍前咨询，且支持防重复发货）
        if Self::is_confirmed_delivery_request(text) {
            if already_delivered {
                return AIReplyResult {
                    reply: "亲，系统显示刚才已经为您自动发过货啦，麻烦您往上翻看一下聊天记录里的发货卡片哦；如果链接异常请随时告诉我，人工客服立刻帮您核实补发~".to_string(),
                    intent: "delivery".to_string(),
                    should_handoff: false,
                    should_deliver: false,
                    delivery_text: None,
                    engine_mode: "rule_fallback".to_string(),
                    error: None,
                    latency_ms: 0,
                    prompt_tokens: None,
                    completion_tokens: None,
                    total_tokens: None,
                    model_used: None,
                    compliance_filtered: false,
                    sensitive_hits: Vec::new(),
                    delivery_skipped_reason: Some("该会话已完成自动发货，已跳过重复发货".to_string()),
                };
            }

            let delivery_text = if config.auto_deliver_enabled {
                product
                    .map(|p| p.delivery_content.trim().to_string())
                    .filter(|s| !s.is_empty())
            } else {
                None
            };

            let reply = if delivery_text.is_some() {
                "收到亲的订单啦，已为您触发自动发货，请查收下方的发货内容，有问题随时喊我~"
                    .to_string()
            } else {
                "收到亲已拍下的消息啦，我这边立刻为您核对订单并安排发货，请稍等一下哦~".to_string()
            };

            return AIReplyResult {
                reply,
                intent: "delivery".to_string(),
                should_handoff: false,
                should_deliver: true,
                delivery_text,
                engine_mode: "rule_fallback".to_string(),
                error: None,
                latency_ms: 0,
                prompt_tokens: None,
                completion_tokens: None,
                total_tokens: None,
                model_used: None,
                compliance_filtered: false,
                sensitive_hits: Vec::new(),
                delivery_skipped_reason: None,
            };
        }

        // 2.5 拍前咨询发货方式（「怎么发货/多久发/自动发货吗/支持发货吗」）-> inquiry，绝不发货
        if Self::is_pre_sale_delivery_inquiry(text) {
            let has_auto = config.auto_deliver_enabled
                && product
                    .map(|p| !p.delivery_content.trim().is_empty())
                    .unwrap_or(false);
            let reply = if has_auto {
                "亲，支持自动发货哦！您在闲鱼直接拍下付款后，系统会立刻在聊天窗口自动发送对应内容，放心拍就好~"
                    .to_string()
            } else {
                "亲，您在闲鱼直接拍下付款后，客服看到订单会第一时间在闲鱼聊天窗口安排发货哦~"
                    .to_string()
            };
            return AIReplyResult {
                reply,
                intent: "inquiry".to_string(),
                should_handoff: false,
                should_deliver: false,
                delivery_text: None,
                engine_mode: "rule_fallback".to_string(),
                error: None,
                latency_ms: 0,
                prompt_tokens: None,
                completion_tokens: None,
                total_tokens: None,
                model_used: None,
                compliance_filtered: false,
                sensitive_hits: Vec::new(),
                delivery_skipped_reason: None,
            };
        }

        // 3. 砍价 / 便宜 / 底价 / 刀 / 抹零 / 多少钱 -> bargain
        let bargain_keywords = [
            "砍价",
            "便宜",
            "最低",
            "底价",
            "刀",
            "抹零",
            "多少钱",
            "少点",
            "能少",
            "优惠",
            "降价",
            "能出吗",
            "卖吗",
            "卖不卖",
            "行吗",
            "包邮",
            "改价",
        ];
        let has_bargain_kw = Self::contains_any(text, &bargain_keywords);
        let extracted_offer =
            Self::extract_offer_price(text, product.map(|p| p.price), has_bargain_kw);
        if has_bargain_kw || extracted_offer.is_some() {
            let reply = match (product, extracted_offer) {
                (Some(p), Some(offer)) => {
                    let floor = if p.min_price > 0.0 {
                        p.min_price
                    } else {
                        p.price
                    };
                    if offer + 1e-6 >= floor {
                        format!(
                            "看亲很有诚意，「{}」按 ¥{} 给您出！直接拍下我给您改价，拍完马上安排~",
                            p.title,
                            Self::fmt_price(offer)
                        )
                    } else {
                        format!(
                            "亲不好意思呀，¥{} 确实太低出不了呢。「{}」原价 ¥{}，诚心要最低只能给到 ¥{} 底价，已经没有利润空间啦，合适的话直接拍就行~",
                            Self::fmt_price(offer),
                            p.title,
                            Self::fmt_price(p.price),
                            Self::fmt_price(floor)
                        )
                    }
                }
                (Some(p), None) => {
                    let floor = if p.min_price > 0.0 {
                        p.min_price
                    } else {
                        p.price
                    };
                    if (p.price - floor).abs() < 0.01 {
                        format!(
                            "亲，「{}」标价 ¥{} 已经是一口最低价啦，品质靠谱放心拍，拍下立刻安排~",
                            p.title,
                            Self::fmt_price(p.price)
                        )
                    } else {
                        format!(
                            "亲，「{}」原价 ¥{}，诚心想要的话给您个痛快价，最低 ¥{} 可以出，确定要我帮您改价哦~",
                            p.title,
                            Self::fmt_price(p.price),
                            Self::fmt_price(floor)
                        )
                    }
                }
                (None, Some(offer)) => format!(
                    "亲您报的 ¥{} 这边看到啦，方便点一下具体宝贝链接发我吗？我马上按底价给您确认~",
                    Self::fmt_price(offer)
                ),
                (None, None) => {
                    "亲咱家宝贝标价都很实在啦，诚心要可以小刀一点，您看中哪款发我看看呀~"
                        .to_string()
                }
            };

            return AIReplyResult {
                reply,
                intent: "bargain".to_string(),
                should_handoff: false,
                should_deliver: false,
                delivery_text: None,
                engine_mode: "rule_fallback".to_string(),
                error: None,
                latency_ms: 0,
                prompt_tokens: None,
                completion_tokens: None,
                total_tokens: None,
                model_used: None,
                compliance_filtered: false,
                sensitive_hits: Vec::new(),
                delivery_skipped_reason: None,
            };
        }

        // 4. 常规咨询 -> inquiry
        let reply = match product {
            Some(p) => {
                let stock_tip = if p.stock > 0 {
                    format!("目前有货（库存 {} 件）", p.stock)
                } else {
                    "当前库存紧张，拍前可先确认".to_string()
                };
                let desc_part = if p.description.trim().is_empty() {
                    String::new()
                } else {
                    format!("商品说明：{}。", p.description.trim())
                };
                format!(
                    "亲在的！「{}」目前标价 ¥{}，{}。{}喜欢的话直接拍下即可，有问题随时问我~",
                    p.title,
                    Self::fmt_price(p.price),
                    stock_tip,
                    desc_part
                )
            }
            None => {
                "亲在的！欢迎光临，宝贝都在架可拍，请问您对哪款商品感兴趣或者想了解什么细节呢？"
                    .to_string()
            }
        };

        AIReplyResult {
            reply,
            intent: "inquiry".to_string(),
            should_handoff: false,
            should_deliver: false,
            delivery_text: None,
            engine_mode: "rule_fallback".to_string(),
            error: None,
            latency_ms: 0,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: None,
            model_used: None,
            compliance_filtered: false,
            sensitive_hits: Vec::new(),
            delivery_skipped_reason: None,
        }
    }

    fn contains_any(text: &str, keywords: &[&str]) -> bool {
        keywords.iter().any(|kw| text.contains(kw))
    }

    fn fmt_price(price: f64) -> String {
        if (price.fract()).abs() < 1e-6 {
            format!("{:.0}", price)
        } else {
            format!("{:.2}", price)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    }

    /// 提取买家消息中的数字报价，支持：
    /// - 直接报价："18能出吗"、"25.5块卖吗"、"最低20行吗"、"¥18"、"20元"
    /// - 减价表达："便宜5块"、"少10元"、"刀5块"（当已知原价时换算为 price - delta）
    /// - 过滤型号/规格数字（如 M3、Win11、iPhone15、256G、v2、16GB、4K）及无议价/货币语境的普通数字
    fn extract_offer_price(
        text: &str,
        list_price: Option<f64>,
        has_bargain_context: bool,
    ) -> Option<f64> {
        let trimmed_all = text.trim();
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut idx = 0;

        while idx < chars.len() {
            if chars[idx].1.is_ascii_digit() {
                let start_byte = chars[idx].0;
                let mut end_idx = idx;
                let mut has_dot = false;

                while end_idx < chars.len() {
                    let ch = chars[end_idx].1;
                    if ch.is_ascii_digit() {
                        end_idx += 1;
                    } else if ch == '.'
                        && !has_dot
                        && end_idx + 1 < chars.len()
                        && chars[end_idx + 1].1.is_ascii_digit()
                    {
                        has_dot = true;
                        end_idx += 1;
                    } else {
                        break;
                    }
                }

                let end_byte = if end_idx < chars.len() {
                    chars[end_idx].0
                } else {
                    text.len()
                };

                let num_str = &text[start_byte..end_byte];
                let prefix = &text[..start_byte];
                let suffix = &text[end_byte..];

                let prev_char = prefix.chars().next_back();
                if matches!(prev_char, Some(c) if c.is_ascii_alphabetic() || c == '.' || c == '_' || c == '-')
                {
                    idx = end_idx;
                    continue;
                }

                let non_price_suffixes = [
                    "小时", "分钟", "秒", "天", "月", "年", "号", "件", "个", "张", "次", "代",
                    "版", "位", "核", "寸", "岁", "级", "楼", "步", "gb", "GB", "tb", "TB", "mb",
                    "MB", "hz", "Hz", "HZ", "g", "G", "k", "K", "p", "P", "d", "D", "w", "W",
                ];
                if non_price_suffixes.iter().any(|s| suffix.starts_with(s)) {
                    idx = end_idx;
                    continue;
                }

                if let Some(next_ch) = suffix.chars().next() {
                    if next_ch.is_ascii_alphabetic() && next_ch != 'r' && next_ch != 'R' {
                        idx = end_idx;
                        continue;
                    }
                }

                let has_currency_prefix = matches!(prev_char, Some('¥' | '￥' | '$'));
                let has_currency_suffix = ["元", "块", "米", "毛", "r", "R"]
                    .iter()
                    .any(|s| suffix.starts_with(s));
                let is_pure_number = trimmed_all == num_str;

                if !has_bargain_context
                    && !has_currency_prefix
                    && !has_currency_suffix
                    && !is_pure_number
                {
                    idx = end_idx;
                    continue;
                }

                if let Ok(val) = num_str.parse::<f64>() {
                    if val > 0.0 && val < 1_000_000.0 {
                        let discount_prefixes = ["便宜", "少", "减", "降", "优惠", "刀", "砍"];
                        let is_discount_delta = discount_prefixes
                            .iter()
                            .any(|kw| prefix.ends_with(kw))
                            && !prefix.ends_with("最少")
                            && !prefix.ends_with("多少");

                        if is_discount_delta {
                            if let Some(orig) = list_price {
                                if orig > val {
                                    return Some((orig - val).max(0.0));
                                }
                            }
                        }
                        return Some(val);
                    }
                }
                idx = end_idx;
            } else {
                idx += 1;
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_product() -> Product {
        Product {
            id: 1,
            account_id: 1,
            title: "Rust 实战全套教程".to_string(),
            price: 39.9,
            min_price: 25.0,
            stock: 99,
            description: "支持 Mac/Windows".to_string(),
            delivery_content: "网盘链接：https://example.com 提取码：8888".to_string(),
            status: "active".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            polish_count: 0,
            last_polished_at: None,
            auto_polish: true,
            xianyu_coin_discount: 0,
            external_item_id: None,
            pic_url: None,
            source: "manual".to_string(),
        }
    }

    #[tokio::test]
    async fn test_model_numbers_not_misclassified_as_bargain() {
        let engine = AIEngine::new();
        let cfg = AIConfig::default();
        let product = sample_product();

        for msg in [
            "你好，这个教程还有货吗？Mac M3能用吗",
            "Win11系统可以装吗",
            "iPhone15 256G能看吗",
            "支持v2版本吗，大概3小时能看完吗",
        ] {
            let res = engine
                .generate_reply(&cfg, msg, &[], Some(&product), "闲鱼1号", true)
                .await;
            assert_eq!(res.intent, "inquiry", "误判消息: {}", msg);
        }
    }

    #[tokio::test]
    async fn test_pre_sale_delivery_inquiry_never_delivers_and_anti_duplicate() {
        let engine = AIEngine::new();
        let cfg = AIConfig::default();
        let product = sample_product();

        for msg in [
            "怎么发货",
            "多久发货啊",
            "自动发货吗",
            "支持发货吗？拍下多久发",
        ] {
            let res = engine
                .generate_reply_with_context(
                    &cfg,
                    msg,
                    &[],
                    Some(&product),
                    "闲鱼1号",
                    "虚拟资料",
                    false,
                    None,
                    true,
                )
                .await;
            assert_eq!(res.intent, "inquiry", "拍前咨询不应判为发货: {}", msg);
            assert!(!res.should_deliver, "拍前咨询绝不能触发发货: {}", msg);
            assert!(res.delivery_text.is_none());
        }

        // 首次已拍下 -> 触发自动发货
        let first = engine
            .generate_reply_with_context(
                &cfg,
                "已拍下付款了，请发货",
                &[],
                Some(&product),
                "闲鱼1号",
                "虚拟资料",
                false,
                None,
                true,
            )
            .await;
        assert_eq!(first.intent, "delivery");
        assert!(first.should_deliver);
        assert!(first.delivery_text.is_some());
        assert!(first.delivery_skipped_reason.is_none());

        // 二次催发（already_delivered=true）-> 跳过重复发货
        let second = engine
            .generate_reply_with_context(
                &cfg,
                "发货了吗谢谢",
                &[],
                Some(&product),
                "闲鱼1号",
                "虚拟资料",
                true,
                None,
                true,
            )
            .await;
        assert_eq!(second.intent, "delivery");
        assert!(!second.should_deliver);
        assert!(second.delivery_text.is_none());
        assert!(second.delivery_skipped_reason.is_some());
    }

    #[test]
    fn test_compliance_filter_fullwidth_and_custom_words() {
        let mut cfg = ComplianceConfig::default();
        cfg.custom_words.push("外挂刷单".to_string());

        let (clean, filtered, hits) =
            apply_compliance_filter("亲可以加我ＶＸ或者微 信，也可支付宝转账哦，外挂刷单", &cfg);
        assert!(filtered);
        assert!(!clean.contains("ＶＸ"));
        assert!(!clean.contains("微 信"));
        assert!(!clean.contains("支付宝"));
        assert!(!clean.contains("转账"));
        assert!(!clean.contains("外挂刷单"));
        assert!(hits.len() >= 4);

        // 正常闲鱼回复与网盘链接不应误伤
        let (ok_text, ok_filtered, ok_hits) = apply_compliance_filter(
            "亲直接闲鱼拍下即可，网盘链接：https://pan.baidu.com/s/1testvx23 提取码8888",
            &cfg,
        );
        assert!(!ok_filtered);
        assert!(ok_hits.is_empty());
        assert!(ok_text.contains("https://pan.baidu.com"));

        // block 模式
        cfg.mode = "block".to_string();
        let (blocked, is_blocked, _) = apply_compliance_filter("加我QQ123456聊", &cfg);
        assert!(is_blocked);
        assert!(blocked.contains("闲鱼平台内"));
    }

    #[test]
    fn test_parse_structured_reply_fences_and_plaintext() {
        let fenced = "```json\n{\"reply\":\"亲在的\",\"intent\":\"inquiry\",\"should_handoff\":false,\"should_deliver\":false}\n```";
        let p = AIEngine::parse_structured_reply(fenced).expect("parse fenced json");
        assert_eq!(p.reply, "亲在的");

        let plain = "亲您好，这款目前有货，拍下立刻安排~";
        let p2 = AIEngine::parse_structured_reply(plain).expect("fallback plaintext");
        assert_eq!(p2.reply, plain);
        assert!(!p2.should_deliver);
    }

    #[tokio::test]
    async fn test_bargain_and_overrides() {
        let engine = AIEngine::new();
        let cfg = AIConfig::default().with_overrides(
            Some("qwen"),
            Some("https://dashscope.aliyuncs.com/compatible-mode/v1"),
            None,
            Some("qwen-plus"),
        );
        assert_eq!(cfg.provider, "qwen");
        assert_eq!(cfg.model, "qwen-plus");

        let product = sample_product();
        let accept = engine
            .generate_reply(&cfg, "28能出吗", &[], Some(&product), "闲鱼1号", true)
            .await;
        assert_eq!(accept.intent, "bargain");
        assert!(accept.reply.contains("28"));

        let reject = engine
            .generate_reply(&cfg, "15块卖吗", &[], Some(&product), "闲鱼1号", true)
            .await;
        assert_eq!(reject.intent, "bargain");
        assert!(reject.reply.contains("25"));
    }

    #[test]
    fn test_auto_reply_rules_pipeline_priority_and_regex() {
        assert!(validate_active_hours("").is_ok());
        assert!(validate_active_hours("23:00-08:00").is_ok());
        assert!(validate_active_hours("00:00-23:59").is_ok());
        assert!(validate_active_hours("25:00-08:00").is_err());
        assert!(validate_active_hours("invalid").is_err());

        // 跨午夜时段判断
        assert!(is_within_active_hours("23:00-08:00", 23 * 60 + 30));
        assert!(is_within_active_hours("23:00-08:00", 2 * 60));
        assert!(!is_within_active_hours("23:00-08:00", 14 * 60));

        let rules = vec![
            AutoReplyRule {
                id: 1,
                rule_type: "welcome".to_string(),
                name: "欢迎语".to_string(),
                match_mode: "contains".to_string(),
                keywords: vec![],
                reply_content: "欢迎 {buyer_name} 光临 {account_name}".to_string(),
                account_scope: vec![3],
                active_hours: "00:00-23:59".to_string(),
                enabled: true,
                priority: 10,
                created_at: String::new(),
            },
            AutoReplyRule {
                id: 2,
                rule_type: "night_duty".to_string(),
                name: "夜间值守".to_string(),
                match_mode: "contains".to_string(),
                keywords: vec![],
                reply_content: "夜间自动值守中".to_string(),
                account_scope: vec![],
                active_hours: "23:00-08:00".to_string(),
                enabled: true,
                priority: 20,
                created_at: String::new(),
            },
            AutoReplyRule {
                id: 3,
                rule_type: "keyword".to_string(),
                name: "正则查单".to_string(),
                match_mode: "regex".to_string(),
                keywords: vec![r"订单号\d{4,}".to_string()],
                reply_content: "已收到您的订单编号，马上核实".to_string(),
                account_scope: vec![],
                active_hours: String::new(),
                enabled: true,
                priority: 30,
                created_at: String::new(),
            },
            AutoReplyRule {
                id: 4,
                rule_type: "keyword".to_string(),
                name: "精确暗号".to_string(),
                match_mode: "exact".to_string(),
                keywords: vec!["暗号666".to_string()],
                reply_content: "老客暗号已生效".to_string(),
                account_scope: vec![],
                active_hours: String::new(),
                enabled: true,
                priority: 15,
                created_at: String::new(),
            },
        ];

        // 账号3 首次进线优先命中欢迎语（即便夜间）
        let m1 = match_auto_reply_rules(&rules, 3, "暗号666", true, 23 * 60 + 15, "23:00-08:00")
            .expect("welcome should match");
        assert_eq!(m1.rule_type, "welcome");
        let rendered = render_rule_reply(&m1.reply, "小明", "闲鱼3号", None);
        assert_eq!(rendered, "欢迎 小明 光临 闲鱼3号");

        // 账号1 不在欢迎语作用域，夜间命中夜间值守
        let m2 = match_auto_reply_rules(&rules, 1, "你好", true, 2 * 60, "23:00-08:00")
            .expect("night_duty should match");
        assert_eq!(m2.rule_type, "night_duty");

        // 白天命中正则关键词
        let m3 = match_auto_reply_rules(&rules, 1, "查一下订单号123456", false, 12 * 60, "23:00-08:00")
            .expect("regex keyword should match");
        assert_eq!(m3.rule_type, "keyword");
        assert_eq!(m3.rule_id, 3);

        // 精确匹配
        let m4 = match_auto_reply_rules(&rules, 1, "暗号666", false, 12 * 60, "23:00-08:00")
            .expect("exact keyword should match");
        assert_eq!(m4.rule_id, 4);
        assert!(match_auto_reply_rules(&rules, 1, "暗号666啊", false, 12 * 60, "23:00-08:00").is_none());
    }
}
