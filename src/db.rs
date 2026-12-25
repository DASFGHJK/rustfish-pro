use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use rand::Rng;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;

use crate::models::{
    AIConfig, AccountRow, AnalyticsReport, AuditLogRow, AutoReplyRule, BackupPayload,
    BatchPriceReq, BatchPriceResult, BuyerProfile, ClientSettings, ComplianceConfig, Conversation,
    ConversationFilter, CreateAccountReq, CreateAutoReplyRuleReq, CreateOrderReq, CreateProductReq,
    CreateQuickReplyReq, MarketingConfig, MarketingStats, Message, Order, OrderFilter,
    OrderStatusBreakdown, PolishBatchResult, PolishLog, Product, QuickReply, QuickReplyRankItem,
    ServiceKeyInfo, ShopAnalytics, SyncedRealConversation, SyncedRealProduct, UpdateAccountReq,
    UpdateAutoReplyRuleReq, UpdateConversationReq, UpdateOrderReq, UpdateProductReq,
    UpdateQuickReplyReq, UpsertBuyerProfileReq,
};

#[derive(Debug, Clone)]
pub struct DbStats {
    pub total_accounts: usize,
    pub ai_enabled_accounts: usize,
    pub total_conversations: usize,
    pub unread_messages: i64,
    pub total_messages: i64,
    pub ai_replies: i64,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;
            ",
        )?;

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        db.seed_if_empty()?;
        Ok(db)
    }

    fn lock_conn(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn with_conn<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>,
    {
        let conn = self.lock_conn();
        f(&conn).map_err(|e| format!("database error: {e}"))
    }

    fn now_iso() -> String {
        Utc::now().to_rfc3339()
    }

    fn round_money(value: f64) -> f64 {
        (value * 100.0).round() / 100.0
    }

    fn polish_cooldown_remaining_mins(
        last_polished_at: Option<&str>,
        interval_hours: u32,
        now: DateTime<Utc>,
    ) -> Option<i64> {
        let raw = last_polished_at?.trim();
        if raw.is_empty() || interval_hours == 0 {
            return None;
        }
        let parsed = DateTime::parse_from_rfc3339(raw)
            .ok()?
            .with_timezone(&Utc);
        let elapsed_secs = now.signed_duration_since(parsed).num_seconds();
        let required_secs = i64::from(interval_hours) * 3600;
        if elapsed_secs < required_secs {
            let remaining_secs = (required_secs - elapsed_secs.max(0)).max(1);
            Some((remaining_secs + 59) / 60)
        } else {
            None
        }
    }

    fn today_prefix() -> String {
        Utc::now().format("%Y-%m-%d").to_string()
    }

    fn generate_order_no() -> String {
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let suffix: u32 = rand::thread_rng().gen_range(1000..=9999);
        format!("XY{ts}{suffix}")
    }

    fn existing_columns(conn: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
        let sql = format!("PRAGMA table_info({table})");
        let mut stmt = conn.prepare(&sql)?;
        let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
        cols.collect::<rusqlite::Result<HashSet<String>>>()
    }

    fn parse_string_vec(raw: &str) -> Vec<String> {
        serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
    }

    fn parse_i64_vec(raw: &str) -> Vec<i64> {
        serde_json::from_str::<Vec<i64>>(raw).unwrap_or_default()
    }

    fn init_schema(&self) -> rusqlite::Result<()> {
        let conn = self.lock_conn();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS accounts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                remark TEXT NOT NULL DEFAULT '',
                proxy_url TEXT NOT NULL DEFAULT '',
                cookie TEXT NOT NULL DEFAULT '',
                ai_enabled INTEGER NOT NULL DEFAULT 1,
                auto_deliver INTEGER NOT NULL DEFAULT 1,
                slot_index INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                goofish_nick TEXT,
                goofish_uid TEXT
            );

            CREATE TABLE IF NOT EXISTS products (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                price REAL NOT NULL DEFAULT 0.0,
                min_price REAL NOT NULL DEFAULT 0.0,
                stock INTEGER NOT NULL DEFAULT 99,
                description TEXT NOT NULL DEFAULT '',
                delivery_content TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL,
                polish_count INTEGER NOT NULL DEFAULT 0,
                last_polished_at TEXT,
                auto_polish INTEGER NOT NULL DEFAULT 1,
                xianyu_coin_discount INTEGER NOT NULL DEFAULT 0,
                external_item_id TEXT,
                pic_url TEXT,
                source TEXT NOT NULL DEFAULT 'manual',
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS polish_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                product_title TEXT NOT NULL,
                trigger_mode TEXT NOT NULL DEFAULT 'manual',
                status TEXT NOT NULL DEFAULT 'success',
                message TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS conversations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                product_id INTEGER,
                buyer_name TEXT NOT NULL,
                ai_enabled INTEGER NOT NULL DEFAULT 1,
                status TEXT NOT NULL DEFAULT 'open',
                unread_count INTEGER NOT NULL DEFAULT 0,
                last_message TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_starred INTEGER NOT NULL DEFAULT 0,
                needs_reply INTEGER NOT NULL DEFAULT 0,
                assigned_agent TEXT NOT NULL DEFAULT '',
                external_session_id TEXT,
                source TEXT NOT NULL DEFAULT 'demo',
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id INTEGER NOT NULL,
                sender_type TEXT NOT NULL,
                msg_type TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                intent TEXT NOT NULL DEFAULT '',
                engine_mode TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                latency_ms INTEGER,
                total_tokens INTEGER,
                meta_json TEXT,
                is_recalled INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS orders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                order_no TEXT NOT NULL UNIQUE,
                account_id INTEGER NOT NULL,
                conversation_id INTEGER,
                product_id INTEGER,
                buyer_name TEXT NOT NULL,
                product_title TEXT NOT NULL,
                original_price REAL NOT NULL DEFAULT 0.0,
                final_price REAL NOT NULL DEFAULT 0.0,
                status TEXT NOT NULL DEFAULT 'pending_payment',
                express_company TEXT NOT NULL DEFAULT '',
                tracking_no TEXT NOT NULL DEFAULT '',
                remark TEXT NOT NULL DEFAULT '',
                reminded_pay INTEGER NOT NULL DEFAULT 0,
                evaluated INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(conversation_id) REFERENCES conversations(id) ON DELETE SET NULL,
                FOREIGN KEY(product_id) REFERENCES products(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS quick_replies (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                group_name TEXT NOT NULL DEFAULT '常用咨询',
                title TEXT NOT NULL,
                content TEXT NOT NULL,
                shortcut TEXT NOT NULL DEFAULT '',
                sort_order INTEGER NOT NULL DEFAULT 0,
                use_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS auto_reply_rules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                rule_type TEXT NOT NULL DEFAULT 'keyword',
                name TEXT NOT NULL,
                match_mode TEXT NOT NULL DEFAULT 'contains',
                keywords_json TEXT NOT NULL DEFAULT '[]',
                reply_content TEXT NOT NULL,
                account_scope_json TEXT NOT NULL DEFAULT '[]',
                active_hours TEXT NOT NULL DEFAULT '',
                enabled INTEGER NOT NULL DEFAULT 1,
                priority INTEGER NOT NULL DEFAULT 100,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS buyer_profiles (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id INTEGER NOT NULL,
                buyer_name TEXT NOT NULL,
                tags_json TEXT NOT NULL DEFAULT '[]',
                notes TEXT NOT NULL DEFAULT '',
                is_blacklisted INTEGER NOT NULL DEFAULT 0,
                order_count INTEGER NOT NULL DEFAULT 0,
                total_spent REAL NOT NULL DEFAULT 0.0,
                updated_at TEXT NOT NULL,
                UNIQUE(account_id, buyer_name),
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS audit_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                category TEXT NOT NULL,
                level TEXT NOT NULL DEFAULT 'info',
                account_id INTEGER,
                message TEXT NOT NULL,
                detail_json TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            ",
        )?;

        // 兼容迁移：旧库 accounts 表若缺少真实闲鱼身份列则自动补齐
        let acc_cols = Self::existing_columns(&conn, "accounts")?;
        if !acc_cols.contains("goofish_nick") {
            conn.execute("ALTER TABLE accounts ADD COLUMN goofish_nick TEXT", [])?;
        }
        if !acc_cols.contains("goofish_uid") {
            conn.execute("ALTER TABLE accounts ADD COLUMN goofish_uid TEXT", [])?;
        }

        // 兼容迁移：旧库 products 表若缺少擦亮/营销/真实同步扩展列则自动补齐
        let prod_cols = Self::existing_columns(&conn, "products")?;
        if !prod_cols.contains("polish_count") {
            conn.execute(
                "ALTER TABLE products ADD COLUMN polish_count INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !prod_cols.contains("last_polished_at") {
            conn.execute("ALTER TABLE products ADD COLUMN last_polished_at TEXT", [])?;
        }
        if !prod_cols.contains("auto_polish") {
            conn.execute(
                "ALTER TABLE products ADD COLUMN auto_polish INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        if !prod_cols.contains("xianyu_coin_discount") {
            conn.execute(
                "ALTER TABLE products ADD COLUMN xianyu_coin_discount INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !prod_cols.contains("external_item_id") {
            conn.execute("ALTER TABLE products ADD COLUMN external_item_id TEXT", [])?;
        }
        if !prod_cols.contains("pic_url") {
            conn.execute("ALTER TABLE products ADD COLUMN pic_url TEXT", [])?;
        }
        if !prod_cols.contains("source") {
            conn.execute(
                "ALTER TABLE products ADD COLUMN source TEXT NOT NULL DEFAULT 'manual'",
                [],
            )?;
            // 识别旧库中的预置演示商品并标记为 demo
            let _ = conn.execute(
                "UPDATE products SET source = 'demo'
                 WHERE external_item_id IS NULL AND title IN (
                    'Mac效率神器+AI自动化实战教程合集（拍下秒发）',
                    '闲鱼多号运营SOP+选品爆款模板资料包',
                    'macOS 生产力工作流插件大礼包（Raycast/Alfred/快捷指令）',
                    '99新 Keychron K3 Pro 矮轴机械键盘（茶轴/Mac双模/箱说全）'
                 )",
                [],
            );
        }

        // 兼容迁移：旧库 conversations 表若缺少扩展列则自动补齐
        let conv_cols = Self::existing_columns(&conn, "conversations")?;
        if !conv_cols.contains("is_pinned") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !conv_cols.contains("is_starred") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN is_starred INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !conv_cols.contains("needs_reply") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN needs_reply INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !conv_cols.contains("assigned_agent") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN assigned_agent TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        if !conv_cols.contains("external_session_id") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN external_session_id TEXT",
                [],
            )?;
        }
        if !conv_cols.contains("source") {
            conn.execute(
                "ALTER TABLE conversations ADD COLUMN source TEXT NOT NULL DEFAULT 'demo'",
                [],
            )?;
        }

        // 兼容迁移：旧库 messages 表若缺少扩展列则自动补齐
        let msg_cols = Self::existing_columns(&conn, "messages")?;
        if !msg_cols.contains("latency_ms") {
            conn.execute("ALTER TABLE messages ADD COLUMN latency_ms INTEGER", [])?;
        }
        if !msg_cols.contains("total_tokens") {
            conn.execute("ALTER TABLE messages ADD COLUMN total_tokens INTEGER", [])?;
        }
        if !msg_cols.contains("meta_json") {
            conn.execute("ALTER TABLE messages ADD COLUMN meta_json TEXT", [])?;
        }
        if !msg_cols.contains("msg_type") {
            conn.execute(
                "ALTER TABLE messages ADD COLUMN msg_type TEXT NOT NULL DEFAULT 'text'",
                [],
            )?;
        }
        if !msg_cols.contains("is_recalled") {
            conn.execute(
                "ALTER TABLE messages ADD COLUMN is_recalled INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }

        conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_products_account_id ON products(account_id);
            CREATE INDEX IF NOT EXISTS idx_products_acc_ext_id ON products(account_id, external_item_id);
            CREATE INDEX IF NOT EXISTS idx_products_source ON products(source);
            CREATE INDEX IF NOT EXISTS idx_conversations_account_id ON conversations(account_id);
            CREATE INDEX IF NOT EXISTS idx_conversations_acc_buyer ON conversations(account_id, buyer_name);
            CREATE INDEX IF NOT EXISTS idx_conversations_acc_ext_sid ON conversations(account_id, external_session_id);
            CREATE INDEX IF NOT EXISTS idx_conversations_source ON conversations(source);
            CREATE INDEX IF NOT EXISTS idx_conversations_updated ON conversations(updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_conversations_pinned_updated ON conversations(is_pinned DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_conversations_needs_reply ON conversations(needs_reply);
            CREATE INDEX IF NOT EXISTS idx_messages_conversation_id ON messages(conversation_id);
            CREATE INDEX IF NOT EXISTS idx_messages_conv_intent ON messages(conversation_id, intent);
            CREATE INDEX IF NOT EXISTS idx_messages_created ON messages(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_orders_account_id ON orders(account_id);
            CREATE INDEX IF NOT EXISTS idx_orders_conversation_id ON orders(conversation_id);
            CREATE INDEX IF NOT EXISTS idx_orders_status ON orders(status);
            CREATE INDEX IF NOT EXISTS idx_orders_buyer ON orders(account_id, buyer_name);
            CREATE INDEX IF NOT EXISTS idx_quick_replies_group ON quick_replies(group_name, sort_order ASC);
            CREATE INDEX IF NOT EXISTS idx_auto_reply_rules_type_prio ON auto_reply_rules(rule_type, priority ASC);
            CREATE INDEX IF NOT EXISTS idx_buyer_profiles_acc_buyer ON buyer_profiles(account_id, buyer_name);
            CREATE INDEX IF NOT EXISTS idx_buyer_profiles_blacklist ON buyer_profiles(is_blacklisted);
            CREATE INDEX IF NOT EXISTS idx_audit_logs_created ON audit_logs(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_polish_logs_created ON polish_logs(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_polish_logs_product ON polish_logs(product_id);
            CREATE INDEX IF NOT EXISTS idx_polish_logs_account ON polish_logs(account_id);
            ",
        )?;

        Ok(())
    }

    fn seed_if_empty(&self) -> rusqlite::Result<()> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM accounts", [], |row| row.get(0))?;
        let now = Self::now_iso();

        if count == 0 {
            let demo_accounts = [
                ("闲鱼1号-主力接单", "主力数码/虚拟资源号，全天 AI 托管自动发货", 1),
                ("闲鱼2号-虚拟资料", "网盘教程与电子书专区，支持拍下秒发", 2),
                ("闲鱼3号-软件工具", "Mac 效率工具与插件咨询号", 3),
                ("闲鱼4号-闲置数码", "二手配件与外设出清号，支持议价底线控制", 4),
                ("闲鱼5号-备用测品", "新品测流与活动备用号", 5),
            ];

            let mut inserted_ids = Vec::with_capacity(demo_accounts.len());
            for (name, remark, slot_index) in demo_accounts {
                tx.execute(
                    "INSERT INTO accounts (name, remark, proxy_url, cookie, ai_enabled, auto_deliver, slot_index, created_at, updated_at)
                     VALUES (?1, ?2, '', '', 1, 1, ?3, ?4, ?4)",
                    params![name, remark, slot_index, now],
                )?;
                inserted_ids.push(tx.last_insert_rowid());
            }

            let acc1_id = inserted_ids[0];
            let acc2_id = inserted_ids[1];
            let acc3_id = inserted_ids[2];
            let acc4_id = inserted_ids[3];

            // 预置 4 个逼真商品（保持商品 1、2 与既有核心参数 100% 一致，并明确标记 source='demo'）
            tx.execute(
                "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, 'demo')",
                params![
                    acc1_id,
                    "Mac效率神器+AI自动化实战教程合集（拍下秒发）",
                    29.9_f64,
                    22.0_f64,
                    999_i32,
                    "包含完整视频教程、配置文件与常见问题手册，支持 Mac Apple Silicon 与 Intel，拍下系统自动发送网盘链接，永久有效。",
                    "感谢拍下！您的资源已自动发货：\n网盘链接：https://pan.baidu.com/s/1demoMacAi2026\n提取码：8866\n如遇链接失效请直接回复，客服第一时间补发。",
                    now
                ],
            )?;
            let prod1_id = tx.last_insert_rowid();

            tx.execute(
                "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, 'demo')",
                params![
                    acc2_id,
                    "闲鱼多号运营SOP+选品爆款模板资料包",
                    39.0_f64,
                    28.0_f64,
                    500_i32,
                    "涵盖5账号矩阵防关联配置清单、高转化话术库、自动发货SOP与日常运营表格，拍下自动发网盘。",
                    "已为您自动发货，请查收：\n网盘链接：https://pan.baidu.com/s/1demoXianyuSop\n提取码：6699\n解压密码：xianyu2026，祝您爆单！",
                    now
                ],
            )?;
            let prod2_id = tx.last_insert_rowid();

            tx.execute(
                "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, 'demo')",
                params![
                    acc3_id,
                    "macOS 生产力工作流插件大礼包（Raycast/Alfred/快捷指令）",
                    19.9_f64,
                    15.0_f64,
                    300_i32,
                    "精选 40+ 效率工作流脚本、中文配置文档与一键导入包，支持 macOS 13~15，拍下秒发。",
                    "感谢下单！工作流插件包已自动发放：\n网盘链接：https://pan.baidu.com/s/1demoMacFlow\n提取码：2026\n内附图文安装步骤。",
                    now
                ],
            )?;
            let prod3_id = tx.last_insert_rowid();

            tx.execute(
                "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, 'demo')",
                params![
                    acc4_id,
                    "99新 Keychron K3 Pro 矮轴机械键盘（茶轴/Mac双模/箱说全）",
                    368.0_f64,
                    320.0_f64,
                    3_i32,
                    "自用仅拆封试打一周，Mac 键帽原装齐全，蓝牙 5.1 + 有线双模，顺丰包邮，支持闲鱼验货宝。",
                    "顺丰包邮发货，寄出后第一时间同步运单号给您。",
                    now
                ],
            )?;
            let prod4_id = tx.last_insert_rowid();

            // 预置 3 个演示会话与真实感聊天记录（明确标记 source='demo'）
            tx.execute(
                "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent, source)
                 VALUES (?1, ?2, ?3, 1, 'open', 1, ?4, ?5, 1, 1, 1, '值班客服A', 'demo')",
                params![
                    acc1_id,
                    prod1_id,
                    "数码控阿杰",
                    "亲，我已经拍下待付款了，能给改个 26 元吗？",
                    now
                ],
            )?;
            let conv1_id = tx.last_insert_rowid();

            tx.execute(
                "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, is_recalled)
                 VALUES (?1, 'buyer', 'text', '你好，Mac M3 芯片能用这个教程和工具吗？', 'buyer_input', '', ?2, 0)",
                params![conv1_id, now],
            )?;
            tx.execute(
                "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, is_recalled)
                 VALUES (?1, 'ai', 'text', '完全支持的亲！Apple Silicon (M1/M2/M3/M4) 和 Intel 都配好了全套安装包与步骤视频，拍下秒发哦~', 'inquiry', 'rule_fallback', ?2, 32, 0)",
                params![conv1_id, now],
            )?;
            tx.execute(
                "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, is_recalled)
                 VALUES (?1, 'buyer', 'text', '亲，我已经拍下待付款了，能给改个 26 元吗？', 'buyer_input', '', ?2, 0)",
                params![conv1_id, now],
            )?;

            tx.execute(
                "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent, source)
                 VALUES (?1, ?2, ?3, 1, 'open', 0, ?4, ?5, 0, 1, 0, '值班客服A', 'demo')",
                params![
                    acc4_id,
                    prod4_id,
                    "极客老周",
                    "已拍下付款啦，麻烦今天发顺丰哦！",
                    now
                ],
            )?;
            let conv2_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, is_recalled)
                 VALUES (?1, 'buyer', 'text', '已拍下付款啦，麻烦今天发顺丰哦！', 'buyer_input', '', ?2, 0)",
                params![conv2_id, now],
            )?;

            tx.execute(
                "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent, source)
                 VALUES (?1, ?2, ?3, 0, 'handoff', 1, ?4, ?5, 0, 0, 1, '售后专员B', 'demo')",
                params![
                    acc2_id,
                    prod2_id,
                    "运营小陈",
                    "网盘解压时提示密码错误，我先申请了退款麻烦帮我核实下",
                    now
                ],
            )?;
            let conv3_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, is_recalled)
                 VALUES (?1, 'buyer', 'text', '网盘解压时提示密码错误，我先申请了退款麻烦帮我核实下', 'buyer_input', '', ?2, 0)",
                params![conv3_id, now],
            )?;

            // 预置 4 条演示订单（覆盖 pending_payment / pending_shipment / shipped / refunding）
            let demo_orders = [
                (
                    "XY202612250001",
                    acc1_id,
                    Some(conv1_id),
                    Some(prod1_id),
                    "数码控阿杰",
                    "Mac效率神器+AI自动化实战教程合集（拍下秒发）",
                    29.9_f64,
                    29.9_f64,
                    "pending_payment",
                    "",
                    "",
                    "买家意向改价至 26 元",
                    0_i64,
                    0_i64,
                ),
                (
                    "XY202612250002",
                    acc4_id,
                    Some(conv2_id),
                    Some(prod4_id),
                    "极客老周",
                    "99新 Keychron K3 Pro 矮轴机械键盘（茶轴/Mac双模/箱说全）",
                    368.0_f64,
                    350.0_f64,
                    "pending_shipment",
                    "",
                    "",
                    "备注发顺丰，随箱附 Mac 替换键帽",
                    0_i64,
                    0_i64,
                ),
                (
                    "XY202612250003",
                    acc3_id,
                    None,
                    Some(prod3_id),
                    "设计师林琳",
                    "macOS 生产力工作流插件大礼包（Raycast/Alfred/快捷指令）",
                    19.9_f64,
                    19.9_f64,
                    "shipped",
                    "虚拟自动发货",
                    "AUTO-20261225-03",
                    "已自动发出网盘链接与安装文档",
                    0_i64,
                    0_i64,
                ),
                (
                    "XY202612250004",
                    acc2_id,
                    Some(conv3_id),
                    Some(prod2_id),
                    "运营小陈",
                    "闲鱼多号运营SOP+选品爆款模板资料包",
                    39.0_f64,
                    35.0_f64,
                    "refunding",
                    "虚拟自动发货",
                    "AUTO-20261225-04",
                    "买家反馈解压密码问题，待人工核实处理",
                    0_i64,
                    0_i64,
                ),
            ];

            for (
                order_no,
                account_id,
                conversation_id,
                product_id,
                buyer_name,
                product_title,
                original_price,
                final_price,
                status,
                express_company,
                tracking_no,
                remark,
                reminded_pay,
                evaluated,
            ) in demo_orders
            {
                tx.execute(
                    "INSERT INTO orders (order_no, account_id, conversation_id, product_id, buyer_name, product_title, original_price, final_price, status, express_company, tracking_no, remark, reminded_pay, evaluated, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
                    params![
                        order_no,
                        account_id,
                        conversation_id,
                        product_id,
                        buyer_name,
                        product_title,
                        original_price,
                        final_price,
                        status,
                        express_company,
                        tracking_no,
                        remark,
                        reminded_pay,
                        evaluated,
                        now
                    ],
                )?;
            }

            // 预置 4 条示例买家档案
            let demo_buyers = [
                (
                    acc1_id,
                    "数码控阿杰",
                    r#"["高意向","老客复购"]"#,
                    "M3 MacBook 用户，沟通爽快，可给 26 元老客价",
                    0_i64,
                    1_i64,
                    29.9_f64,
                ),
                (
                    acc4_id,
                    "极客老周",
                    r#"["爽快付款","数码发烧友"]"#,
                    "优先发顺丰标快，包装注意防震",
                    0_i64,
                    1_i64,
                    350.0_f64,
                ),
                (
                    acc2_id,
                    "运营小陈",
                    r#"["售后跟进"]"#,
                    "反映解压密码异常，优先人工协助解决",
                    0_i64,
                    1_i64,
                    35.0_f64,
                ),
                (
                    acc3_id,
                    "恶意薅羊毛测试号",
                    r#"["同行骚扰","风控拉黑"]"#,
                    "多次诱导站外交易并恶意差评威胁，已拉黑拦截",
                    1_i64,
                    0_i64,
                    0.0_f64,
                ),
            ];
            for (account_id, buyer_name, tags_json, notes, is_blacklisted, order_count, total_spent)
                in demo_buyers
            {
                tx.execute(
                    "INSERT INTO buyer_profiles (account_id, buyer_name, tags_json, notes, is_blacklisted, order_count, total_spent, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        account_id,
                        buyer_name,
                        tags_json,
                        notes,
                        is_blacklisted,
                        order_count,
                        total_spent,
                        now
                    ],
                )?;
            }
        }

        // 预置 3 组常用闲鱼快捷话术（若表为空）
        let qr_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM quick_replies", [], |row| row.get(0))?;
        if qr_count == 0 {
            let demo_quick_replies = [
                (
                    "售前接待",
                    "在售可拍秒发",
                    "亲在的哦~ 宝贝都有货，直接拍下付款后系统自动秒发网盘链接和详细教程，有问题随时找我！",
                    "/1",
                    10,
                    18_i64,
                ),
                (
                    "售前接待",
                    "礼貌拒大刀",
                    "亲不好意思哈，咱们标价已经很实在啦，诚心要的话可以给您小刀一点，拍下我马上给您改价~",
                    "/2",
                    20,
                    14_i64,
                ),
                (
                    "售前接待",
                    "平台安全交易",
                    "亲，为了保障双方权益，咱们全程都在闲鱼平台内沟通和下单哦，直接点击立即购买即可~",
                    "/3",
                    30,
                    9_i64,
                ),
                (
                    "订单发货",
                    "已发货提醒",
                    "亲已经为您安排发货啦！请留意聊天记录里的网盘/运单信息，收到后有任何问题随时联系我~",
                    "/fh",
                    40,
                    25_i64,
                ),
                (
                    "订单发货",
                    "待付款催付",
                    "亲您好，看到您刚才拍下了宝贝还未付款，现在付款马上为您优先安排发货哦，库存紧张先付先得~",
                    "/cf",
                    50,
                    11_i64,
                ),
                (
                    "订单发货",
                    "顺丰包邮说明",
                    "实物配件默认顺丰包邮寄出，当天 18:00 前付款当天发出，发前会拍打包视频给您确认！",
                    "/sf",
                    60,
                    7_i64,
                ),
                (
                    "售后评价",
                    "链接失效补发",
                    "亲别急哈，马上帮您核实并补发最新有效链接，耽误您时间真不好意思，请稍等 1 分钟~",
                    "/bf",
                    70,
                    6_i64,
                ),
                (
                    "售后评价",
                    "礼貌求好评小红花",
                    "亲感谢惠顾！如果资料/宝贝用着满意，麻烦点个确认收货并送一朵小红花好评鼓励下哦，下次复购给您优惠~",
                    "/hp",
                    80,
                    16_i64,
                ),
                (
                    "售后评价",
                    "售后转人工安抚",
                    "亲非常理解您的心情，我已经第一时间转交人工售后专员为您一对一处理，请放心一定帮您妥善解决！",
                    "/rg",
                    90,
                    4_i64,
                ),
            ];
            for (group_name, title, content, shortcut, sort_order, use_count) in demo_quick_replies
            {
                tx.execute(
                    "INSERT INTO quick_replies (group_name, title, content, shortcut, sort_order, use_count, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        group_name, title, content, shortcut, sort_order, use_count, now
                    ],
                )?;
            }
        }

        // 预置默认自动回复规则（欢迎语 + 关键词 + 夜间值守 + 拍后提醒）
        // 注意：为避免干扰 1 号主力测试店的 AI 议价/咨询/自动发货回归链路，
        // 欢迎语默认作用域指向 3/4 号店铺，夜间值守默认待一键开启，关键词使用专属精确词组。
        let rule_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM auto_reply_rules", [], |row| row.get(0))?;
        if rule_count == 0 {
            let demo_rules = [
                (
                    "welcome",
                    "首次进线自动欢迎语",
                    "contains",
                    "[]",
                    "您好亲！欢迎光临小店，宝贝在线均在售，有任何规格/发货问题直接留言，客服马上为您解答~",
                    "[3,4]",
                    "00:00-23:59",
                    1_i64,
                    10_i32,
                ),
                (
                    "keyword",
                    "包邮与快递时效咨询",
                    "contains",
                    r#"["包邮","发什么快递","快递费","运费"]"#,
                    "亲，虚拟教程拍下自动秒发无需运费；实物闲置数码均顺丰包邮，当天 18:00 前付款当天发出哦！",
                    "[]",
                    "00:00-23:59",
                    1_i64,
                    20_i32,
                ),
                (
                    "keyword",
                    "开票与质保说明",
                    "contains",
                    r#"["发票","开票","保修","质保"]"#,
                    "亲，闲鱼个人出清与虚拟教程均不支持开具增值税发票哦，虚拟资料提供永久链接补发与答疑支持~",
                    "[]",
                    "00:00-23:59",
                    1_i64,
                    30_i32,
                ),
                (
                    "night_duty",
                    "夜间值守自动接待（23:00-08:00）",
                    "contains",
                    "[]",
                    "亲您好，现在是夜间值守时段，虚拟商品直接拍下依然 24 小时自动秒发！如需人工改价或售后，明早 8:30 上线第一时间为您处理~",
                    "[]",
                    "23:00-08:00",
                    0_i64,
                    40_i32,
                ),
            ];
            for (
                rule_type,
                name,
                match_mode,
                keywords_json,
                reply_content,
                account_scope_json,
                active_hours,
                enabled,
                priority,
            ) in demo_rules
            {
                tx.execute(
                    "INSERT INTO auto_reply_rules (rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        rule_type,
                        name,
                        match_mode,
                        keywords_json,
                        reply_content,
                        account_scope_json,
                        active_hours,
                        enabled,
                        priority,
                        now
                    ],
                )?;
            }
        }

        let has_ai_config: i64 = tx.query_row(
            "SELECT COUNT(*) FROM settings WHERE key = 'ai_config'",
            [],
            |row| row.get(0),
        )?;
        if has_ai_config == 0 {
            let default_cfg = AIConfig::default();
            let json = serde_json::to_string(&default_cfg).unwrap_or_else(|_| "{}".to_string());
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('ai_config', ?1, ?2)",
                params![json, now],
            )?;
        }

        let has_compliance_config: i64 = tx.query_row(
            "SELECT COUNT(*) FROM settings WHERE key = 'compliance_config'",
            [],
            |row| row.get(0),
        )?;
        if has_compliance_config == 0 {
            let default_comp = ComplianceConfig::default();
            let json = serde_json::to_string(&default_comp).unwrap_or_else(|_| "{}".to_string());
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('compliance_config', ?1, ?2)",
                params![json, now],
            )?;
        }

        let has_client_settings: i64 = tx.query_row(
            "SELECT COUNT(*) FROM settings WHERE key = 'client_settings'",
            [],
            |row| row.get(0),
        )?;
        if has_client_settings == 0 {
            let default_cs = ClientSettings::default();
            let json = serde_json::to_string(&default_cs).unwrap_or_else(|_| "{}".to_string());
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('client_settings', ?1, ?2)",
                params![json, now],
            )?;
        }

        let has_marketing_config: i64 = tx.query_row(
            "SELECT COUNT(*) FROM settings WHERE key = 'marketing_config'",
            [],
            |row| row.get(0),
        )?;
        if has_marketing_config == 0 {
            let default_mc = MarketingConfig::default();
            let json = serde_json::to_string(&default_mc).unwrap_or_else(|_| "{}".to_string());
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('marketing_config', ?1, ?2)",
                params![json, now],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    // ==================== Row Mappers ====================

    fn row_to_account(row: &Row<'_>) -> rusqlite::Result<AccountRow> {
        Ok(AccountRow {
            id: row.get(0)?,
            name: row.get(1)?,
            remark: row.get(2)?,
            proxy_url: row.get(3)?,
            cookie: row.get(4)?,
            ai_enabled: row.get::<_, i64>(5)? != 0,
            auto_deliver: row.get::<_, i64>(6)? != 0,
            slot_index: row.get(7)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
            goofish_nick: row.get(10)?,
            goofish_uid: row.get(11)?,
            bridge_connected: false,
        })
    }

    fn row_to_product(row: &Row<'_>) -> rusqlite::Result<Product> {
        Ok(Product {
            id: row.get(0)?,
            account_id: row.get(1)?,
            title: row.get(2)?,
            price: row.get(3)?,
            min_price: row.get(4)?,
            stock: row.get(5)?,
            description: row.get(6)?,
            delivery_content: row.get(7)?,
            status: row.get(8)?,
            created_at: row.get(9)?,
            polish_count: row.get(10)?,
            last_polished_at: row.get(11)?,
            auto_polish: row.get::<_, i64>(12)? != 0,
            xianyu_coin_discount: row.get(13)?,
            external_item_id: row.get(14)?,
            pic_url: row.get(15)?,
            source: row.get(16)?,
        })
    }

    fn row_to_polish_log(row: &Row<'_>) -> rusqlite::Result<PolishLog> {
        Ok(PolishLog {
            id: row.get(0)?,
            account_id: row.get(1)?,
            account_name: row.get(2)?,
            product_id: row.get(3)?,
            product_title: row.get(4)?,
            trigger_mode: row.get(5)?,
            status: row.get(6)?,
            message: row.get(7)?,
            created_at: row.get(8)?,
        })
    }

    fn row_to_conversation(row: &Row<'_>) -> rusqlite::Result<Conversation> {
        let tags_raw: String = row.get(15)?;
        Ok(Conversation {
            id: row.get(0)?,
            account_id: row.get(1)?,
            account_name: row.get(2)?,
            product_id: row.get(3)?,
            product_title: row.get(4)?,
            buyer_name: row.get(5)?,
            ai_enabled: row.get::<_, i64>(6)? != 0,
            status: row.get(7)?,
            unread_count: row.get(8)?,
            last_message: row.get(9)?,
            updated_at: row.get(10)?,
            is_pinned: row.get::<_, i64>(11)? != 0,
            is_starred: row.get::<_, i64>(12)? != 0,
            needs_reply: row.get::<_, i64>(13)? != 0,
            assigned_agent: row.get(14)?,
            buyer_tags: Self::parse_string_vec(&tags_raw),
            buyer_notes: row.get(16)?,
            is_blacklisted: row.get::<_, i64>(17)? != 0,
            external_session_id: row.get(18)?,
            source: row.get(19)?,
        })
    }

    fn row_to_message(row: &Row<'_>) -> rusqlite::Result<Message> {
        let latency_ms = row
            .get::<_, Option<i64>>(8)?
            .and_then(|v| u64::try_from(v).ok());
        let total_tokens = row
            .get::<_, Option<i64>>(9)?
            .and_then(|v| u64::try_from(v).ok());
        let meta_json: Option<String> = row.get(10)?;
        Ok(Message {
            id: row.get(0)?,
            conversation_id: row.get(1)?,
            sender_type: row.get(2)?,
            msg_type: row.get(3)?,
            content: row.get(4)?,
            intent: row.get(5)?,
            engine_mode: row.get(6)?,
            created_at: row.get(7)?,
            latency_ms,
            total_tokens,
            meta_json,
            is_recalled: row.get::<_, i64>(11)? != 0,
        })
    }

    fn row_to_order(row: &Row<'_>) -> rusqlite::Result<Order> {
        Ok(Order {
            id: row.get(0)?,
            order_no: row.get(1)?,
            account_id: row.get(2)?,
            account_name: row.get(3)?,
            conversation_id: row.get(4)?,
            product_id: row.get(5)?,
            buyer_name: row.get(6)?,
            product_title: row.get(7)?,
            original_price: row.get(8)?,
            final_price: row.get(9)?,
            status: row.get(10)?,
            express_company: row.get(11)?,
            tracking_no: row.get(12)?,
            remark: row.get(13)?,
            reminded_pay: row.get::<_, i64>(14)? != 0,
            evaluated: row.get::<_, i64>(15)? != 0,
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
        })
    }

    fn row_to_quick_reply(row: &Row<'_>) -> rusqlite::Result<QuickReply> {
        Ok(QuickReply {
            id: row.get(0)?,
            group_name: row.get(1)?,
            title: row.get(2)?,
            content: row.get(3)?,
            shortcut: row.get(4)?,
            sort_order: row.get(5)?,
            use_count: row.get(6)?,
            created_at: row.get(7)?,
        })
    }

    fn row_to_auto_reply_rule(row: &Row<'_>) -> rusqlite::Result<AutoReplyRule> {
        let keywords_raw: String = row.get(4)?;
        let scope_raw: String = row.get(6)?;
        Ok(AutoReplyRule {
            id: row.get(0)?,
            rule_type: row.get(1)?,
            name: row.get(2)?,
            match_mode: row.get(3)?,
            keywords: Self::parse_string_vec(&keywords_raw),
            reply_content: row.get(5)?,
            account_scope: Self::parse_i64_vec(&scope_raw),
            active_hours: row.get(7)?,
            enabled: row.get::<_, i64>(8)? != 0,
            priority: row.get(9)?,
            created_at: row.get(10)?,
        })
    }

    fn row_to_buyer_profile(row: &Row<'_>) -> rusqlite::Result<BuyerProfile> {
        let tags_raw: String = row.get(4)?;
        Ok(BuyerProfile {
            id: row.get(0)?,
            account_id: row.get(1)?,
            account_name: row.get(2)?,
            buyer_name: row.get(3)?,
            tags: Self::parse_string_vec(&tags_raw),
            notes: row.get(5)?,
            is_blacklisted: row.get::<_, i64>(6)? != 0,
            order_count: row.get(7)?,
            total_spent: row.get(8)?,
            updated_at: row.get(9)?,
        })
    }

    fn row_to_audit_log(row: &Row<'_>) -> rusqlite::Result<AuditLogRow> {
        Ok(AuditLogRow {
            id: row.get(0)?,
            category: row.get(1)?,
            level: row.get(2)?,
            account_id: row.get(3)?,
            message: row.get(4)?,
            detail_json: row.get(5)?,
            created_at: row.get(6)?,
        })
    }

    // ==================== Accounts ====================

    const ACCOUNT_SELECT_COLS: &'static str =
        "id, name, remark, proxy_url, cookie, ai_enabled, auto_deliver, slot_index, created_at, updated_at, goofish_nick, goofish_uid";

    pub fn list_accounts(&self) -> rusqlite::Result<Vec<AccountRow>> {
        let conn = self.lock_conn();
        let sql = format!(
            "SELECT {} FROM accounts ORDER BY slot_index ASC, id ASC",
            Self::ACCOUNT_SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], Self::row_to_account)?;
        rows.collect()
    }

    pub fn get_account(&self, id: i64) -> rusqlite::Result<Option<AccountRow>> {
        let conn = self.lock_conn();
        let sql = format!(
            "SELECT {} FROM accounts WHERE id = ?1",
            Self::ACCOUNT_SELECT_COLS
        );
        conn.query_row(&sql, params![id], Self::row_to_account)
            .optional()
    }

    pub fn create_account(&self, req: &CreateAccountReq) -> rusqlite::Result<AccountRow> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let next_slot: i32 = match req.slot_index {
            Some(s) if s > 0 => s,
            _ => {
                let max_slot: i32 = conn.query_row(
                    "SELECT COALESCE(MAX(slot_index), 0) FROM accounts",
                    [],
                    |row| row.get(0),
                )?;
                (max_slot + 1).min(50)
            }
        };

        let remark = req.remark.clone().unwrap_or_default();
        let proxy_url = req.proxy_url.clone().unwrap_or_default();
        let cookie = req.cookie.clone().unwrap_or_default();
        let ai_enabled = if req.ai_enabled.unwrap_or(true) { 1 } else { 0 };
        let auto_deliver = if req.auto_deliver.unwrap_or(true) {
            1
        } else {
            0
        };

        conn.execute(
            "INSERT INTO accounts (name, remark, proxy_url, cookie, ai_enabled, auto_deliver, slot_index, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                req.name.trim(),
                remark.trim(),
                proxy_url.trim(),
                cookie.trim(),
                ai_enabled,
                auto_deliver,
                next_slot,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        let sql = format!(
            "SELECT {} FROM accounts WHERE id = ?1",
            Self::ACCOUNT_SELECT_COLS
        );
        conn.query_row(&sql, params![id], Self::row_to_account)
    }

    pub fn update_account(
        &self,
        id: i64,
        req: &UpdateAccountReq,
    ) -> rusqlite::Result<Option<AccountRow>> {
        let conn = self.lock_conn();
        let select_sql = format!(
            "SELECT {} FROM accounts WHERE id = ?1",
            Self::ACCOUNT_SELECT_COLS
        );
        let existing = conn
            .query_row(&select_sql, params![id], Self::row_to_account)
            .optional()?;

        let Some(curr) = existing else {
            return Ok(None);
        };

        let name = req
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.name);
        let remark = req
            .remark
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.remark);
        let proxy_url = req
            .proxy_url
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.proxy_url);
        let cookie = req
            .cookie
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.cookie);
        let ai_enabled = req.ai_enabled.unwrap_or(curr.ai_enabled);
        let auto_deliver = req.auto_deliver.unwrap_or(curr.auto_deliver);
        let slot_index = req.slot_index.unwrap_or(curr.slot_index);
        let now = Self::now_iso();

        conn.execute(
            "UPDATE accounts
             SET name = ?1, remark = ?2, proxy_url = ?3, cookie = ?4, ai_enabled = ?5, auto_deliver = ?6, slot_index = ?7, updated_at = ?8
             WHERE id = ?9",
            params![
                name,
                remark,
                proxy_url,
                cookie,
                if ai_enabled { 1 } else { 0 },
                if auto_deliver { 1 } else { 0 },
                slot_index,
                now,
                id
            ],
        )?;

        conn.query_row(&select_sql, params![id], Self::row_to_account)
            .optional()
    }

    pub fn update_account_goofish_identity(
        &self,
        account_id: i64,
        nick: Option<&str>,
        uid: Option<&str>,
    ) -> rusqlite::Result<AccountRow> {
        let conn = self.lock_conn();
        let select_sql = format!(
            "SELECT {} FROM accounts WHERE id = ?1",
            Self::ACCOUNT_SELECT_COLS
        );
        let curr = conn.query_row(&select_sql, params![account_id], Self::row_to_account)?;

        let next_nick = nick
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(curr.goofish_nick);
        let next_uid = uid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(curr.goofish_uid);
        let now = Self::now_iso();

        conn.execute(
            "UPDATE accounts SET goofish_nick = ?1, goofish_uid = ?2, updated_at = ?3 WHERE id = ?4",
            params![next_nick, next_uid, now, account_id],
        )?;

        conn.query_row(&select_sql, params![account_id], Self::row_to_account)
    }

    pub fn delete_account(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let affected = conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // ==================== Products ====================

    const PRODUCT_SELECT_COLS: &'static str =
        "id, account_id, title, price, min_price, stock, description, delivery_content, status, created_at, polish_count, last_polished_at, auto_polish, xianyu_coin_discount, external_item_id, pic_url, source";

    pub fn list_products(&self, account_id: Option<i64>) -> rusqlite::Result<Vec<Product>> {
        let conn = self.lock_conn();
        if let Some(aid) = account_id {
            let sql = format!(
                "SELECT {} FROM products WHERE account_id = ?1 ORDER BY id DESC",
                Self::PRODUCT_SELECT_COLS
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![aid], Self::row_to_product)?;
            rows.collect()
        } else {
            let sql = format!(
                "SELECT {} FROM products ORDER BY id DESC",
                Self::PRODUCT_SELECT_COLS
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], Self::row_to_product)?;
            rows.collect()
        }
    }

    pub fn get_product(&self, id: i64) -> rusqlite::Result<Option<Product>> {
        let conn = self.lock_conn();
        let sql = format!(
            "SELECT {} FROM products WHERE id = ?1",
            Self::PRODUCT_SELECT_COLS
        );
        conn.query_row(&sql, params![id], Self::row_to_product)
            .optional()
    }

    pub fn create_product(&self, req: &CreateProductReq) -> rusqlite::Result<Product> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let min_price = req.min_price.unwrap_or(req.price);
        let stock = req.stock.unwrap_or(99);
        let description = req.description.clone().unwrap_or_default();
        let delivery_content = req.delivery_content.clone().unwrap_or_default();
        let status = req
            .status
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "active".to_string());
        let auto_polish = req.auto_polish.unwrap_or(true);
        let xianyu_coin_discount = req.xianyu_coin_discount.unwrap_or(0).clamp(0, 30);

        conn.execute(
            "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, polish_count, last_polished_at, auto_polish, xianyu_coin_discount, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, NULL, ?10, ?11, 'manual')",
            params![
                req.account_id,
                req.title.trim(),
                req.price,
                min_price,
                stock,
                description.trim(),
                delivery_content.trim(),
                status.trim(),
                now,
                if auto_polish { 1 } else { 0 },
                xianyu_coin_discount
            ],
        )?;
        let id = conn.last_insert_rowid();
        let sql = format!(
            "SELECT {} FROM products WHERE id = ?1",
            Self::PRODUCT_SELECT_COLS
        );
        conn.query_row(&sql, params![id], Self::row_to_product)
    }

    pub fn update_product(
        &self,
        id: i64,
        req: &UpdateProductReq,
    ) -> rusqlite::Result<Option<Product>> {
        let conn = self.lock_conn();
        let select_sql = format!(
            "SELECT {} FROM products WHERE id = ?1",
            Self::PRODUCT_SELECT_COLS
        );
        let existing = conn
            .query_row(&select_sql, params![id], Self::row_to_product)
            .optional()?;

        let Some(curr) = existing else {
            return Ok(None);
        };

        let account_id = req.account_id.unwrap_or(curr.account_id);
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.title);
        let price = req.price.unwrap_or(curr.price);
        let min_price = req.min_price.unwrap_or(curr.min_price);
        let stock = req.stock.unwrap_or(curr.stock);
        let description = req
            .description
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.description);
        let delivery_content = req
            .delivery_content
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.delivery_content);
        let status = req
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.status);
        let auto_polish = req.auto_polish.unwrap_or(curr.auto_polish);
        let xianyu_coin_discount = req
            .xianyu_coin_discount
            .unwrap_or(curr.xianyu_coin_discount)
            .clamp(0, 30);

        conn.execute(
            "UPDATE products
             SET account_id = ?1, title = ?2, price = ?3, min_price = ?4, stock = ?5, description = ?6, delivery_content = ?7, status = ?8, auto_polish = ?9, xianyu_coin_discount = ?10
             WHERE id = ?11",
            params![
                account_id,
                title,
                price,
                min_price,
                stock,
                description,
                delivery_content,
                status,
                if auto_polish { 1 } else { 0 },
                xianyu_coin_discount,
                id
            ],
        )?;

        conn.query_row(&select_sql, params![id], Self::row_to_product)
            .optional()
    }

    pub fn delete_product(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let affected = conn.execute("DELETE FROM products WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    /// 幂等同步来自内置 WKWebView 的真实闲鱼商品（按 `(account_id, external_item_id)` 合并，标记 `source='real_sync'`）
    pub fn upsert_real_products(
        &self,
        account_id: i64,
        items: &[SyncedRealProduct],
        clear_demo: bool,
    ) -> rusqlite::Result<Vec<Product>> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();

        if clear_demo {
            tx.execute(
                "DELETE FROM products WHERE account_id = ?1 AND source = 'demo'",
                params![account_id],
            )?;
        }

        let select_one_sql = format!(
            "SELECT {} FROM products WHERE id = ?1",
            Self::PRODUCT_SELECT_COLS
        );
        let mut results = Vec::with_capacity(items.len());

        for item in items {
            let ext_id = item.external_item_id.trim();
            let title = item.title.trim();
            if ext_id.is_empty() && title.is_empty() {
                continue;
            }
            let effective_title = if title.is_empty() {
                format!("闲鱼商品 #{ext_id}")
            } else {
                title.to_string()
            };
            let price = if item.price.is_finite() && item.price >= 0.0 {
                Self::round_money(item.price)
            } else {
                0.0
            };
            let pic_url = item
                .pic_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let desc = item
                .description
                .as_deref()
                .map(str::trim)
                .unwrap_or("");
            let status_norm = match item
                .status
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("paused" | "offline" | "sold" | "inactive" | "down" | "deleted" | "1" | "2" | "3") => "paused",
                _ => "active",
            };

            let existing_id: Option<i64> = if !ext_id.is_empty() {
                tx.query_row(
                    "SELECT id FROM products WHERE account_id = ?1 AND external_item_id = ?2 ORDER BY id ASC LIMIT 1",
                    params![account_id, ext_id],
                    |r| r.get(0),
                )
                .optional()?
            } else {
                tx.query_row(
                    "SELECT id FROM products WHERE account_id = ?1 AND title = ?2 AND source = 'real_sync' ORDER BY id ASC LIMIT 1",
                    params![account_id, effective_title],
                    |r| r.get(0),
                )
                .optional()?
            };

            let prod_id = if let Some(pid) = existing_id {
                let stock_update = item.stock.map(|s| s.max(0));
                tx.execute(
                    "UPDATE products
                     SET title = ?1,
                         price = ?2,
                         min_price = CASE WHEN min_price > ?2 THEN ?2 ELSE min_price END,
                         stock = COALESCE(?3, stock),
                         description = CASE WHEN ?4 != '' THEN ?4 ELSE description END,
                         pic_url = COALESCE(?5, pic_url),
                         status = ?6,
                         external_item_id = COALESCE(?7, external_item_id),
                         source = 'real_sync'
                     WHERE id = ?8",
                    params![
                        effective_title,
                        price,
                        stock_update,
                        desc,
                        pic_url,
                        status_norm,
                        if ext_id.is_empty() { None } else { Some(ext_id) },
                        pid
                    ],
                )?;
                pid
            } else {
                let stock = item.stock.unwrap_or(1).max(0);
                let ext_opt = if ext_id.is_empty() { None } else { Some(ext_id) };
                tx.execute(
                    "INSERT INTO products (account_id, title, price, min_price, stock, description, delivery_content, status, created_at, polish_count, last_polished_at, auto_polish, xianyu_coin_discount, external_item_id, pic_url, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8, 0, NULL, 1, 0, ?9, ?10, 'real_sync')",
                    params![
                        account_id,
                        effective_title,
                        price,
                        price,
                        stock,
                        desc,
                        status_norm,
                        now,
                        ext_opt,
                        pic_url
                    ],
                )?;
                tx.last_insert_rowid()
            };

            let saved = tx.query_row(&select_one_sql, params![prod_id], Self::row_to_product)?;
            results.push(saved);
        }

        tx.commit()?;
        Ok(results)
    }

    /// 幂等同步来自内置 WKWebView 的真实闲鱼聊天会话与历史消息（自动去重避免重复消息，标记 `source='real_sync'`）
    pub fn upsert_real_conversations(
        &self,
        account_id: i64,
        convs: &[SyncedRealConversation],
        clear_demo: bool,
    ) -> rusqlite::Result<Vec<Conversation>> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();

        if clear_demo {
            tx.execute(
                "DELETE FROM conversations WHERE account_id = ?1 AND source = 'demo'",
                params![account_id],
            )?;
        }

        let acc_ai_enabled: i64 = tx
            .query_row(
                "SELECT ai_enabled FROM accounts WHERE id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(1);

        let mut results = Vec::with_capacity(convs.len());

        for item in convs {
            let ext_sid = item.external_session_id.trim();
            let raw_buyer = item.buyer_name.trim();
            if ext_sid.is_empty() && raw_buyer.is_empty() {
                continue;
            }
            let buyer_name = if raw_buyer.is_empty() {
                format!("闲鱼买家_{ext_sid}")
            } else {
                raw_buyer.to_string()
            };

            // 尝试按 external_item_id 或 item_title 匹配本地商品
            let matched_product_id: Option<i64> = if let Some(ext_item) = item
                .item_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                tx.query_row(
                    "SELECT id FROM products WHERE account_id = ?1 AND external_item_id = ?2 ORDER BY id DESC LIMIT 1",
                    params![account_id, ext_item],
                    |r| r.get(0),
                )
                .optional()?
            } else if let Some(title) = item
                .item_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                tx.query_row(
                    "SELECT id FROM products WHERE account_id = ?1 AND title = ?2 ORDER BY id DESC LIMIT 1",
                    params![account_id, title],
                    |r| r.get(0),
                )
                .optional()?
            } else {
                None
            };

            // 先按 (account_id, external_session_id) 查找，找不到再按 (account_id, buyer_name) 兜底合并
            let existing_id: Option<i64> = if !ext_sid.is_empty() {
                let by_sid = tx
                    .query_row(
                        "SELECT id FROM conversations WHERE account_id = ?1 AND external_session_id = ?2 ORDER BY id DESC LIMIT 1",
                        params![account_id, ext_sid],
                        |r| r.get(0),
                    )
                    .optional()?;
                if by_sid.is_some() {
                    by_sid
                } else {
                    tx.query_row(
                        "SELECT id FROM conversations WHERE account_id = ?1 AND buyer_name = ?2 ORDER BY (CASE WHEN source = 'real_sync' THEN 0 ELSE 1 END), id DESC LIMIT 1",
                        params![account_id, buyer_name],
                        |r| r.get(0),
                    )
                    .optional()?
                }
            } else {
                tx.query_row(
                    "SELECT id FROM conversations WHERE account_id = ?1 AND buyer_name = ?2 ORDER BY (CASE WHEN source = 'real_sync' THEN 0 ELSE 1 END), id DESC LIMIT 1",
                    params![account_id, buyer_name],
                    |r| r.get(0),
                )
                .optional()?
            };

            let ext_sid_opt = if ext_sid.is_empty() {
                None
            } else {
                Some(ext_sid)
            };
            let provided_last_msg = item
                .last_message
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let provided_unread = item.unread_count.map(|u| u.max(0));

            let conv_id = if let Some(cid) = existing_id {
                tx.execute(
                    "UPDATE conversations
                     SET buyer_name = ?1,
                         product_id = COALESCE(?2, product_id),
                         external_session_id = COALESCE(?3, external_session_id),
                         source = 'real_sync',
                         last_message = COALESCE(?4, last_message),
                         unread_count = COALESCE(?5, unread_count),
                         updated_at = ?6
                     WHERE id = ?7",
                    params![
                        buyer_name,
                        matched_product_id,
                        ext_sid_opt,
                        provided_last_msg,
                        provided_unread,
                        now,
                        cid
                    ],
                )?;
                cid
            } else {
                let init_last_msg = provided_last_msg
                    .clone()
                    .or_else(|| {
                        item.messages
                            .last()
                            .map(|m| m.content.trim().to_string())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_default();
                let unread = provided_unread.unwrap_or(0);
                let needs_reply = if unread > 0 { 1 } else { 0 };
                tx.execute(
                    "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent, external_session_id, source)
                     VALUES (?1, ?2, ?3, ?4, 'open', ?5, ?6, ?7, 0, 0, ?8, '', ?9, 'real_sync')",
                    params![
                        account_id,
                        matched_product_id,
                        buyer_name,
                        acc_ai_enabled,
                        unread,
                        init_last_msg,
                        now,
                        needs_reply,
                        ext_sid_opt
                    ],
                )?;
                tx.last_insert_rowid()
            };

            let mut newest_msg_preview: Option<String> = None;
            let mut newest_sender: Option<&'static str> = None;

            for msg in &item.messages {
                let content = msg.content.trim();
                if content.is_empty() {
                    continue;
                }
                let sender_norm: &'static str = match msg.sender_type.trim().to_ascii_lowercase().as_str() {
                    "ai" => "ai",
                    "human" | "seller" | "me" | "self" => "human",
                    "system" => "system",
                    _ => "buyer",
                };
                let msg_type = msg
                    .msg_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("text");
                let explicit_ts = msg
                    .created_at
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                // 幂等去重：同会话 + 同发送方 + 同内容（有时间戳则同时比对时间戳）已存在则跳过
                let dup_count: i64 = if let Some(ts) = explicit_ts {
                    tx.query_row(
                        "SELECT COUNT(*) FROM messages
                         WHERE conversation_id = ?1 AND sender_type = ?2 AND content = ?3 AND created_at = ?4",
                        params![conv_id, sender_norm, content, ts],
                        |r| r.get(0),
                    )?
                } else {
                    tx.query_row(
                        "SELECT COUNT(*) FROM messages
                         WHERE conversation_id = ?1 AND sender_type = ?2 AND content = ?3",
                        params![conv_id, sender_norm, content],
                        |r| r.get(0),
                    )?
                };

                if dup_count == 0 {
                    let ts_to_save = explicit_ts.unwrap_or(&now);
                    tx.execute(
                        "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, is_recalled)
                         VALUES (?1, ?2, ?3, ?4, 'bridge_sync', 'goofish_bridge', ?5, 0)",
                        params![conv_id, sender_norm, msg_type, content, ts_to_save],
                    )?;
                }

                newest_msg_preview = Some(content.to_string());
                newest_sender = Some(sender_norm);
            }

            if let Some(ref preview) = provided_last_msg.or(newest_msg_preview) {
                if !preview.is_empty() {
                    if let Some("buyer") = newest_sender {
                        tx.execute(
                            "UPDATE conversations SET last_message = ?1, needs_reply = 1, updated_at = ?2 WHERE id = ?3",
                            params![preview, now, conv_id],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE conversations SET last_message = ?1, updated_at = ?2 WHERE id = ?3",
                            params![preview, now, conv_id],
                        )?;
                    }
                }
            }

            if let Some(conv) = Self::fetch_conversation_by_id(&tx, conv_id)? {
                results.push(conv);
            }
        }

        tx.commit()?;
        Ok(results)
    }

    /// 为实时桥接买家来信查找或创建 `source='real_sync'` 会话（自动绑定外部商品）
    pub fn find_or_create_real_conversation(
        &self,
        account_id: i64,
        external_session_id: Option<&str>,
        buyer_name: &str,
        external_item_id: Option<&str>,
        item_title: Option<&str>,
    ) -> rusqlite::Result<Conversation> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();
        let ext_sid = external_session_id
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let trimmed_buyer = buyer_name.trim();
        let effective_buyer = if trimmed_buyer.is_empty() {
            ext_sid
                .map(|s| format!("闲鱼买家_{s}"))
                .unwrap_or_else(|| "闲鱼买家".to_string())
        } else {
            trimmed_buyer.to_string()
        };

        let matched_product_id: Option<i64> = if let Some(ext_item) =
            external_item_id.map(str::trim).filter(|s| !s.is_empty())
        {
            tx.query_row(
                "SELECT id FROM products WHERE account_id = ?1 AND external_item_id = ?2 ORDER BY id DESC LIMIT 1",
                params![account_id, ext_item],
                |r| r.get(0),
            )
            .optional()?
        } else if let Some(title) = item_title.map(str::trim).filter(|s| !s.is_empty()) {
            tx.query_row(
                "SELECT id FROM products WHERE account_id = ?1 AND title = ?2 ORDER BY id DESC LIMIT 1",
                params![account_id, title],
                |r| r.get(0),
            )
            .optional()?
        } else {
            None
        };

        let existing_id: Option<i64> = if let Some(sid) = ext_sid {
            let by_sid = tx
                .query_row(
                    "SELECT id FROM conversations WHERE account_id = ?1 AND external_session_id = ?2 ORDER BY id DESC LIMIT 1",
                    params![account_id, sid],
                    |r| r.get(0),
                )
                .optional()?;
            if by_sid.is_some() {
                by_sid
            } else {
                tx.query_row(
                    "SELECT id FROM conversations WHERE account_id = ?1 AND buyer_name = ?2 ORDER BY (CASE WHEN source = 'real_sync' THEN 0 ELSE 1 END), id DESC LIMIT 1",
                    params![account_id, effective_buyer],
                    |r| r.get(0),
                )
                .optional()?
            }
        } else {
            tx.query_row(
                "SELECT id FROM conversations WHERE account_id = ?1 AND buyer_name = ?2 ORDER BY (CASE WHEN source = 'real_sync' THEN 0 ELSE 1 END), id DESC LIMIT 1",
                params![account_id, effective_buyer],
                |r| r.get(0),
            )
            .optional()?
        };

        let conv_id = if let Some(cid) = existing_id {
            tx.execute(
                "UPDATE conversations
                 SET buyer_name = ?1,
                     product_id = COALESCE(?2, product_id),
                     external_session_id = COALESCE(?3, external_session_id),
                     source = 'real_sync',
                     updated_at = ?4
                 WHERE id = ?5",
                params![effective_buyer, matched_product_id, ext_sid, now, cid],
            )?;
            cid
        } else {
            let acc_ai_enabled: i64 = tx
                .query_row(
                    "SELECT ai_enabled FROM accounts WHERE id = ?1",
                    params![account_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(1);

            tx.execute(
                "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent, external_session_id, source)
                 VALUES (?1, ?2, ?3, ?4, 'open', 0, '', ?5, 0, 0, 0, '', ?6, 'real_sync')",
                params![
                    account_id,
                    matched_product_id,
                    effective_buyer,
                    acc_ai_enabled,
                    now,
                    ext_sid
                ],
            )?;
            tx.last_insert_rowid()
        };

        let conv = Self::fetch_conversation_by_id(&tx, conv_id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(conv)
    }

    /// 检查短时间内是否刚入库过相同的买家消息（防止 WebSocket 与 DOM 监听双通道重复触发 AI 回复）
    pub fn has_recent_duplicate_buyer_message(
        &self,
        conversation_id: i64,
        content: &str,
        within_secs: i64,
    ) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let last: Option<(String, String)> = conn
            .query_row(
                "SELECT content, created_at FROM messages
                 WHERE conversation_id = ?1 AND sender_type = 'buyer' AND is_recalled = 0
                 ORDER BY id DESC LIMIT 1",
                params![conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let Some((last_content, last_ts)) = last else {
            return Ok(false);
        };
        if last_content.trim() != content.trim() {
            return Ok(false);
        }
        let Ok(parsed) = DateTime::parse_from_rfc3339(&last_ts) else {
            return Ok(false);
        };
        let elapsed = Utc::now()
            .signed_duration_since(parsed.with_timezone(&Utc))
            .num_seconds();
        Ok(elapsed >= 0 && elapsed <= within_secs)
    }

    /// 一键清理假演示商品与假演示会话（仅删除 `source = 'demo'`，绝不误删 `real_sync` 或用户 `manual` 创建的真实数据）
    /// 返回 `(products_deleted, conversations_deleted)`
    pub fn clear_demo_seed_data(&self, account_id: Option<i64>) -> rusqlite::Result<(usize, usize)> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;

        let (products_deleted, conversations_deleted) = if let Some(aid) = account_id {
            let convs = tx.execute(
                "DELETE FROM conversations WHERE account_id = ?1 AND source = 'demo'",
                params![aid],
            )?;
            let prods = tx.execute(
                "DELETE FROM products WHERE account_id = ?1 AND source = 'demo'",
                params![aid],
            )?;
            (prods, convs)
        } else {
            let convs = tx.execute("DELETE FROM conversations WHERE source = 'demo'", [])?;
            let prods = tx.execute("DELETE FROM products WHERE source = 'demo'", [])?;
            (prods, convs)
        };

        tx.commit()?;
        Ok((products_deleted, conversations_deleted))
    }

    // ==================== Conversations (1:1 Enhanced) ====================

    const CONV_SELECT_PREFIX: &'static str =
        "SELECT c.id, c.account_id, COALESCE(a.name, ''), c.product_id, p.title, c.buyer_name,
                c.ai_enabled, c.status, c.unread_count, c.last_message, c.updated_at,
                c.is_pinned, c.is_starred, c.needs_reply, c.assigned_agent,
                COALESCE(bp.tags_json, '[]'), COALESCE(bp.notes, ''), COALESCE(bp.is_blacklisted, 0),
                c.external_session_id, c.source
         FROM conversations c
         LEFT JOIN accounts a ON c.account_id = a.id
         LEFT JOIN products p ON c.product_id = p.id
         LEFT JOIN buyer_profiles bp ON bp.account_id = c.account_id AND bp.buyer_name = c.buyer_name";

    fn fetch_conversation_by_id(
        conn: &Connection,
        id: i64,
    ) -> rusqlite::Result<Option<Conversation>> {
        let sql = format!("{} WHERE c.id = ?1", Self::CONV_SELECT_PREFIX);
        conn.query_row(&sql, params![id], Self::row_to_conversation)
            .optional()
    }

    pub fn list_conversations(
        &self,
        account_id: Option<i64>,
    ) -> rusqlite::Result<Vec<Conversation>> {
        self.list_conversations_filtered(&ConversationFilter {
            account_id,
            ..Default::default()
        })
    }

    pub fn list_conversations_filtered(
        &self,
        filter: &ConversationFilter,
    ) -> rusqlite::Result<Vec<Conversation>> {
        let conn = self.lock_conn();
        let sql = format!(
            "{} ORDER BY c.is_pinned DESC, c.updated_at DESC, c.id DESC",
            Self::CONV_SELECT_PREFIX
        );
        let mut stmt = conn.prepare(&sql)?;
        let all = stmt
            .query_map([], Self::row_to_conversation)?
            .collect::<rusqlite::Result<Vec<Conversation>>>()?;

        let status_f = filter
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let agent_f = filter
            .assigned_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let kw_lower = filter
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        let filtered = all
            .into_iter()
            .filter(|c| {
                if let Some(aid) = filter.account_id {
                    if c.account_id != aid {
                        return false;
                    }
                }
                if let Some(st) = status_f {
                    if c.status != st {
                        return false;
                    }
                }
                if let Some(pinned) = filter.is_pinned {
                    if c.is_pinned != pinned {
                        return false;
                    }
                }
                if let Some(starred) = filter.is_starred {
                    if c.is_starred != starred {
                        return false;
                    }
                }
                if let Some(nr) = filter.needs_reply {
                    if c.needs_reply != nr {
                        return false;
                    }
                }
                if filter.unread_only == Some(true) && c.unread_count <= 0 {
                    return false;
                }
                if let Some(ag) = agent_f {
                    if c.assigned_agent != ag {
                        return false;
                    }
                }
                if let Some(ref kw) = kw_lower {
                    let matched = c.buyer_name.to_lowercase().contains(kw)
                        || c.account_name.to_lowercase().contains(kw)
                        || c.last_message.to_lowercase().contains(kw)
                        || c.buyer_notes.to_lowercase().contains(kw)
                        || c.assigned_agent.to_lowercase().contains(kw)
                        || c.product_title
                            .as_deref()
                            .map(|t| t.to_lowercase().contains(kw))
                            .unwrap_or(false)
                        || c.buyer_tags.iter().any(|t| t.to_lowercase().contains(kw));
                    if !matched {
                        return false;
                    }
                }
                true
            })
            .collect();

        Ok(filtered)
    }

    pub fn get_conversation(&self, id: i64) -> rusqlite::Result<Option<Conversation>> {
        let conn = self.lock_conn();
        Self::fetch_conversation_by_id(&conn, id)
    }

    pub fn find_or_create_conversation(
        &self,
        account_id: i64,
        buyer_name: &str,
        product_id: Option<i64>,
    ) -> rusqlite::Result<Conversation> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let trimmed_buyer = buyer_name.trim();
        let existing_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM conversations WHERE account_id = ?1 AND buyer_name = ?2 ORDER BY id DESC LIMIT 1",
                params![account_id, trimmed_buyer],
                |row| row.get(0),
            )
            .optional()?;

        let now = Self::now_iso();
        if let Some(conv_id) = existing_id {
            if let Some(pid) = product_id {
                tx.execute(
                    "UPDATE conversations SET product_id = ?1, updated_at = ?2 WHERE id = ?3",
                    params![pid, now, conv_id],
                )?;
            }
            if let Some(conv) = Self::fetch_conversation_by_id(&tx, conv_id)? {
                tx.commit()?;
                return Ok(conv);
            }
        }

        let acc_ai_enabled: i64 = tx
            .query_row(
                "SELECT ai_enabled FROM accounts WHERE id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(1);

        tx.execute(
            "INSERT INTO conversations (account_id, product_id, buyer_name, ai_enabled, status, unread_count, last_message, updated_at, is_pinned, is_starred, needs_reply, assigned_agent)
             VALUES (?1, ?2, ?3, ?4, 'open', 0, '', ?5, 0, 0, 0, '')",
            params![account_id, product_id, trimmed_buyer, acc_ai_enabled, now],
        )?;
        let new_id = tx.last_insert_rowid();
        let conv = Self::fetch_conversation_by_id(&tx, new_id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(conv)
    }

    pub fn update_conversation(
        &self,
        id: i64,
        req: &UpdateConversationReq,
    ) -> rusqlite::Result<Option<Conversation>> {
        let conn = self.lock_conn();
        let Some(curr) = Self::fetch_conversation_by_id(&conn, id)? else {
            return Ok(None);
        };

        let ai_enabled = req.ai_enabled.unwrap_or(curr.ai_enabled);
        let status = req
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.status);
        let unread_count = req.unread_count.unwrap_or(curr.unread_count);
        let is_pinned = req.is_pinned.unwrap_or(curr.is_pinned);
        let is_starred = req.is_starred.unwrap_or(curr.is_starred);
        let needs_reply = req.needs_reply.unwrap_or(curr.needs_reply);
        let assigned_agent = req
            .assigned_agent
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.assigned_agent);
        let now = Self::now_iso();

        conn.execute(
            "UPDATE conversations
             SET ai_enabled = ?1, status = ?2, unread_count = ?3, updated_at = ?4,
                 is_pinned = ?5, is_starred = ?6, needs_reply = ?7, assigned_agent = ?8
             WHERE id = ?9",
            params![
                if ai_enabled { 1 } else { 0 },
                status,
                unread_count,
                now,
                if is_pinned { 1 } else { 0 },
                if is_starred { 1 } else { 0 },
                if needs_reply { 1 } else { 0 },
                assigned_agent,
                id
            ],
        )?;

        Self::fetch_conversation_by_id(&conn, id)
    }

    pub fn clear_all_unread(&self, account_id: Option<i64>) -> rusqlite::Result<usize> {
        let conn = self.lock_conn();
        if let Some(aid) = account_id {
            conn.execute(
                "UPDATE conversations SET unread_count = 0 WHERE account_id = ?1 AND unread_count > 0",
                params![aid],
            )
        } else {
            conn.execute(
                "UPDATE conversations SET unread_count = 0 WHERE unread_count > 0",
                [],
            )
        }
    }

    // ==================== Messages (1:1 Enhanced) ====================

    pub fn list_messages(&self, conversation_id: i64) -> rusqlite::Result<Vec<Message>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled
             FROM messages WHERE conversation_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![conversation_id], Self::row_to_message)?;
        rows.collect()
    }

    pub fn get_message(&self, message_id: i64) -> rusqlite::Result<Option<Message>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled
             FROM messages WHERE id = ?1",
            params![message_id],
            Self::row_to_message,
        )
        .optional()
    }

    pub fn count_buyer_messages(&self, conversation_id: i64) -> rusqlite::Result<i64> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE conversation_id = ?1 AND sender_type = 'buyer' AND is_recalled = 0",
            params![conversation_id],
            |r| r.get(0),
        )
    }

    pub fn add_message(
        &self,
        conversation_id: i64,
        sender_type: &str,
        content: &str,
        intent: &str,
        engine_mode: &str,
        increment_unread: bool,
    ) -> rusqlite::Result<Message> {
        self.add_message_full(
            conversation_id,
            sender_type,
            if sender_type == "system" {
                "system"
            } else {
                "text"
            },
            content,
            intent,
            engine_mode,
            increment_unread,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_message_with_meta(
        &self,
        conversation_id: i64,
        sender_type: &str,
        content: &str,
        intent: &str,
        engine_mode: &str,
        increment_unread: bool,
        latency_ms: Option<u64>,
        total_tokens: Option<u64>,
        meta_json: Option<&str>,
    ) -> rusqlite::Result<Message> {
        let inferred_type = if sender_type == "system" {
            "system"
        } else {
            "text"
        };
        self.add_message_full(
            conversation_id,
            sender_type,
            inferred_type,
            content,
            intent,
            engine_mode,
            increment_unread,
            latency_ms,
            total_tokens,
            meta_json,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_message_full(
        &self,
        conversation_id: i64,
        sender_type: &str,
        msg_type: &str,
        content: &str,
        intent: &str,
        engine_mode: &str,
        increment_unread: bool,
        latency_ms: Option<u64>,
        total_tokens: Option<u64>,
        meta_json: Option<&str>,
    ) -> rusqlite::Result<Message> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();
        let latency_i64 = latency_ms.and_then(|v| i64::try_from(v).ok());
        let tokens_i64 = total_tokens.and_then(|v| i64::try_from(v).ok());
        let effective_msg_type = if msg_type.trim().is_empty() {
            "text"
        } else {
            msg_type.trim()
        };

        tx.execute(
            "INSERT INTO messages (conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
            params![
                conversation_id,
                sender_type,
                effective_msg_type,
                content,
                intent,
                engine_mode,
                now,
                latency_i64,
                tokens_i64,
                meta_json
            ],
        )?;
        let id = tx.last_insert_rowid();

        let preview = match effective_msg_type {
            "image" => "[图片]".to_string(),
            "product_card" => format!("[商品卡片] {content}"),
            "order_card" => format!("[订单卡片] {content}"),
            _ => content.to_string(),
        };

        let unread_delta = if increment_unread { 1_i32 } else { 0_i32 };
        let needs_reply_val: Option<i64> = match sender_type {
            "buyer" => Some(1),
            "ai" | "human" => Some(0),
            _ => None,
        };

        if let Some(nr) = needs_reply_val {
            tx.execute(
                "UPDATE conversations
                 SET last_message = ?1, unread_count = unread_count + ?2, updated_at = ?3, needs_reply = ?4
                 WHERE id = ?5",
                params![preview, unread_delta, now, nr, conversation_id],
            )?;
        } else {
            tx.execute(
                "UPDATE conversations
                 SET last_message = ?1, unread_count = unread_count + ?2, updated_at = ?3
                 WHERE id = ?4",
                params![preview, unread_delta, now, conversation_id],
            )?;
        }

        let saved = tx.query_row(
            "SELECT id, conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled
             FROM messages WHERE id = ?1",
            params![id],
            Self::row_to_message,
        )?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn recall_message(
        &self,
        conversation_id: i64,
        message_id: i64,
    ) -> rusqlite::Result<Option<Message>> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let existing = tx
            .query_row(
                "SELECT id, conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled
                 FROM messages WHERE id = ?1 AND conversation_id = ?2",
                params![message_id, conversation_id],
                Self::row_to_message,
            )
            .optional()?;

        if existing.is_none() {
            return Ok(None);
        }

        let now = Self::now_iso();
        tx.execute(
            "UPDATE messages
             SET is_recalled = 1, msg_type = 'recalled', content = '你撤回了一条消息'
             WHERE id = ?1 AND conversation_id = ?2",
            params![message_id, conversation_id],
        )?;

        let latest_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM messages WHERE conversation_id = ?1 ORDER BY id DESC LIMIT 1",
                params![conversation_id],
                |r| r.get(0),
            )
            .optional()?;
        if latest_id == Some(message_id) {
            tx.execute(
                "UPDATE conversations SET last_message = '你撤回了一条消息', updated_at = ?1 WHERE id = ?2",
                params![now, conversation_id],
            )?;
        }

        let updated = tx.query_row(
            "SELECT id, conversation_id, sender_type, msg_type, content, intent, engine_mode, created_at, latency_ms, total_tokens, meta_json, is_recalled
             FROM messages WHERE id = ?1",
            params![message_id],
            Self::row_to_message,
        )?;
        tx.commit()?;
        Ok(Some(updated))
    }

    /// 检查会话是否已执行过自动发货（防同一会话重复发出网盘/卡密）
    pub fn has_delivered_in_conversation(
        &self,
        conversation_id: i64,
        product_id: Option<i64>,
    ) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT meta_json FROM messages
             WHERE conversation_id = ?1 AND intent = 'auto_delivery' AND is_recalled = 0",
        )?;
        let metas: Vec<Option<String>> = stmt
            .query_map(params![conversation_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;

        if metas.is_empty() {
            return Ok(false);
        }

        let Some(target_pid) = product_id else {
            return Ok(true);
        };

        for meta_opt in metas {
            let Some(meta_str) = meta_opt else {
                return Ok(true);
            };
            let Ok(val) = serde_json::from_str::<Value>(&meta_str) else {
                return Ok(true);
            };
            match val.get("product_id").and_then(Value::as_i64) {
                Some(pid) if pid == target_pid => return Ok(true),
                None => return Ok(true),
                _ => {}
            }
        }

        Ok(false)
    }

    // ==================== Orders ====================

    const ORDER_SELECT_PREFIX: &'static str =
        "SELECT o.id, o.order_no, o.account_id, COALESCE(a.name, ''), o.conversation_id, o.product_id,
                o.buyer_name, o.product_title, o.original_price, o.final_price, o.status,
                o.express_company, o.tracking_no, o.remark, o.reminded_pay, o.evaluated,
                o.created_at, o.updated_at
         FROM orders o
         LEFT JOIN accounts a ON o.account_id = a.id";

    fn fetch_order_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<Order>> {
        let sql = format!("{} WHERE o.id = ?1", Self::ORDER_SELECT_PREFIX);
        conn.query_row(&sql, params![id], Self::row_to_order)
            .optional()
    }

    fn sync_buyer_stats_in_conn(
        conn: &Connection,
        account_id: i64,
        buyer_name: &str,
    ) -> rusqlite::Result<()> {
        let trimmed = buyer_name.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let (order_count, total_spent): (i64, f64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN status NOT IN ('closed') THEN final_price ELSE 0.0 END), 0.0)
             FROM orders
             WHERE account_id = ?1 AND buyer_name = ?2",
            params![account_id, trimmed],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO buyer_profiles (account_id, buyer_name, tags_json, notes, is_blacklisted, order_count, total_spent, updated_at)
             VALUES (?1, ?2, '[]', '', 0, ?3, ?4, ?5)
             ON CONFLICT(account_id, buyer_name) DO UPDATE SET
                order_count = excluded.order_count,
                total_spent = excluded.total_spent,
                updated_at = excluded.updated_at",
            params![account_id, trimmed, order_count, total_spent, now],
        )?;
        Ok(())
    }

    pub fn list_orders(&self, filter: &OrderFilter) -> rusqlite::Result<Vec<Order>> {
        let conn = self.lock_conn();
        let sql = format!(
            "{} ORDER BY o.updated_at DESC, o.id DESC",
            Self::ORDER_SELECT_PREFIX
        );
        let mut stmt = conn.prepare(&sql)?;
        let all = stmt
            .query_map([], Self::row_to_order)?
            .collect::<rusqlite::Result<Vec<Order>>>()?;

        let buyer_f = filter
            .buyer_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let status_f = filter
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let kw_lower = filter
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        Ok(all
            .into_iter()
            .filter(|o| {
                if let Some(aid) = filter.account_id {
                    if o.account_id != aid {
                        return false;
                    }
                }
                if let Some(cid) = filter.conversation_id {
                    if o.conversation_id != Some(cid) {
                        return false;
                    }
                }
                if let Some(bn) = buyer_f {
                    if o.buyer_name != bn {
                        return false;
                    }
                }
                if let Some(st) = status_f {
                    if o.status != st {
                        return false;
                    }
                }
                if let Some(ref kw) = kw_lower {
                    let matched = o.order_no.to_lowercase().contains(kw)
                        || o.buyer_name.to_lowercase().contains(kw)
                        || o.product_title.to_lowercase().contains(kw)
                        || o.tracking_no.to_lowercase().contains(kw)
                        || o.remark.to_lowercase().contains(kw)
                        || o.account_name.to_lowercase().contains(kw);
                    if !matched {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn get_order(&self, id: i64) -> rusqlite::Result<Option<Order>> {
        let conn = self.lock_conn();
        Self::fetch_order_by_id(&conn, id)
    }

    pub fn create_order(&self, req: &CreateOrderReq) -> rusqlite::Result<Order> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();
        let order_no = req
            .order_no
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(Self::generate_order_no);
        let final_price = req.final_price.unwrap_or(req.original_price);
        let status = req
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("pending_payment");
        let express_company = req.express_company.as_deref().map(str::trim).unwrap_or("");
        let tracking_no = req.tracking_no.as_deref().map(str::trim).unwrap_or("");
        let remark = req.remark.as_deref().map(str::trim).unwrap_or("");

        tx.execute(
            "INSERT INTO orders (order_no, account_id, conversation_id, product_id, buyer_name, product_title, original_price, final_price, status, express_company, tracking_no, remark, reminded_pay, evaluated, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, 0, ?13, ?13)",
            params![
                order_no,
                req.account_id,
                req.conversation_id,
                req.product_id,
                req.buyer_name.trim(),
                req.product_title.trim(),
                req.original_price,
                final_price,
                status,
                express_company,
                tracking_no,
                remark,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let _ = Self::sync_buyer_stats_in_conn(&tx, req.account_id, &req.buyer_name);
        let saved =
            Self::fetch_order_by_id(&tx, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        tx.commit()?;
        Ok(saved)
    }

    pub fn update_order(&self, id: i64, req: &UpdateOrderReq) -> rusqlite::Result<Option<Order>> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let Some(curr) = Self::fetch_order_by_id(&tx, id)? else {
            return Ok(None);
        };

        let conversation_id = req.conversation_id.or(curr.conversation_id);
        let product_id = req.product_id.or(curr.product_id);
        let product_title = req
            .product_title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.product_title);
        let original_price = req.original_price.unwrap_or(curr.original_price);
        let final_price = req.final_price.unwrap_or(curr.final_price);
        let status = req
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.status);
        let express_company = req
            .express_company
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.express_company);
        let tracking_no = req
            .tracking_no
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.tracking_no);
        let remark = req
            .remark
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.remark);
        let reminded_pay = req.reminded_pay.unwrap_or(curr.reminded_pay);
        let evaluated = req.evaluated.unwrap_or(curr.evaluated);
        let now = Self::now_iso();

        tx.execute(
            "UPDATE orders
             SET conversation_id = ?1, product_id = ?2, product_title = ?3, original_price = ?4, final_price = ?5,
                 status = ?6, express_company = ?7, tracking_no = ?8, remark = ?9, reminded_pay = ?10, evaluated = ?11, updated_at = ?12
             WHERE id = ?13",
            params![
                conversation_id,
                product_id,
                product_title,
                original_price,
                final_price,
                status,
                express_company,
                tracking_no,
                remark,
                if reminded_pay { 1 } else { 0 },
                if evaluated { 1 } else { 0 },
                now,
                id
            ],
        )?;

        let _ = Self::sync_buyer_stats_in_conn(&tx, curr.account_id, &curr.buyer_name);
        let updated = Self::fetch_order_by_id(&tx, id)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn change_order_price(
        &self,
        id: i64,
        final_price: f64,
        reason: Option<&str>,
    ) -> rusqlite::Result<Option<Order>> {
        let Some(curr) = self.get_order(id)? else {
            return Ok(None);
        };
        let new_remark = match reason.map(str::trim).filter(|s| !s.is_empty()) {
            Some(r) if curr.remark.is_empty() => format!("改价说明：{r}"),
            Some(r) => format!("{} | 改价说明：{r}", curr.remark),
            None => curr.remark,
        };
        self.update_order(
            id,
            &UpdateOrderReq {
                final_price: Some(final_price),
                remark: Some(new_remark),
                ..Default::default()
            },
        )
    }

    pub fn ship_order(
        &self,
        id: i64,
        express_company: &str,
        tracking_no: &str,
        delivery_note: Option<&str>,
    ) -> rusqlite::Result<Option<Order>> {
        let Some(curr) = self.get_order(id)? else {
            return Ok(None);
        };
        let new_remark = match delivery_note.map(str::trim).filter(|s| !s.is_empty()) {
            Some(n) if curr.remark.is_empty() => n.to_string(),
            Some(n) => format!("{} | {n}", curr.remark),
            None => curr.remark,
        };
        self.update_order(
            id,
            &UpdateOrderReq {
                status: Some("shipped".to_string()),
                express_company: Some(express_company.trim().to_string()),
                tracking_no: Some(tracking_no.trim().to_string()),
                remark: Some(new_remark),
                ..Default::default()
            },
        )
    }

    pub fn mark_order_reminded_pay(&self, id: i64) -> rusqlite::Result<Option<Order>> {
        self.update_order(
            id,
            &UpdateOrderReq {
                reminded_pay: Some(true),
                ..Default::default()
            },
        )
    }

    pub fn handle_order_refund(
        &self,
        id: i64,
        action: &str,
        reason: Option<&str>,
    ) -> rusqlite::Result<Option<Order>> {
        let Some(curr) = self.get_order(id)? else {
            return Ok(None);
        };
        let next_status = match action.trim() {
            "agree" => "closed",
            "reject" => {
                if curr.tracking_no.trim().is_empty() {
                    "pending_shipment"
                } else {
                    "shipped"
                }
            }
            "request" => "refunding",
            _ => curr.status.as_str(),
        };
        let action_label = match action.trim() {
            "agree" => "已同意退款",
            "reject" => "已拒绝退款",
            "request" => "买家申请退款",
            _ => "退款状态更新",
        };
        let detail = match reason.map(str::trim).filter(|s| !s.is_empty()) {
            Some(r) => format!("{action_label}（{r}）"),
            None => action_label.to_string(),
        };
        let new_remark = if curr.remark.is_empty() {
            detail
        } else {
            format!("{} | {detail}", curr.remark)
        };
        self.update_order(
            id,
            &UpdateOrderReq {
                status: Some(next_status.to_string()),
                remark: Some(new_remark),
                ..Default::default()
            },
        )
    }

    pub fn rate_order(&self, id: i64, comment: Option<&str>) -> rusqlite::Result<Option<Order>> {
        let Some(curr) = self.get_order(id)? else {
            return Ok(None);
        };
        let next_status = if curr.status == "shipped" {
            "completed"
        } else {
            curr.status.as_str()
        };
        let new_remark = match comment.map(str::trim).filter(|s| !s.is_empty()) {
            Some(c) if curr.remark.is_empty() => format!("已评价：{c}"),
            Some(c) => format!("{} | 已评价：{c}", curr.remark),
            None => curr.remark,
        };
        self.update_order(
            id,
            &UpdateOrderReq {
                status: Some(next_status.to_string()),
                evaluated: Some(true),
                remark: Some(new_remark),
                ..Default::default()
            },
        )
    }

    pub fn delete_order(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let existing = Self::fetch_order_by_id(&tx, id)?;
        let affected = tx.execute("DELETE FROM orders WHERE id = ?1", params![id])?;
        if let Some(o) = existing {
            let _ = Self::sync_buyer_stats_in_conn(&tx, o.account_id, &o.buyer_name);
        }
        tx.commit()?;
        Ok(affected > 0)
    }

    pub fn list_orders_for_receipt_remind(
        &self,
        account_id: Option<i64>,
    ) -> rusqlite::Result<Vec<Order>> {
        let conn = self.lock_conn();
        if let Some(aid) = account_id {
            let sql = format!(
                "{} WHERE o.status = 'shipped' AND o.account_id = ?1 ORDER BY o.updated_at ASC, o.id ASC",
                Self::ORDER_SELECT_PREFIX
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![aid], Self::row_to_order)?;
            rows.collect()
        } else {
            let sql = format!(
                "{} WHERE o.status = 'shipped' ORDER BY o.updated_at ASC, o.id ASC",
                Self::ORDER_SELECT_PREFIX
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], Self::row_to_order)?;
            rows.collect()
        }
    }

    pub fn list_orders_for_flower_request(
        &self,
        account_id: Option<i64>,
    ) -> rusqlite::Result<Vec<Order>> {
        let conn = self.lock_conn();
        if let Some(aid) = account_id {
            let sql = format!(
                "{} WHERE o.status IN ('shipped', 'completed') AND o.evaluated = 0 AND o.account_id = ?1 ORDER BY o.updated_at ASC, o.id ASC",
                Self::ORDER_SELECT_PREFIX
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![aid], Self::row_to_order)?;
            rows.collect()
        } else {
            let sql = format!(
                "{} WHERE o.status IN ('shipped', 'completed') AND o.evaluated = 0 ORDER BY o.updated_at ASC, o.id ASC",
                Self::ORDER_SELECT_PREFIX
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], Self::row_to_order)?;
            rows.collect()
        }
    }

    // ==================== Quick Replies ====================

    pub fn list_quick_replies(
        &self,
        group_name: Option<&str>,
        keyword: Option<&str>,
    ) -> rusqlite::Result<Vec<QuickReply>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
             FROM quick_replies
             ORDER BY sort_order ASC, id ASC",
        )?;
        let all = stmt
            .query_map([], Self::row_to_quick_reply)?
            .collect::<rusqlite::Result<Vec<QuickReply>>>()?;

        let group_f = group_name.map(str::trim).filter(|s| !s.is_empty());
        let kw_lower = keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        Ok(all
            .into_iter()
            .filter(|q| {
                if let Some(g) = group_f {
                    if q.group_name != g {
                        return false;
                    }
                }
                if let Some(ref kw) = kw_lower {
                    let matched = q.title.to_lowercase().contains(kw)
                        || q.content.to_lowercase().contains(kw)
                        || q.shortcut.to_lowercase().contains(kw)
                        || q.group_name.to_lowercase().contains(kw);
                    if !matched {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn list_quick_reply_groups(&self) -> rusqlite::Result<Vec<String>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT group_name FROM quick_replies GROUP BY group_name ORDER BY MIN(sort_order) ASC, group_name ASC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect()
    }

    pub fn get_quick_reply(&self, id: i64) -> rusqlite::Result<Option<QuickReply>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
             FROM quick_replies WHERE id = ?1",
            params![id],
            Self::row_to_quick_reply,
        )
        .optional()
    }

    pub fn create_quick_reply(&self, req: &CreateQuickReplyReq) -> rusqlite::Result<QuickReply> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let group_name = if req.group_name.trim().is_empty() {
            "默认分组"
        } else {
            req.group_name.trim()
        };
        let shortcut = req.shortcut.as_deref().map(str::trim).unwrap_or("");
        let sort_order = match req.sort_order {
            Some(s) => s,
            None => {
                let max_order: i32 = conn.query_row(
                    "SELECT COALESCE(MAX(sort_order), 0) FROM quick_replies",
                    [],
                    |r| r.get(0),
                )?;
                max_order + 10
            }
        };

        conn.execute(
            "INSERT INTO quick_replies (group_name, title, content, shortcut, sort_order, use_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                group_name,
                req.title.trim(),
                req.content.trim(),
                shortcut,
                sort_order,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
             FROM quick_replies WHERE id = ?1",
            params![id],
            Self::row_to_quick_reply,
        )
    }

    pub fn update_quick_reply(
        &self,
        id: i64,
        req: &UpdateQuickReplyReq,
    ) -> rusqlite::Result<Option<QuickReply>> {
        let conn = self.lock_conn();
        let existing = conn
            .query_row(
                "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
                 FROM quick_replies WHERE id = ?1",
                params![id],
                Self::row_to_quick_reply,
            )
            .optional()?;
        let Some(curr) = existing else {
            return Ok(None);
        };

        let group_name = req
            .group_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.group_name);
        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.title);
        let content = req
            .content
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.content);
        let shortcut = req
            .shortcut
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.shortcut);
        let sort_order = req.sort_order.unwrap_or(curr.sort_order);

        conn.execute(
            "UPDATE quick_replies
             SET group_name = ?1, title = ?2, content = ?3, shortcut = ?4, sort_order = ?5
             WHERE id = ?6",
            params![group_name, title, content, shortcut, sort_order, id],
        )?;

        conn.query_row(
            "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
             FROM quick_replies WHERE id = ?1",
            params![id],
            Self::row_to_quick_reply,
        )
        .optional()
    }

    pub fn increment_quick_reply_use(&self, id: i64) -> rusqlite::Result<Option<QuickReply>> {
        let conn = self.lock_conn();
        let affected = conn.execute(
            "UPDATE quick_replies SET use_count = use_count + 1 WHERE id = ?1",
            params![id],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        conn.query_row(
            "SELECT id, group_name, title, content, shortcut, sort_order, use_count, created_at
             FROM quick_replies WHERE id = ?1",
            params![id],
            Self::row_to_quick_reply,
        )
        .optional()
    }

    pub fn delete_quick_reply(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let affected = conn.execute("DELETE FROM quick_replies WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn import_quick_replies(
        &self,
        items: &[CreateQuickReplyReq],
        replace_existing: bool,
    ) -> rusqlite::Result<usize> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        if replace_existing {
            tx.execute("DELETE FROM quick_replies", [])?;
        }
        let now = Self::now_iso();
        let mut count = 0_usize;
        for (idx, item) in items.iter().enumerate() {
            let title = item.title.trim();
            let content = item.content.trim();
            if title.is_empty() || content.is_empty() {
                continue;
            }
            let group_name = if item.group_name.trim().is_empty() {
                "默认分组"
            } else {
                item.group_name.trim()
            };
            let shortcut = item.shortcut.as_deref().map(str::trim).unwrap_or("");
            let sort_order = item.sort_order.unwrap_or(((idx + 1) * 10) as i32);
            tx.execute(
                "INSERT INTO quick_replies (group_name, title, content, shortcut, sort_order, use_count, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![group_name, title, content, shortcut, sort_order, now],
            )?;
            count += 1;
        }
        tx.commit()?;
        Ok(count)
    }

    // ==================== Auto Reply Rules ====================

    pub fn list_auto_reply_rules(
        &self,
        rule_type: Option<&str>,
        enabled_only: bool,
    ) -> rusqlite::Result<Vec<AutoReplyRule>> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at
             FROM auto_reply_rules
             ORDER BY priority ASC, id ASC",
        )?;
        let all = stmt
            .query_map([], Self::row_to_auto_reply_rule)?
            .collect::<rusqlite::Result<Vec<AutoReplyRule>>>()?;

        let rt_f = rule_type.map(str::trim).filter(|s| !s.is_empty());
        Ok(all
            .into_iter()
            .filter(|r| {
                if enabled_only && !r.enabled {
                    return false;
                }
                if let Some(rt) = rt_f {
                    if r.rule_type != rt {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn get_auto_reply_rule(&self, id: i64) -> rusqlite::Result<Option<AutoReplyRule>> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at
             FROM auto_reply_rules WHERE id = ?1",
            params![id],
            Self::row_to_auto_reply_rule,
        )
        .optional()
    }

    pub fn create_auto_reply_rule(
        &self,
        req: &CreateAutoReplyRuleReq,
    ) -> rusqlite::Result<AutoReplyRule> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let match_mode = req
            .match_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("contains");
        let clean_keywords: Vec<String> = req
            .keywords
            .iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        let keywords_json =
            serde_json::to_string(&clean_keywords).unwrap_or_else(|_| "[]".to_string());
        let scope_json =
            serde_json::to_string(&req.account_scope).unwrap_or_else(|_| "[]".to_string());
        let active_hours = req.active_hours.as_deref().map(str::trim).unwrap_or("");
        let enabled = if req.enabled.unwrap_or(true) { 1 } else { 0 };
        let priority = req.priority.unwrap_or(100);

        conn.execute(
            "INSERT INTO auto_reply_rules (rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                req.rule_type.trim(),
                req.name.trim(),
                match_mode,
                keywords_json,
                req.reply_content.trim(),
                scope_json,
                active_hours,
                enabled,
                priority,
                now
            ],
        )?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at
             FROM auto_reply_rules WHERE id = ?1",
            params![id],
            Self::row_to_auto_reply_rule,
        )
    }

    pub fn update_auto_reply_rule(
        &self,
        id: i64,
        req: &UpdateAutoReplyRuleReq,
    ) -> rusqlite::Result<Option<AutoReplyRule>> {
        let conn = self.lock_conn();
        let existing = conn
            .query_row(
                "SELECT id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at
                 FROM auto_reply_rules WHERE id = ?1",
                params![id],
                Self::row_to_auto_reply_rule,
            )
            .optional()?;
        let Some(curr) = existing else {
            return Ok(None);
        };

        let rule_type = req
            .rule_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.rule_type);
        let name = req
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.name);
        let match_mode = req
            .match_mode
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.match_mode);
        let keywords: Vec<String> = match &req.keywords {
            Some(kws) => kws
                .iter()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect(),
            None => curr.keywords,
        };
        let keywords_json = serde_json::to_string(&keywords).unwrap_or_else(|_| "[]".to_string());
        let reply_content = req
            .reply_content
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&curr.reply_content);
        let scope = req.account_scope.as_ref().unwrap_or(&curr.account_scope);
        let scope_json = serde_json::to_string(scope).unwrap_or_else(|_| "[]".to_string());
        let active_hours = req
            .active_hours
            .as_deref()
            .map(str::trim)
            .unwrap_or(&curr.active_hours);
        let enabled = req.enabled.unwrap_or(curr.enabled);
        let priority = req.priority.unwrap_or(curr.priority);

        conn.execute(
            "UPDATE auto_reply_rules
             SET rule_type = ?1, name = ?2, match_mode = ?3, keywords_json = ?4, reply_content = ?5,
                 account_scope_json = ?6, active_hours = ?7, enabled = ?8, priority = ?9
             WHERE id = ?10",
            params![
                rule_type,
                name,
                match_mode,
                keywords_json,
                reply_content,
                scope_json,
                active_hours,
                if enabled { 1 } else { 0 },
                priority,
                id
            ],
        )?;

        conn.query_row(
            "SELECT id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at
             FROM auto_reply_rules WHERE id = ?1",
            params![id],
            Self::row_to_auto_reply_rule,
        )
        .optional()
    }

    pub fn delete_auto_reply_rule(&self, id: i64) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let affected = conn.execute("DELETE FROM auto_reply_rules WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // ==================== Buyer Profiles ====================

    const BUYER_SELECT_PREFIX: &'static str =
        "SELECT bp.id, bp.account_id, COALESCE(a.name, ''), bp.buyer_name, bp.tags_json,
                bp.notes, bp.is_blacklisted, bp.order_count, bp.total_spent, bp.updated_at
         FROM buyer_profiles bp
         LEFT JOIN accounts a ON bp.account_id = a.id";

    pub fn list_buyer_profiles(
        &self,
        account_id: Option<i64>,
        blacklisted_only: bool,
        keyword: Option<&str>,
    ) -> rusqlite::Result<Vec<BuyerProfile>> {
        let conn = self.lock_conn();
        let sql = format!(
            "{} ORDER BY bp.is_blacklisted DESC, bp.updated_at DESC, bp.id DESC",
            Self::BUYER_SELECT_PREFIX
        );
        let mut stmt = conn.prepare(&sql)?;
        let all = stmt
            .query_map([], Self::row_to_buyer_profile)?
            .collect::<rusqlite::Result<Vec<BuyerProfile>>>()?;

        let kw_lower = keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        Ok(all
            .into_iter()
            .filter(|b| {
                if let Some(aid) = account_id {
                    if b.account_id != aid {
                        return false;
                    }
                }
                if blacklisted_only && !b.is_blacklisted {
                    return false;
                }
                if let Some(ref kw) = kw_lower {
                    let matched = b.buyer_name.to_lowercase().contains(kw)
                        || b.notes.to_lowercase().contains(kw)
                        || b.account_name.to_lowercase().contains(kw)
                        || b.tags.iter().any(|t| t.to_lowercase().contains(kw));
                    if !matched {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn get_buyer_profile(
        &self,
        account_id: i64,
        buyer_name: &str,
    ) -> rusqlite::Result<Option<BuyerProfile>> {
        let conn = self.lock_conn();
        let sql = format!(
            "{} WHERE bp.account_id = ?1 AND bp.buyer_name = ?2",
            Self::BUYER_SELECT_PREFIX
        );
        conn.query_row(&sql, params![account_id, buyer_name.trim()], Self::row_to_buyer_profile)
            .optional()
    }

    pub fn is_buyer_blacklisted(
        &self,
        account_id: i64,
        buyer_name: &str,
    ) -> rusqlite::Result<bool> {
        let conn = self.lock_conn();
        let flag: Option<i64> = conn
            .query_row(
                "SELECT is_blacklisted FROM buyer_profiles WHERE account_id = ?1 AND buyer_name = ?2",
                params![account_id, buyer_name.trim()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(flag.unwrap_or(0) != 0)
    }

    pub fn upsert_buyer_profile(
        &self,
        account_id: i64,
        buyer_name: &str,
        req: &UpsertBuyerProfileReq,
    ) -> rusqlite::Result<BuyerProfile> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let trimmed_name = buyer_name.trim();
        let sql_get = format!(
            "{} WHERE bp.account_id = ?1 AND bp.buyer_name = ?2",
            Self::BUYER_SELECT_PREFIX
        );
        let existing = tx
            .query_row(&sql_get, params![account_id, trimmed_name], Self::row_to_buyer_profile)
            .optional()?;

        let (order_count, total_spent): (i64, f64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN status NOT IN ('closed') THEN final_price ELSE 0.0 END), 0.0)
             FROM orders
             WHERE account_id = ?1 AND buyer_name = ?2",
            params![account_id, trimmed_name],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        let tags: Vec<String> = match &req.tags {
            Some(ts) => ts
                .iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            None => existing.as_ref().map(|e| e.tags.clone()).unwrap_or_default(),
        };
        let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string());
        let notes = match &req.notes {
            Some(n) => n.trim().to_string(),
            None => existing.as_ref().map(|e| e.notes.clone()).unwrap_or_default(),
        };
        let is_blacklisted = req
            .is_blacklisted
            .unwrap_or_else(|| existing.as_ref().map(|e| e.is_blacklisted).unwrap_or(false));
        let now = Self::now_iso();

        tx.execute(
            "INSERT INTO buyer_profiles (account_id, buyer_name, tags_json, notes, is_blacklisted, order_count, total_spent, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(account_id, buyer_name) DO UPDATE SET
                tags_json = excluded.tags_json,
                notes = excluded.notes,
                is_blacklisted = excluded.is_blacklisted,
                order_count = excluded.order_count,
                total_spent = excluded.total_spent,
                updated_at = excluded.updated_at",
            params![
                account_id,
                trimmed_name,
                tags_json,
                notes,
                if is_blacklisted { 1 } else { 0 },
                order_count,
                total_spent,
                now
            ],
        )?;

        let saved = tx.query_row(
            &sql_get,
            params![account_id, trimmed_name],
            Self::row_to_buyer_profile,
        )?;
        tx.commit()?;
        Ok(saved)
    }

    // ==================== Client Settings ====================

    pub fn get_client_settings(&self) -> rusqlite::Result<ClientSettings> {
        let conn = self.lock_conn();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'client_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str::<ClientSettings>(&json).ok())
            .unwrap_or_default())
    }

    pub fn save_client_settings(
        &self,
        settings: &ClientSettings,
    ) -> rusqlite::Result<ClientSettings> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let json = serde_json::to_string(settings).unwrap_or_else(|_| "{}".to_string());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('client_settings', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(settings.clone())
    }

    // ==================== Audit Logs ====================

    pub fn add_audit_log(
        &self,
        category: &str,
        level: &str,
        account_id: Option<i64>,
        message: &str,
        detail_json: Option<&str>,
    ) -> rusqlite::Result<AuditLogRow> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO audit_logs (category, level, account_id, message, detail_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![category, level, account_id, message, detail_json, now],
        )?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT id, category, level, account_id, message, detail_json, created_at
             FROM audit_logs WHERE id = ?1",
            params![id],
            Self::row_to_audit_log,
        )
    }

    pub fn list_audit_logs(
        &self,
        category: Option<&str>,
        level: Option<&str>,
        limit: usize,
    ) -> rusqlite::Result<Vec<AuditLogRow>> {
        let conn = self.lock_conn();
        let capped_limit = limit.clamp(1, 500) as i64;
        let cat = category.map(str::trim).filter(|s| !s.is_empty());
        let lvl = level.map(str::trim).filter(|s| !s.is_empty());

        match (cat, lvl) {
            (Some(c), Some(l)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, category, level, account_id, message, detail_json, created_at
                     FROM audit_logs
                     WHERE category = ?1 AND level = ?2
                     ORDER BY id DESC LIMIT ?3",
                )?;
                let rows = stmt.query_map(params![c, l, capped_limit], Self::row_to_audit_log)?;
                rows.collect()
            }
            (Some(c), None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, category, level, account_id, message, detail_json, created_at
                     FROM audit_logs
                     WHERE category = ?1
                     ORDER BY id DESC LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![c, capped_limit], Self::row_to_audit_log)?;
                rows.collect()
            }
            (None, Some(l)) => {
                let mut stmt = conn.prepare(
                    "SELECT id, category, level, account_id, message, detail_json, created_at
                     FROM audit_logs
                     WHERE level = ?1
                     ORDER BY id DESC LIMIT ?2",
                )?;
                let rows = stmt.query_map(params![l, capped_limit], Self::row_to_audit_log)?;
                rows.collect()
            }
            (None, None) => {
                let mut stmt = conn.prepare(
                    "SELECT id, category, level, account_id, message, detail_json, created_at
                     FROM audit_logs
                     ORDER BY id DESC LIMIT ?1",
                )?;
                let rows = stmt.query_map(params![capped_limit], Self::row_to_audit_log)?;
                rows.collect()
            }
        }
    }

    pub fn clear_audit_logs(&self) -> rusqlite::Result<usize> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM audit_logs", [])
    }

    // ==================== Polish & Marketing Center ====================

    fn normalize_trigger_mode(trigger_mode: &str) -> &'static str {
        match trigger_mode.trim() {
            "batch" => "batch",
            "scheduled" => "scheduled",
            _ => "manual",
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_polish_log_in_conn(
        conn: &Connection,
        account_id: i64,
        account_name: &str,
        product_id: i64,
        product_title: &str,
        trigger_mode: &str,
        status: &str,
        message: &str,
        created_at: &str,
    ) -> rusqlite::Result<PolishLog> {
        conn.execute(
            "INSERT INTO polish_logs (account_id, product_id, product_title, trigger_mode, status, message, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                account_id,
                product_id,
                product_title,
                trigger_mode,
                status,
                message,
                created_at
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(PolishLog {
            id,
            account_id,
            account_name: account_name.to_string(),
            product_id,
            product_title: product_title.to_string(),
            trigger_mode: trigger_mode.to_string(),
            status: status.to_string(),
            message: message.to_string(),
            created_at: created_at.to_string(),
        })
    }

    pub fn polish_product(
        &self,
        product_id: i64,
        trigger_mode: &str,
        force: bool,
        interval_hours: u32,
    ) -> rusqlite::Result<PolishLog> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;

        let (account_id, account_name, title, polish_count, last_polished_at): (
            i64,
            String,
            String,
            i64,
            Option<String>,
        ) = tx.query_row(
            "SELECT p.account_id, COALESCE(a.name, ''), p.title, p.polish_count, p.last_polished_at
             FROM products p
             LEFT JOIN accounts a ON p.account_id = a.id
             WHERE p.id = ?1",
            params![product_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?;

        let mode = Self::normalize_trigger_mode(trigger_mode);
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();

        let log = if !force {
            if let Some(rem_mins) = Self::polish_cooldown_remaining_mins(
                last_polished_at.as_deref(),
                interval_hours,
                now_dt,
            ) {
                let msg = format!(
                    "冷却期内跳过（{}小时内已擦亮，距下次可擦亮约 {} 分钟）",
                    interval_hours, rem_mins
                );
                Self::insert_polish_log_in_conn(
                    &tx,
                    account_id,
                    &account_name,
                    product_id,
                    &title,
                    mode,
                    "skipped",
                    &msg,
                    &now,
                )?
            } else {
                let next_count = polish_count + 1;
                tx.execute(
                    "UPDATE products SET polish_count = ?1, last_polished_at = ?2 WHERE id = ?3",
                    params![next_count, now, product_id],
                )?;
                let msg = format!("擦亮成功（累计第 {} 次）", next_count);
                Self::insert_polish_log_in_conn(
                    &tx,
                    account_id,
                    &account_name,
                    product_id,
                    &title,
                    mode,
                    "success",
                    &msg,
                    &now,
                )?
            }
        } else {
            let next_count = polish_count + 1;
            tx.execute(
                "UPDATE products SET polish_count = ?1, last_polished_at = ?2 WHERE id = ?3",
                params![next_count, now, product_id],
            )?;
            let msg = format!("强制擦亮成功（累计第 {} 次）", next_count);
            Self::insert_polish_log_in_conn(
                &tx,
                account_id,
                &account_name,
                product_id,
                &title,
                mode,
                "success",
                &msg,
                &now,
            )?
        };

        tx.commit()?;
        Ok(log)
    }

    pub fn polish_products_batch(
        &self,
        account_id: Option<i64>,
        trigger_mode: &str,
        force: bool,
        interval_hours: u32,
        daily_limit: u32,
    ) -> rusqlite::Result<PolishBatchResult> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let mode = Self::normalize_trigger_mode(trigger_mode);
        let now_dt = Utc::now();
        let now = now_dt.to_rfc3339();
        let today_like = format!("{}%", now_dt.format("%Y-%m-%d"));

        let mut today_counts: HashMap<i64, u32> = HashMap::new();
        {
            let mut stmt = tx.prepare(
                "SELECT account_id, COUNT(*)
                 FROM polish_logs
                 WHERE status = 'success' AND created_at LIKE ?1
                 GROUP BY account_id",
            )?;
            let rows = stmt.query_map(params![today_like], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
            for item in rows {
                let (aid, cnt) = item?;
                today_counts.insert(aid, cnt.max(0) as u32);
            }
        }

        type CandidateRow = (i64, i64, String, String, i64, Option<String>);
        let candidates: Vec<CandidateRow> = if let Some(aid) = account_id {
            let mut stmt = tx.prepare(
                "SELECT p.id, p.account_id, COALESCE(a.name, ''), p.title, p.polish_count, p.last_polished_at
                 FROM products p
                 LEFT JOIN accounts a ON p.account_id = a.id
                 WHERE p.status = 'active' AND p.auto_polish != 0 AND p.account_id = ?1
                 ORDER BY (p.last_polished_at IS NOT NULL) ASC, p.last_polished_at ASC, p.id ASC",
            )?;
            let rows = stmt.query_map(params![aid], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            let mut stmt = tx.prepare(
                "SELECT p.id, p.account_id, COALESCE(a.name, ''), p.title, p.polish_count, p.last_polished_at
                 FROM products p
                 LEFT JOIN accounts a ON p.account_id = a.id
                 WHERE p.status = 'active' AND p.auto_polish != 0
                 ORDER BY (p.last_polished_at IS NOT NULL) ASC, p.last_polished_at ASC, p.id ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut logs = Vec::with_capacity(candidates.len());
        let mut polished_count = 0_usize;
        let mut skipped_count = 0_usize;

        for (pid, aid, acc_name, title, polish_count, last_polished_at) in candidates {
            let shop_today = *today_counts.get(&aid).unwrap_or(&0);
            if !force && daily_limit > 0 && shop_today >= daily_limit {
                let msg = format!("已达今日店铺擦亮上限（{}次），自动跳过", daily_limit);
                let log = Self::insert_polish_log_in_conn(
                    &tx, aid, &acc_name, pid, &title, mode, "skipped", &msg, &now,
                )?;
                logs.push(log);
                skipped_count += 1;
                continue;
            }

            if !force {
                if let Some(rem_mins) = Self::polish_cooldown_remaining_mins(
                    last_polished_at.as_deref(),
                    interval_hours,
                    now_dt,
                ) {
                    let msg = format!(
                        "冷却期内跳过（{}小时内已擦亮，距下次可擦亮约 {} 分钟）",
                        interval_hours, rem_mins
                    );
                    let log = Self::insert_polish_log_in_conn(
                        &tx, aid, &acc_name, pid, &title, mode, "skipped", &msg, &now,
                    )?;
                    logs.push(log);
                    skipped_count += 1;
                    continue;
                }
            }

            let next_count = polish_count + 1;
            tx.execute(
                "UPDATE products SET polish_count = ?1, last_polished_at = ?2 WHERE id = ?3",
                params![next_count, now, pid],
            )?;
            let msg = if force {
                format!("强制批量擦亮成功（累计第 {} 次）", next_count)
            } else {
                format!("批量擦亮成功（累计第 {} 次）", next_count)
            };
            let log = Self::insert_polish_log_in_conn(
                &tx, aid, &acc_name, pid, &title, mode, "success", &msg, &now,
            )?;
            logs.push(log);
            polished_count += 1;
            *today_counts.entry(aid).or_insert(0) += 1;
        }

        let message = if logs.is_empty() {
            "当前没有可擦亮的在售商品（请确认商品状态为在售且已开启参与自动擦亮）".to_string()
        } else {
            format!(
                "批量擦亮完成：成功 {} 件，跳过 {} 件",
                polished_count, skipped_count
            )
        };

        tx.commit()?;
        Ok(PolishBatchResult {
            ok: true,
            polished_count,
            skipped_count,
            logs,
            message,
        })
    }

    pub fn list_polish_logs(
        &self,
        account_id: Option<i64>,
        limit: usize,
    ) -> rusqlite::Result<Vec<PolishLog>> {
        let conn = self.lock_conn();
        let capped_limit = limit.clamp(1, 500) as i64;
        if let Some(aid) = account_id {
            let mut stmt = conn.prepare(
                "SELECT pl.id, pl.account_id, COALESCE(a.name, ''), pl.product_id, pl.product_title,
                        pl.trigger_mode, pl.status, pl.message, pl.created_at
                 FROM polish_logs pl
                 LEFT JOIN accounts a ON pl.account_id = a.id
                 WHERE pl.account_id = ?1
                 ORDER BY pl.id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![aid, capped_limit], Self::row_to_polish_log)?;
            rows.collect()
        } else {
            let mut stmt = conn.prepare(
                "SELECT pl.id, pl.account_id, COALESCE(a.name, ''), pl.product_id, pl.product_title,
                        pl.trigger_mode, pl.status, pl.message, pl.created_at
                 FROM polish_logs pl
                 LEFT JOIN accounts a ON pl.account_id = a.id
                 ORDER BY pl.id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![capped_limit], Self::row_to_polish_log)?;
            rows.collect()
        }
    }

    pub fn clear_polish_logs(&self) -> rusqlite::Result<usize> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM polish_logs", [])
    }

    pub fn batch_adjust_prices(&self, req: &BatchPriceReq) -> rusqlite::Result<BatchPriceResult> {
        let mode = req.mode.trim();
        if !matches!(mode, "percent" | "fixed_delta" | "set_coin_discount") {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "unsupported batch price mode: {mode}"
            )));
        }

        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;

        let all_sql = format!(
            "SELECT {} FROM products ORDER BY id ASC",
            Self::PRODUCT_SELECT_COLS
        );
        let all_products: Vec<Product> = {
            let mut stmt = tx.prepare(&all_sql)?;
            let rows = stmt.query_map([], Self::row_to_product)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let id_filter: Option<HashSet<i64>> = req
            .product_ids
            .as_ref()
            .filter(|ids| !ids.is_empty())
            .map(|ids| ids.iter().copied().collect());

        let targets: Vec<Product> = all_products
            .into_iter()
            .filter(|p| {
                if let Some(aid) = req.account_id {
                    if p.account_id != aid {
                        return false;
                    }
                }
                if let Some(ref set) = id_filter {
                    if !set.contains(&p.id) {
                        return false;
                    }
                }
                true
            })
            .collect();

        let select_one_sql = format!(
            "SELECT {} FROM products WHERE id = ?1",
            Self::PRODUCT_SELECT_COLS
        );
        let mut updated_products = Vec::with_capacity(targets.len());

        for prod in targets {
            match mode {
                "percent" => {
                    let factor = 1.0 + (req.value / 100.0);
                    let new_price = Self::round_money(prod.price * factor).max(0.01);
                    let new_min_price = if prod.min_price > new_price {
                        new_price
                    } else {
                        prod.min_price.max(0.0)
                    };
                    tx.execute(
                        "UPDATE products SET price = ?1, min_price = ?2 WHERE id = ?3",
                        params![new_price, new_min_price, prod.id],
                    )?;
                }
                "fixed_delta" => {
                    let new_price = Self::round_money(prod.price + req.value).max(0.01);
                    let new_min_price = if prod.min_price > new_price {
                        new_price
                    } else {
                        prod.min_price.max(0.0)
                    };
                    tx.execute(
                        "UPDATE products SET price = ?1, min_price = ?2 WHERE id = ?3",
                        params![new_price, new_min_price, prod.id],
                    )?;
                }
                "set_coin_discount" => {
                    let discount = (req.value.round() as i32).clamp(0, 30);
                    tx.execute(
                        "UPDATE products SET xianyu_coin_discount = ?1 WHERE id = ?2",
                        params![discount, prod.id],
                    )?;
                }
                _ => unreachable!(),
            }

            if let Some(updated) = tx
                .query_row(&select_one_sql, params![prod.id], Self::row_to_product)
                .optional()?
            {
                updated_products.push(updated);
            }
        }

        tx.commit()?;
        Ok(BatchPriceResult {
            ok: true,
            updated_count: updated_products.len(),
            products: updated_products,
        })
    }

    pub fn get_marketing_config(&self) -> rusqlite::Result<MarketingConfig> {
        let conn = self.lock_conn();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'marketing_config'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str::<MarketingConfig>(&json).ok())
            .unwrap_or_default())
    }

    pub fn save_marketing_config(
        &self,
        config: &MarketingConfig,
    ) -> rusqlite::Result<MarketingConfig> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('marketing_config', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(config.clone())
    }

    pub fn get_marketing_stats(&self) -> rusqlite::Result<MarketingStats> {
        let cfg = self.get_marketing_config()?;
        let conn = self.lock_conn();
        let now_dt = Utc::now();
        let today_like = format!("{}%", now_dt.format("%Y-%m-%d"));

        let total_polished_today: i64 = conn.query_row(
            "SELECT COUNT(*) FROM polish_logs WHERE status = 'success' AND created_at LIKE ?1",
            params![today_like],
            |r| r.get(0),
        )?;
        let total_polished_all: i64 = conn.query_row(
            "SELECT COUNT(*) FROM polish_logs WHERE status = 'success'",
            [],
            |r| r.get(0),
        )?;

        let eligible_for_polish: i64 = {
            let mut stmt = conn.prepare(
                "SELECT last_polished_at FROM products WHERE status = 'active' AND auto_polish != 0",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, Option<String>>(0))?;
            let mut count = 0_i64;
            for item in rows {
                let last = item?;
                if Self::polish_cooldown_remaining_mins(
                    last.as_deref(),
                    cfg.polish_interval_hours,
                    now_dt,
                )
                .is_none()
                {
                    count += 1;
                }
            }
            count
        };

        let pending_receipt_orders: i64 = conn.query_row(
            "SELECT COUNT(*) FROM orders WHERE status = 'shipped'",
            [],
            |r| r.get(0),
        )?;
        let pending_flower_orders: i64 = conn.query_row(
            "SELECT COUNT(*) FROM orders WHERE status IN ('shipped', 'completed') AND evaluated = 0",
            [],
            |r| r.get(0),
        )?;

        Ok(MarketingStats {
            total_polished_today,
            total_polished_all,
            eligible_for_polish,
            pending_receipt_orders,
            pending_flower_orders,
            auto_polish_enabled: cfg.auto_polish_enabled,
        })
    }

    // ==================== Compliance Config ====================

    pub fn get_compliance_config(&self) -> rusqlite::Result<ComplianceConfig> {
        let conn = self.lock_conn();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'compliance_config'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str::<ComplianceConfig>(&json).ok())
            .unwrap_or_default())
    }

    pub fn save_compliance_config(
        &self,
        config: &ComplianceConfig,
    ) -> rusqlite::Result<ComplianceConfig> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('compliance_config', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(config.clone())
    }

    // ==================== Backup Export / Import ====================

    pub fn export_backup(&self) -> rusqlite::Result<BackupPayload> {
        let accounts = self.list_accounts()?;
        let products = self.list_products(None)?;
        let ai_config = self.get_stored_ai_config()?;
        let compliance_config = self.get_compliance_config()?;
        let orders = self.list_orders(&OrderFilter::default())?;
        let quick_replies = self.list_quick_replies(None, None)?;
        let auto_reply_rules = self.list_auto_reply_rules(None, false)?;
        let buyer_profiles = self.list_buyer_profiles(None, false, None)?;
        let client_settings = self.get_client_settings()?;
        let marketing_config = self.get_marketing_config()?;
        Ok(BackupPayload {
            version: "3.1.0".to_string(),
            exported_at: Self::now_iso(),
            accounts,
            products,
            ai_config,
            compliance_config,
            orders,
            quick_replies,
            auto_reply_rules,
            buyer_profiles,
            client_settings,
            marketing_config: Some(marketing_config),
        })
    }

    pub fn import_backup(&self, payload: &BackupPayload) -> rusqlite::Result<(usize, usize)> {
        let conn = self.lock_conn();
        let tx = conn.unchecked_transaction()?;
        let now = Self::now_iso();

        let mut acc_count = 0_usize;
        let mut prod_count = 0_usize;

        if !payload.accounts.is_empty() {
            tx.execute("DELETE FROM products", [])?;
            tx.execute("DELETE FROM accounts", [])?;
            for acc in &payload.accounts {
                let created_at = if acc.created_at.trim().is_empty() {
                    now.as_str()
                } else {
                    acc.created_at.as_str()
                };
                let updated_at = if acc.updated_at.trim().is_empty() {
                    now.as_str()
                } else {
                    acc.updated_at.as_str()
                };
                tx.execute(
                    "INSERT INTO accounts (id, name, remark, proxy_url, cookie, ai_enabled, auto_deliver, slot_index, created_at, updated_at, goofish_nick, goofish_uid)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        acc.id,
                        acc.name.trim(),
                        acc.remark.trim(),
                        acc.proxy_url.trim(),
                        acc.cookie.trim(),
                        if acc.ai_enabled { 1 } else { 0 },
                        if acc.auto_deliver { 1 } else { 0 },
                        acc.slot_index.clamp(1, 50),
                        created_at,
                        updated_at,
                        acc.goofish_nick.as_deref(),
                        acc.goofish_uid.as_deref()
                    ],
                )?;
                acc_count += 1;
            }
        }

        let valid_account_ids: HashSet<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM accounts")?;
            let ids = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            ids.collect::<rusqlite::Result<HashSet<i64>>>()?
        };

        if !payload.products.is_empty() {
            if payload.accounts.is_empty() {
                tx.execute("DELETE FROM products", [])?;
            }

            for prod in &payload.products {
                if !valid_account_ids.contains(&prod.account_id) {
                    continue;
                }
                let created_at = if prod.created_at.trim().is_empty() {
                    now.as_str()
                } else {
                    prod.created_at.as_str()
                };
                let status = if prod.status.trim() == "paused" {
                    "paused"
                } else {
                    "active"
                };
                let prod_source = match prod.source.trim() {
                    "real_sync" => "real_sync",
                    "demo" => "demo",
                    _ => "manual",
                };
                tx.execute(
                    "INSERT INTO products (id, account_id, title, price, min_price, stock, description, delivery_content, status, created_at, polish_count, last_polished_at, auto_polish, xianyu_coin_discount, external_item_id, pic_url, source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                    params![
                        prod.id,
                        prod.account_id,
                        prod.title.trim(),
                        prod.price.max(0.0),
                        prod.min_price.clamp(0.0, prod.price.max(0.0)),
                        prod.stock.max(0),
                        prod.description.trim(),
                        prod.delivery_content.trim(),
                        status,
                        created_at,
                        prod.polish_count.max(0),
                        prod.last_polished_at.as_deref(),
                        if prod.auto_polish { 1 } else { 0 },
                        prod.xianyu_coin_discount.clamp(0, 30),
                        prod.external_item_id.as_deref(),
                        prod.pic_url.as_deref(),
                        prod_source
                    ],
                )?;
                prod_count += 1;
            }
        }

        if !payload.quick_replies.is_empty() {
            tx.execute("DELETE FROM quick_replies", [])?;
            for qr in &payload.quick_replies {
                let created_at = if qr.created_at.trim().is_empty() {
                    now.as_str()
                } else {
                    qr.created_at.as_str()
                };
                tx.execute(
                    "INSERT INTO quick_replies (id, group_name, title, content, shortcut, sort_order, use_count, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        qr.id,
                        qr.group_name.trim(),
                        qr.title.trim(),
                        qr.content.trim(),
                        qr.shortcut.trim(),
                        qr.sort_order,
                        qr.use_count.max(0),
                        created_at
                    ],
                )?;
            }
        }

        if !payload.auto_reply_rules.is_empty() {
            tx.execute("DELETE FROM auto_reply_rules", [])?;
            for rule in &payload.auto_reply_rules {
                let created_at = if rule.created_at.trim().is_empty() {
                    now.as_str()
                } else {
                    rule.created_at.as_str()
                };
                let kw_json =
                    serde_json::to_string(&rule.keywords).unwrap_or_else(|_| "[]".to_string());
                let scope_json =
                    serde_json::to_string(&rule.account_scope).unwrap_or_else(|_| "[]".to_string());
                tx.execute(
                    "INSERT INTO auto_reply_rules (id, rule_type, name, match_mode, keywords_json, reply_content, account_scope_json, active_hours, enabled, priority, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        rule.id,
                        rule.rule_type.trim(),
                        rule.name.trim(),
                        rule.match_mode.trim(),
                        kw_json,
                        rule.reply_content.trim(),
                        scope_json,
                        rule.active_hours.trim(),
                        if rule.enabled { 1 } else { 0 },
                        rule.priority,
                        created_at
                    ],
                )?;
            }
        }

        if !payload.buyer_profiles.is_empty() {
            tx.execute("DELETE FROM buyer_profiles", [])?;
            for bp in &payload.buyer_profiles {
                if !valid_account_ids.contains(&bp.account_id) {
                    continue;
                }
                let updated_at = if bp.updated_at.trim().is_empty() {
                    now.as_str()
                } else {
                    bp.updated_at.as_str()
                };
                let tags_json =
                    serde_json::to_string(&bp.tags).unwrap_or_else(|_| "[]".to_string());
                tx.execute(
                    "INSERT INTO buyer_profiles (account_id, buyer_name, tags_json, notes, is_blacklisted, order_count, total_spent, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(account_id, buyer_name) DO UPDATE SET
                        tags_json = excluded.tags_json,
                        notes = excluded.notes,
                        is_blacklisted = excluded.is_blacklisted,
                        order_count = excluded.order_count,
                        total_spent = excluded.total_spent,
                        updated_at = excluded.updated_at",
                    params![
                        bp.account_id,
                        bp.buyer_name.trim(),
                        tags_json,
                        bp.notes.trim(),
                        if bp.is_blacklisted { 1 } else { 0 },
                        bp.order_count.max(0),
                        bp.total_spent.max(0.0),
                        updated_at
                    ],
                )?;
            }
        }

        if !payload.orders.is_empty() {
            let valid_product_ids: HashSet<i64> = {
                let mut stmt = tx.prepare("SELECT id FROM products")?;
                let ids = stmt.query_map([], |r| r.get::<_, i64>(0))?;
                ids.collect::<rusqlite::Result<HashSet<i64>>>()?
            };
            let valid_conv_ids: HashSet<i64> = {
                let mut stmt = tx.prepare("SELECT id FROM conversations")?;
                let ids = stmt.query_map([], |r| r.get::<_, i64>(0))?;
                ids.collect::<rusqlite::Result<HashSet<i64>>>()?
            };
            tx.execute("DELETE FROM orders", [])?;
            for o in &payload.orders {
                if !valid_account_ids.contains(&o.account_id) {
                    continue;
                }
                let prod_id = o.product_id.filter(|pid| valid_product_ids.contains(pid));
                let conv_id = o.conversation_id.filter(|cid| valid_conv_ids.contains(cid));
                let created_at = if o.created_at.trim().is_empty() {
                    now.as_str()
                } else {
                    o.created_at.as_str()
                };
                let updated_at = if o.updated_at.trim().is_empty() {
                    now.as_str()
                } else {
                    o.updated_at.as_str()
                };
                tx.execute(
                    "INSERT INTO orders (id, order_no, account_id, conversation_id, product_id, buyer_name, product_title, original_price, final_price, status, express_company, tracking_no, remark, reminded_pay, evaluated, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                    params![
                        o.id,
                        o.order_no.trim(),
                        o.account_id,
                        conv_id,
                        prod_id,
                        o.buyer_name.trim(),
                        o.product_title.trim(),
                        o.original_price.max(0.0),
                        o.final_price.max(0.0),
                        o.status.trim(),
                        o.express_company.trim(),
                        o.tracking_no.trim(),
                        o.remark.trim(),
                        if o.reminded_pay { 1 } else { 0 },
                        if o.evaluated { 1 } else { 0 },
                        created_at,
                        updated_at
                    ],
                )?;
            }
        }

        let ai_json =
            serde_json::to_string(&payload.ai_config).unwrap_or_else(|_| "{}".to_string());
        tx.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('ai_config', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![ai_json, now],
        )?;

        let comp_json =
            serde_json::to_string(&payload.compliance_config).unwrap_or_else(|_| "{}".to_string());
        tx.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('compliance_config', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![comp_json, now],
        )?;

        let cs_json =
            serde_json::to_string(&payload.client_settings).unwrap_or_else(|_| "{}".to_string());
        tx.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('client_settings', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![cs_json, now],
        )?;

        if let Some(ref mc) = payload.marketing_config {
            let mc_json = serde_json::to_string(mc).unwrap_or_else(|_| "{}".to_string());
            tx.execute(
                "INSERT INTO settings (key, value, updated_at)
                 VALUES ('marketing_config', ?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![mc_json, now],
            )?;
        }

        tx.commit()?;
        Ok((acc_count, prod_count))
    }

    // ==================== Settings / AI Config & Service API Key ====================

    pub fn is_service_api_key_env_overridden() -> bool {
        std::env::var("XIANYU_SERVICE_API_KEY")
            .ok()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    }

    fn generate_service_api_key() -> String {
        let mut bytes = [0u8; 16];
        rand::thread_rng().fill(&mut bytes);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("xyhub_{hex}")
    }

    pub fn get_or_init_service_api_key(&self) -> rusqlite::Result<ServiceKeyInfo> {
        if let Ok(env_key) = std::env::var("XIANYU_SERVICE_API_KEY") {
            let trimmed = env_key.trim();
            if !trimmed.is_empty() {
                return Ok(ServiceKeyInfo {
                    api_key: trimmed.to_string(),
                    source: "env".to_string(),
                });
            }
        }

        let conn = self.lock_conn();
        let existing: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'service_api_key'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(key) = existing {
            let trimmed = key.trim();
            if !trimmed.is_empty() {
                return Ok(ServiceKeyInfo {
                    api_key: trimmed.to_string(),
                    source: "db".to_string(),
                });
            }
        }

        let new_key = Self::generate_service_api_key();
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('service_api_key', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![new_key, now],
        )?;

        Ok(ServiceKeyInfo {
            api_key: new_key,
            source: "db".to_string(),
        })
    }

    pub fn rotate_service_api_key(&self) -> Result<ServiceKeyInfo, String> {
        if Self::is_service_api_key_env_overridden() {
            return Err(
                "当前正在使用环境变量 XIANYU_SERVICE_API_KEY，无法在线轮换；请修改环境变量后重启服务"
                    .to_string(),
            );
        }

        let conn = self.lock_conn();
        let new_key = Self::generate_service_api_key();
        let now = Self::now_iso();
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('service_api_key', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![new_key, now],
        )
        .map_err(|e| format!("database error: {e}"))?;

        Ok(ServiceKeyInfo {
            api_key: new_key,
            source: "db".to_string(),
        })
    }

    pub fn get_stored_ai_config(&self) -> rusqlite::Result<AIConfig> {
        let conn = self.lock_conn();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'ai_config'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str::<AIConfig>(&json).ok())
            .unwrap_or_default())
    }

    pub fn get_ai_config(&self) -> rusqlite::Result<AIConfig> {
        let base = self.get_stored_ai_config()?;
        Ok(base.apply_env_overrides())
    }

    pub fn save_ai_config(&self, config: &AIConfig) -> rusqlite::Result<AIConfig> {
        let conn = self.lock_conn();
        let now = Self::now_iso();
        let json = serde_json::to_string(config).unwrap_or_else(|_| "{}".to_string());
        conn.execute(
            "INSERT INTO settings (key, value, updated_at)
             VALUES ('ai_config', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(config.clone())
    }

    // ==================== Stats & Analytics ====================

    pub fn get_db_stats(&self) -> rusqlite::Result<DbStats> {
        let conn = self.lock_conn();
        let total_accounts: i64 =
            conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
        let ai_enabled_accounts: i64 = conn.query_row(
            "SELECT COUNT(*) FROM accounts WHERE ai_enabled != 0",
            [],
            |r| r.get(0),
        )?;
        let total_conversations: i64 =
            conn.query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0))?;
        let unread_messages: i64 = conn.query_row(
            "SELECT COALESCE(SUM(unread_count), 0) FROM conversations",
            [],
            |r| r.get(0),
        )?;
        let total_messages: i64 =
            conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
        let ai_replies: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE sender_type = 'ai'",
            [],
            |r| r.get(0),
        )?;

        Ok(DbStats {
            total_accounts: total_accounts.max(0) as usize,
            ai_enabled_accounts: ai_enabled_accounts.max(0) as usize,
            total_conversations: total_conversations.max(0) as usize,
            unread_messages,
            total_messages,
            ai_replies,
        })
    }

    pub fn get_analytics(&self) -> rusqlite::Result<AnalyticsReport> {
        let conn = self.lock_conn();
        let today_like = format!("{}%", Self::today_prefix());

        let total_conversations: i64 =
            conn.query_row("SELECT COUNT(*) FROM conversations", [], |r| r.get(0))?;
        let today_conversations: i64 = conn.query_row(
            "SELECT COUNT(*) FROM conversations WHERE updated_at LIKE ?1",
            params![today_like],
            |r| r.get(0),
        )?;
        let needs_reply_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM conversations WHERE needs_reply != 0",
            [],
            |r| r.get(0),
        )?;
        let unread_messages: i64 = conn.query_row(
            "SELECT COALESCE(SUM(unread_count), 0) FROM conversations",
            [],
            |r| r.get(0),
        )?;

        let total_orders: i64 =
            conn.query_row("SELECT COUNT(*) FROM orders", [], |r| r.get(0))?;
        let (paid_orders, total_gmv): (i64, f64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(final_price), 0.0)
             FROM orders
             WHERE status IN ('pending_shipment', 'shipped', 'completed')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (today_paid_orders, today_gmv): (i64, f64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(final_price), 0.0)
             FROM orders
             WHERE status IN ('pending_shipment', 'shipped', 'completed') AND updated_at LIKE ?1",
            params![today_like],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

        let ai_replies: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE sender_type = 'ai' AND engine_mode NOT LIKE 'auto_rule%' AND is_recalled = 0",
            [],
            |r| r.get(0),
        )?;
        let rule_replies: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE sender_type = 'ai' AND engine_mode LIKE 'auto_rule%' AND is_recalled = 0",
            [],
            |r| r.get(0),
        )?;
        let human_replies: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE sender_type = 'human' AND is_recalled = 0",
            [],
            |r| r.get(0),
        )?;

        let total_seller_replies = ai_replies + rule_replies + human_replies;
        let auto_reply_rate = if total_seller_replies > 0 {
            (((ai_replies + rule_replies) as f64) / (total_seller_replies as f64) * 1000.0).round()
                / 10.0
        } else {
            0.0
        };
        let conversion_rate = if total_conversations > 0 {
            ((paid_orders as f64) / (total_conversations as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let blacklisted_buyers: i64 = conn.query_row(
            "SELECT COUNT(*) FROM buyer_profiles WHERE is_blacklisted != 0",
            [],
            |r| r.get(0),
        )?;

        let count_status = |st: &str| -> rusqlite::Result<i64> {
            conn.query_row(
                "SELECT COUNT(*) FROM orders WHERE status = ?1",
                params![st],
                |r| r.get(0),
            )
        };
        let order_status_breakdown = OrderStatusBreakdown {
            pending_payment: count_status("pending_payment")?,
            pending_shipment: count_status("pending_shipment")?,
            shipped: count_status("shipped")?,
            refunding: count_status("refunding")?,
            completed: count_status("completed")?,
            closed: count_status("closed")?,
        };

        let top_quick_replies: Vec<QuickReplyRankItem> = {
            let mut stmt = conn.prepare(
                "SELECT id, group_name, title, shortcut, use_count
                 FROM quick_replies
                 ORDER BY use_count DESC, sort_order ASC, id ASC
                 LIMIT 10",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(QuickReplyRankItem {
                    id: r.get(0)?,
                    group_name: r.get(1)?,
                    title: r.get(2)?,
                    shortcut: r.get(3)?,
                    use_count: r.get(4)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let shop_stats: Vec<ShopAnalytics> = {
            let mut stmt = conn.prepare(
                "SELECT a.id, a.name,
                    (SELECT COUNT(*) FROM conversations c WHERE c.account_id = a.id) AS total_convs,
                    (SELECT COUNT(*) FROM conversations c WHERE c.account_id = a.id AND c.updated_at LIKE ?1) AS today_convs,
                    (SELECT COUNT(*) FROM conversations c WHERE c.account_id = a.id AND c.needs_reply != 0) AS needs_reply,
                    (SELECT COALESCE(SUM(c.unread_count), 0) FROM conversations c WHERE c.account_id = a.id) AS unread_msgs,
                    (SELECT COUNT(*) FROM orders o WHERE o.account_id = a.id) AS order_cnt,
                    (SELECT COUNT(*) FROM orders o WHERE o.account_id = a.id AND o.status IN ('pending_shipment', 'shipped', 'completed')) AS paid_cnt,
                    (SELECT COALESCE(SUM(o.final_price), 0.0) FROM orders o WHERE o.account_id = a.id AND o.status IN ('pending_shipment', 'shipped', 'completed')) AS gmv,
                    (SELECT COUNT(*) FROM messages m INNER JOIN conversations c ON m.conversation_id = c.id WHERE c.account_id = a.id AND m.sender_type = 'ai' AND m.is_recalled = 0) AS ai_cnt,
                    (SELECT COUNT(*) FROM messages m INNER JOIN conversations c ON m.conversation_id = c.id WHERE c.account_id = a.id AND m.sender_type = 'human' AND m.is_recalled = 0) AS human_cnt
                 FROM accounts a
                 ORDER BY a.slot_index ASC, a.id ASC",
            )?;
            let rows = stmt.query_map(params![today_like], |r| {
                Ok(ShopAnalytics {
                    account_id: r.get(0)?,
                    account_name: r.get(1)?,
                    total_conversations: r.get(2)?,
                    today_conversations: r.get(3)?,
                    needs_reply_count: r.get(4)?,
                    unread_messages: r.get(5)?,
                    order_count: r.get(6)?,
                    paid_order_count: r.get(7)?,
                    gmv: r.get(8)?,
                    ai_replies: r.get(9)?,
                    human_replies: r.get(10)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        Ok(AnalyticsReport {
            today_conversations,
            total_conversations,
            needs_reply_count,
            unread_messages,
            total_orders,
            paid_orders,
            today_paid_orders,
            total_gmv,
            today_gmv,
            conversion_rate,
            ai_replies,
            rule_replies,
            human_replies,
            auto_reply_rate,
            blacklisted_buyers,
            order_status_breakdown,
            top_quick_replies,
            shop_stats,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn open_temp_db() -> (TempDir, Database) {
        let dir = TempDir::new().expect("temp dir");
        let db = Database::open(&dir.path().join("test.db")).expect("open db");
        (dir, db)
    }

    #[test]
    fn test_seed_1to1_business_entities() {
        let (_dir, db) = open_temp_db();

        assert_eq!(db.list_accounts().unwrap().len(), 5);
        assert_eq!(db.list_products(None).unwrap().len(), 4);
        assert_eq!(db.list_conversations(None).unwrap().len(), 3);

        let orders = db.list_orders(&OrderFilter::default()).unwrap();
        assert_eq!(orders.len(), 4);
        assert!(orders.iter().any(|o| o.status == "pending_payment"));
        assert!(orders.iter().any(|o| o.status == "pending_shipment"));
        assert!(orders.iter().any(|o| o.status == "shipped"));
        assert!(orders.iter().any(|o| o.status == "refunding"));

        let qrs = db.list_quick_replies(None, None).unwrap();
        assert_eq!(qrs.len(), 9);
        assert_eq!(db.list_quick_reply_groups().unwrap().len(), 3);

        let rules = db.list_auto_reply_rules(None, false).unwrap();
        assert_eq!(rules.len(), 4);
        assert!(rules.iter().any(|r| r.rule_type == "welcome"));
        assert!(rules.iter().any(|r| r.rule_type == "keyword"));
        assert!(rules.iter().any(|r| r.rule_type == "night_duty"));

        let buyers = db.list_buyer_profiles(None, false, None).unwrap();
        assert_eq!(buyers.len(), 4);
        assert!(db.is_buyer_blacklisted(3, "恶意薅羊毛测试号").unwrap());

        let cs = db.get_client_settings().unwrap();
        assert!(cs.sound_enabled);
        assert_eq!(cs.send_hotkey, "enter");
    }

    #[test]
    fn test_orders_quick_replies_rules_buyers_and_recall_crud() {
        let (_dir, db) = open_temp_db();

        // Conversation pin/star/agent & message recall
        let convs = db.list_conversations(None).unwrap();
        let cid = convs[0].id;
        let updated_conv = db
            .update_conversation(
                cid,
                &UpdateConversationReq {
                    is_pinned: Some(true),
                    is_starred: Some(true),
                    needs_reply: Some(false),
                    assigned_agent: Some("金牌客服".to_string()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert!(updated_conv.is_pinned);
        assert!(updated_conv.is_starred);
        assert!(!updated_conv.needs_reply);
        assert_eq!(updated_conv.assigned_agent, "金牌客服");

        let card_msg = db
            .add_message_full(
                cid,
                "human",
                "product_card",
                "推荐商品卡",
                "manual",
                "human",
                false,
                None,
                None,
                Some(r#"{"product_id":1}"#),
            )
            .unwrap();
        assert_eq!(card_msg.msg_type, "product_card");
        assert!(!card_msg.is_recalled);

        let recalled = db.recall_message(cid, card_msg.id).unwrap().unwrap();
        assert!(recalled.is_recalled);
        assert_eq!(recalled.msg_type, "recalled");

        // Order lifecycle
        let created = db
            .create_order(&CreateOrderReq {
                order_no: None,
                account_id: 1,
                conversation_id: Some(cid),
                product_id: Some(1),
                buyer_name: "新测试买家".to_string(),
                product_title: "测试商品".to_string(),
                original_price: 99.0,
                final_price: Some(88.0),
                status: None,
                express_company: None,
                tracking_no: None,
                remark: None,
            })
            .unwrap();
        assert_eq!(created.status, "pending_payment");
        let repriced = db
            .change_order_price(created.id, 79.0, Some("老客优惠"))
            .unwrap()
            .unwrap();
        assert!((repriced.final_price - 79.0).abs() < 1e-6);
        let reminded = db.mark_order_reminded_pay(created.id).unwrap().unwrap();
        assert!(reminded.reminded_pay);
        let shipped = db
            .ship_order(created.id, "顺丰速运", "SF1234567890", Some("已发"))
            .unwrap()
            .unwrap();
        assert_eq!(shipped.status, "shipped");
        assert_eq!(shipped.tracking_no, "SF1234567890");
        let rated = db.rate_order(created.id, Some("五星好评")).unwrap().unwrap();
        assert!(rated.evaluated);
        assert_eq!(rated.status, "completed");

        // Buyer profile stats auto-synced
        let bp = db.get_buyer_profile(1, "新测试买家").unwrap().unwrap();
        assert_eq!(bp.order_count, 1);
        assert!((bp.total_spent - 79.0).abs() < 1e-6);

        // Quick reply CRUD & use increment
        let qr = db
            .create_quick_reply(&CreateQuickReplyReq {
                group_name: "测试组".to_string(),
                title: "测试话术".to_string(),
                content: "你好测试".to_string(),
                shortcut: Some("/test".to_string()),
                sort_order: None,
            })
            .unwrap();
        let used = db.increment_quick_reply_use(qr.id).unwrap().unwrap();
        assert_eq!(used.use_count, 1);
        assert!(db.delete_quick_reply(qr.id).unwrap());

        // Auto reply rule CRUD
        let rule = db
            .create_auto_reply_rule(&CreateAutoReplyRuleReq {
                rule_type: "keyword".to_string(),
                name: "正则测试".to_string(),
                match_mode: Some("regex".to_string()),
                keywords: vec![r"最低\d+".to_string()],
                reply_content: "底价不刀哦".to_string(),
                account_scope: vec![1],
                active_hours: Some("09:00-22:00".to_string()),
                enabled: Some(true),
                priority: Some(5),
            })
            .unwrap();
        assert_eq!(rule.match_mode, "regex");
        assert_eq!(rule.account_scope, vec![1]);
        assert!(db.delete_auto_reply_rule(rule.id).unwrap());

        // Analytics & Backup roundtrip
        let analytics = db.get_analytics().unwrap();
        assert!(analytics.total_orders >= 5);
        assert_eq!(analytics.shop_stats.len(), 5);
        assert!(!analytics.top_quick_replies.is_empty());

        let backup = db.export_backup().unwrap();
        assert_eq!(backup.accounts.len(), 5);
        assert_eq!(backup.products.len(), 4);
        assert_eq!(backup.quick_replies.len(), 9);
        assert!(backup.marketing_config.is_some());
        let (acc_n, prod_n) = db.import_backup(&backup).unwrap();
        assert_eq!(acc_n, 5);
        assert_eq!(prod_n, 4);
    }

    #[test]
    fn test_marketing_polish_batch_price_and_with_conn() {
        let (_dir, db) = open_temp_db();

        // 1. with_conn 辅助可用
        let cnt = db
            .with_conn(|conn| conn.query_row("SELECT COUNT(*) FROM products", [], |r| r.get::<_, i64>(0)))
            .unwrap();
        assert_eq!(cnt, 4);

        // 2. 营销配置读写与默认值
        let default_mc = db.get_marketing_config().unwrap();
        assert!(!default_mc.auto_polish_enabled);
        assert_eq!(default_mc.polish_interval_hours, 24);
        assert_eq!(default_mc.polish_daily_limit, 50);

        let mut custom_mc = default_mc.clone();
        custom_mc.auto_polish_enabled = true;
        custom_mc.polish_time = "10:15".to_string();
        custom_mc.default_coin_discount = 10;
        let saved_mc = db.save_marketing_config(&custom_mc).unwrap();
        assert!(saved_mc.auto_polish_enabled);
        assert_eq!(db.get_marketing_config().unwrap().polish_time, "10:15");

        // 3. 单品擦亮：首次 success，冷却期内 skipped，force=true success
        let first_log = db.polish_product(1, "manual", false, 24).unwrap();
        assert_eq!(first_log.status, "success");
        assert_eq!(first_log.trigger_mode, "manual");
        let prod1 = db.get_product(1).unwrap().unwrap();
        assert_eq!(prod1.polish_count, 1);
        assert!(prod1.last_polished_at.is_some());

        let second_log = db.polish_product(1, "manual", false, 24).unwrap();
        assert_eq!(second_log.status, "skipped");
        assert_eq!(db.get_product(1).unwrap().unwrap().polish_count, 1);

        let forced_log = db.polish_product(1, "manual", true, 24).unwrap();
        assert_eq!(forced_log.status, "success");
        assert_eq!(db.get_product(1).unwrap().unwrap().polish_count, 2);

        // 4. 批量擦亮：prod1 冷却跳过，其余 3 件成功
        let batch = db
            .polish_products_batch(None, "batch", false, 24, 50)
            .unwrap();
        assert!(batch.ok);
        assert_eq!(batch.polished_count, 3);
        assert_eq!(batch.skipped_count, 1);

        // 擦亮日志查询与清空
        let all_logs = db.list_polish_logs(None, 100).unwrap();
        assert_eq!(all_logs.len(), 7);
        let acc1_logs = db.list_polish_logs(Some(1), 100).unwrap();
        assert_eq!(acc1_logs.len(), 4);

        // 5. 批量调价与闲鱼币抵扣（保障 min_price <= price 且 price >= 0.01）
        let price_res = db
            .batch_adjust_prices(&BatchPriceReq {
                account_id: None,
                product_ids: Some(vec![1]),
                mode: "percent".to_string(),
                value: -50.0,
            })
            .unwrap();
        assert!(price_res.ok);
        assert_eq!(price_res.updated_count, 1);
        assert!((price_res.products[0].price - 14.95).abs() < 1e-6);
        assert!((price_res.products[0].min_price - 14.95).abs() < 1e-6);

        let delta_res = db
            .batch_adjust_prices(&BatchPriceReq {
                account_id: None,
                product_ids: Some(vec![1]),
                mode: "fixed_delta".to_string(),
                value: -100.0,
            })
            .unwrap();
        assert!((delta_res.products[0].price - 0.01).abs() < 1e-6);
        assert!((delta_res.products[0].min_price - 0.01).abs() < 1e-6);

        let coin_res = db
            .batch_adjust_prices(&BatchPriceReq {
                account_id: Some(1),
                product_ids: None,
                mode: "set_coin_discount".to_string(),
                value: 15.0,
            })
            .unwrap();
        assert_eq!(coin_res.updated_count, 1);
        assert_eq!(coin_res.products[0].xianyu_coin_discount, 15);

        // 6. 统计与订单提醒筛选
        let stats = db.get_marketing_stats().unwrap();
        assert!(stats.auto_polish_enabled);
        assert_eq!(stats.total_polished_today, 5);
        assert_eq!(stats.total_polished_all, 5);
        assert_eq!(stats.eligible_for_polish, 0);
        assert_eq!(stats.pending_receipt_orders, 1);
        assert_eq!(stats.pending_flower_orders, 1);

        let remind_orders = db.list_orders_for_receipt_remind(None).unwrap();
        assert_eq!(remind_orders.len(), 1);
        assert_eq!(remind_orders[0].status, "shipped");

        let flower_orders = db.list_orders_for_flower_request(None).unwrap();
        assert_eq!(flower_orders.len(), 1);
        assert!(!flower_orders[0].evaluated);

        // 7. 备份还原保留 marketing_config 及擦亮字段
        let backup = db.export_backup().unwrap();
        assert_eq!(
            backup.marketing_config.as_ref().unwrap().polish_time,
            "10:15"
        );
        let cleared = db.clear_polish_logs().unwrap();
        assert_eq!(cleared, 7);
        assert!(db.list_polish_logs(None, 50).unwrap().is_empty());
    }

    #[test]
    fn test_real_bridge_sync_dedup_and_clear_demo() {
        use crate::models::SyncedRealMessage;

        let (_dir, db) = open_temp_db();

        // 初始种子商品和会话均为 demo
        let initial_prods = db.list_products(None).unwrap();
        assert_eq!(initial_prods.len(), 4);
        assert!(initial_prods.iter().all(|p| p.source == "demo"));
        let initial_convs = db.list_conversations(None).unwrap();
        assert_eq!(initial_convs.len(), 3);
        assert!(initial_convs.iter().all(|c| c.source == "demo"));

        // 1. 更新真实闲鱼身份
        let updated_acc = db
            .update_account_goofish_identity(1, Some("真实闲鱼卖家A"), Some("2200888999"))
            .unwrap();
        assert_eq!(updated_acc.goofish_nick.as_deref(), Some("真实闲鱼卖家A"));
        assert_eq!(updated_acc.goofish_uid.as_deref(), Some("2200888999"));

        // 2. 用户手动创建一件商品（source = "manual"）
        let manual_prod = db
            .create_product(&CreateProductReq {
                account_id: 1,
                title: "用户自建真实手工商品".to_string(),
                price: 88.0,
                min_price: Some(70.0),
                stock: Some(5),
                description: None,
                delivery_content: None,
                status: None,
                auto_polish: None,
                xianyu_coin_discount: None,
            })
            .unwrap();
        assert_eq!(manual_prod.source, "manual");

        // 3. 同步 2 件真实商品（clear_demo = true 清掉账号 1 的 demo 商品）
        let synced1 = db
            .upsert_real_products(
                1,
                &[
                    SyncedRealProduct {
                        external_item_id: "item_1001".to_string(),
                        title: "实拍索尼 WH-1000XM5 降噪耳机".to_string(),
                        price: 1599.0,
                        stock: Some(1),
                        description: Some("99新国行".to_string()),
                        pic_url: Some("https://img.alicdn.com/test1.jpg".to_string()),
                        status: Some("active".to_string()),
                    },
                    SyncedRealProduct {
                        external_item_id: "item_1002".to_string(),
                        title: "实拍 Mac mini M4 16+256G".to_string(),
                        price: 3699.0,
                        stock: Some(1),
                        description: None,
                        pic_url: Some("https://img.alicdn.com/test2.jpg".to_string()),
                        status: Some("active".to_string()),
                    },
                ],
                true,
            )
            .unwrap();
        assert_eq!(synced1.len(), 2);
        assert!(synced1.iter().all(|p| p.source == "real_sync"));

        // 再次同步同 external_item_id 更新价格，绝不产生重复记录
        let synced2 = db
            .upsert_real_products(
                1,
                &[SyncedRealProduct {
                    external_item_id: "item_1001".to_string(),
                    title: "实拍索尼 WH-1000XM5 降噪耳机（降价出）".to_string(),
                    price: 1499.0,
                    stock: Some(1),
                    description: None,
                    pic_url: None,
                    status: Some("active".to_string()),
                }],
                false,
            )
            .unwrap();
        assert_eq!(synced2.len(), 1);
        assert!((synced2[0].price - 1499.0).abs() < 1e-6);
        let acc1_prods = db.list_products(Some(1)).unwrap();
        // 1 件 manual + 2 件 real_sync（账号 1 的 1 件 demo 已被清除）
        assert_eq!(acc1_prods.len(), 3);

        // 4. 真实会话与消息同步 + 幂等去重
        let conv_payload = vec![SyncedRealConversation {
            external_session_id: "sess_real_001".to_string(),
            buyer_name: "实盘买家小李".to_string(),
            item_id: Some("item_1001".to_string()),
            item_title: None,
            last_message: Some("耳机还在吗？".to_string()),
            unread_count: Some(1),
            messages: vec![
                SyncedRealMessage {
                    sender_type: "buyer".to_string(),
                    content: "你好，在吗？".to_string(),
                    msg_type: Some("text".to_string()),
                    created_at: Some("2026-12-25T10:00:00Z".to_string()),
                },
                SyncedRealMessage {
                    sender_type: "buyer".to_string(),
                    content: "耳机还在吗？".to_string(),
                    msg_type: Some("text".to_string()),
                    created_at: Some("2026-12-25T10:01:00Z".to_string()),
                },
            ],
        }];
        let real_convs1 = db.upsert_real_conversations(1, &conv_payload, false).unwrap();
        assert_eq!(real_convs1.len(), 1);
        assert_eq!(real_convs1[0].source, "real_sync");
        assert_eq!(real_convs1[0].external_session_id.as_deref(), Some("sess_real_001"));
        assert_eq!(real_convs1[0].product_id, Some(synced1[0].id));
        assert_eq!(db.list_messages(real_convs1[0].id).unwrap().len(), 2);

        // 重复同步同一批会话与消息 -> 绝不重复插入
        let real_convs2 = db.upsert_real_conversations(1, &conv_payload, false).unwrap();
        assert_eq!(real_convs2[0].id, real_convs1[0].id);
        assert_eq!(db.list_messages(real_convs1[0].id).unwrap().len(), 2);

        // 5. 全局一键清空演示数据：清掉其余 3 件 demo 商品与 3 条 demo 会话，绝不误删 real_sync 与 manual
        let (prods_del, convs_del) = db.clear_demo_seed_data(None).unwrap();
        assert_eq!(prods_del, 3);
        assert_eq!(convs_del, 3);

        let left_prods = db.list_products(None).unwrap();
        assert_eq!(left_prods.len(), 3); // 1 manual + 2 real_sync
        assert!(left_prods.iter().all(|p| p.source != "demo"));
        let left_convs = db.list_conversations(None).unwrap();
        assert_eq!(left_convs.len(), 1);
        assert_eq!(left_convs[0].source, "real_sync");
    }
}
