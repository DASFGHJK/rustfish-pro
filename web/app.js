(() => {
  "use strict";

  const AI_PRESETS = {
    deepseek: {
      provider: "deepseek",
      base_url: "https://api.deepseek.com/v1",
      model: "deepseek-chat",
    },
    qwen: {
      provider: "qwen",
      base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
      model: "qwen-plus",
    },
    openai: {
      provider: "openai",
      base_url: "https://api.openai.com/v1",
      model: "gpt-4o-mini",
    },
    ollama: {
      provider: "ollama",
      base_url: "http://127.0.0.1:11434/v1",
      model: "qwen2.5:7b",
    },
  };

  const INTENT_LABELS = {
    bargain: "议价/砍价",
    delivery: "已拍催发货",
    handoff: "售后/转人工",
    inquiry: "商品咨询",
    auto_deliver: "自动发货",
    auto_delivery: "自动发货",
    manual_redeliver: "手动补发",
    manual: "人工回复",
    general: "常规咨询",
    welcome: "首次欢迎语",
    night_duty: "夜间值守",
    keyword_rule: "关键词规则",
    after_sale: "售后安抚",
    order_change_price: "订单改价",
    order_shipped: "订单发货",
    order_remind_pay: "订单催付",
    order_refund: "退款处理",
    order_rated: "订单评价",
    product_card: "商品推荐",
    image: "图片消息",
  };

  const AUDIT_CATEGORY_LABELS = {
    ai: "AI 推理",
    rule: "自动规则",
    order: "订单操作",
    delivery: "自动发货",
    compliance: "防封合规",
    marketing: "营销擦亮",
    browser: "内置小窗",
    listener: "消息监听",
    external_api: "开放平台",
    erp: "ERP 业务",
    auth: "接口鉴权",
    backup: "备份恢复",
    system: "系统事件",
  };

  const POLISH_TRIGGER_LABELS = {
    manual: { label: "手动单擦", badge: "badge-blue" },
    batch: { label: "一键批量", badge: "badge-amber" },
    scheduled: { label: "定时自动", badge: "badge-purple" },
  };

  const ORDER_STATUS_META = {
    pending_payment: { label: "待付款", badge: "badge-amber" },
    pending_shipment: { label: "待发货", badge: "badge-blue" },
    shipped: { label: "已发货", badge: "badge-purple" },
    refunding: { label: "退款中", badge: "badge-red" },
    completed: { label: "已完成", badge: "badge-green" },
    closed: { label: "已关闭", badge: "badge-gray" },
  };

  const RULE_TYPE_META = {
    welcome: { label: "首次欢迎语", badge: "badge-green" },
    keyword: { label: "关键词触发", badge: "badge-blue" },
    night_duty: { label: "夜间值守", badge: "badge-purple" },
    timeout: { label: "超时提醒", badge: "badge-amber" },
    post_order: { label: "拍下/订单通知", badge: "badge-orange" },
    after_sale: { label: "售后安抚", badge: "badge-red" },
  };

  const MATCH_MODE_LABELS = {
    contains: "包含匹配",
    exact: "完全相等",
    regex: "正则表达式",
  };

  const COMMON_EMOJIS = [
    "😊", "😄", "😁", "🥰", "😘", "🤗", "🤝", "🙏",
    "👍", "👌", "👏", "💪", "🎉", "✨", "🌟", "💯",
    "❤️", "🧡", "💛", "💚", "💙", "🌸", "🎁", "📦",
    "🚚", "⚡", "🔥", "💰", "💎", "🛒", "🏷️", "✅",
    "😅", "😂", "🥹", "😮", "🤔", "😉", "😎", "🥳",
    "🙇", "🙌", "🫶", "🫡", "💬", "📌", "⏰", "🛡️",
  ];

  const STORAGE_KEYS = {
    theme: "xy_theme",
    pauseAiOnHuman: "xy_pause_ai_on_human",
    sidebarCollapsed: "xy_sidebar_collapsed",
  };

  const state = {
    activeTab: "chat",
    activeErpView: null,
    isMiniChatMode: false,
    activeInspectorTab: "orders",
    stats: null,
    accounts: [],
    products: [],
    conversations: [],
    activeConversationId: null,
    activeMessages: [],
    activeBuyerProfile: null,
    activeBuyerOrders: [],
    activeBuyerTags: [],

    orders: [],
    quickReplies: [],
    autoReplyRules: [],
    analytics: null,
    marketingConfig: null,
    marketingStats: null,
    polishLogs: [],
    marketingAccountFilter: "",
    clientSettings: {
      sound_enabled: true,
      sound_volume: 0.75,
      desktop_notify: true,
      send_hotkey: "enter",
      always_on_top: false,
      auto_mark_read: true,
      night_duty_range: "23:00-08:00",
      auto_remind_pay: false,
      auto_evaluate: true,
    },

    aiConfig: null,
    serviceKey: null,
    serviceKeyVisible: false,
    compliance: {
      enabled: true,
      mode: "replace",
      replacement: "***",
      custom_words: [],
      builtin_words: [],
    },
    auditLogs: [],
    expandedAuditIds: new Set(),

    // 搜索与筛选
    accountSearch: "",
    chatAccountFilter: "",
    chatSearch: "",
    chatStatusFilter: "all",
    inspectorOrderFilter: "",
    inspectorQrSearch: "",
    inspectorQrGroup: "",

    orderSearch: "",
    orderAccountFilter: "",
    orderStatusFilter: "",

    ruleSearch: "",
    ruleAccountFilter: "",
    ruleTypeFilter: "",

    qrSearch: "",
    qrGroupFilter: "",

    productAccountFilter: "",
    productStatusFilter: "",
    productSearch: "",

    auditCategoryFilter: "",
    auditLevelFilter: "",
    auditSearch: "",

    analyticsAccountFilter: "",
    sendProductSearch: "",

    // 斜杠短语联想状态
    slashMatches: [],
    slashActiveIndex: 0,
    slashOpen: false,

    // 备份暂存
    pendingBackupPayload: null,

    // 二次确认状态
    confirmResolver: null,

    // AudioContext（懒初始化）
    audioCtx: null,

    // WebSocket 与防抖
    ws: null,
    wsReconnectTimer: null,
    wsRetryMs: 1500,
    refreshTimer: null,
    pendingRefreshFlags: {},
  };

  // ===== 基础工具 =====
  function $(id) {
    return document.getElementById(id);
  }

  function escapeHtml(value) {
    if (value === null || value === undefined) return "";
    return String(value)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function asList(payload, key) {
    if (Array.isArray(payload)) return payload;
    if (payload && key && Array.isArray(payload[key])) return payload[key];
    if (payload && Array.isArray(payload.items)) return payload.items;
    return [];
  }

  function formatMoney(num) {
    const n = Number(num);
    if (!Number.isFinite(n)) return "0.00";
    return n.toFixed(2);
  }

  function formatPercent(ratio) {
    const n = Number(ratio);
    if (!Number.isFinite(n)) return "0.0%";
    const pct = n <= 1 && n >= 0 ? n * 100 : n;
    return `${pct.toFixed(1)}%`;
  }

  function formatTime(isoStr) {
    if (!isoStr) return "";
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) {
      return String(isoStr).slice(0, 19).replace("T", " ");
    }
    const pad = (x) => String(x).padStart(2, "0");
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  }

  function formatShortTime(isoStr) {
    if (!isoStr) return "";
    const d = new Date(isoStr);
    if (Number.isNaN(d.getTime())) {
      return String(isoStr).slice(11, 16);
    }
    const now = new Date();
    const pad = (x) => String(x).padStart(2, "0");
    const sameDay =
      d.getFullYear() === now.getFullYear() &&
      d.getMonth() === now.getMonth() &&
      d.getDate() === now.getDate();
    if (sameDay) {
      return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
    }
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function formatIntent(intent) {
    if (!intent) return "";
    return INTENT_LABELS[intent] || intent;
  }

  function safeParseJson(raw) {
    if (!raw) return null;
    if (typeof raw === "object") return raw;
    try {
      return JSON.parse(raw);
    } catch (_err) {
      return null;
    }
  }

  function isSafeImageUrl(url) {
    if (!url || typeof url !== "string") return false;
    const trimmed = url.trim();
    return (
      /^https?:\/\/.+/i.test(trimmed) ||
      /^data:image\/(png|jpe?g|gif|webp|bmp);base64,[a-zA-Z0-9+/=\s]+$/i.test(trimmed)
    );
  }

  function triggerJsonDownload(data, filename) {
    const jsonStr = typeof data === "string" ? data : JSON.stringify(data, null, 2);
    const blob = new Blob([jsonStr], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  function formatTimestampForFile() {
    const d = new Date();
    const pad = (x) => String(x).padStart(2, "0");
    return `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
  }

  function showToast(message, type = "info") {
    const container = $("toast-container");
    if (!container) return;
    const toast = document.createElement("div");
    toast.className = `toast ${type === "success" ? "toast-success" : type === "error" ? "toast-error" : ""}`;
    toast.textContent = message;
    container.appendChild(toast);
    setTimeout(() => {
      toast.style.opacity = "0";
      toast.style.transition = "opacity 0.2s";
      setTimeout(() => toast.remove(), 220);
    }, 3400);
  }

  async function withButtonLoading(btn, loadingText, asyncFn) {
    if (!btn) return asyncFn();
    if (btn.dataset.busy === "1") return;
    const originalHtml = btn.innerHTML;
    btn.dataset.busy = "1";
    btn.disabled = true;
    btn.classList.add("is-loading");
    if (loadingText) {
      btn.textContent = loadingText;
    }
    try {
      return await asyncFn();
    } finally {
      btn.dataset.busy = "0";
      btn.disabled = false;
      btn.classList.remove("is-loading");
      btn.innerHTML = originalHtml;
    }
  }

  async function apiRequest(path, options = {}) {
    const init = {
      method: options.method || "GET",
      headers: {
        Accept: "application/json",
        ...(options.body !== undefined ? { "Content-Type": "application/json" } : {}),
        ...(options.headers || {}),
      },
    };
    if (options.body !== undefined) {
      init.body = typeof options.body === "string" ? options.body : JSON.stringify(options.body);
    }

    const res = await fetch(path, init);
    const text = await res.text();
    let data = null;
    if (text) {
      try {
        data = JSON.parse(text);
      } catch (_err) {
        data = { raw: text };
      }
    }

    if (!res.ok) {
      const detail =
        (data && (data.error || data.detail || data.message)) ||
        `请求失败 (${res.status})`;
      throw new Error(typeof detail === "string" ? detail : JSON.stringify(detail));
    }
    return data;
  }

  function findAccountById(id) {
    return state.accounts.find((a) => Number(a.id) === Number(id)) || null;
  }

  function findProductById(id) {
    return state.products.find((p) => Number(p.id) === Number(id)) || null;
  }

  function findConversationById(id) {
    return state.conversations.find((c) => Number(c.id) === Number(id)) || null;
  }

  function findOrderById(id) {
    return (
      state.orders.find((o) => Number(o.id) === Number(id)) ||
      state.activeBuyerOrders.find((o) => Number(o.id) === Number(id)) ||
      null
    );
  }

  function findQuickReplyById(id) {
    return state.quickReplies.find((q) => Number(q.id) === Number(id)) || null;
  }

  function findRuleById(id) {
    return state.autoReplyRules.find((r) => Number(r.id) === Number(id)) || null;
  }

  function getShopColorHue(accountId) {
    const palette = [38, 210, 152, 275, 16, 190, 330];
    const idx = Math.abs(Number(accountId) || 0) % palette.length;
    return palette[idx];
  }

  // ===== Web Audio API 零依赖合成“叮咚”提示音 & 桌面通知 =====
  function ensureAudioContext() {
    const AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (!AudioCtx) return null;
    if (!state.audioCtx) {
      state.audioCtx = new AudioCtx();
    }
    if (state.audioCtx.state === "suspended") {
      state.audioCtx.resume().catch(() => {});
    }
    return state.audioCtx;
  }

  function playDingDongSound(force = false) {
    const cfg = state.clientSettings || {};
    if (!force && !cfg.sound_enabled) return;
    const vol = Math.max(0, Math.min(1, Number(cfg.sound_volume ?? 0.75)));
    if (vol <= 0.01 && !force) return;
    const gainLevel = Math.max(0.08, (vol || 0.75) * 0.28);

    try {
      const ctx = ensureAudioContext();
      if (!ctx) return;
      const now = ctx.currentTime + 0.01;

      const scheduleTone = (freq, startAt, duration, peakGain) => {
        const osc = ctx.createOscillator();
        const overtone = ctx.createOscillator();
        const gain = ctx.createGain();
        const overtoneGain = ctx.createGain();

        osc.type = "sine";
        osc.frequency.setValueAtTime(freq, startAt);

        overtone.type = "triangle";
        overtone.frequency.setValueAtTime(freq * 2, startAt);
        overtoneGain.gain.setValueAtTime(0.14, startAt);

        gain.gain.setValueAtTime(0.0001, startAt);
        gain.gain.exponentialRampToValueAtTime(peakGain, startAt + 0.014);
        gain.gain.exponentialRampToValueAtTime(0.0001, startAt + duration);

        osc.connect(gain);
        overtone.connect(overtoneGain);
        overtoneGain.connect(gain);
        gain.connect(ctx.destination);

        osc.start(startAt);
        overtone.start(startAt);
        osc.stop(startAt + duration + 0.02);
        overtone.stop(startAt + duration + 0.02);
      };

      // 清脆“叮-咚”双音（E6 -> C6）
      scheduleTone(1318.51, now, 0.22, gainLevel);
      scheduleTone(1046.5, now + 0.125, 0.34, gainLevel * 0.92);
    } catch (_err) {
      // 忽略浏览器自动播放策略拦截
    }
  }

  function showDesktopNotification(title, body, convId = null) {
    const cfg = state.clientSettings || {};
    if (!cfg.desktop_notify) return;
    if (!("Notification" in window)) return;
    if (Notification.permission !== "granted") return;

    try {
      const n = new Notification(title || "锈鱼引擎 · 新买家消息", {
        body: String(body || "").slice(0, 120),
        silent: true,
      });
      n.onclick = () => {
        try {
          window.focus();
        } catch (_e) {}
        switchTab("chat");
        if (convId) {
          selectConversation(convId).catch(() => {});
        }
        n.close();
      };
      setTimeout(() => n.close(), 5000);
    } catch (_err) {
      // 忽略 WKWebView 通知环境差异
    }
  }

  function maybeRequestNotificationPermission() {
    if (!("Notification" in window)) return;
    if (Notification.permission === "default") {
      try {
        Notification.requestPermission().catch(() => {});
      } catch (_err) {
        // 忽略旧版回调风格或拒绝异常
      }
    }
  }

  // ===== 主题与偏好 =====
  function applyTheme(theme) {
    const normalized = theme === "dark" ? "dark" : "light";
    document.documentElement.setAttribute("data-theme", normalized);
    try {
      localStorage.setItem(STORAGE_KEYS.theme, normalized);
    } catch (_e) {}
  }

  function toggleTheme() {
    const current = document.documentElement.getAttribute("data-theme") || "light";
    const next = current === "dark" ? "light" : "dark";
    applyTheme(next);
    showToast(next === "dark" ? "已切换至暗黑工作台主题" : "已切换至浅色工作台主题", "info");
  }

  function initMiniChatModeFromUrl() {
    try {
      const params = new URLSearchParams(window.location.search || "");
      const miniParam = (params.get("mini") || "").trim().toLowerCase();
      if (miniParam === "1" || miniParam === "true") {
        state.isMiniChatMode = true;
        document.body.classList.add("mini-chat-mode");
        document.body.classList.add("mini-sidebar-open");
      }
      const accParam = (params.get("account_id") || "").trim();
      if (accParam && /^\d+$/.test(accParam)) {
        state.chatAccountFilter = accParam;
      }
    } catch (_e) {}
  }

  function initPreferences() {
    initMiniChatModeFromUrl();
    const chk = $("chk-pause-ai-on-human");
    if (chk) {
      try {
        const saved = localStorage.getItem(STORAGE_KEYS.pauseAiOnHuman);
        chk.checked = saved === null ? true : saved === "true";
      } catch (_e) {
        chk.checked = true;
      }
    }
    const rail = $("app-rail");
    if (rail && !state.isMiniChatMode) {
      try {
        const collapsed = localStorage.getItem(STORAGE_KEYS.sidebarCollapsed) === "true";
        rail.classList.toggle("is-collapsed", collapsed);
      } catch (_e) {}
    }
    renderEmojiPicker();
  }

  // ===== 自定义二次确认弹窗（零原生弹窗） =====
  function showConfirm(options = {}) {
    const {
      title = "请确认操作",
      message = "确定要继续执行此操作吗？",
      detail = "",
      confirmText = "确认执行",
      cancelText = "取消",
      danger = true,
    } = options;

    return new Promise((resolve) => {
      if (state.confirmResolver) {
        state.confirmResolver(false);
        state.confirmResolver = null;
      }

      $("confirm-modal-title").textContent = title;
      $("confirm-modal-message").textContent = message;

      const detailEl = $("confirm-modal-detail");
      if (detail) {
        detailEl.textContent = detail;
        detailEl.classList.remove("hidden");
        detailEl.classList.toggle("info-detail", !danger);
      } else {
        detailEl.classList.add("hidden");
      }

      const iconEl = $("confirm-modal-icon");
      iconEl.classList.toggle("info-icon", !danger);

      const okBtn = $("btn-confirm-ok");
      const cancelBtn = $("btn-confirm-cancel");
      okBtn.textContent = confirmText;
      cancelBtn.textContent = `${cancelText} (ESC)`;
      okBtn.className = danger ? "btn btn-danger btn-sm" : "btn btn-primary btn-sm";

      state.confirmResolver = resolve;
      $("confirm-modal").classList.remove("hidden");
      okBtn.focus();
    });
  }

  function resolveConfirm(result) {
    const modal = $("confirm-modal");
    if (modal) modal.classList.add("hidden");
    if (state.confirmResolver) {
      const fn = state.confirmResolver;
      state.confirmResolver = null;
      fn(Boolean(result));
    }
  }

  // ===== 标签页、弹窗、浮层与沙箱抽屉 =====
  function switchTab(tabName) {
    if (!tabName) return;
    if (state.isMiniChatMode && tabName !== "chat") {
      tabName = "chat";
    }
    state.activeTab = tabName;
    const isErp = tabName.startsWith("erp:");
    state.activeErpView = isErp ? tabName.slice(4) : null;

    document.querySelectorAll(".nav-item[data-tab]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.tab === tabName);
    });

    const targetPanelId = isErp ? "tab-erp-view" : `tab-${tabName}`;
    document.querySelectorAll(".tab-panel").forEach((panel) => {
      panel.classList.toggle("active", panel.id === targetPanelId);
    });

    const main = $("main-content");
    if (main) {
      main.classList.toggle("chat-mode", tabName === "chat");
    }

    if (isErp) {
      const erpView = state.activeErpView;
      if (window.ErpModule && typeof window.ErpModule.render === "function") {
        window.ErpModule.render(erpView);
      } else {
        const root = $("erp-root");
        if (root) {
          root.innerHTML = `<div class="empty-state">正在加载业务模块（${escapeHtml(erpView)}）...</div>`;
        }
      }
      return;
    }

    if (tabName === "orders") {
      loadOrders().catch(() => {});
    } else if (tabName === "marketing") {
      loadMarketingAll().catch(() => {});
    } else if (tabName === "rules") {
      loadAutoReplyRules().catch(() => {});
    } else if (tabName === "quick-replies") {
      loadQuickReplies().catch(() => {});
    } else if (tabName === "compliance") {
      loadComplianceConfig().catch(() => {});
    } else if (tabName === "audit") {
      loadAuditLogs().catch(() => {});
    } else if (tabName === "analytics") {
      loadAnalytics().catch(() => {});
    } else if (tabName === "ai") {
      loadClientSettings().catch(() => {});
    }
  }

  function switchInspectorTab(tabName) {
    state.activeInspectorTab = tabName;
    document.querySelectorAll("#inspector-tabs .inspector-tab").forEach((btn) => {
      const active = btn.dataset.inspectorTab === tabName;
      btn.classList.toggle("active", active);
      btn.setAttribute("aria-selected", active ? "true" : "false");
    });
    document.querySelectorAll(".inspector-pane").forEach((pane) => {
      pane.classList.toggle("active", pane.id === `inspector-pane-${tabName}`);
    });
  }

  function openModal(modalId) {
    const el = $(modalId);
    if (el) el.classList.remove("hidden");
  }

  function closeModal(modalId) {
    const el = $(modalId);
    if (el) el.classList.add("hidden");
  }

  function closeComposerPopovers() {
    const emojiPop = $("emoji-picker-popover");
    if (emojiPop) emojiPop.classList.add("hidden");
    closeSlashSuggest();
  }

  function openSandboxDrawer() {
    syncAccountSelectors();
    syncProductSelectors();
    $("sandbox-drawer-backdrop").classList.remove("hidden");
    $("sandbox-drawer").classList.remove("hidden");
    const input = $("sim-content");
    if (input) setTimeout(() => input.focus(), 60);
  }

  function closeSandboxDrawer() {
    $("sandbox-drawer-backdrop").classList.add("hidden");
    $("sandbox-drawer").classList.add("hidden");
  }

  function toggleChatInspector(forceOpen = null) {
    const layout = $("chat-layout");
    const backdrop = $("inspector-backdrop");
    if (!layout) return;
    const isNarrow = state.isMiniChatMode || window.innerWidth <= 1200;

    if (isNarrow) {
      const willOpen = forceOpen !== null ? forceOpen : !layout.classList.contains("inspector-open");
      layout.classList.toggle("inspector-open", willOpen);
      if (backdrop) backdrop.classList.toggle("hidden", !willOpen);
    } else {
      const willCollapse = forceOpen !== null ? !forceOpen : !layout.classList.contains("inspector-collapsed");
      layout.classList.toggle("inspector-collapsed", willCollapse);
      if (backdrop) backdrop.classList.add("hidden");
    }
  }

  function closeTopOverlayOnEsc() {
    if (!$("confirm-modal").classList.contains("hidden")) {
      resolveConfirm(false);
      return true;
    }
    if (state.slashOpen) {
      closeSlashSuggest();
      return true;
    }
    const emojiPop = $("emoji-picker-popover");
    if (emojiPop && !emojiPop.classList.contains("hidden")) {
      emojiPop.classList.add("hidden");
      return true;
    }
    const openModals = Array.from(document.querySelectorAll(".modal-backdrop:not(.hidden)"));
    if (openModals.length > 0) {
      openModals[openModals.length - 1].classList.add("hidden");
      return true;
    }
    if (!$("sandbox-drawer").classList.contains("hidden")) {
      closeSandboxDrawer();
      return true;
    }
    const layout = $("chat-layout");
    if (layout && layout.classList.contains("inspector-open")) {
      toggleChatInspector(false);
      return true;
    }
    return false;
  }

  // ===== 数据加载 =====
  async function loadStats() {
    const data = await apiRequest("/api/stats");
    state.stats = data;
    renderStats();
  }

  async function loadAccounts() {
    const data = await apiRequest("/api/accounts");
    state.accounts = asList(data, "accounts");
    renderAccounts();
    renderShopStrip();
    syncAccountSelectors();
    updateDynamicCounts();
  }

  async function loadProducts() {
    const data = await apiRequest("/api/products");
    state.products = asList(data, "products");
    renderProducts();
    renderMarketingProductsTable();
    syncProductSelectors();
    renderInspectorProduct();
    renderChatContextProductBar();
    updateDynamicCounts();
  }

  async function loadConversations() {
    const data = await apiRequest("/api/conversations");
    state.conversations = asList(data, "conversations");

    if (state.activeConversationId && !findConversationById(state.activeConversationId)) {
      state.activeConversationId = null;
      state.activeMessages = [];
      state.activeBuyerProfile = null;
      state.activeBuyerOrders = [];
      state.activeBuyerTags = [];
    }

    renderShopStrip();
    renderConversations();
    renderChatHeader();
    renderChatContextProductBar();
    renderInspectorProduct();
    renderInspectorBuyer();
  }

  async function loadMessages(conversationId, { markRead = false, forceScroll = false } = {}) {
    if (!conversationId) return;
    const prevCount = state.activeMessages.length;
    const data = await apiRequest(`/api/conversations/${conversationId}/messages`);
    if (Number(state.activeConversationId) !== Number(conversationId)) return;
    const nextMessages = asList(data, "messages");
    const hasNewMessages = nextMessages.length > prevCount;
    state.activeMessages = nextMessages;
    renderMessages({ forceScroll, hasNewMessages });

    const autoRead = Boolean(state.clientSettings?.auto_mark_read ?? true);
    if (markRead && autoRead) {
      const conv = findConversationById(conversationId);
      if (conv && (Number(conv.unread_count) > 0 || conv.needs_reply)) {
        try {
          await apiRequest(`/api/conversations/${conversationId}`, {
            method: "PATCH",
            body: { unread_count: 0 },
          });
          await Promise.all([loadConversations(), loadStats()]);
        } catch (_err) {
          // 忽略已读清零非关键异常
        }
      }
    }
  }

  async function loadActiveBuyerContext(conv) {
    if (!conv) {
      state.activeBuyerProfile = null;
      state.activeBuyerOrders = [];
      state.activeBuyerTags = [];
      renderInspectorOrders();
      renderInspectorBuyer();
      return;
    }

    const convIdSnapshot = conv.id;
    try {
      const encodedName = encodeURIComponent(conv.buyer_name);
      const data = await apiRequest(`/api/buyers/${conv.account_id}/${encodedName}`);
      if (Number(state.activeConversationId) !== Number(convIdSnapshot)) return;

      state.activeBuyerProfile = data || null;
      state.activeBuyerOrders = Array.isArray(data?.orders) ? data.orders : [];
      state.activeBuyerTags = Array.isArray(data?.tags) ? [...data.tags] : [];
      renderInspectorOrders();
      renderInspectorBuyer();
    } catch (_err) {
      // 降级从全局订单筛选
      if (Number(state.activeConversationId) !== Number(convIdSnapshot)) return;
      state.activeBuyerProfile = null;
      state.activeBuyerOrders = state.orders.filter(
        (o) => Number(o.account_id) === Number(conv.account_id) && o.buyer_name === conv.buyer_name
      );
      state.activeBuyerTags = Array.isArray(conv.buyer_tags) ? [...conv.buyer_tags] : [];
      renderInspectorOrders();
      renderInspectorBuyer();
    }
  }

  async function loadOrders() {
    const data = await apiRequest("/api/orders");
    state.orders = asList(data, "orders");
    renderOrdersPage();
    updateDynamicCounts();
    const conv = findConversationById(state.activeConversationId);
    if (conv) {
      state.activeBuyerOrders = state.orders.filter(
        (o) => Number(o.account_id) === Number(conv.account_id) && o.buyer_name === conv.buyer_name
      );
      renderInspectorOrders();
    }
  }

  async function loadQuickReplies() {
    const data = await apiRequest("/api/quick-replies");
    state.quickReplies = asList(data, "quick_replies");
    renderQuickRepliesPage();
    renderInspectorQuickReplies();
    updateDynamicCounts();
  }

  async function loadAutoReplyRules() {
    const data = await apiRequest("/api/auto-reply-rules");
    state.autoReplyRules = asList(data, "rules");
    renderRulesPage();
    updateDynamicCounts();
  }

  async function loadAnalytics() {
    const data = await apiRequest("/api/analytics");
    state.analytics = data;
    renderAnalyticsPage();
  }

  async function loadClientSettings() {
    const data = await apiRequest("/api/client-settings");
    if (data && typeof data === "object") {
      state.clientSettings = {
        ...state.clientSettings,
        ...data,
      };
      renderClientSettings();
    }
  }

  async function loadAIConfig() {
    const data = await apiRequest("/api/ai/config");
    state.aiConfig = data;
    renderAIConfig();
  }

  async function loadServiceKey() {
    const data = await apiRequest("/api/service-key");
    state.serviceKey = data;
    renderServiceKey();
  }

  async function loadComplianceConfig() {
    const data = await apiRequest("/api/compliance/rules");
    if (data && typeof data === "object") {
      state.compliance = {
        enabled: Boolean(data.enabled),
        mode: data.mode || "replace",
        replacement: data.replacement ?? "***",
        custom_words: Array.isArray(data.custom_words) ? data.custom_words : [],
        builtin_words: Array.isArray(data.builtin_words) ? data.builtin_words : [],
      };
      renderCompliance();
    }
  }

  async function loadMarketingConfig() {
    const data = await apiRequest("/api/marketing/config");
    if (data && typeof data === "object") {
      state.marketingConfig = data;
      renderMarketingConfigForm();
    }
  }

  async function loadMarketingStats() {
    const data = await apiRequest("/api/marketing/stats");
    if (data && typeof data === "object") {
      state.marketingStats = data;
      renderMarketingStats();
    }
  }

  async function loadPolishLogs() {
    const params = new URLSearchParams();
    params.set("limit", "100");
    if (state.marketingAccountFilter) {
      params.set("account_id", state.marketingAccountFilter);
    }
    const data = await apiRequest(`/api/marketing/polish-logs?${params.toString()}`);
    state.polishLogs = asList(data, "logs");
    renderPolishLogsTable();
  }

  async function loadMarketingAll() {
    await Promise.all([
      loadMarketingStats().catch(() => {}),
      loadMarketingConfig().catch(() => {}),
      loadPolishLogs().catch(() => {}),
    ]);
    renderMarketingProductsTable();
  }

  async function loadAuditLogs() {
    const params = new URLSearchParams();
    params.set("limit", "200");
    if (state.auditCategoryFilter) params.set("category", state.auditCategoryFilter);
    if (state.auditLevelFilter) params.set("level", state.auditLevelFilter);
    const data = await apiRequest(`/api/audit-logs?${params.toString()}`);
    state.auditLogs = asList(data, "logs");
    renderAuditLogs();
  }

  async function refreshAll(showNotice = false) {
    try {
      await Promise.all([
        loadClientSettings().catch(() => {}),
        loadStats(),
        loadAccounts(),
        loadProducts(),
        loadConversations(),
        loadOrders().catch(() => {}),
        loadQuickReplies().catch(() => {}),
        loadAutoReplyRules().catch(() => {}),
        loadAnalytics().catch(() => {}),
        loadMarketingAll().catch(() => {}),
        loadAIConfig(),
        loadServiceKey(),
        loadComplianceConfig().catch(() => {}),
        loadAuditLogs().catch(() => {}),
      ]);

      if (!state.activeConversationId && state.conversations.length > 0) {
        const first = getFilteredConversations()[0] || state.conversations[0];
        if (first) {
          state.activeConversationId = Number(first.id);
          renderConversations();
          renderChatHeader();
          renderChatContextProductBar();
          renderInspectorProduct();
          await Promise.all([
            loadMessages(first.id, { markRead: false, forceScroll: true }),
            loadActiveBuyerContext(first),
          ]);
        }
      } else if (state.activeConversationId) {
        const conv = findConversationById(state.activeConversationId);
        await Promise.all([
          loadMessages(state.activeConversationId, { markRead: false, forceScroll: false }),
          loadActiveBuyerContext(conv),
        ]);
      }

      if (state.activeErpView && window.ErpModule && typeof window.ErpModule.refreshIfActive === "function") {
        window.ErpModule.refreshIfActive();
      }

      if (showNotice) showToast("全量数据已刷新", "success");
    } catch (err) {
      showToast(`加载数据失败：${err.message}`, "error");
    }
  }

  function scheduleRefresh(options = {}) {
    state.pendingRefreshFlags = {
      ...state.pendingRefreshFlags,
      ...options,
    };
    if (state.refreshTimer) clearTimeout(state.refreshTimer);
    state.refreshTimer = setTimeout(async () => {
      const opts = { ...state.pendingRefreshFlags };
      state.pendingRefreshFlags = {};
      try {
        const tasks = [loadStats()];
        if (opts.accounts) tasks.push(loadAccounts());
        if (opts.conversations) tasks.push(loadConversations());
        if (opts.products) tasks.push(loadProducts());
        if (opts.orders) tasks.push(loadOrders());
        if (opts.quickReplies) tasks.push(loadQuickReplies());
        if (opts.rules) tasks.push(loadAutoReplyRules());
        if (opts.marketing || state.activeTab === "marketing") tasks.push(loadMarketingAll());
        if (opts.analytics || state.activeTab === "analytics") tasks.push(loadAnalytics());
        if (opts.clientSettings) tasks.push(loadClientSettings());
        if (opts.audit) tasks.push(loadAuditLogs());
        await Promise.all(tasks);

        if (opts.messages && state.activeConversationId) {
          await loadMessages(state.activeConversationId, { markRead: false, forceScroll: false });
        }
        if (opts.buyer && state.activeConversationId) {
          const conv = findConversationById(state.activeConversationId);
          if (conv) await loadActiveBuyerContext(conv);
        }
      } catch (_err) {
        // 静默跳过后台防抖刷新异常
      }
    }, 150);
  }

  // ===== 动态计数与 KPI =====
  function updateDynamicCounts() {
    const accTotal = state.accounts.length;
    const prodTotal = state.products.length;
    const rulesTotal = state.autoReplyRules.length;
    const qrTotal = state.quickReplies.length;
    const pendingOrders = state.orders.filter(
      (o) =>
        o.status === "pending_payment" ||
        o.status === "pending_shipment" ||
        o.status === "refunding"
    ).length;

    const setElText = (id, text) => {
      const el = $(id);
      if (el) el.textContent = String(text);
    };

    setElText("nav-account-count", accTotal);
    setElText("accounts-heading-count", accTotal);
    setElText("nav-product-count", prodTotal);
    setElText("nav-rules-count", rulesTotal);
    setElText("nav-qr-count", qrTotal);

    const ordBadge = $("nav-order-pending-badge");
    if (ordBadge) {
      if (pendingOrders > 0) {
        ordBadge.textContent = pendingOrders > 99 ? "99+" : String(pendingOrders);
        ordBadge.classList.remove("hidden");
      } else {
        ordBadge.classList.add("hidden");
      }
    }
  }

  function renderStats() {
    const s = state.stats || {};
    const totalAccounts = Number(s.total_accounts ?? state.accounts.length ?? 0);
    const aiAccounts = Number(s.ai_enabled_accounts ?? 0);
    const runningBrowsers = Number(s.running_browsers ?? 0);
    const runningListeners = Number(s.running_listeners ?? 0);
    const totalConvs = Number(s.total_conversations ?? state.conversations.length ?? 0);
    const unread = Number(s.unread_messages ?? 0);
    const totalMsgs = Number(s.total_messages ?? 0);
    const aiReplies = Number(s.ai_replies ?? 0);

    const setElText = (id, val) => {
      const el = $(id);
      if (el) el.textContent = String(val);
    };

    setElText("kpi-unread", unread > 99 ? "99+" : unread);
    setElText("kpi-accounts", `${aiAccounts} / ${totalAccounts}`);
    setElText("kpi-browsers", runningBrowsers);
    setElText("kpi-conversations", totalConvs);
    setElText("kpi-ai-replies", aiReplies);

    setElText("sum-acc-total", totalAccounts);
    setElText("sum-acc-ai", aiAccounts);
    setElText("sum-acc-browser", runningBrowsers);
    setElText("sum-acc-listener", runningListeners);

    setElText("side-listeners", runningListeners);
    setElText("side-unread", unread);
    setElText("side-messages", totalMsgs);

    const dot = $("rail-status-dot");
    if (dot) {
      dot.className = `rail-status-dot ${runningListeners > 0 || runningBrowsers > 0 ? "dot-green" : "dot-amber"}`;
    }

    setElText("nav-account-count", totalAccounts);
    setElText("accounts-heading-count", totalAccounts);

    const badge = $("nav-unread-badge");
    if (badge) {
      if (unread > 0) {
        badge.textContent = unread > 99 ? "99+" : String(unread);
        badge.classList.remove("hidden");
      } else {
        badge.classList.add("hidden");
      }
    }

    document.title =
      unread > 0
        ? `(${unread > 99 ? "99+" : unread}未读) 锈鱼引擎 · RustFish Pro`
        : "锈鱼引擎 · RustFish Pro · 多号聚合客服与运营工作台";
  }

  // ===== 客户端设置渲染与同步 =====
  function renderClientSettings() {
    const cfg = state.clientSettings || {};
    const volPct = Math.round(Math.max(0, Math.min(1, Number(cfg.sound_volume ?? 0.75))) * 100);

    if ($("cs-sound-enabled")) $("cs-sound-enabled").checked = Boolean(cfg.sound_enabled);
    if ($("cs-sound-volume")) $("cs-sound-volume").value = String(volPct);
    if ($("cs-sound-volume-val")) $("cs-sound-volume-val").textContent = `${volPct}%`;
    if ($("cs-desktop-notify")) $("cs-desktop-notify").checked = Boolean(cfg.desktop_notify);
    if ($("cs-always-on-top")) $("cs-always-on-top").checked = Boolean(cfg.always_on_top);
    if ($("cs-auto-mark-read")) $("cs-auto-mark-read").checked = Boolean(cfg.auto_mark_read);
    if ($("cs-auto-remind-pay")) $("cs-auto-remind-pay").checked = Boolean(cfg.auto_remind_pay);
    if ($("cs-auto-rate")) $("cs-auto-rate").checked = Boolean(cfg.auto_evaluate);
    if ($("cs-send-shortcut")) {
      $("cs-send-shortcut").value = cfg.send_hotkey === "ctrl_enter" ? "ctrl_enter" : "enter";
    }

    const rangeParts = String(cfg.night_duty_range || "23:00-08:00").split("-");
    if ($("cs-night-start")) $("cs-night-start").value = (rangeParts[0] || "23:00").trim();
    if ($("cs-night-end")) $("cs-night-end").value = (rangeParts[1] || "08:00").trim();

    // 同步顶栏快捷按钮
    const soundBtn = $("btn-toggle-sound");
    if (soundBtn) {
      soundBtn.classList.toggle("is-active", Boolean(cfg.sound_enabled));
      soundBtn.title = cfg.sound_enabled
        ? "消息提示音：已开启（点击静音）"
        : "消息提示音：已静音（点击开启）";
    }

    const pinBtn = $("btn-toggle-pin-window");
    if (pinBtn) {
      pinBtn.classList.toggle("is-active", Boolean(cfg.always_on_top));
      pinBtn.title = cfg.always_on_top
        ? "窗口已置顶（点击取消置顶）"
        : "窗口置顶（原生 macOS Always-On-Top）";
    }

    // 同步聊天框发送快捷键提示
    const hint = $("composer-shortcut-hint");
    if (hint) {
      hint.textContent =
        cfg.send_hotkey === "ctrl_enter"
          ? "Ctrl/Cmd+Enter 发送 · Enter 换行"
          : "Enter 发送 · Shift+Enter 换行";
    }
  }

  async function saveClientSettingsPayload(patch, successMsg = "客户端设置已保存") {
    const merged = {
      ...state.clientSettings,
      ...patch,
    };
    const saved = await apiRequest("/api/client-settings", {
      method: "PUT",
      body: merged,
    });
    state.clientSettings = { ...merged, ...(saved || {}) };
    renderClientSettings();
    if (successMsg) showToast(successMsg, "success");
    return state.clientSettings;
  }

  async function toggleAlwaysOnTop() {
    const next = !Boolean(state.clientSettings.always_on_top);
    const btn = $("btn-toggle-pin-window");
    try {
      const res = await apiRequest("/api/window/always-on-top", {
        method: "POST",
        body: { always_on_top: next },
      });
      state.clientSettings.always_on_top = Boolean(res?.always_on_top ?? next);
      renderClientSettings();
      const nativeHint = res?.native_window_applied
        ? "（macOS 原生窗口已生效）"
        : "（偏好已保存，桌面窗口模式自动生效）";
      showToast(
        state.clientSettings.always_on_top
          ? `已开启窗口置顶${nativeHint}`
          : `已取消窗口置顶${nativeHint}`,
        "success"
      );
    } catch (err) {
      showToast(`切换窗口置顶失败：${err.message}`, "error");
    } finally {
      if (btn) btn.blur();
    }
  }

  // ===== 渲染：店铺快捷切换条 =====
  function renderShopStrip() {
    const strip = $("chat-shop-strip");
    if (!strip) return;

    const unreadByAcc = new Map();
    let totalUnread = 0;
    state.conversations.forEach((c) => {
      const u = Number(c.unread_count) || 0;
      totalUnread += u;
      const aid = Number(c.account_id);
      unreadByAcc.set(aid, (unreadByAcc.get(aid) || 0) + u);
    });

    const isAllActive = !state.chatAccountFilter;
    const allChipHtml = `
      <button type="button" class="shop-pill ${isAllActive ? "active" : ""}" id="shop-chip-all" data-shop-id="">
        <span class="shop-pill-dot"></span>
        <span class="shop-pill-name">全部店铺</span>
        <span class="shop-pill-badge ${totalUnread > 0 ? "" : "hidden"}" id="shop-badge-all">${totalUnread > 99 ? "99+" : totalUnread}</span>
      </button>`;

    const shopChipsHtml = state.accounts
      .map((acc) => {
        const active = String(state.chatAccountFilter) === String(acc.id);
        const unread = unreadByAcc.get(Number(acc.id)) || 0;
        const online = Boolean(
          acc.bridge_connected ||
            acc.browser_status?.bridge_connected ||
            acc.listener_status?.mode === "bridge_live" ||
            acc.listener_status?.running ||
            acc.browser_status?.running
        );
        const shortName = acc.name || `闲鱼${acc.slot_index}号`;
        const nickSuffix = acc.goofish_nick ? ` (@${acc.goofish_nick})` : "";
        return `
          <button type="button" class="shop-pill ${active ? "active" : ""}" data-shop-id="${acc.id}" title="${escapeHtml(shortName)}${escapeHtml(nickSuffix)}${acc.remark ? ` - ${escapeHtml(acc.remark)}` : ""}">
            <span class="shop-pill-dot ${online ? "" : "offline"}"></span>
            <span class="shop-pill-name">${escapeHtml(shortName)}</span>
            <span class="shop-pill-badge ${unread > 0 ? "" : "hidden"}">${unread > 99 ? "99+" : unread}</span>
          </button>`;
      })
      .join("");

    strip.innerHTML = allChipHtml + shopChipsHtml;
  }

  // ===== 渲染：账号矩阵 =====
  function renderAccounts() {
    const grid = $("accounts-grid");
    if (!grid) return;
    const kw = state.accountSearch.trim().toLowerCase();
    const filtered = kw
      ? state.accounts.filter((acc) => {
          const proxyDisplay = acc.proxy_masked || acc.proxy_url || "";
          return (
            String(acc.name || "").toLowerCase().includes(kw) ||
            String(acc.remark || "").toLowerCase().includes(kw) ||
            String(acc.goofish_nick || "").toLowerCase().includes(kw) ||
            String(acc.goofish_uid || "").toLowerCase().includes(kw) ||
            String(acc.slot_index || "").includes(kw) ||
            proxyDisplay.toLowerCase().includes(kw)
          );
        })
      : state.accounts;

    if (!state.accounts.length) {
      grid.innerHTML = `<div class="empty-state">暂无闲鱼账号，请点击右上角「+ 新增闲鱼号」添加。</div>`;
      return;
    }

    if (!filtered.length) {
      grid.innerHTML = `<div class="empty-state">未找到匹配「${escapeHtml(state.accountSearch)}」的闲鱼账号</div>`;
      return;
    }

    grid.innerHTML = filtered
      .map((acc) => {
        const b = acc.browser_status || {};
        const l = acc.listener_status || {};
        const browserRunning = Boolean(b.running);
        const listenerRunning = Boolean(l.running);
        const listenerMode = l.mode || "";
        const isBridgeLive =
          listenerMode === "bridge_live" ||
          Boolean(acc.bridge_connected) ||
          Boolean(b.bridge_connected);
        const goofishNick = String(acc.goofish_nick || "").trim();
        const goofishUid = String(acc.goofish_uid || "").trim();

        const windowModeLabel = b.window_mode === "native_webview" ? "WKWebView" : b.window_mode === "headless_sim" ? "无头模拟" : "内置小窗";
        const browserBadge = browserRunning
          ? `<span class="badge badge-green" title="${escapeHtml(b.message || "应用内置原生独立小窗运行中")}"><span class="status-dot dot-green"></span>内置小窗运行 · ${escapeHtml(windowModeLabel)}</span>`
          : `<span class="badge badge-gray"><span class="status-dot dot-gray"></span>内置小窗未打开</span>`;

        let loginBadge = "";
        if (isBridgeLive || b.login_detected === true) {
          const loginTip = goofishNick
            ? `已登录闲鱼账号 @${goofishNick}${goofishUid ? ` (UID: ${goofishUid})` : ""}`
            : b.active_url || "已检测到闲鱼真实登录态";
          loginBadge = `<span class="badge badge-green" title="${escapeHtml(loginTip)}">已登录</span>`;
        } else if (b.login_detected === false) {
          loginBadge = `<span class="badge badge-amber" title="${escapeHtml(b.active_url || "请在内置小窗内扫码登录")}">未登录</span>`;
        } else if (browserRunning) {
          loginBadge = `<span class="badge badge-gray" title="点击「同步登录态」或在内置小窗登录即可自动探测">待探测登录态</span>`;
        }

        const nickBadgeHtml = goofishNick
          ? `<span class="account-nick-pill" title="已绑定真实闲鱼账号${goofishUid ? ` · UID: ${escapeHtml(goofishUid)}` : ""}">@${escapeHtml(goofishNick)}</span>`
          : "";

        const fullSandboxHex = String(b.data_store_hex || "").trim();
        const shortSandboxHex = fullSandboxHex
          ? fullSandboxHex.length > 12
            ? `${fullSandboxHex.slice(0, 12)}…`
            : fullSandboxHex
          : `slot-${String(acc.slot_index).padStart(2, "0")}`;
        const sandboxDisplay = `<code>${escapeHtml(shortSandboxHex)}</code>`;
        const sandboxTitle = fullSandboxHex
          ? `独立持久化沙箱 ID：${fullSandboxHex}${b.active_url ? ` · URL: ${b.active_url}` : ""}`
          : "每号独立 WKWebView 持久化沙箱，重启留存登录态、彻底防串号";

        let listenerHtml = "";
        if (isBridgeLive) {
          const liveTip = l.message || "内置小窗实时桥接在线，支持自动抓取商品/聊天与双向收发";
          listenerHtml = `
            <span class="badge badge-green bridge-live-badge" title="${escapeHtml(liveTip)}">
              <span class="status-dot dot-green"></span>
              <span>内置小窗实时桥接在线</span>
            </span>`;
        } else {
          let listenerDotClass = "dot-gray";
          let listenerText = "监听未启动";
          if (listenerRunning) {
            if (listenerMode === "cookie_ready") {
              listenerDotClass = "dot-green";
              listenerText = `真机监听中 (心跳 ${l.heartbeat_count ?? 0})`;
            } else if (listenerMode === "cookie_incomplete") {
              listenerDotClass = "dot-amber";
              listenerText = `Cookie 字段不全 (心跳 ${l.heartbeat_count ?? 0})`;
            } else {
              listenerDotClass = "dot-amber";
              listenerText = `待机监听 (心跳 ${l.heartbeat_count ?? 0})`;
            }
          }
          listenerHtml = `
            <span class="meta-value" title="${escapeHtml(l.message || listenerText)}">
              <span class="status-dot ${listenerDotClass}"></span>
              <span>${escapeHtml(listenerText)}</span>
            </span>`;
        }

        const proxyMasked = acc.proxy_masked || acc.proxy_url || "";
        const proxyText = proxyMasked ? proxyMasked : "本地直连（建议配独立代理）";
        const cookieText = acc.has_cookie
          ? `已配置 (${acc.cookie_preview || "***"})`
          : isBridgeLive
          ? "内置小窗登录态在线"
          : "未配置 Cookie";
        const cookieDotClass = acc.has_cookie || isBridgeLive ? "dot-green" : "dot-gray";

        return `
          <article class="account-card" data-account-id="${acc.id}">
            <div class="account-card-head">
              <div class="account-title-wrap">
                <div class="account-name-row">
                  <span class="slot-tag">槽位 #${escapeHtml(acc.slot_index)}</span>
                  <h3 class="account-name" title="${escapeHtml(acc.name)}">${escapeHtml(acc.name)}</h3>
                  ${nickBadgeHtml}
                </div>
                <div class="account-remark" title="${escapeHtml(acc.remark || "无备注")}">${escapeHtml(acc.remark || "未填写店铺定位备注")}</div>
              </div>
              <div class="account-head-badges">
                ${browserBadge}
                ${loginBadge}
              </div>
            </div>

            <div class="account-meta-grid">
              <div class="meta-item">
                <span class="meta-label">监听状态</span>
                ${listenerHtml}
              </div>
              <div class="meta-item">
                <span class="meta-label">独立沙箱 ID</span>
                <span class="meta-value" title="${escapeHtml(sandboxTitle)}">
                  <span class="status-dot ${fullSandboxHex || browserRunning ? "dot-green" : "dot-amber"}"></span>
                  <span>${sandboxDisplay}</span>
                </span>
              </div>
              <div class="meta-item">
                <span class="meta-label">Cookie 状态</span>
                <span class="meta-value" title="${escapeHtml(cookieText)}">
                  <span class="status-dot ${cookieDotClass}"></span>
                  <span>${escapeHtml(cookieText)}</span>
                </span>
              </div>
              <div class="meta-item">
                <span class="meta-label">独立代理（已脱敏）</span>
                <span class="meta-value" title="${escapeHtml(proxyText)}">
                  <span class="status-dot ${proxyMasked ? "dot-green" : "dot-amber"}"></span>
                  <span>${escapeHtml(proxyText)}</span>
                </span>
              </div>
            </div>

            <div class="account-switches">
              <label class="toggle-inline">
                <input type="checkbox" data-acc-toggle="ai_enabled" data-id="${acc.id}" ${acc.ai_enabled ? "checked" : ""} />
                <span class="toggle-track"></span>
                <span class="toggle-label">AI 自动托管</span>
              </label>
              <label class="toggle-inline">
                <input type="checkbox" data-acc-toggle="auto_deliver" data-id="${acc.id}" ${acc.auto_deliver ? "checked" : ""} />
                <span class="toggle-track"></span>
                <span class="toggle-label">拍下自动发货</span>
              </label>
            </div>

            <div class="account-actions">
              <button type="button" class="btn btn-sm btn-success account-sync-all-btn" data-acc-action="sync-all" data-id="${acc.id}" title="一键同步该店铺的真实闲鱼商品与真实聊天记录（自动清理假演示数据）">
                <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <polyline points="23 4 23 10 17 10"></polyline>
                  <polyline points="1 20 1 14 7 14"></polyline>
                  <path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15"></path>
                </svg>
                <span>同步真实商品与聊天</span>
              </button>
              <button type="button" class="btn btn-sm ${browserRunning ? "btn-outline-danger" : "btn-accent"}" data-acc-action="${browserRunning ? "browser-stop" : "browser-start"}" data-id="${acc.id}">
                ${browserRunning ? "关闭内置小窗" : "打开内置小窗"}
              </button>
              <button type="button" class="btn btn-sm ${listenerRunning ? "btn-ghost" : "btn-outline"}" data-acc-action="${listenerRunning ? "listener-stop" : "listener-start"}" data-id="${acc.id}">
                ${listenerRunning ? "停止监听" : "启动监听"}
              </button>
              <div class="account-actions-sub">
                <button type="button" class="btn btn-outline btn-sm" data-acc-action="sync-cookie" data-id="${acc.id}" title="通过应用内置 WKWebView 沙箱一键读取并回填闲鱼登录态">
                  同步登录态
                </button>
                <div class="account-actions-sub-right">
                  <button type="button" class="btn btn-ghost btn-sm" data-acc-action="edit" data-id="${acc.id}">编辑</button>
                  <button type="button" class="btn btn-outline-danger btn-sm" data-acc-action="delete" data-id="${acc.id}">删除</button>
                </div>
              </div>
            </div>
          </article>
        `;
      })
      .join("");
  }

  function syncAccountSelectors() {
    const selectors = [
      { id: "chat-account-filter", allLabel: "全部", keepVal: state.chatAccountFilter },
      { id: "order-account-filter", allLabel: "全部店铺订单", keepVal: state.orderAccountFilter },
      { id: "product-account-filter", allLabel: "全部店铺商品", keepVal: state.productAccountFilter },
      { id: "rule-account-filter", allLabel: "全部店铺规则", keepVal: state.ruleAccountFilter },
      { id: "rule-account-scope", allLabel: "全部闲鱼店铺", keepVal: $("rule-account-scope")?.value || "" },
      { id: "analytics-account-filter", allLabel: "全部闲鱼店铺", keepVal: state.analyticsAccountFilter },
      { id: "mkt-account-filter", allLabel: "全部闲鱼店铺", keepVal: state.marketingAccountFilter },
      { id: "mkt-bp-account", allLabel: "全部闲鱼店铺商品", keepVal: $("mkt-bp-account")?.value || "" },
      { id: "sim-account", allLabel: null, keepVal: $("sim-account")?.value || "" },
      { id: "prod-account", allLabel: null, keepVal: $("prod-account")?.value || "" },
      { id: "ord-account", allLabel: null, keepVal: $("ord-account")?.value || "" },
    ];

    selectors.forEach(({ id, allLabel, keepVal }) => {
      const el = $(id);
      if (!el) return;
      const options = [];
      if (allLabel !== null) {
        options.push(`<option value="">${escapeHtml(allLabel)}</option>`);
      }
      state.accounts.forEach((acc) => {
        options.push(`<option value="${acc.id}">[#${acc.slot_index}] ${escapeHtml(acc.name)}</option>`);
      });
      el.innerHTML = options.join("");
      if (keepVal && state.accounts.some((a) => String(a.id) === String(keepVal))) {
        el.value = String(keepVal);
      } else if (allLabel === null && state.accounts.length > 0) {
        el.value = String(state.accounts[0].id);
      }
    });
  }

  function syncProductSelectors() {
    const simAccId = $("sim-account")?.value || "";
    const simProd = $("sim-product");
    const aiTestProd = $("ai-test-product");
    const ordAccId = $("ord-account")?.value || "";
    const ordProd = $("ord-product");

    if (simProd) {
      const prev = simProd.value;
      const filtered = simAccId
        ? state.products.filter((p) => String(p.account_id) === String(simAccId))
        : state.products;
      const list = filtered.length ? filtered : state.products;
      simProd.innerHTML =
        `<option value="">不指定具体商品</option>` +
        list
          .map((p) => `<option value="${p.id}">¥${formatMoney(p.price)} - ${escapeHtml(p.title)}</option>`)
          .join("");
      if (prev && list.some((p) => String(p.id) === String(prev))) {
        simProd.value = prev;
      } else if (list.length > 0) {
        simProd.value = String(list[0].id);
      }
    }

    if (ordProd) {
      const prev = ordProd.value;
      const filtered = ordAccId
        ? state.products.filter((p) => String(p.account_id) === String(ordAccId))
        : state.products;
      const list = filtered.length ? filtered : state.products;
      ordProd.innerHTML =
        `<option value="">自定义商品</option>` +
        list
          .map((p) => `<option value="${p.id}">¥${formatMoney(p.price)} - ${escapeHtml(p.title)}</option>`)
          .join("");
      if (prev && list.some((p) => String(p.id) === String(prev))) {
        ordProd.value = prev;
      }
    }

    if (aiTestProd) {
      const prev = aiTestProd.value;
      aiTestProd.innerHTML =
        `<option value="">不关联商品</option>` +
        state.products
          .map(
            (p) =>
              `<option value="${p.id}">¥${formatMoney(p.price)} (底价¥${formatMoney(p.min_price)}) - ${escapeHtml(p.title)}</option>`
          )
          .join("");
      if (prev && state.products.some((p) => String(p.id) === String(prev))) {
        aiTestProd.value = prev;
      } else if (state.products.length > 0) {
        aiTestProd.value = String(state.products[0].id);
      }
    }
  }

  // ===== 渲染：聚合客服工作台 =====
  function getFilteredConversations() {
    const kw = state.chatSearch.trim().toLowerCase();
    const st = state.chatStatusFilter;
    const accFilter = state.chatAccountFilter;

    const list = state.conversations.filter((conv) => {
      if (accFilter && String(conv.account_id) !== String(accFilter)) return false;
      if (st === "unread" && Number(conv.unread_count) <= 0) return false;
      if (st === "needs_reply" && !conv.needs_reply) return false;
      if (st === "pinned" && !conv.is_pinned) return false;
      if (st === "starred" && !conv.is_starred) return false;
      if (st === "handoff" && conv.status !== "handoff") return false;
      if (
        st === "ai" &&
        !(conv.ai_enabled && conv.status !== "resolved" && conv.status !== "closed" && conv.status !== "handoff")
      ) {
        return false;
      }
      if (st === "resolved" && conv.status !== "resolved" && conv.status !== "closed") return false;

      if (kw) {
        const tagsStr = Array.isArray(conv.buyer_tags) ? conv.buyer_tags.join(" ") : "";
        const hay = `${conv.buyer_name || ""} ${conv.last_message || ""} ${conv.product_title || ""} ${conv.account_name || ""} ${conv.buyer_notes || ""} ${conv.assigned_agent || ""} ${tagsStr}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    // 置顶优先，其次更新时间倒序
    return list.sort((a, b) => {
      if (Boolean(a.is_pinned) !== Boolean(b.is_pinned)) {
        return a.is_pinned ? -1 : 1;
      }
      return String(b.updated_at || "").localeCompare(String(a.updated_at || ""));
    });
  }

  function renderConversations() {
    const listEl = $("conversation-list");
    if (!listEl) return;
    const filtered = getFilteredConversations();

    if (!state.conversations.length) {
      listEl.innerHTML = `<div class="empty-state compact">暂无买家会话，开启店铺监听或点击顶部「沙箱演练」验证客服流程</div>`;
      return;
    }

    if (!filtered.length) {
      listEl.innerHTML = `<div class="empty-state compact">当前筛选条件下暂无匹配会话</div>`;
      return;
    }

    listEl.innerHTML = filtered
      .map((conv) => {
        const active = Number(conv.id) === Number(state.activeConversationId);
        const acc = findAccountById(conv.account_id);
        const accLabel = conv.account_name || (acc ? acc.name : `店铺#${conv.account_id}`);
        const unread = Number(conv.unread_count) || 0;
        const hue = getShopColorHue(conv.account_id);

        let statusBadge = "";
        if (conv.is_blacklisted) {
          statusBadge = `<span class="badge badge-red">已拉黑</span>`;
        } else if (conv.status === "handoff") {
          statusBadge = `<span class="badge badge-orange">需人工</span>`;
        } else if (conv.status === "resolved" || conv.status === "closed") {
          statusBadge = `<span class="badge badge-gray">已处理</span>`;
        } else if (conv.ai_enabled) {
          statusBadge = `<span class="badge badge-blue">AI</span>`;
        } else {
          statusBadge = `<span class="badge badge-gray">人工</span>`;
        }

        const classes = [
          "conv-item",
          active ? "active" : "",
          conv.is_pinned ? "is-pinned" : "",
          unread > 0 ? "is-unread" : "",
          conv.is_blacklisted ? "is-blacklisted" : "",
        ]
          .filter(Boolean)
          .join(" ");

        const isRealConv = conv.source === "real_sync" || Boolean(conv.external_session_id);
        const sourceBadge = isRealConv
          ? `<span class="badge badge-green badge-live-conv" title="${conv.external_session_id ? `真实闲鱼会话 ID: ${escapeHtml(conv.external_session_id)}` : "真实同步会话"}">实盘</span>`
          : `<span class="badge badge-gray badge-demo" title="系统预置演示会话">演示</span>`;

        return `
          <button type="button" class="${classes}" data-conv-id="${conv.id}">
            <div class="conv-top">
              <div class="conv-title-left">
                <span class="conv-shop-dot" style="background:hsl(${hue} 78% 48%)"></span>
                <span class="conv-buyer" title="${escapeHtml(conv.buyer_name)}">${escapeHtml(conv.buyer_name)}</span>
                ${conv.is_pinned ? `<span class="conv-pin-icon" title="已置顶">顶</span>` : ""}
                ${conv.is_starred ? `<span class="conv-star-icon" title="已标星">★</span>` : ""}
              </div>
              <span class="conv-time">${escapeHtml(formatShortTime(conv.updated_at))}</span>
            </div>
            <div class="conv-mid">
              <div class="conv-preview">${escapeHtml(conv.last_message || "暂无消息")}</div>
              ${unread > 0 ? `<span class="unread-pill">${unread > 99 ? "99+" : unread}</span>` : ""}
            </div>
            <div class="conv-bottom">
              <div class="conv-badges">
                ${sourceBadge}
                <span class="conv-shop-tag">${escapeHtml(accLabel)}</span>
                ${statusBadge}
                ${conv.needs_reply ? `<span class="conv-wait-tag">待回复</span>` : ""}
                ${conv.assigned_agent ? `<span class="badge badge-purple">${escapeHtml(conv.assigned_agent)}</span>` : ""}
              </div>
            </div>
          </button>
        `;
      })
      .join("");
  }

  function renderChatHeader() {
    const conv = findConversationById(state.activeConversationId);
    const controls = $("chat-main-controls");
    const input = $("human-reply-input");
    const sendBtn = $("btn-human-send");
    const redeliverBtn = $("btn-conv-redeliver");
    const sourceBadgeEl = $("chat-active-source-badge");
    const shopBadge = $("chat-active-shop-badge");
    const agentBadge = $("chat-active-agent-badge");
    const tagsEl = $("chat-active-tags");
    const avatarEl = $("chat-active-avatar");
    const blacklistBanner = $("chat-blacklist-banner");

    const toolBtnIds = [
      "btn-tool-emoji",
      "btn-tool-image",
      "btn-tool-product",
      "btn-tool-quick-reply",
      "btn-tool-change-price",
      "btn-tool-remind-pay",
    ];

    if (!conv) {
      $("chat-active-buyer").textContent = "请选择左侧会话";
      $("chat-active-meta").textContent =
        "实时汇聚多店铺买家咨询、AI 智能议价、订单改价发货卡片与防封合规过滤";
      if (avatarEl) avatarEl.textContent = "买";
      if (sourceBadgeEl) sourceBadgeEl.classList.add("hidden");
      if (shopBadge) shopBadge.classList.add("hidden");
      if (agentBadge) agentBadge.classList.add("hidden");
      if (tagsEl) tagsEl.innerHTML = "";
      if (blacklistBanner) blacklistBanner.classList.add("hidden");
      if (controls) controls.classList.add("hidden");
      if (input) input.disabled = true;
      if (sendBtn) sendBtn.disabled = true;
      toolBtnIds.forEach((id) => {
        const el = $(id);
        if (el) el.disabled = true;
      });
      return;
    }

    const acc = findAccountById(conv.account_id);
    const accLabel = conv.account_name || (acc ? acc.name : `店铺#${conv.account_id}`);
    const isRealConv = conv.source === "real_sync" || Boolean(conv.external_session_id);
    const statusLabel =
      conv.status === "handoff"
        ? "需人工介入"
        : conv.status === "resolved" || conv.status === "closed"
        ? "已处理"
        : conv.needs_reply
        ? "待回复"
        : "对话中";

    if (avatarEl) avatarEl.textContent = String(conv.buyer_name || "买").slice(0, 1);
    $("chat-active-buyer").textContent = conv.buyer_name;
    if (sourceBadgeEl) {
      sourceBadgeEl.textContent = isRealConv ? "实盘" : "演示";
      sourceBadgeEl.className = isRealConv ? "badge badge-green badge-live-conv" : "badge badge-gray badge-demo";
      sourceBadgeEl.title = isRealConv
        ? `真实闲鱼会话${conv.external_session_id ? ` (${conv.external_session_id})` : ""}，回复将自动下发至内置小窗发送`
        : "系统预置演示会话";
    }
    if (shopBadge) {
      shopBadge.textContent = accLabel;
      shopBadge.classList.remove("hidden");
    }
    if (agentBadge) {
      if (conv.assigned_agent) {
        agentBadge.textContent = `坐席：${conv.assigned_agent}`;
        agentBadge.classList.remove("hidden");
      } else {
        agentBadge.classList.add("hidden");
      }
    }
    if (tagsEl) {
      const tags = Array.isArray(conv.buyer_tags) ? conv.buyer_tags : [];
      tagsEl.innerHTML = tags
        .slice(0, 4)
        .map((t) => `<span class="badge badge-gray">${escapeHtml(t)}</span>`)
        .join("");
    }

    const metaParts = [`状态：${statusLabel}`];
    if (conv.buyer_notes) metaParts.push(`备注：${conv.buyer_notes}`);
    if (conv.product_title) metaParts.push(`咨询：${conv.product_title}`);
    $("chat-active-meta").textContent = metaParts.join(" · ");

    if (blacklistBanner) {
      blacklistBanner.classList.toggle("hidden", !conv.is_blacklisted);
    }

    if (controls) controls.classList.remove("hidden");
    $("toggle-conv-ai").checked = Boolean(conv.ai_enabled);

    const pinBtn = $("btn-conv-pin");
    if (pinBtn) {
      pinBtn.classList.toggle("is-active", Boolean(conv.is_pinned));
      pinBtn.title = conv.is_pinned ? "取消置顶会话" : "置顶会话";
    }
    const starBtn = $("btn-conv-star");
    if (starBtn) {
      starBtn.classList.toggle("is-active", Boolean(conv.is_starred));
      starBtn.title = conv.is_starred ? "取消标星" : "标星会话";
    }
    const blBtn = $("btn-conv-blacklist");
    if (blBtn) {
      blBtn.classList.toggle("is-active", Boolean(conv.is_blacklisted));
      blBtn.title = conv.is_blacklisted ? "解除拉黑该买家" : "拉黑该买家";
    }
    const readBtn = $("btn-conv-mark-read");
    if (readBtn) {
      const needClear = Number(conv.unread_count) > 0 || Boolean(conv.needs_reply);
      readBtn.classList.toggle("is-active", !needClear);
      readBtn.title = needClear ? "标为已读并消除待回复" : "重新标为待回复";
    }

    if (redeliverBtn) {
      redeliverBtn.disabled = !conv.product_id;
      redeliverBtn.title = conv.product_id
        ? "手动补发当前关联商品的自动发货文案"
        : "该会话未关联商品，无法补发";
    }

    if (input) input.disabled = false;
    if (sendBtn) sendBtn.disabled = false;
    toolBtnIds.forEach((id) => {
      const el = $(id);
      if (el) el.disabled = false;
    });
  }

  function renderChatContextProductBar() {
    const bar = $("chat-context-product-bar");
    if (!bar) return;
    const conv = findConversationById(state.activeConversationId);
    const prod = conv && conv.product_id ? findProductById(conv.product_id) : null;
    if (!conv || !prod) {
      bar.classList.add("hidden");
      return;
    }
    bar.classList.remove("hidden");
    $("ctx-prod-title").textContent = prod.title;
    $("ctx-prod-price").textContent = `¥${formatMoney(prod.price)}`;
    $("ctx-prod-floor").textContent = `底价 ¥${formatMoney(prod.min_price)}`;
  }

  function isStreamNearBottom(stream, threshold = 88) {
    if (!stream) return true;
    return stream.scrollHeight - stream.scrollTop - stream.clientHeight <= threshold;
  }

  function buildMessageTelemetryHtml(msg) {
    const meta = safeParseJson(msg.meta_json) || {};
    const pills = [];

    if (typeof msg.engine_mode === "string" && msg.engine_mode.startsWith("auto_rule:")) {
      const ruleType = msg.engine_mode.slice("auto_rule:".length);
      const rLabel = RULE_TYPE_META[ruleType]?.label || ruleType;
      const ruleName = meta.rule_name ? `·${meta.rule_name}` : "";
      pills.push(
        `<span class="telemetry-pill rule" title="命中自动回复规则">命中规则：${escapeHtml(rLabel)}${escapeHtml(ruleName)}</span>`
      );
    } else if (meta.matched_rule && meta.matched_rule.name) {
      pills.push(
        `<span class="telemetry-pill rule">命中规则：${escapeHtml(meta.matched_rule.name)}</span>`
      );
    }

    if (typeof msg.latency_ms === "number" && Number.isFinite(msg.latency_ms)) {
      pills.push(`<span class="telemetry-pill" title="AI 生成耗时">${msg.latency_ms}ms</span>`);
    } else if (typeof meta.latency_ms === "number") {
      pills.push(`<span class="telemetry-pill" title="AI 生成耗时">${meta.latency_ms}ms</span>`);
    }

    const tokens =
      typeof msg.total_tokens === "number" && msg.total_tokens > 0
        ? msg.total_tokens
        : typeof meta.total_tokens === "number" && meta.total_tokens > 0
        ? meta.total_tokens
        : null;
    if (tokens !== null) {
      pills.push(`<span class="telemetry-pill" title="Token 总消耗">${tokens} tok</span>`);
    }

    if (meta.model_used) {
      pills.push(`<span class="telemetry-pill">${escapeHtml(meta.model_used)}</span>`);
    }

    const hits = Array.isArray(meta.sensitive_hits) ? meta.sensitive_hits : [];
    if (meta.compliance_filtered || hits.length > 0) {
      const tip = hits.length ? `命中词：${hits.join("、")}` : "已触发闲鱼防封敏感词过滤";
      pills.push(
        `<span class="telemetry-pill danger" title="${escapeHtml(tip)}">敏感词已过滤${hits.length ? ` (${hits.length})` : ""}</span>`
      );
    }

    const errMsg = meta.fallback_error || meta.error;
    if (errMsg) {
      pills.push(`<span class="telemetry-pill warn" title="${escapeHtml(errMsg)}">降级告警</span>`);
    }

    if (meta.delivery_skipped_reason) {
      pills.push(
        `<span class="telemetry-pill warn" title="${escapeHtml(meta.delivery_skipped_reason)}">已防重复发货</span>`
      );
    }

    if (meta.bridge_dispatched || meta.real_sent) {
      pills.push(
        `<span class="telemetry-pill bridge-sent" title="该条回复已自动下发至内置闲鱼小窗发送">已下发至内置小窗发送</span>`
      );
    }

    if (!pills.length) return "";
    return `<div class="msg-telemetry">${pills.join("")}</div>`;
  }

  function renderRichBubbleBody(msg, meta) {
    const msgType = msg.msg_type || "text";

    if (msgType === "image") {
      const rawUrl = (meta && (meta.image_url || meta.url)) || msg.content || "";
      const caption = (meta && meta.caption) || (rawUrl !== msg.content ? msg.content : "");
      if (isSafeImageUrl(rawUrl)) {
        return `
          <div class="msg-image-card">
            <img class="msg-image-thumb" src="${escapeHtml(rawUrl)}" alt="${escapeHtml(caption || "图片消息")}" loading="lazy" />
            ${caption && caption !== "[图片]" ? `<div class="msg-image-caption">${escapeHtml(caption)}</div>` : ""}
          </div>`;
      }
      return `<div class="msg-bubble">${escapeHtml(msg.content || "[图片消息]")}</div>`;
    }

    if (msgType === "product_card") {
      const title = (meta && meta.title) || msg.content || "推荐商品";
      const price = meta && meta.price !== undefined ? `¥${formatMoney(meta.price)}` : "";
      const minPrice = meta && meta.min_price !== undefined ? `底价 ¥${formatMoney(meta.min_price)}` : "";
      const desc = (meta && meta.description) || "";
      return `
        <div class="msg-product-card">
          <div class="msg-product-card-head">
            <span class="badge badge-amber">商品推荐卡片</span>
            ${meta && meta.stock !== undefined ? `<span class="muted small">库存 ${escapeHtml(meta.stock)}</span>` : ""}
          </div>
          <div class="msg-product-card-title">${escapeHtml(title)}</div>
          ${desc ? `<div class="muted small" style="margin-top:4px">${escapeHtml(desc)}</div>` : ""}
          <div class="msg-product-card-price">
            ${price ? `<strong>${escapeHtml(price)}</strong>` : ""}
            ${minPrice ? `<span class="muted small">${escapeHtml(minPrice)}</span>` : ""}
          </div>
        </div>`;
    }

    if (msgType === "order_card") {
      const intent = msg.intent || (meta && meta.action) || "";
      let cardMod = "";
      let cardHead = "订单状态卡片";
      if (intent === "order_shipped") {
        cardMod = "card-ship";
        cardHead = "订单已发货";
      } else if (intent === "order_change_price") {
        cardMod = "card-price";
        cardHead = "订单改价通知";
      } else if (intent === "order_refund") {
        cardMod = "card-refund";
        cardHead = "订单退款处理";
      } else if (intent === "order_remind_pay") {
        cardMod = "card-price";
        cardHead = "待付款催付提醒";
      } else if (intent === "order_rated") {
        cardMod = "card-ship";
        cardHead = "订单评价完成";
      }

      const orderNo = (meta && meta.order_no) || "";
      const tracking =
        meta && (meta.express_company || meta.tracking_no)
          ? `${meta.express_company || ""} ${meta.tracking_no || ""}`.trim()
          : "";
      const priceLine =
        meta && meta.final_price !== undefined
          ? `实付金额：¥${formatMoney(meta.final_price)}`
          : "";

      return `
        <div class="msg-order-card ${cardMod}">
          <div class="msg-order-card-head">
            <strong>${escapeHtml(cardHead)}</strong>
            ${orderNo ? `<span class="muted small">${escapeHtml(orderNo)}</span>` : ""}
          </div>
          <div class="msg-order-card-body">${escapeHtml(msg.content)}</div>
          ${
            tracking || priceLine
              ? `<div class="msg-order-card-foot">
                   ${priceLine ? `<span>${escapeHtml(priceLine)}</span>` : ""}
                   ${tracking ? `<span>物流：${escapeHtml(tracking)}</span>` : ""}
                 </div>`
              : ""
          }
        </div>`;
    }

    return `<div class="msg-bubble">${escapeHtml(msg.content)}</div>`;
  }

  function renderMessages({ forceScroll = false, hasNewMessages = false } = {}) {
    const stream = $("message-list");
    const scrollBtn = $("btn-scroll-bottom");
    if (!stream) return;

    const wasNearBottom = isStreamNearBottom(stream);
    const prevScrollTop = stream.scrollTop;

    if (!state.activeConversationId) {
      stream.innerHTML = `
        <div class="empty-state">
          <p>尚未选中会话</p>
          <span class="muted small">所有店铺收到的买家消息、规则/AI 回复、订单改价发货卡片与防封过滤记录都会实时聚合在此。</span>
        </div>`;
      if (scrollBtn) scrollBtn.classList.add("hidden");
      return;
    }

    if (!state.activeMessages.length) {
      stream.innerHTML = `<div class="empty-state">该会话暂无消息记录</div>`;
      if (scrollBtn) scrollBtn.classList.add("hidden");
      return;
    }

    stream.innerHTML = state.activeMessages
      .map((msg) => {
        const sender = msg.sender_type || "buyer";
        const msgType = msg.msg_type || "text";
        const timeText = formatTime(msg.created_at);
        const intentText = formatIntent(msg.intent);
        const meta = safeParseJson(msg.meta_json) || {};

        if (msg.is_recalled || msgType === "recalled") {
          return `
            <div class="msg-row msg-recalled" data-msg-id="${msg.id}">
              <div class="msg-recalled-pill">已撤回一条消息 · ${escapeHtml(timeText)}</div>
            </div>`;
        }

        const isDelivery =
          sender === "delivery" ||
          msg.intent === "auto_deliver" ||
          msg.intent === "auto_delivery" ||
          msg.intent === "manual_redeliver";

        if (isDelivery) {
          const cardTitle =
            msg.intent === "manual_redeliver" ? "手动补发卡片" : "自动发货卡片";
          return `
            <div class="msg-row msg-system" data-msg-id="${msg.id}">
              <div class="delivery-card">
                <div class="delivery-card-head">
                  <span>${escapeHtml(cardTitle)}</span>
                  <span>${escapeHtml(timeText)}</span>
                </div>
                <div class="delivery-card-body">${escapeHtml(msg.content)}</div>
              </div>
            </div>`;
        }

        if (sender === "system" && msgType !== "order_card") {
          return `
            <div class="msg-row msg-system" data-msg-id="${msg.id}">
              <div class="msg-recalled-pill">${escapeHtml(msg.content)} · ${escapeHtml(timeText)}</div>
            </div>`;
        }

        const recallBtnHtml =
          sender !== "buyer"
            ? `<div class="msg-hover-actions">
                 <button type="button" class="btn-msg-recall" data-recall-msg-id="${msg.id}" title="撤回此条消息">撤回</button>
               </div>`
            : "";

        const bodyHtml = renderRichBubbleBody(msg, meta);

        if (sender === "buyer") {
          return `
            <div class="msg-row msg-buyer" data-msg-id="${msg.id}">
              <div class="msg-meta">
                <strong>买家</strong>
                <span>${escapeHtml(timeText)}</span>
              </div>
              <div class="msg-bubble-wrap">${bodyHtml}</div>
            </div>`;
        }

        if (sender === "human" || (sender === "system" && msgType === "order_card")) {
          const activeConv = findConversationById(state.activeConversationId);
          const activeAcc = activeConv ? findAccountById(activeConv.account_id) : null;
          const isRealConv = Boolean(
            activeConv && (activeConv.source === "real_sync" || activeConv.external_session_id)
          );
          const showBridgeSent =
            sender === "human" &&
            (Boolean(meta.bridge_dispatched || meta.real_sent) ||
              (isRealConv && Boolean(activeAcc?.browser_status?.running || activeAcc?.bridge_connected)));
          const humanTelemetryHtml = showBridgeSent
            ? `<div class="msg-telemetry"><span class="telemetry-pill bridge-sent" title="已下发至内置闲鱼小窗真实发送">已下发至内置小窗发送</span></div>`
            : "";
          return `
            <div class="msg-row msg-human" data-msg-id="${msg.id}">
              <div class="msg-meta">
                ${intentText ? `<span class="badge badge-amber">${escapeHtml(intentText)}</span>` : ""}
                <span class="badge badge-green">${sender === "system" ? "订单系统" : "人工客服"}</span>
                <span>${escapeHtml(timeText)}</span>
              </div>
              <div class="msg-bubble-wrap">
                ${recallBtnHtml}
                ${bodyHtml}
              </div>
              ${humanTelemetryHtml}
            </div>`;
        }

        // AI / 自动规则回复
        let engineLabel = "";
        if (msg.engine_mode === "llm") {
          engineLabel = "大模型 LLM";
        } else if (typeof msg.engine_mode === "string" && msg.engine_mode.startsWith("auto_rule:")) {
          engineLabel = "自动规则";
        } else if (msg.engine_mode) {
          engineLabel = "规则引擎";
        }
        const activeConvForAi = findConversationById(state.activeConversationId);
        const activeAccForAi = activeConvForAi ? findAccountById(activeConvForAi.account_id) : null;
        const isRealAiConv = Boolean(
          activeConvForAi && (activeConvForAi.source === "real_sync" || activeConvForAi.external_session_id)
        );
        const aiMetaMerged =
          !meta.bridge_dispatched &&
          !meta.real_sent &&
          isRealAiConv &&
          Boolean(activeAccForAi?.browser_status?.running || activeAccForAi?.bridge_connected)
            ? { ...msg, meta_json: JSON.stringify({ ...meta, bridge_dispatched: true }) }
            : msg;
        const telemetryHtml = buildMessageTelemetryHtml(aiMetaMerged);

        return `
          <div class="msg-row msg-ai" data-msg-id="${msg.id}">
            <div class="msg-meta">
              ${intentText ? `<span class="badge badge-amber">${escapeHtml(intentText)}</span>` : ""}
              ${engineLabel ? `<span class="badge badge-blue">${escapeHtml(engineLabel)}</span>` : ""}
              <span>自动接待 · ${escapeHtml(timeText)}</span>
            </div>
            <div class="msg-bubble-wrap">
              ${recallBtnHtml}
              ${bodyHtml}
            </div>
            ${telemetryHtml}
          </div>`;
      })
      .join("");

    if (forceScroll || wasNearBottom) {
      stream.scrollTop = stream.scrollHeight;
      if (scrollBtn) scrollBtn.classList.add("hidden");
    } else {
      stream.scrollTop = prevScrollTop;
      if (hasNewMessages && scrollBtn) {
        scrollBtn.classList.remove("hidden");
      }
    }
  }

  // ===== 渲染：右侧 3 Tab 业务助手 =====
  function renderInspectorOrders() {
    const listEl = $("inspector-orders-list");
    const countEl = $("inspector-orders-count");
    if (!listEl) return;

    const conv = findConversationById(state.activeConversationId);
    if (!conv) {
      if (countEl) countEl.textContent = "0";
      listEl.innerHTML = `<div class="empty-state compact">选中会话后展示该买家在本店的全部订单，支持一键改价、发货、催付、评价与处理退款。</div>`;
      return;
    }

    const allOrders = state.activeBuyerOrders || [];
    if (countEl) countEl.textContent = String(allOrders.length);

    const statusFilter = state.inspectorOrderFilter;
    const filtered = statusFilter
      ? allOrders.filter((o) => o.status === statusFilter)
      : allOrders;

    if (!allOrders.length) {
      listEl.innerHTML = `<div class="empty-state compact">该买家在本店暂无订单记录，可点击上方「+ 建单」快速创建。</div>`;
      return;
    }

    if (!filtered.length) {
      listEl.innerHTML = `<div class="empty-state compact">该状态下暂无订单</div>`;
      return;
    }

    listEl.innerHTML = filtered
      .map((ord) => {
        const stMeta = ORDER_STATUS_META[ord.status] || { label: ord.status, badge: "badge-gray" };
        const priceChanged = Math.abs(Number(ord.final_price) - Number(ord.original_price)) > 0.001;
        const trackingLine =
          ord.express_company || ord.tracking_no
            ? `${ord.express_company || "物流"} · ${ord.tracking_no || "-"}`
            : "";

        const actionBtns = [];
        if (ord.status === "pending_payment") {
          actionBtns.push(`<button type="button" class="btn btn-accent btn-xs" data-order-action="change-price" data-id="${ord.id}">改价</button>`);
          actionBtns.push(`<button type="button" class="btn btn-outline btn-xs" data-order-action="remind-pay" data-id="${ord.id}">${ord.reminded_pay ? "再次催付" : "催付"}</button>`);
        }
        if (ord.status === "pending_shipment" || ord.status === "pending_payment") {
          actionBtns.push(`<button type="button" class="btn btn-primary btn-xs" data-order-action="ship" data-id="${ord.id}">发货</button>`);
        }
        if (ord.status === "shipped" || ord.status === "completed") {
          actionBtns.push(`<button type="button" class="btn btn-outline btn-xs" data-order-action="rate" data-id="${ord.id}">${ord.evaluated ? "已评" : "评价"}</button>`);
        }
        if (ord.status !== "closed") {
          actionBtns.push(`<button type="button" class="btn btn-outline-danger btn-xs" data-order-action="refund" data-id="${ord.id}">${ord.status === "refunding" ? "处理退款" : "退款"}</button>`);
        }

        return `
          <div class="order-mini-card" data-order-id="${ord.id}">
            <div class="order-mini-head">
              <span class="order-mini-no" title="${escapeHtml(ord.order_no)}">${escapeHtml(ord.order_no)}</span>
              <span class="badge ${stMeta.badge}">${escapeHtml(stMeta.label)}</span>
            </div>
            <div class="order-mini-title">${escapeHtml(ord.product_title)}</div>
            <div class="order-mini-price-row">
              <strong class="order-mini-pay">¥${formatMoney(ord.final_price)}</strong>
              ${priceChanged ? `<span class="order-mini-orig">原 ¥${formatMoney(ord.original_price)}</span>` : ""}
              ${ord.reminded_pay ? `<span class="badge badge-amber">已催付</span>` : ""}
              ${ord.evaluated ? `<span class="badge badge-green">已评价</span>` : ""}
            </div>
            ${trackingLine ? `<div class="order-mini-tracking">${escapeHtml(trackingLine)}</div>` : ""}
            ${ord.remark ? `<div class="muted small">备注：${escapeHtml(ord.remark)}</div>` : ""}
            <div class="order-mini-actions">${actionBtns.join("")}</div>
          </div>
        `;
      })
      .join("");
  }

  function renderInspectorQuickReplies() {
    const listEl = $("quick-reply-list");
    const groupSelect = $("inspector-qr-group");
    if (!listEl) return;

    const groups = Array.from(new Set(state.quickReplies.map((q) => q.group_name).filter(Boolean)));
    if (groupSelect) {
      const prev = state.inspectorQrGroup;
      groupSelect.innerHTML =
        `<option value="">全部分组话术 (${state.quickReplies.length})</option>` +
        groups.map((g) => `<option value="${escapeHtml(g)}">${escapeHtml(g)}</option>`).join("");
      if (prev && groups.includes(prev)) {
        groupSelect.value = prev;
      } else {
        state.inspectorQrGroup = "";
      }
    }

    const kw = state.inspectorQrSearch.trim().toLowerCase();
    const filtered = state.quickReplies.filter((q) => {
      if (state.inspectorQrGroup && q.group_name !== state.inspectorQrGroup) return false;
      if (kw) {
        const hay = `${q.title || ""} ${q.content || ""} ${q.shortcut || ""} ${q.group_name || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!filtered.length) {
      listEl.innerHTML = `<div class="empty-state compact">暂无匹配的快捷话术，点击「+ 新增」创建</div>`;
      return;
    }

    listEl.innerHTML = filtered
      .map(
        (q) => `
          <div class="quick-reply-btn" data-qr-card-id="${q.id}" title="单击填入输入框，双击直接发送">
            <div class="qr-item-head">
              <span class="qr-item-title">${escapeHtml(q.title)}</span>
              <span class="qr-item-meta">
                ${q.shortcut ? `<code class="slash-code">${escapeHtml(q.shortcut)}</code>` : ""}
                <span class="muted small">${escapeHtml(q.use_count ?? 0)}次</span>
              </span>
            </div>
            <div class="qr-item-body">${escapeHtml(q.content)}</div>
            <div class="qr-item-actions">
              <span class="badge badge-gray">${escapeHtml(q.group_name)}</span>
              <button type="button" class="btn btn-accent btn-xs" data-qr-direct-send="${q.id}">直接发送</button>
            </div>
          </div>
        `
      )
      .join("");
  }

  function renderInspectorProduct() {
    const body = $("inspector-product-body");
    const sendBtn = $("btn-inspector-send-product");
    const redeliverBtn = $("btn-inspector-redeliver");
    if (!body) return;

    const conv = findConversationById(state.activeConversationId);
    const prod = conv && conv.product_id ? findProductById(conv.product_id) : null;

    if (sendBtn) sendBtn.disabled = !prod;
    if (redeliverBtn) redeliverBtn.disabled = !prod;

    if (!conv || !conv.product_id) {
      body.innerHTML = `<div class="muted small">当前会话未绑定商品；选中已关联商品的买家会话后，将自动展示标价、砍价底线与自动发货文案。</div>`;
      return;
    }

    if (!prod) {
      body.innerHTML = `<div class="muted small">关联商品 #${escapeHtml(conv.product_id)}（${escapeHtml(conv.product_title || "已删除")}）</div>`;
      return;
    }

    body.innerHTML = `
      <div class="prod-title-cell">${escapeHtml(prod.title)}</div>
      <div class="inspector-kv"><span>标价</span><strong>¥${formatMoney(prod.price)}</strong></div>
      <div class="inspector-kv"><span>最低砍价底线</span><strong class="price-floor">¥${formatMoney(prod.min_price)}</strong></div>
      <div class="inspector-kv"><span>库存</span><strong>${escapeHtml(prod.stock)} 件</strong></div>
      <div class="inspector-kv"><span>闲鱼币抵扣</span><strong>${Number(prod.xianyu_coin_discount) > 0 ? `${escapeHtml(prod.xianyu_coin_discount)}%` : "未开启"}</strong></div>
      <div class="inspector-kv"><span>累计擦亮</span><strong>${escapeHtml(prod.polish_count ?? 0)} 次</strong></div>
      <div class="inspector-kv"><span>状态</span><strong>${prod.status === "active" ? "在售" : "下架"}</strong></div>
      ${prod.description ? `<div class="muted small" style="margin-top:6px">${escapeHtml(prod.description)}</div>` : ""}
      <div class="inspector-delivery-box">
        <strong>自动发货文案：</strong>\n${escapeHtml(prod.delivery_content || "未配置自动发货内容")}
      </div>
    `;
  }

  function renderInspectorBuyer() {
    const conv = findConversationById(state.activeConversationId);
    const blToggle = $("toggle-buyer-blacklist");
    const tagInput = $("buyer-tag-input");
    const addTagBtn = $("btn-add-buyer-tag");
    const notesInput = $("buyer-notes-input");
    const saveBtn = $("btn-save-buyer-profile");
    const tagsList = $("buyer-tags-list");

    const disabled = !conv;
    if (blToggle) blToggle.disabled = disabled;
    if (tagInput) tagInput.disabled = disabled;
    if (addTagBtn) addTagBtn.disabled = disabled;
    if (notesInput) notesInput.disabled = disabled;
    if (saveBtn) saveBtn.disabled = disabled;

    if (!conv) {
      if ($("buyer-stat-orders")) $("buyer-stat-orders").textContent = "0";
      if ($("buyer-stat-spent")) $("buyer-stat-spent").textContent = "¥0.00";
      if ($("buyer-stat-convs")) $("buyer-stat-convs").textContent = "0";
      if (blToggle) blToggle.checked = false;
      if (notesInput) notesInput.value = "";
      if (tagsList) tagsList.innerHTML = `<span class="muted small">暂无标签</span>`;
      return;
    }

    const prof = state.activeBuyerProfile || {};
    const orderCount = Number(prof.order_count ?? state.activeBuyerOrders.length ?? 0);
    const totalSpent = Number(prof.total_spent ?? 0);
    const convCount = Array.isArray(prof.conversations) ? prof.conversations.length : 1;

    if ($("buyer-stat-orders")) $("buyer-stat-orders").textContent = String(orderCount);
    if ($("buyer-stat-spent")) $("buyer-stat-spent").textContent = `¥${formatMoney(totalSpent)}`;
    if ($("buyer-stat-convs")) $("buyer-stat-convs").textContent = String(convCount);
    if (blToggle) blToggle.checked = Boolean(prof.is_blacklisted ?? conv.is_blacklisted);
    if (notesInput) notesInput.value = prof.notes ?? conv.buyer_notes ?? "";

    renderBuyerTagsCloud();
  }

  function renderBuyerTagsCloud() {
    const tagsList = $("buyer-tags-list");
    if (!tagsList) return;
    if (!state.activeBuyerTags.length) {
      tagsList.innerHTML = `<span class="muted small">暂无标签，可在下方输入添加</span>`;
      return;
    }
    tagsList.innerHTML = state.activeBuyerTags
      .map(
        (tag, idx) => `
          <span class="word-tag custom-tag">
            <span>${escapeHtml(tag)}</span>
            <button type="button" class="word-tag-remove" data-remove-buyer-tag="${idx}" aria-label="移除标签">&times;</button>
          </span>`
      )
      .join("");
  }

  // ===== 表情面板 & 斜杠快捷话术联想 =====
  function renderEmojiPicker() {
    const grid = $("emoji-picker-grid");
    if (!grid) return;
    grid.innerHTML = COMMON_EMOJIS.map(
      (emoji) => `<button type="button" class="emoji-btn" data-emoji="${emoji}">${emoji}</button>`
    ).join("");
  }

  function insertTextAtCursor(textarea, text) {
    if (!textarea) return;
    const start = textarea.selectionStart ?? textarea.value.length;
    const end = textarea.selectionEnd ?? textarea.value.length;
    const before = textarea.value.slice(0, start);
    const after = textarea.value.slice(end);
    textarea.value = before + text + after;
    const nextPos = start + text.length;
    textarea.focus();
    try {
      textarea.setSelectionRange(nextPos, nextPos);
    } catch (_e) {}
  }

  function closeSlashSuggest() {
    state.slashOpen = false;
    state.slashMatches = [];
    state.slashActiveIndex = 0;
    const pop = $("slash-suggest-popover");
    if (pop) pop.classList.add("hidden");
  }

  function updateSlashSuggestFromInput() {
    const input = $("human-reply-input");
    const pop = $("slash-suggest-popover");
    if (!input || !pop || !state.activeConversationId) {
      closeSlashSuggest();
      return;
    }

    const val = input.value;
    const cursor = input.selectionStart ?? val.length;
    const beforeCursor = val.slice(0, cursor);
    const match = beforeCursor.match(/(?:^|\s)(\/[^\s]*)$/);

    if (!match) {
      closeSlashSuggest();
      return;
    }

    const token = match[1].toLowerCase();
    const query = token.slice(1);
    const matches = state.quickReplies
      .filter((q) => {
        if (!query) return true;
        const sc = String(q.shortcut || "").toLowerCase();
        const title = String(q.title || "").toLowerCase();
        const content = String(q.content || "").toLowerCase();
        const group = String(q.group_name || "").toLowerCase();
        return sc.includes(token) || sc.includes(query) || title.includes(query) || content.includes(query) || group.includes(query);
      })
      .slice(0, 8);

    if (!matches.length) {
      closeSlashSuggest();
      return;
    }

    state.slashMatches = matches;
    state.slashActiveIndex = Math.min(state.slashActiveIndex, matches.length - 1);
    state.slashOpen = true;
    renderSlashSuggestList();
    pop.classList.remove("hidden");
  }

  function renderSlashSuggestList() {
    const listEl = $("slash-suggest-list");
    if (!listEl) return;
    listEl.innerHTML = state.slashMatches
      .map(
        (q, idx) => `
          <button type="button" class="slash-item ${idx === state.slashActiveIndex ? "active" : ""}" data-slash-idx="${idx}">
            <div class="slash-item-head">
              <strong>${escapeHtml(q.title)}</strong>
              ${q.shortcut ? `<code class="slash-code">${escapeHtml(q.shortcut)}</code>` : `<span class="badge badge-gray">${escapeHtml(q.group_name)}</span>`}
            </div>
            <div class="slash-item-preview">${escapeHtml(q.content)}</div>
          </button>`
      )
      .join("");
  }

  function applySlashSelection(qr) {
    if (!qr) return;
    const input = $("human-reply-input");
    if (input) {
      const val = input.value;
      const cursor = input.selectionStart ?? val.length;
      const beforeCursor = val.slice(0, cursor);
      const afterCursor = val.slice(cursor);
      const replacedBefore = beforeCursor.replace(/(\/[^\s]*)$/, qr.content);
      input.value = replacedBefore + afterCursor;
      const pos = replacedBefore.length;
      input.focus();
      try {
        input.setSelectionRange(pos, pos);
      } catch (_e) {}
    }
    closeSlashSuggest();
    trackQuickReplyUse(qr.id);
  }

  async function trackQuickReplyUse(qrId) {
    if (!qrId) return;
    try {
      const updated = await apiRequest(`/api/quick-replies/${qrId}/use`, { method: "POST" });
      if (updated && updated.id) {
        const idx = state.quickReplies.findIndex((q) => Number(q.id) === Number(updated.id));
        if (idx >= 0) state.quickReplies[idx] = updated;
        renderInspectorQuickReplies();
        renderQuickRepliesPage();
      }
    } catch (_err) {
      // 计数失败不打断发消息
    }
  }

  // ===== 渲染：订单管理中心 =====
  function renderOrdersPage() {
    const tbody = $("orders-table-body");
    if (!tbody) return;

    const counts = {
      all: state.orders.length,
      pending_payment: 0,
      pending_shipment: 0,
      shipped: 0,
      refunding: 0,
      completed: 0,
      closed: 0,
    };
    let gmv = 0;

    state.orders.forEach((o) => {
      if (counts[o.status] !== undefined) counts[o.status] += 1;
      if (o.status === "pending_shipment" || o.status === "shipped" || o.status === "completed") {
        gmv += Number(o.final_price) || 0;
      }
    });

    const setElText = (id, v) => {
      const el = $(id);
      if (el) el.textContent = String(v);
    };

    setElText("ord-cnt-all", counts.all);
    setElText("ord-cnt-pending-payment", counts.pending_payment);
    setElText("ord-cnt-pending-shipment", counts.pending_shipment);
    setElText("ord-cnt-shipped", counts.shipped);
    setElText("ord-cnt-refunding", counts.refunding);
    setElText("ord-cnt-completed", counts.completed);
    setElText("ord-cnt-closed", counts.closed);

    setElText("ord-sum-total", counts.all);
    setElText("ord-sum-pending-pay", counts.pending_payment);
    setElText("ord-sum-pending-ship", counts.pending_shipment);
    setElText("ord-sum-refunding", counts.refunding);
    setElText("ord-sum-gmv", `¥${formatMoney(gmv)}`);

    const kw = state.orderSearch.trim().toLowerCase();
    const filtered = state.orders.filter((o) => {
      if (state.orderStatusFilter && o.status !== state.orderStatusFilter) return false;
      if (state.orderAccountFilter && String(o.account_id) !== String(state.orderAccountFilter)) {
        return false;
      }
      if (kw) {
        const hay = `${o.order_no || ""} ${o.buyer_name || ""} ${o.product_title || ""} ${o.tracking_no || ""} ${o.express_company || ""} ${o.remark || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!state.orders.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">暂无订单记录，点击右上角「+ 新建订单」或使用沙箱模拟拍下。</td></tr>`;
      return;
    }

    if (!filtered.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">当前筛选条件下暂无匹配订单</td></tr>`;
      return;
    }

    tbody.innerHTML = filtered
      .map((o) => {
        const acc = findAccountById(o.account_id);
        const accName = o.account_name || (acc ? acc.name : `店铺#${o.account_id}`);
        const stMeta = ORDER_STATUS_META[o.status] || { label: o.status, badge: "badge-gray" };
        const priceChanged = Math.abs(Number(o.final_price) - Number(o.original_price)) > 0.001;

        const btns = [];
        if (o.status === "pending_payment") {
          btns.push(`<button type="button" class="btn btn-accent btn-xs" data-order-action="change-price" data-id="${o.id}">改价</button>`);
          btns.push(`<button type="button" class="btn btn-outline btn-xs" data-order-action="remind-pay" data-id="${o.id}">${o.reminded_pay ? "再催付" : "催付"}</button>`);
        }
        if (o.status === "pending_shipment" || o.status === "pending_payment") {
          btns.push(`<button type="button" class="btn btn-primary btn-xs" data-order-action="ship" data-id="${o.id}">发货</button>`);
        }
        if (o.status === "shipped" || o.status === "completed") {
          btns.push(`<button type="button" class="btn btn-outline btn-xs" data-order-action="rate" data-id="${o.id}">${o.evaluated ? "已评" : "评价"}</button>`);
        }
        if (o.status !== "closed") {
          btns.push(`<button type="button" class="btn btn-outline-danger btn-xs" data-order-action="refund" data-id="${o.id}">${o.status === "refunding" ? "处理退款" : "退款"}</button>`);
        }
        btns.push(`<button type="button" class="btn btn-ghost btn-xs" data-order-action="edit" data-id="${o.id}">编辑</button>`);
        btns.push(`<button type="button" class="btn btn-outline-danger btn-xs" data-order-action="delete" data-id="${o.id}">删除</button>`);

        return `
          <tr>
            <td>
              <div><code>${escapeHtml(o.order_no)}</code></div>
              <div class="muted small">${escapeHtml(formatTime(o.created_at))}</div>
            </td>
            <td>
              <div><span class="badge badge-amber">${escapeHtml(accName)}</span></div>
              <div style="margin-top:4px"><strong>${escapeHtml(o.buyer_name)}</strong></div>
            </td>
            <td>
              <div class="prod-title-cell">${escapeHtml(o.product_title)}</div>
              ${o.remark ? `<div class="muted small">备注：${escapeHtml(o.remark)}</div>` : ""}
            </td>
            <td>
              <div><strong>¥${formatMoney(o.final_price)}</strong></div>
              ${priceChanged ? `<div class="muted small">原价 ¥${formatMoney(o.original_price)}</div>` : ""}
            </td>
            <td>
              ${
                o.express_company || o.tracking_no
                  ? `<div>${escapeHtml(o.express_company || "虚拟发货")}</div><div class="muted small"><code>${escapeHtml(o.tracking_no || "-")}</code></div>`
                  : `<span class="muted small">暂未发货</span>`
              }
            </td>
            <td>
              <div><span class="badge ${stMeta.badge}">${escapeHtml(stMeta.label)}</span></div>
              <div style="margin-top:4px">
                ${o.reminded_pay ? `<span class="badge badge-amber">已催付</span> ` : ""}
                ${o.evaluated ? `<span class="badge badge-green">已评价</span>` : ""}
              </div>
            </td>
            <td class="col-actions-wide">
              <div class="table-actions">${btns.join("")}</div>
            </td>
          </tr>
        `;
      })
      .join("");
  }

  // ===== 渲染：商品与自动发货 =====
  function renderProducts() {
    const tbody = $("products-table-body");
    if (!tbody) return;
    const kw = state.productSearch.trim().toLowerCase();

    const filtered = state.products.filter((p) => {
      if (state.productAccountFilter && String(p.account_id) !== String(state.productAccountFilter)) {
        return false;
      }
      if (state.productStatusFilter && p.status !== state.productStatusFilter) {
        return false;
      }
      if (kw) {
        const hay = `${p.title || ""} ${p.description || ""} ${p.delivery_content || ""} ${p.external_item_id || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!state.products.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">暂无商品，可点击「同步真实商品」或「+ 新增商品」。</td></tr>`;
      return;
    }

    if (!filtered.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">当前筛选条件下暂无匹配商品</td></tr>`;
      return;
    }

    tbody.innerHTML = filtered
      .map((prod) => {
        const acc = findAccountById(prod.account_id);
        const accName = acc ? acc.name : `账号 #${prod.account_id}`;
        const statusBadge =
          prod.status === "active"
            ? `<span class="badge badge-green">在售</span>`
            : prod.status === "sold"
            ? `<span class="badge badge-amber">已售</span>`
            : `<span class="badge badge-gray">下架</span>`;
        const coinDiscount = Number(prod.xianyu_coin_discount) || 0;
        const polishCount = Number(prod.polish_count) || 0;
        const autoPolish = prod.auto_polish !== false;
        const lastPolishText = prod.last_polished_at ? formatShortTime(prod.last_polished_at) : "从未擦亮";
        const isRealProd = prod.source === "real_sync";
        const isDemoProd = prod.source === "demo";
        const sourceBadgeHtml = isRealProd
          ? `<span class="badge badge-green">真实商品</span>`
          : isDemoProd
          ? `<span class="badge badge-gray badge-demo">演示</span>`
          : "";
        const extItemIdHtml = prod.external_item_id
          ? `<code class="item-id-code" title="真实闲鱼商品 ID">ID:${escapeHtml(prod.external_item_id)}</code>`
          : "";
        const thumbHtml = isSafeImageUrl(prod.pic_url)
          ? `<img class="prod-thumb" src="${escapeHtml(prod.pic_url)}" alt="${escapeHtml(prod.title)}" loading="lazy" referrerpolicy="no-referrer" onerror="this.style.display='none'" />`
          : "";

        return `
          <tr>
            <td><span class="badge badge-amber">${escapeHtml(accName)}</span></td>
            <td>
              <div class="prod-cell-with-thumb">
                ${thumbHtml}
                <div class="prod-cell-main">
                  <div class="prod-title-row">
                    <span class="prod-title-cell">${escapeHtml(prod.title)}</span>
                    ${sourceBadgeHtml}
                    ${extItemIdHtml}
                  </div>
                  <div class="prod-desc-cell">${escapeHtml(prod.description || "暂无商品说明")}</div>
                </div>
              </div>
            </td>
            <td>
              <div><strong>¥${formatMoney(prod.price)}</strong></div>
              <div class="small muted">底线 ¥${formatMoney(prod.min_price)}</div>
              ${coinDiscount > 0 ? `<div style="margin-top:3px"><span class="badge badge-purple">闲鱼币抵扣 ${escapeHtml(coinDiscount)}%</span></div>` : ""}
            </td>
            <td>
              <div>${escapeHtml(prod.stock)} 件</div>
              <div style="margin-top:4px">${statusBadge}</div>
            </td>
            <td>
              <div class="polish-meta-cell">
                <div class="polish-meta-row">
                  <span class="badge badge-blue">已擦 ${polishCount} 次</span>
                  <span class="badge ${autoPolish ? "badge-green" : "badge-gray"}">${autoPolish ? "自动擦亮" : "手动"}</span>
                </div>
                <div class="muted small">上次：${escapeHtml(lastPolishText)}</div>
              </div>
            </td>
            <td>
              <div class="delivery-preview-cell">${escapeHtml(prod.delivery_content || "未配置")}</div>
            </td>
            <td class="col-actions-wide">
              <div class="table-actions">
                <button type="button" class="btn btn-accent btn-sm" data-prod-action="polish" data-id="${prod.id}" ${prod.status !== "active" ? "disabled" : ""} title="${isRealProd && prod.external_item_id ? "立即擦亮并下发至内置小窗执行真实擦亮" : "立即擦亮该商品提升曝光"}">一键擦亮</button>
                <button type="button" class="btn btn-ghost btn-sm" data-prod-action="edit" data-id="${prod.id}">编辑</button>
                <button type="button" class="btn btn-outline-danger btn-sm" data-prod-action="delete" data-id="${prod.id}">删除</button>
              </div>
            </td>
          </tr>
        `;
      })
      .join("");
  }

  // ===== 渲染与交互：营销与擦亮中心 =====
  function renderMarketingStats() {
    const s = state.marketingStats || {};
    const setElText = (id, v) => {
      const el = $(id);
      if (el) el.textContent = String(v);
    };
    const todayPolished = Number(s.total_polished_today ?? 0);
    setElText("mkt-kpi-today", todayPolished);
    setElText("mkt-kpi-total", Number(s.total_polished_all ?? 0));
    setElText("mkt-kpi-eligible", Number(s.eligible_for_polish ?? 0));
    setElText("mkt-kpi-receipt", Number(s.pending_receipt_orders ?? 0));
    setElText("mkt-kpi-flower", Number(s.pending_flower_orders ?? 0));
    setElText("mkt-kpi-auto-status", s.auto_polish_enabled ? "已开启" : "未开启");
    setElText("nav-polish-today-badge", todayPolished > 99 ? "99+" : todayPolished);
  }

  function renderMarketingConfigForm() {
    const cfg = state.marketingConfig;
    if (!cfg) return;
    if ($("mkt-auto-polish-enabled")) $("mkt-auto-polish-enabled").checked = Boolean(cfg.auto_polish_enabled);
    if ($("mkt-auto-free-shipping")) $("mkt-auto-free-shipping").checked = Boolean(cfg.auto_free_shipping_tag);
    if ($("mkt-polish-time")) $("mkt-polish-time").value = cfg.polish_time || "09:30";
    if ($("mkt-polish-interval")) $("mkt-polish-interval").value = String(cfg.polish_interval_hours ?? 24);
    if ($("mkt-polish-random-delay")) $("mkt-polish-random-delay").value = String(cfg.polish_random_delay_sec ?? 3);
    if ($("mkt-polish-daily-limit")) $("mkt-polish-daily-limit").value = String(cfg.polish_daily_limit ?? 50);
    if ($("mkt-default-coin-discount")) $("mkt-default-coin-discount").value = String(cfg.default_coin_discount ?? 0);
    if ($("mkt-auto-remind-receipt")) $("mkt-auto-remind-receipt").checked = Boolean(cfg.auto_remind_receipt);
    if ($("mkt-remind-receipt-days")) $("mkt-remind-receipt-days").value = String(cfg.remind_receipt_days ?? 3);
    if ($("mkt-remind-receipt-template")) $("mkt-remind-receipt-template").value = cfg.remind_receipt_template || "";
    if ($("mkt-auto-request-flower")) $("mkt-auto-request-flower").checked = Boolean(cfg.auto_request_flower);
    if ($("mkt-request-flower-template")) $("mkt-request-flower-template").value = cfg.request_flower_template || "";
    const lastEl = $("mkt-last-auto-polish");
    if (lastEl) {
      lastEl.textContent = cfg.last_auto_polish_at
        ? `上次自动擦亮：${formatTime(cfg.last_auto_polish_at)}`
        : "上次自动擦亮：暂无";
    }
  }

  function renderMarketingProductsTable() {
    const tbody = $("mkt-products-table-body");
    if (!tbody) return;
    const accFilter = state.marketingAccountFilter;
    const activeProducts = state.products.filter((p) => {
      if (p.status !== "active") return false;
      if (accFilter && String(p.account_id) !== String(accFilter)) return false;
      return true;
    });

    if (!activeProducts.length) {
      tbody.innerHTML = `<tr><td colspan="8" class="empty-cell">当前筛选下暂无在售商品，请先在「商品」页上架商品。</td></tr>`;
      return;
    }

    tbody.innerHTML = activeProducts
      .map((p) => {
        const acc = findAccountById(p.account_id);
        const accName = acc ? acc.name : `店铺 #${p.account_id}`;
        const coin = Number(p.xianyu_coin_discount) || 0;
        const polishCount = Number(p.polish_count) || 0;
        const lastAt = p.last_polished_at ? formatTime(p.last_polished_at) : "从未擦亮";
        const autoPolish = p.auto_polish !== false;
        const srcBadge =
          p.source === "real_sync"
            ? `<span class="badge badge-green">真实商品</span>`
            : p.source === "demo"
            ? `<span class="badge badge-gray badge-demo">演示</span>`
            : "";
        const thumbSm = isSafeImageUrl(p.pic_url)
          ? `<img class="prod-thumb-sm" src="${escapeHtml(p.pic_url)}" alt="${escapeHtml(p.title)}" loading="lazy" referrerpolicy="no-referrer" onerror="this.style.display='none'" />`
          : "";
        return `
          <tr>
            <td>
              <div class="prod-cell-with-thumb">
                ${thumbSm}
                <div class="prod-cell-main">
                  <div class="prod-title-row">
                    <span class="prod-title-cell">${escapeHtml(p.title)}</span>
                    ${srcBadge}
                  </div>
                  <div class="muted small">底价 ¥${formatMoney(p.min_price)} · 库存 ${escapeHtml(p.stock)}${p.external_item_id ? ` · ID:${escapeHtml(p.external_item_id)}` : ""}</div>
                </div>
              </div>
            </td>
            <td><span class="badge badge-amber">${escapeHtml(accName)}</span></td>
            <td><strong>¥${formatMoney(p.price)}</strong></td>
            <td>${coin > 0 ? `<span class="badge badge-purple">${escapeHtml(coin)}%</span>` : `<span class="muted small">0%</span>`}</td>
            <td><strong>${polishCount}</strong> 次</td>
            <td class="small muted">${escapeHtml(lastAt)}</td>
            <td>
              <label class="toggle-inline toggle-compact">
                <input type="checkbox" data-mkt-prod-auto-polish="${p.id}" ${autoPolish ? "checked" : ""} />
                <span class="toggle-track"></span>
              </label>
            </td>
            <td class="col-actions">
              <div class="table-actions">
                <button type="button" class="btn btn-accent btn-xs" data-mkt-polish-id="${p.id}">立即擦亮</button>
                <button type="button" class="btn btn-ghost btn-xs" data-mkt-polish-force-id="${p.id}" title="忽略冷却间隔强制擦亮">强擦</button>
              </div>
            </td>
          </tr>`;
      })
      .join("");
  }

  function renderPolishLogsTable() {
    const tbody = $("mkt-polish-logs-body");
    if (!tbody) return;
    if (!state.polishLogs.length) {
      tbody.innerHTML = `<tr><td colspan="6" class="empty-cell">暂无擦亮与营销执行记录</td></tr>`;
      return;
    }

    tbody.innerHTML = state.polishLogs
      .map((log) => {
        const trig = POLISH_TRIGGER_LABELS[log.trigger_mode] || {
          label: log.trigger_mode || "manual",
          badge: "badge-gray",
        };
        const isSuccess = log.status === "success";
        return `
          <tr>
            <td class="audit-time">${escapeHtml(formatTime(log.created_at))}</td>
            <td><span class="badge ${trig.badge}">${escapeHtml(trig.label)}</span></td>
            <td><span class="badge badge-amber">${escapeHtml(log.account_name || `店铺#${log.account_id}`)}</span></td>
            <td><strong>${escapeHtml(log.product_title || `商品#${log.product_id}`)}</strong></td>
            <td><span class="badge ${isSuccess ? "badge-green" : "badge-gray"}">${isSuccess ? "成功" : "已跳过"}</span></td>
            <td class="small">${escapeHtml(log.message || "-")}</td>
          </tr>`;
      })
      .join("");
  }

  function buildMarketingConfigPayloadFromForm() {
    const base = state.marketingConfig || {};
    return {
      auto_polish_enabled: $("mkt-auto-polish-enabled") ? $("mkt-auto-polish-enabled").checked : Boolean(base.auto_polish_enabled),
      polish_time: ($("mkt-polish-time")?.value || base.polish_time || "09:30").trim(),
      polish_interval_hours: Math.round(Number($("mkt-polish-interval")?.value ?? base.polish_interval_hours ?? 24)),
      polish_random_delay_sec: Math.round(Number($("mkt-polish-random-delay")?.value ?? base.polish_random_delay_sec ?? 3)),
      polish_daily_limit: Math.round(Number($("mkt-polish-daily-limit")?.value ?? base.polish_daily_limit ?? 50)),
      auto_remind_receipt: $("mkt-auto-remind-receipt") ? $("mkt-auto-remind-receipt").checked : Boolean(base.auto_remind_receipt),
      remind_receipt_days: Math.round(Number($("mkt-remind-receipt-days")?.value ?? base.remind_receipt_days ?? 3)),
      remind_receipt_template: ($("mkt-remind-receipt-template")?.value ?? base.remind_receipt_template ?? "").trim(),
      auto_request_flower: $("mkt-auto-request-flower") ? $("mkt-auto-request-flower").checked : Boolean(base.auto_request_flower),
      request_flower_template: ($("mkt-request-flower-template")?.value ?? base.request_flower_template ?? "").trim(),
      auto_free_shipping_tag: $("mkt-auto-free-shipping") ? $("mkt-auto-free-shipping").checked : Boolean(base.auto_free_shipping_tag),
      default_coin_discount: Math.round(Number($("mkt-default-coin-discount")?.value ?? base.default_coin_discount ?? 0)),
      last_auto_polish_at: base.last_auto_polish_at || null,
    };
  }

  async function saveMarketingConfig(btn, successMsg = "擦亮与营销配置已保存") {
    const payload = buildMarketingConfigPayloadFromForm();
    if (!/^\d{2}:\d{2}$/.test(payload.polish_time)) {
      showToast("每日定时擦亮时间格式须为 HH:MM", "error");
      return;
    }
    if (payload.polish_interval_hours < 1 || payload.polish_interval_hours > 168) {
      showToast("最小擦亮间隔须在 1~168 小时之间", "error");
      return;
    }
    if (payload.polish_daily_limit < 1 || payload.polish_daily_limit > 500) {
      showToast("单店每日擦亮上限须在 1~500 之间", "error");
      return;
    }
    if (payload.default_coin_discount < 0 || payload.default_coin_discount > 30) {
      showToast("默认闲鱼币抵扣须在 0~30% 之间", "error");
      return;
    }

    await withButtonLoading(btn, "保存中...", async () => {
      try {
        const saved = await apiRequest("/api/marketing/config", {
          method: "PUT",
          body: payload,
        });
        state.marketingConfig = saved || payload;
        renderMarketingConfigForm();
        await loadMarketingStats().catch(() => {});
        showToast(successMsg, "success");
      } catch (err) {
        showToast(`保存营销配置失败：${err.message}`, "error");
      }
    });
  }

  async function handlePolishSingleProduct(productId, btn = null, force = false) {
    await withButtonLoading(btn, "擦亮中...", async () => {
      try {
        const url = force ? `/api/products/${productId}/polish?force=true` : `/api/products/${productId}/polish`;
        const log = await apiRequest(url, {
          method: "POST",
          body: { force: Boolean(force) },
        });
        if (log && log.status === "success") {
          showToast(log.message || `商品「${log.product_title || `#${productId}`}」擦亮成功`, "success");
        } else {
          showToast((log && log.message) || "该商品处于冷却间隔内，已跳过（如需立即擦亮请点强擦）", "info");
        }
        await Promise.all([loadProducts(), loadMarketingAll()]);
      } catch (err) {
        showToast(`擦亮失败：${err.message}`, "error");
      }
    });
  }

  async function handlePolishBatch(force = false) {
    const btn = force ? $("btn-mkt-polish-force") : $("btn-mkt-polish-batch");
    const accId = state.marketingAccountFilter ? Number(state.marketingAccountFilter) : null;
    const accObj = accId ? findAccountById(accId) : null;

    if (force) {
      const ok = await showConfirm({
        title: "确认强制立即全量擦亮",
        message: accObj
          ? `确定忽略冷却间隔，强制立即擦亮「${accObj.name}」的全部在售商品吗？`
          : "确定忽略冷却间隔，强制立即擦亮全部店铺的在售商品吗？",
        detail: "闲鱼平台建议每商品每 24 小时擦亮 1 次，频繁强制擦亮可能触发限流提示。",
        confirmText: "强制擦亮",
        danger: true,
      });
      if (!ok) return;
    }

    await withButtonLoading(btn, "擦亮中...", async () => {
      try {
        const res = await apiRequest("/api/products/polish-all", {
          method: "POST",
          body: {
            account_id: accId,
            force: Boolean(force),
          },
        });
        const msg =
          (res && res.message) ||
          `批量擦亮完成：成功 ${res?.polished_count ?? 0} 件，跳过 ${res?.skipped_count ?? 0} 件`;
        showToast(msg, "success");
        await Promise.all([loadProducts(), loadMarketingAll()]);
      } catch (err) {
        showToast(`批量擦亮失败：${err.message}`, "error");
      }
    });
  }

  async function handleRemindReceiptSubmit(e) {
    e.preventDefault();
    const accId = state.marketingAccountFilter ? Number(state.marketingAccountFilter) : null;
    const customMsg = ($("mkt-remind-receipt-template")?.value || "").trim();
    await withButtonLoading($("btn-mkt-remind-receipt"), "发送中...", async () => {
      try {
        const res = await apiRequest("/api/marketing/remind-receipt", {
          method: "POST",
          body: {
            account_id: accId,
            custom_message: customMsg || undefined,
          },
        });
        const count = res?.sent_count ?? 0;
        showToast(
          res?.message || (count > 0 ? `已向 ${count} 笔已发货订单买家发送提醒收货` : "当前暂无符合条件的已发货订单"),
          count > 0 ? "success" : "info"
        );
        await Promise.all([loadMarketingStats(), loadConversations(), loadStats()]);
      } catch (err) {
        showToast(`批量提醒收货失败：${err.message}`, "error");
      }
    });
  }

  async function handleRequestFlowerSubmit(e) {
    e.preventDefault();
    const accId = state.marketingAccountFilter ? Number(state.marketingAccountFilter) : null;
    const customMsg = ($("mkt-request-flower-template")?.value || "").trim();
    await withButtonLoading($("btn-mkt-request-flower"), "发送中...", async () => {
      try {
        const res = await apiRequest("/api/marketing/request-flower", {
          method: "POST",
          body: {
            account_id: accId,
            custom_message: customMsg || undefined,
          },
        });
        const count = res?.sent_count ?? 0;
        showToast(
          res?.message || (count > 0 ? `已向 ${count} 笔待评订单买家发送求小红花话术` : "当前暂无待求小红花好评的订单"),
          count > 0 ? "success" : "info"
        );
        await Promise.all([loadMarketingStats(), loadConversations(), loadStats()]);
      } catch (err) {
        showToast(`批量求小红花失败：${err.message}`, "error");
      }
    });
  }

  function updateBatchPriceModeHint() {
    const mode = $("mkt-bp-mode")?.value || "percent";
    const hint = $("mkt-bp-hint");
    if (!hint) return;
    if (mode === "percent") {
      hint.textContent = "输入负数降价（如 -5 表示降价 5%），正数涨价；降价后自动保持砍价底线 ≤ 标价。";
    } else if (mode === "fixed_delta") {
      hint.textContent = "输入固定金额增减（如 -5 表示每件直降 5 元，+10 表示涨 10 元）。";
    } else {
      hint.textContent = "统一设置商品的闲鱼币抵扣比例（0 ~ 30% 整数，0 表示关闭抵扣）。";
    }
  }

  async function handleBatchPriceSubmit(e) {
    e.preventDefault();
    const accVal = $("mkt-bp-account")?.value || "";
    const mode = $("mkt-bp-mode")?.value || "percent";
    const value = Number($("mkt-bp-value")?.value);
    if (!Number.isFinite(value)) {
      showToast("请输入有效的调整数值", "error");
      return;
    }
    if (mode === "set_coin_discount" && (value < 0 || value > 30)) {
      showToast("闲鱼币抵扣比例须在 0~30% 之间", "error");
      return;
    }

    const accObj = accVal ? findAccountById(accVal) : null;
    const modeLabel =
      mode === "percent"
        ? `按百分比调整 ${value > 0 ? `+${value}` : value}%`
        : mode === "fixed_delta"
        ? `按固定金额调整 ${value > 0 ? `+${value}` : value} 元`
        : `统一设置闲鱼币抵扣 ${Math.round(value)}%`;

    const ok = await showConfirm({
      title: "确认执行批量调价 / 闲鱼币设置",
      message: `确定对「${accObj ? accObj.name : "全部闲鱼店铺"}」的在售商品执行：${modeLabel}？`,
      detail: "系统会自动保证修改后的商品价格 > 0 且砍价底线 ≤ 新标价。",
      confirmText: "确认执行",
      danger: false,
    });
    if (!ok) return;

    await withButtonLoading($("btn-mkt-batch-price"), "执行中...", async () => {
      try {
        const res = await apiRequest("/api/marketing/batch-price", {
          method: "POST",
          body: {
            account_id: accVal ? Number(accVal) : null,
            mode,
            value,
          },
        });
        showToast(`批量调整成功，共更新 ${res?.updated_count ?? 0} 件商品`, "success");
        await Promise.all([loadProducts(), loadMarketingAll()]);
      } catch (err) {
        showToast(`批量调价失败：${err.message}`, "error");
      }
    });
  }

  async function handleClearPolishLogs() {
    const ok = await showConfirm({
      title: "确认清空擦亮与营销执行记录",
      message: "确定清空本地数据库中的全部擦亮流水记录吗？",
      detail: "商品累计擦亮次数与配置不受影响，仅清理历史执行日志表。",
      confirmText: "确认清空",
      danger: true,
    });
    if (!ok) return;

    await withButtonLoading($("btn-mkt-clear-logs"), "清空中...", async () => {
      try {
        await apiRequest("/api/marketing/polish-logs", { method: "DELETE" });
        state.polishLogs = [];
        renderPolishLogsTable();
        await loadMarketingStats().catch(() => {});
        showToast("擦亮执行记录已清空", "success");
      } catch (err) {
        showToast(`清空记录失败：${err.message}`, "error");
      }
    });
  }

  // ===== 应用内置原生小窗口控制器 =====
  async function openMiniChatWindow(accountId = null, btn = null) {
    await withButtonLoading(btn, "打开中...", async () => {
      try {
        const body = { always_on_top: true };
        if (accountId) body.account_id = Number(accountId);
        const res = await apiRequest("/api/window/mini-chat", {
          method: "POST",
          body,
        });
        if (res && res.native_window_applied) {
          showToast(res.message || "已弹出应用内置迷你聊单浮窗（支持置顶）", "success");
        } else {
          showToast(
            (res && res.message) ||
              `无头模式下可访问 ${res?.url || "/?mini=1"} 体验紧凑迷你聊单模式`,
            "info"
          );
        }
      } catch (err) {
        showToast(`打开迷你聊单小窗失败：${err.message}`, "error");
      }
    });
  }

  async function openAccountNativeWindow(accountId, btn = null) {
    if (!accountId) {
      showToast("请先选择一个具体店铺或会话", "info");
      return;
    }
    await withButtonLoading(btn, "打开中...", async () => {
      try {
        const res = await apiRequest(`/api/accounts/${accountId}/window/open`, {
          method: "POST",
          body: {},
        });
        showToast((res && res.message) || "已打开应用内置闲鱼小窗", "success");
        await Promise.all([loadAccounts(), loadStats()]);
      } catch (err) {
        showToast(`打开内置闲鱼小窗失败：${err.message}`, "error");
      }
    });
  }

  // ===== 渲染：自动回复规则中心 =====
  function renderRulesPage() {
    const tbody = $("rules-table-body");
    if (!tbody) return;

    const kw = state.ruleSearch.trim().toLowerCase();
    const filtered = state.autoReplyRules.filter((r) => {
      if (state.ruleTypeFilter && r.rule_type !== state.ruleTypeFilter) return false;
      if (state.ruleAccountFilter) {
        const scope = Array.isArray(r.account_scope) ? r.account_scope : [];
        if (scope.length > 0 && !scope.some((id) => String(id) === String(state.ruleAccountFilter))) {
          return false;
        }
      }
      if (kw) {
        const kwStr = Array.isArray(r.keywords) ? r.keywords.join(" ") : "";
        const hay = `${r.name || ""} ${kwStr} ${r.reply_content || ""} ${r.rule_type || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!state.autoReplyRules.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">暂无自动回复规则，点击右上角「+ 新增规则」创建。</td></tr>`;
      return;
    }

    if (!filtered.length) {
      tbody.innerHTML = `<tr><td colspan="7" class="empty-cell">当前筛选条件下暂无匹配规则</td></tr>`;
      return;
    }

    tbody.innerHTML = filtered
      .map((r) => {
        const meta = RULE_TYPE_META[r.rule_type] || { label: r.rule_type, badge: "badge-gray" };
        const modeLabel = MATCH_MODE_LABELS[r.match_mode] || r.match_mode;
        const keywords = Array.isArray(r.keywords) ? r.keywords : [];
        const scope = Array.isArray(r.account_scope) ? r.account_scope : [];
        const scopeText = scope.length
          ? scope
              .map((aid) => {
                const acc = findAccountById(aid);
                return acc ? acc.name : `店#${aid}`;
              })
              .join("、")
          : "全部店铺";

        return `
          <tr>
            <td><strong>#${escapeHtml(r.priority)}</strong></td>
            <td><span class="badge ${meta.badge}">${escapeHtml(meta.label)}</span></td>
            <td>
              <div class="prod-title-cell">${escapeHtml(r.name)}</div>
              <div class="muted small" style="margin-top:4px">
                ${escapeHtml(modeLabel)}
                ${
                  keywords.length
                    ? ` · 关键词：${keywords.map((k) => `<span class="word-tag">${escapeHtml(k)}</span>`).join(" ")}`
                    : " · 无需关键词"
                }
              </div>
            </td>
            <td>
              <div class="delivery-preview-cell">${escapeHtml(r.reply_content)}</div>
            </td>
            <td>
              <div class="small">${escapeHtml(scopeText)}</div>
              <div class="muted small">${escapeHtml(r.active_hours || "全天生效")}</div>
            </td>
            <td>
              <label class="toggle-inline toggle-compact">
                <input type="checkbox" data-rule-toggle="${r.id}" ${r.enabled ? "checked" : ""} />
                <span class="toggle-track"></span>
              </label>
            </td>
            <td class="col-actions">
              <div class="table-actions">
                <button type="button" class="btn btn-ghost btn-sm" data-rule-action="edit" data-id="${r.id}">编辑</button>
                <button type="button" class="btn btn-outline-danger btn-sm" data-rule-action="delete" data-id="${r.id}">删除</button>
              </div>
            </td>
          </tr>
        `;
      })
      .join("");
  }

  // ===== 渲染：快捷话术库 =====
  function renderQuickRepliesPage() {
    const groupsEl = $("qr-groups-list");
    const tbody = $("qr-table-body");
    const datalist = $("qr-group-datalist");
    if (!tbody) return;

    const groupCounts = new Map();
    state.quickReplies.forEach((q) => {
      const g = q.group_name || "默认分组";
      groupCounts.set(g, (groupCounts.get(g) || 0) + 1);
    });
    const groupNames = Array.from(groupCounts.keys());

    if (datalist) {
      datalist.innerHTML = groupNames.map((g) => `<option value="${escapeHtml(g)}"></option>`).join("");
    }

    if (groupsEl) {
      const allBtn = `
        <button type="button" class="qr-group-item ${state.qrGroupFilter === "" ? "active" : ""}" data-qr-group="">
          <span>全部话术</span>
          <span class="nav-meta" id="qr-group-all-count">${state.quickReplies.length}</span>
        </button>`;
      const groupBtns = groupNames
        .map(
          (g) => `
            <button type="button" class="qr-group-item ${state.qrGroupFilter === g ? "active" : ""}" data-qr-group="${escapeHtml(g)}">
              <span>${escapeHtml(g)}</span>
              <span class="nav-meta">${groupCounts.get(g)}</span>
            </button>`
        )
        .join("");
      groupsEl.innerHTML = allBtn + groupBtns;
    }

    const kw = state.qrSearch.trim().toLowerCase();
    const filtered = state.quickReplies.filter((q) => {
      if (state.qrGroupFilter && q.group_name !== state.qrGroupFilter) return false;
      if (kw) {
        const hay = `${q.title || ""} ${q.content || ""} ${q.shortcut || ""} ${q.group_name || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!state.quickReplies.length) {
      tbody.innerHTML = `<tr><td colspan="6" class="empty-cell">暂无快捷话术，点击右上角「+ 新增话术」或导入 JSON。</td></tr>`;
      return;
    }

    if (!filtered.length) {
      tbody.innerHTML = `<tr><td colspan="6" class="empty-cell">当前分组或搜索条件下暂无匹配话术</td></tr>`;
      return;
    }

    tbody.innerHTML = filtered
      .map(
        (q) => `
          <tr>
            <td>${q.shortcut ? `<code class="slash-code">${escapeHtml(q.shortcut)}</code>` : `<span class="muted small">-</span>`}</td>
            <td><span class="badge badge-blue">${escapeHtml(q.group_name)}</span></td>
            <td><strong>${escapeHtml(q.title)}</strong></td>
            <td><div class="delivery-preview-cell">${escapeHtml(q.content)}</div></td>
            <td><strong>${escapeHtml(q.use_count ?? 0)}</strong></td>
            <td class="col-actions">
              <div class="table-actions">
                <button type="button" class="btn btn-ghost btn-sm" data-qr-action="edit" data-id="${q.id}">编辑</button>
                <button type="button" class="btn btn-outline-danger btn-sm" data-qr-action="delete" data-id="${q.id}">删除</button>
              </div>
            </td>
          </tr>
        `
      )
      .join("");
  }

  // ===== 渲染：运营数据统计看板 =====
  function renderAnalyticsPage() {
    const report = state.analytics;
    if (!report) return;

    const updatedEl = $("analytics-updated-at");
    if (updatedEl) {
      const now = new Date();
      const pad = (x) => String(x).padStart(2, "0");
      updatedEl.textContent = `更新时间：${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
    }

    const filterAccId = state.analyticsAccountFilter;
    const shops = Array.isArray(report.shop_stats) ? report.shop_stats : [];
    const selectedShop = filterAccId
      ? shops.find((s) => String(s.account_id) === String(filterAccId))
      : null;

    let totalConvs = Number(report.total_conversations || 0);
    let todayConvs = Number(report.today_conversations || 0);
    let needsReply = Number(report.needs_reply_count || 0);
    let unreadTotal = Number(report.unread_messages || 0);
    let paidOrders = Number(report.paid_orders || 0);
    let totalOrders = Number(report.total_orders || 0);
    let totalGmv = Number(report.total_gmv || 0);
    let conversionRate = Number(report.conversion_rate || 0);
    let autoReplyRate = Number(report.auto_reply_rate || 0);
    let aiReplies = Number(report.ai_replies || 0) + Number(report.rule_replies || 0);

    if (selectedShop) {
      totalConvs = Number(selectedShop.total_conversations || 0);
      todayConvs = Number(selectedShop.today_conversations || 0);
      needsReply = Number(selectedShop.needs_reply_count || 0);
      unreadTotal = Number(selectedShop.unread_messages || 0);
      paidOrders = Number(selectedShop.paid_order_count || 0);
      totalOrders = Number(selectedShop.order_count || 0);
      totalGmv = Number(selectedShop.gmv || 0);
      aiReplies = Number(selectedShop.ai_replies || 0);
      const humanReplies = Number(selectedShop.human_replies || 0);
      conversionRate = totalConvs > 0 ? paidOrders / totalConvs : 0;
      autoReplyRate = aiReplies + humanReplies > 0 ? aiReplies / (aiReplies + humanReplies) : 0;
    }

    const avgOrder = paidOrders > 0 ? totalGmv / paidOrders : 0;

    const setElText = (id, v) => {
      const el = $(id);
      if (el) el.textContent = String(v);
    };

    setElText("an-total-convs", totalConvs);
    setElText("an-today-convs", todayConvs);
    setElText("an-needs-reply", needsReply);
    setElText("an-unread-total", unreadTotal);
    setElText("an-paid-orders", paidOrders);
    setElText("an-total-orders", totalOrders);
    setElText("an-total-gmv", `¥${formatMoney(totalGmv)}`);
    setElText("an-avg-order", `¥${formatMoney(avgOrder)}`);
    setElText("an-conversion-rate", formatPercent(conversionRate));
    setElText("an-ai-rate", formatPercent(autoReplyRate));
    setElText("an-ai-replies", aiReplies);

    // 店铺经营排行表
    const shopTbody = $("analytics-shop-table-body");
    if (shopTbody) {
      const rows = selectedShop ? [selectedShop] : shops;
      if (!rows.length) {
        shopTbody.innerHTML = `<tr><td colspan="6" class="empty-cell">暂无店铺统计数据</td></tr>`;
      } else {
        shopTbody.innerHTML = rows
          .map((s) => {
            const totalR = (Number(s.ai_replies) || 0) + (Number(s.human_replies) || 0);
            const aiRatio = totalR > 0 ? (Number(s.ai_replies) || 0) / totalR : 0;
            return `
              <tr>
                <td><strong>${escapeHtml(s.account_name || `店铺#${s.account_id}`)}</strong></td>
                <td>${escapeHtml(s.total_conversations)} <span class="muted small">(今+${escapeHtml(s.today_conversations)})</span></td>
                <td>${Number(s.needs_reply_count) > 0 ? `<span class="badge badge-amber">${escapeHtml(s.needs_reply_count)}</span>` : "0"}</td>
                <td>${escapeHtml(s.paid_order_count)} / ${escapeHtml(s.order_count)}</td>
                <td><strong>¥${formatMoney(s.gmv)}</strong></td>
                <td>${formatPercent(aiRatio)}</td>
              </tr>`;
          })
          .join("");
      }
    }

    // 订单状态分布
    const distEl = $("analytics-order-dist");
    if (distEl) {
      const bd = report.order_status_breakdown || {};
      const entries = Object.keys(ORDER_STATUS_META).map((k) => ({
        key: k,
        label: ORDER_STATUS_META[k].label,
        count: Number(bd[k] || 0),
      }));
      const sum = entries.reduce((acc, item) => acc + item.count, 0) || 1;
      distEl.innerHTML = entries
        .map((item) => {
          const pct = Math.round((item.count / sum) * 100);
          return `
            <div class="dist-bar-item">
              <div class="dist-bar-head">
                <span>${escapeHtml(item.label)}</span>
                <span><strong>${item.count}</strong> 单 (${pct}%)</span>
              </div>
              <div class="dist-bar-track">
                <div class="dist-bar-fill" style="width:${pct}%"></div>
              </div>
            </div>`;
        })
        .join("");
    }

    // 热门快捷话术 Top 排行
    const topQrEl = $("analytics-top-qr-list");
    if (topQrEl) {
      const topList = Array.isArray(report.top_quick_replies) ? report.top_quick_replies : [];
      if (!topList.length) {
        topQrEl.innerHTML = `<div class="muted small">暂无话术使用排行，在聊天中点击或使用 / 快捷话术后将自动统计。</div>`;
      } else {
        topQrEl.innerHTML = topList
          .map(
            (q, idx) => `
              <div class="top-qr-row">
                <div>
                  <span class="badge ${idx < 3 ? "badge-amber" : "badge-gray"}">#${idx + 1}</span>
                  <strong>${escapeHtml(q.title)}</strong>
                  ${q.shortcut ? `<code class="slash-code">${escapeHtml(q.shortcut)}</code>` : ""}
                  <span class="muted small">${escapeHtml(q.group_name)}</span>
                </div>
                <strong>${escapeHtml(q.use_count)} 次</strong>
              </div>`
          )
          .join("");
      }
    }
  }

  // ===== 渲染：防封合规中心 =====
  function renderCompliance() {
    const c = state.compliance;
    if ($("comp-enabled")) $("comp-enabled").checked = Boolean(c.enabled);
    if ($("comp-mode")) $("comp-mode").value = c.mode === "block" ? "block" : "replace";
    if ($("comp-replacement")) $("comp-replacement").value = c.replacement ?? "***";

    const badge = $("compliance-status-badge");
    const navMeta = $("nav-compliance-state");
    if (c.enabled) {
      if (badge) {
        badge.textContent = c.mode === "block" ? "已启用 · 拦截转人工" : "已启用 · 替换脱敏";
        badge.className = "badge badge-green";
      }
      if (navMeta) navMeta.textContent = "开";
    } else {
      if (badge) {
        badge.textContent = "已关闭";
        badge.className = "badge badge-gray";
      }
      if (navMeta) navMeta.textContent = "关";
    }

    const builtin = Array.isArray(c.builtin_words) ? c.builtin_words : [];
    const custom = Array.isArray(c.custom_words) ? c.custom_words : [];

    if ($("comp-builtin-count")) $("comp-builtin-count").textContent = String(builtin.length);
    if ($("comp-custom-count")) $("comp-custom-count").textContent = String(custom.length);

    const builtinEl = $("comp-builtin-list");
    if (builtinEl) {
      builtinEl.innerHTML = builtin.length
        ? builtin.map((w) => `<span class="word-tag">${escapeHtml(w)}</span>`).join("")
        : `<span class="muted small">无内置词条</span>`;
    }

    const customEl = $("comp-custom-list");
    if (customEl) {
      customEl.innerHTML = custom.length
        ? custom
            .map(
              (w, idx) => `
                <span class="word-tag custom-tag">
                  <span>${escapeHtml(w)}</span>
                  <button type="button" class="word-tag-remove" data-remove-word-idx="${idx}" aria-label="删除敏感词">&times;</button>
                </span>`
            )
            .join("")
        : `<span class="muted small">暂无自定义敏感词，可在上方输入框添加</span>`;
    }
  }

  function addCustomWordsFromInput() {
    const input = $("comp-custom-input");
    if (!input) return;
    const raw = input.value.trim();
    if (!raw) return;

    const parts = raw
      .split(/[,，、;\n\r\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);

    if (!parts.length) return;
    const existing = new Set(state.compliance.custom_words.map((w) => w.toLowerCase()));
    let added = 0;
    parts.forEach((word) => {
      if (!existing.has(word.toLowerCase())) {
        state.compliance.custom_words.push(word);
        existing.add(word.toLowerCase());
        added += 1;
      }
    });

    input.value = "";
    renderCompliance();
    if (added > 0) {
      showToast(`已添加 ${added} 个自定义敏感词，点击「保存合规规则」生效`, "info");
    } else {
      showToast("输入的词条已在自定义词库中", "info");
    }
  }

  // ===== 渲染：审计日志 =====
  function renderAuditLogs() {
    const tbody = $("audit-table-body");
    const navCount = $("nav-audit-count");
    if (navCount) navCount.textContent = String(state.auditLogs.length);
    if (!tbody) return;

    const kw = state.auditSearch.trim().toLowerCase();
    const filtered = state.auditLogs.filter((row) => {
      if (state.auditCategoryFilter && row.category !== state.auditCategoryFilter) return false;
      if (state.auditLevelFilter && row.level !== state.auditLevelFilter) return false;
      if (kw) {
        const hay = `${row.message || ""} ${row.category || ""} ${row.detail_json || ""}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });

    if (!filtered.length) {
      tbody.innerHTML = `<tr><td colspan="6" class="empty-cell">暂无匹配的审计日志记录</td></tr>`;
      return;
    }

    tbody.innerHTML = filtered
      .map((row) => {
        const level = String(row.level || "info").toLowerCase();
        const levelBadgeClass =
          level === "error" ? "badge-red" : level === "warn" ? "badge-orange" : "badge-blue";
        const catLabel = AUDIT_CATEGORY_LABELS[row.category] || row.category || "system";

        const acc = row.account_id ? findAccountById(row.account_id) : null;
        const accText = row.account_id
          ? acc
            ? escapeHtml(acc.name)
            : `店铺 #${escapeHtml(row.account_id)}`
          : `<span class="muted">全局</span>`;

        const detailObj = safeParseJson(row.detail_json);
        const metricPills = [];
        if (detailObj && typeof detailObj === "object") {
          if (typeof detailObj.latency_ms === "number") {
            metricPills.push(`<span class="telemetry-pill">${detailObj.latency_ms}ms</span>`);
          }
          if (typeof detailObj.total_tokens === "number" && detailObj.total_tokens > 0) {
            metricPills.push(`<span class="telemetry-pill">${detailObj.total_tokens} tok</span>`);
          }
          if (Array.isArray(detailObj.sensitive_hits) && detailObj.sensitive_hits.length > 0) {
            metricPills.push(
              `<span class="telemetry-pill danger">命中敏感词: ${escapeHtml(detailObj.sensitive_hits.join("、"))}</span>`
            );
          }
          if (detailObj.error) {
            metricPills.push(
              `<span class="telemetry-pill warn">错误: ${escapeHtml(String(detailObj.error).slice(0, 60))}</span>`
            );
          }
        }

        const hasDetail = Boolean(row.detail_json && String(row.detail_json).trim());
        const isExpanded = state.expandedAuditIds.has(Number(row.id));

        const mainRow = `
          <tr>
            <td class="audit-time">${escapeHtml(formatTime(row.created_at))}</td>
            <td><span class="badge ${levelBadgeClass}">${escapeHtml(level.toUpperCase())}</span></td>
            <td><span class="badge badge-gray">${escapeHtml(catLabel)}</span></td>
            <td>${accText}</td>
            <td>
              <div class="audit-msg">${escapeHtml(row.message)}</div>
              ${metricPills.length ? `<div class="audit-metrics">${metricPills.join("")}</div>` : ""}
            </td>
            <td>
              ${
                hasDetail
                  ? `<button type="button" class="btn btn-ghost btn-sm" data-audit-toggle="${row.id}">${isExpanded ? "收起" : "展开"}</button>`
                  : `<span class="muted small">-</span>`
              }
            </td>
          </tr>
        `;

        if (!hasDetail || !isExpanded) return mainRow;

        const formattedDetail = detailObj
          ? JSON.stringify(detailObj, null, 2)
          : String(row.detail_json);

        return (
          mainRow +
          `<tr class="audit-detail-row">
            <td colspan="6"><pre class="audit-detail-pre">${escapeHtml(formattedDetail)}</pre></td>
          </tr>`
        );
      })
      .join("");
  }

  // ===== 渲染：AI 配置（脱敏 AIConfigView） =====
  function renderAIConfig() {
    const cfg = state.aiConfig;
    if (!cfg) return;

    const hasKey =
      typeof cfg.has_api_key === "boolean"
        ? cfg.has_api_key
        : Boolean(cfg.api_key && cfg.api_key.trim());
    const maskedKey = cfg.api_key_masked || "";

    $("ai-provider").value = cfg.provider || "deepseek";
    $("ai-provider-badge").textContent = cfg.provider || "custom";
    $("ai-base-url").value = cfg.base_url || "";
    $("ai-model").value = cfg.model || "";
    $("ai-system-prompt").value = cfg.system_prompt || "";
    $("ai-min-delay").value = cfg.min_delay_sec ?? 0.8;
    $("ai-max-delay").value = cfg.max_delay_sec ?? 2.2;
    $("ai-timeout-secs").value = cfg.timeout_secs ?? 25;
    $("ai-auto-deliver").checked = Boolean(cfg.auto_deliver_enabled);

    const keyInput = $("ai-api-key");
    keyInput.value = "";
    keyInput.placeholder = hasKey
      ? `已配置密钥 (${maskedKey || "***"})，留空保留原 Key，输入新 Key 将覆盖`
      : "未配置 Key（留空将使用本地闲鱼规则引擎）";

    const keyHint = $("ai-key-hint");
    const keyBadge = $("ai-key-status-badge");
    if (hasKey) {
      if (keyHint) keyHint.textContent = `（已保存 ${maskedKey || "***"}，留空保留原 Key）`;
      if (keyBadge) {
        keyBadge.textContent = `已配置 Key (${maskedKey || "***"})`;
        keyBadge.className = "badge badge-green";
      }
    } else {
      if (keyHint) keyHint.textContent = "（当前未配置，留空将使用内置规则引擎）";
      if (keyBadge) {
        keyBadge.textContent = "未配置 Key · 规则模式";
        keyBadge.className = "badge badge-gray";
      }
    }

    if ($("side-ai-model")) {
      $("side-ai-model").textContent = hasKey ? cfg.model || cfg.provider : "规则引擎(免Key)";
    }
  }

  // ===== 账号矩阵交互 =====
  function openAccountModal(account = null) {
    const proxyInput = $("acc-proxy");
    const proxyHint = $("acc-proxy-hint");

    if (account) {
      const masked = account.proxy_masked || account.proxy_url || "";
      $("account-modal-title").textContent = `编辑账号：${account.name}`;
      $("acc-id").value = String(account.id);
      $("acc-name").value = account.name || "";
      $("acc-slot").value = account.slot_index ?? 1;
      $("acc-remark").value = account.remark || "";
      proxyInput.value = masked;
      proxyInput.dataset.origProxy = masked;
      if (proxyHint) {
        proxyHint.textContent = masked.includes("***")
          ? "（含脱敏凭据，保持不变可保留原账密，清空则切为直连）"
          : "（支持 http/https/socks5/socks5h，留空直连）";
      }
      $("acc-cookie").value = "";
      $("acc-cookie-hint").textContent = account.has_cookie
        ? `（当前已配置 ${account.cookie_preview || "***"}，留空保持不变）`
        : "（当前未配置，可粘贴 Cookie 或打开内置小窗扫码后一键同步）";
      $("acc-ai-enabled").checked = Boolean(account.ai_enabled);
      $("acc-auto-deliver").checked = Boolean(account.auto_deliver);
    } else {
      const nextSlot =
        state.accounts.reduce((max, a) => Math.max(max, Number(a.slot_index) || 0), 0) + 1;
      $("account-modal-title").textContent = "新增闲鱼号";
      $("acc-id").value = "";
      $("acc-name").value = `闲鱼${nextSlot}号`;
      $("acc-slot").value = nextSlot;
      $("acc-remark").value = "";
      proxyInput.value = "";
      proxyInput.dataset.origProxy = "";
      if (proxyHint) proxyHint.textContent = "（支持 http/https/socks5/socks5h，留空直连）";
      $("acc-cookie").value = "";
      $("acc-cookie-hint").textContent = "（可选，也可打开内置小窗扫码后一键同步内置窗登录态）";
      $("acc-ai-enabled").checked = true;
      $("acc-auto-deliver").checked = true;
    }
    openModal("account-modal");
  }

  async function handleAccountSubmit(e) {
    e.preventDefault();
    const id = $("acc-id").value.trim();
    const proxyInput = $("acc-proxy");
    const proxyVal = proxyInput.value.trim();
    const origProxy = proxyInput.dataset.origProxy || "";

    const payload = {
      name: $("acc-name").value.trim(),
      slot_index: Number($("acc-slot").value) || 1,
      remark: $("acc-remark").value.trim(),
      ai_enabled: $("acc-ai-enabled").checked,
      auto_deliver: $("acc-auto-deliver").checked,
    };

    if (!id || !(origProxy.includes("***") && proxyVal === origProxy)) {
      payload.proxy_url = proxyVal;
    }

    const cookieVal = $("acc-cookie").value.trim();
    if (!id || cookieVal) {
      payload.cookie = cookieVal;
    }

    await withButtonLoading($("btn-submit-account"), "保存中...", async () => {
      try {
        if (id) {
          await apiRequest(`/api/accounts/${id}`, { method: "PATCH", body: payload });
          showToast("账号配置已更新", "success");
        } else {
          await apiRequest("/api/accounts", { method: "POST", body: payload });
          showToast("已新增闲鱼账号", "success");
        }
        closeModal("account-modal");
        await Promise.all([loadAccounts(), loadStats()]);
      } catch (err) {
        showToast(`保存账号失败：${err.message}`, "error");
      }
    });
  }

  async function handleAccountGridClick(e) {
    const btn = e.target.closest("[data-acc-action]");
    if (!btn) return;
    const id = btn.dataset.id;
    const action = btn.dataset.accAction;
    const acc = findAccountById(id);

    if (action === "edit") {
      if (acc) openAccountModal(acc);
      return;
    }

    if (action === "delete") {
      const ok = await showConfirm({
        title: "确认删除闲鱼账号",
        message: `确定永久删除闲鱼账号「${acc ? acc.name : `#${id}`}」吗？`,
        detail: "该操作将自动关闭此账号的内置独立小窗与消息监听，并级联删除关联商品、买家会话与历史聊天记录，且不可撤销。",
        confirmText: "确认删除",
        danger: true,
      });
      if (!ok) return;

      await withButtonLoading(btn, "删除中...", async () => {
        try {
          await apiRequest(`/api/accounts/${id}`, { method: "DELETE" });
          showToast("账号已删除", "success");
          await Promise.all([loadAccounts(), loadProducts(), loadConversations(), loadOrders(), loadStats()]);
        } catch (err) {
          showToast(`删除账号失败：${err.message}`, "error");
        }
      });
      return;
    }

    if (action === "sync-all") {
      if (!acc || !acc.browser_status?.running) {
        showToast("请先点击「打开内置小窗」并扫码登录闲鱼，再同步真实商品与聊天", "error");
        return;
      }
      await withButtonLoading(btn, "同步中...", async () => {
        try {
          const res = await apiRequest(`/api/accounts/${id}/sync-all`, {
            method: "POST",
            body: { clear_demo: true },
          });
          if (res && res.ok) {
            const countHint =
              typeof res.synced_count === "number" ? `（已同步 ${res.synced_count} 条）` : "";
            showToast(
              res.message || `已向内置小窗下发真实同步指令，正在抓取商品与聊天...${countHint}`,
              "success"
            );
          } else {
            showToast(
              (res && res.message) || "同步指令未下发，请确认内置小窗已打开并登录闲鱼",
              "error"
            );
          }
          await Promise.all([loadAccounts(), loadProducts(), loadConversations(), loadStats()]);
        } catch (err) {
          showToast(`一键同步真实商品与聊天失败：${err.message}`, "error");
        }
      });
      return;
    }

    if (action === "sync-cookie") {
      await withButtonLoading(btn, "同步中...", async () => {
        try {
          const res = await apiRequest(`/api/accounts/${id}/browser/sync-cookie`, {
            method: "POST",
          });
          if (res && res.ok) {
            showToast(res.message || `已同步 ${res.cookie_count ?? 0} 条内置窗登录态`, "success");
          } else {
            showToast((res && res.message) || "未检测到有效闲鱼登录态，请先在内置小窗内扫码登录", "error");
          }
          await Promise.all([loadAccounts(), loadStats()]);
        } catch (err) {
          showToast(`同步内置窗登录态失败：${err.message}`, "error");
        }
      });
      return;
    }

    const actionMap = {
      "browser-start": {
        url: `/api/accounts/${id}/browser/start`,
        loading: "打开中...",
        okMsg: "已打开应用内置独立小窗",
      },
      "browser-stop": {
        url: `/api/accounts/${id}/browser/stop`,
        loading: "关闭中...",
        okMsg: "已关闭应用内置小窗",
      },
      "listener-start": {
        url: `/api/accounts/${id}/listener/start`,
        loading: "启动中...",
        okMsg: "已启动消息监听",
      },
      "listener-stop": {
        url: `/api/accounts/${id}/listener/stop`,
        loading: "停止中...",
        okMsg: "已停止消息监听",
      },
    };
    const spec = actionMap[action];
    if (!spec) return;

    await withButtonLoading(btn, spec.loading, async () => {
      try {
        const res = await apiRequest(spec.url, { method: "POST" });
        showToast((res && res.message) || spec.okMsg, "success");
        await Promise.all([loadAccounts(), loadStats()]);
      } catch (err) {
        showToast(`操作失败：${err.message}`, "error");
      }
    });
  }

  async function handleAccountGridChange(e) {
    const input = e.target.closest("[data-acc-toggle]");
    if (!input) return;
    const id = input.dataset.id;
    const field = input.dataset.accToggle;
    const checked = input.checked;

    try {
      await apiRequest(`/api/accounts/${id}`, {
        method: "PATCH",
        body: { [field]: checked },
      });
      showToast(
        field === "ai_enabled"
          ? checked
            ? "已开启该账号 AI 自动托管"
            : "已暂停该账号 AI 自动托管"
          : checked
          ? "已开启自动发货"
          : "已关闭自动发货",
        "success"
      );
      await Promise.all([loadAccounts(), loadStats()]);
    } catch (err) {
      input.checked = !checked;
      showToast(`更新开关失败：${err.message}`, "error");
    }
  }

  // ===== 客服台核心交互 =====
  async function selectConversation(convId) {
    closeComposerPopovers();
    state.activeConversationId = Number(convId);
    if (state.isMiniChatMode && window.innerWidth <= 680) {
      document.body.classList.remove("mini-sidebar-open");
    }
    const conv = findConversationById(convId);
    renderConversations();
    renderChatHeader();
    renderChatContextProductBar();
    renderInspectorProduct();
    await Promise.all([
      loadMessages(convId, { markRead: true, forceScroll: true }),
      loadActiveBuyerContext(conv),
    ]);
  }

  async function handleClearAllUnread() {
    const targetAccId = state.chatAccountFilter ? Number(state.chatAccountFilter) : null;
    const acc = targetAccId ? findAccountById(targetAccId) : null;
    const ok = await showConfirm({
      title: "确认一键清理未读",
      message: acc
        ? `确定将「${acc.name}」下所有未读会话清零吗？`
        : "确定将全部闲鱼店铺的未读消息红点全部清零吗？",
      confirmText: "一键清零",
      danger: false,
    });
    if (!ok) return;

    try {
      const body = targetAccId ? { account_id: targetAccId } : {};
      const res = await apiRequest("/api/conversations/clear-unread", {
        method: "POST",
        body,
      });
      await Promise.all([loadConversations(), loadStats()]);
      showToast(`已清理 ${res?.cleared ?? 0} 条未读会话`, "success");
    } catch (err) {
      showToast(`清理未读失败：${err.message}`, "error");
    }
  }

  function getSyncTargetAccounts(selectedAccountId) {
    if (selectedAccountId) {
      const target = findAccountById(selectedAccountId);
      if (!target) return { targets: [], reason: "未找到所选闲鱼店铺" };
      if (!target.browser_status?.running) {
        return {
          targets: [],
          reason: `店铺「${target.name}」内置小窗未打开，请先在「店铺」页打开内置小窗并登录闲鱼`,
        };
      }
      return { targets: [target], reason: "" };
    }
    const running = state.accounts.filter((a) => Boolean(a.browser_status?.running));
    if (!running.length) {
      return {
        targets: [],
        reason: "暂无运行中的内置闲鱼小窗，请先在「店铺」页点击「打开内置小窗」并登录闲鱼",
      };
    }
    return { targets: running, reason: "" };
  }

  async function handleSyncRealProducts(btn) {
    const { targets, reason } = getSyncTargetAccounts(state.productAccountFilter);
    if (!targets.length) {
      showToast(reason, "error");
      return;
    }

    await withButtonLoading(btn, "同步中...", async () => {
      try {
        const results = await Promise.allSettled(
          targets.map((acc) =>
            apiRequest(`/api/accounts/${acc.id}/sync-products`, {
              method: "POST",
              body: { clear_demo: false },
            })
          )
        );
        let okCount = 0;
        let syncedTotal = 0;
        let hasImmediateCount = false;
        let firstMsg = "";
        results.forEach((r) => {
          if (r.status === "fulfilled" && r.value && r.value.ok) {
            okCount += 1;
            if (!firstMsg && r.value.message) firstMsg = r.value.message;
            if (typeof r.value.synced_count === "number") {
              syncedTotal += r.value.synced_count;
              hasImmediateCount = true;
            }
          }
        });
        if (okCount === 0) {
          const errItem = results.find((r) => r.status === "rejected" || !r.value?.ok);
          const errMsg =
            errItem?.status === "rejected"
              ? errItem.reason?.message
              : errItem?.value?.message || "未成功触发同步，请确认内置小窗已登录闲鱼";
          showToast(errMsg, "error");
          return;
        }
        if (hasImmediateCount) {
          showToast(`真实商品同步完成，共更新 ${syncedTotal} 件商品`, "success");
        } else if (targets.length === 1 && firstMsg) {
          showToast(firstMsg, "success");
        } else {
          showToast(`已向 ${okCount} 个在线内置小窗下发真实商品抓取指令，同步完成后将自动刷新`, "success");
        }
        await Promise.all([loadProducts(), loadStats()]);
      } catch (err) {
        showToast(`同步真实商品失败：${err.message}`, "error");
      }
    });
  }

  async function handleSyncRealChats(btn) {
    const { targets, reason } = getSyncTargetAccounts(state.chatAccountFilter);
    if (!targets.length) {
      showToast(reason, "error");
      return;
    }

    await withButtonLoading(btn, "同步中...", async () => {
      try {
        const results = await Promise.allSettled(
          targets.map((acc) =>
            apiRequest(`/api/accounts/${acc.id}/sync-chats`, {
              method: "POST",
              body: { clear_demo: false },
            })
          )
        );
        let okCount = 0;
        let syncedTotal = 0;
        let hasImmediateCount = false;
        let firstMsg = "";
        results.forEach((r) => {
          if (r.status === "fulfilled" && r.value && r.value.ok) {
            okCount += 1;
            if (!firstMsg && r.value.message) firstMsg = r.value.message;
            if (typeof r.value.synced_count === "number") {
              syncedTotal += r.value.synced_count;
              hasImmediateCount = true;
            }
          }
        });
        if (okCount === 0) {
          const errItem = results.find((r) => r.status === "rejected" || !r.value?.ok);
          const errMsg =
            errItem?.status === "rejected"
              ? errItem.reason?.message
              : errItem?.value?.message || "未成功触发同步，请确认内置小窗已登录闲鱼";
          showToast(errMsg, "error");
          return;
        }
        if (hasImmediateCount) {
          showToast(`真实聊天同步完成，共更新 ${syncedTotal} 条会话`, "success");
        } else if (targets.length === 1 && firstMsg) {
          showToast(firstMsg, "success");
        } else {
          showToast(`已向 ${okCount} 个在线内置小窗下发真实聊天抓取指令，同步完成后将自动刷新`, "success");
        }
        await Promise.all([loadConversations(), loadStats()]);
      } catch (err) {
        showToast(`同步真实聊天失败：${err.message}`, "error");
      }
    });
  }

  async function handleClearDemoData(btn = null, scopeAccountId = null) {
    const acc = scopeAccountId ? findAccountById(scopeAccountId) : null;
    const ok = await showConfirm({
      title: "确认清空演示数据",
      message: acc
        ? `确定清空店铺「${acc.name}」下系统预置的假演示商品与假演示会话吗？`
        : "确定一键清空全部店铺系统预置的假演示商品与假演示会话吗？",
      detail: "仅清理标记为「演示」的示例数据，绝对不会删除真实同步商品、实盘买家会话或您手动创建的商品。",
      confirmText: "确认清空演示数据",
      danger: true,
    });
    if (!ok) return;

    await withButtonLoading(btn, "清空中...", async () => {
      try {
        const body = scopeAccountId ? { account_id: Number(scopeAccountId) } : {};
        const res = await apiRequest("/api/data/clear-demo", {
          method: "POST",
          body,
        });
        await Promise.all([
          loadProducts(),
          loadConversations(),
          loadStats(),
          state.activeTab === "marketing" ? loadMarketingAll() : Promise.resolve(),
        ]);
        const pd = Number(res?.products_deleted ?? 0);
        const cd = Number(res?.conversations_deleted ?? 0);
        showToast(
          (res && res.message) || `已清空 ${pd} 条演示商品与 ${cd} 条演示会话`,
          "success"
        );
      } catch (err) {
        showToast(`清空演示数据失败：${err.message}`, "error");
      }
    });
  }

  async function sendRichMessage(payload, successMsg = "消息已发送") {
    if (!state.activeConversationId) {
      showToast("请先选择一个买家会话", "error");
      return false;
    }
    const conv = findConversationById(state.activeConversationId);
    const acc = conv ? findAccountById(conv.account_id) : null;
    const isRealConv = Boolean(conv && (conv.source === "real_sync" || conv.external_session_id));
    const pauseAi = $("chk-pause-ai-on-human") ? $("chk-pause-ai-on-human").checked : true;
    const res = await apiRequest(`/api/conversations/${state.activeConversationId}/messages`, {
      method: "POST",
      body: {
        pause_ai: pauseAi,
        ...payload,
      },
    });
    await Promise.all([
      loadMessages(state.activeConversationId, { markRead: false, forceScroll: true }),
      loadConversations(),
      loadStats(),
    ]);
    if (successMsg) {
      const dispatched =
        Boolean(res?.bridge_dispatched || res?.real_sent) ||
        (isRealConv && Boolean(acc?.browser_status?.running || acc?.bridge_connected));
      if (dispatched) {
        showToast(`${successMsg}（已下发至内置小窗发送）`, "success");
      } else if (isRealConv) {
        showToast(`${successMsg}（内置小窗未开，仅落库记录）`, "info");
      } else {
        showToast(successMsg, "success");
      }
    }
    return true;
  }

  async function handleHumanReplySubmit(e) {
    e.preventDefault();
    if (!state.activeConversationId) return;
    const input = $("human-reply-input");
    const content = input.value.trim();
    if (!content) return;

    closeComposerPopovers();
    await withButtonLoading($("btn-human-send"), "发送中...", async () => {
      try {
        await sendRichMessage({ content, msg_type: "text" }, "人工回复已发送");
        input.value = "";
      } catch (err) {
        showToast(`发送人工回复失败：${err.message}`, "error");
      }
    });
  }

  async function handleRecallMessage(msgId) {
    if (!state.activeConversationId || !msgId) return;
    const ok = await showConfirm({
      title: "确认撤回该条消息",
      message: "撤回后该条消息在消息流中将变更为“已撤回”状态，确定继续吗？",
      confirmText: "确认撤回",
      danger: true,
    });
    if (!ok) return;

    try {
      await apiRequest(`/api/conversations/${state.activeConversationId}/messages/${msgId}/recall`, {
        method: "POST",
      });
      await Promise.all([
        loadMessages(state.activeConversationId, { markRead: false, forceScroll: false }),
        loadConversations(),
      ]);
      showToast("消息已撤回", "success");
    } catch (err) {
      showToast(`撤回消息失败：${err.message}`, "error");
    }
  }

  async function sendProductCardById(prodId) {
    const prod = findProductById(prodId);
    if (!prod) {
      showToast("未找到目标商品", "error");
      return;
    }
    try {
      await sendRichMessage(
        {
          content: `[商品卡片] ${prod.title} ¥${formatMoney(prod.price)}`,
          msg_type: "product_card",
          meta_json: JSON.stringify({
            product_id: prod.id,
            title: prod.title,
            price: prod.price,
            min_price: prod.min_price,
            stock: prod.stock,
            description: prod.description || "",
          }),
        },
        "商品推荐卡片已发送"
      );
      closeModal("send-product-modal");
    } catch (err) {
      showToast(`发送商品卡片失败：${err.message}`, "error");
    }
  }

  function renderSendProductModalList() {
    const listEl = $("send-product-list");
    if (!listEl) return;
    const conv = findConversationById(state.activeConversationId);
    const kw = state.sendProductSearch.trim().toLowerCase();

    const sorted = [...state.products].sort((a, b) => {
      if (conv) {
        const aSame = Number(a.account_id) === Number(conv.account_id) ? 0 : 1;
        const bSame = Number(b.account_id) === Number(conv.account_id) ? 0 : 1;
        if (aSame !== bSame) return aSame - bSame;
      }
      return Number(b.id) - Number(a.id);
    });

    const filtered = kw
      ? sorted.filter((p) => `${p.title || ""} ${p.description || ""}`.toLowerCase().includes(kw))
      : sorted;

    if (!filtered.length) {
      listEl.innerHTML = `<div class="empty-state compact">暂无可发送商品</div>`;
      return;
    }

    listEl.innerHTML = filtered
      .map((p) => {
        const acc = findAccountById(p.account_id);
        const isCurrentShop = conv && Number(p.account_id) === Number(conv.account_id);
        return `
          <div class="send-product-row">
            <div>
              <div>
                <strong>${escapeHtml(p.title)}</strong>
                ${isCurrentShop ? `<span class="badge badge-green">本店</span>` : `<span class="badge badge-gray">${escapeHtml(acc ? acc.name : `店#${p.account_id}`)}</span>`}
              </div>
              <div class="muted small">标价 ¥${formatMoney(p.price)} · 底价 ¥${formatMoney(p.min_price)} · 库存 ${escapeHtml(p.stock)}</div>
            </div>
            <button type="button" class="btn btn-accent btn-xs" data-send-prod-id="${p.id}">发卡片</button>
          </div>`;
      })
      .join("");
  }

  function openSendImageModal() {
    if (!state.activeConversationId) return;
    $("send-img-file").value = "";
    $("send-img-url").value = "";
    $("send-img-caption").value = "";
    $("send-img-preview-wrap").classList.add("hidden");
    $("send-img-preview").src = "";
    openModal("send-image-modal");
  }

  function updateImageModalPreview(url) {
    const wrap = $("send-img-preview-wrap");
    const img = $("send-img-preview");
    if (!wrap || !img) return;
    if (isSafeImageUrl(url)) {
      img.src = url.trim();
      wrap.classList.remove("hidden");
    } else {
      img.src = "";
      wrap.classList.add("hidden");
    }
  }

  async function handleSendImageSubmit(e) {
    e.preventDefault();
    const url = $("send-img-url").value.trim();
    const caption = $("send-img-caption").value.trim();
    if (!isSafeImageUrl(url)) {
      showToast("请选择本地图片或输入合法的 http(s) / data:image 图片地址", "error");
      return;
    }

    await withButtonLoading($("btn-submit-send-image"), "发送中...", async () => {
      try {
        await sendRichMessage(
          {
            content: caption || "[图片]",
            msg_type: "image",
            meta_json: JSON.stringify({ image_url: url, caption }),
          },
          "图片消息已发送"
        );
        closeModal("send-image-modal");
      } catch (err) {
        showToast(`发送图片失败：${err.message}`, "error");
      }
    });
  }

  function openTransferModal() {
    const conv = findConversationById(state.activeConversationId);
    if (!conv) return;
    $("transfer-conv-id").value = String(conv.id);
    $("transfer-agent-custom").value = "";
    $("transfer-note").value = "";
    openModal("transfer-modal");
  }

  async function handleTransferSubmit(e) {
    e.preventDefault();
    const convId = Number($("transfer-conv-id").value);
    const customAgent = $("transfer-agent-custom").value.trim();
    const selectedAgent = $("transfer-agent-select").value.trim();
    const agent = customAgent || selectedAgent;
    const note = $("transfer-note").value.trim();

    if (!convId || !agent) {
      showToast("请选择或输入目标接待客服名称", "error");
      return;
    }

    await withButtonLoading($("btn-submit-transfer"), "转接中...", async () => {
      try {
        await apiRequest(`/api/conversations/${convId}`, {
          method: "PATCH",
          body: { assigned_agent: agent, status: "handoff", ai_enabled: false },
        });
        if (note) {
          await apiRequest(`/api/conversations/${convId}/messages`, {
            method: "POST",
            body: {
              content: `[会话已转接给 ${agent}] 交接备注：${note}`,
              msg_type: "system",
              pause_ai: true,
            },
          });
        }
        closeModal("transfer-modal");
        await Promise.all([
          loadConversations(),
          loadMessages(convId, { markRead: false, forceScroll: true }),
          loadStats(),
        ]);
        showToast(`会话已转接给「${agent}」`, "success");
      } catch (err) {
        showToast(`转接客服失败：${err.message}`, "error");
      }
    });
  }

  async function toggleBuyerBlacklistForActive(forceState = null) {
    const conv = findConversationById(state.activeConversationId);
    if (!conv) return;
    const current = Boolean(state.activeBuyerProfile?.is_blacklisted ?? conv.is_blacklisted);
    const next = forceState !== null ? Boolean(forceState) : !current;

    if (next) {
      const ok = await showConfirm({
        title: "确认拉黑该买家",
        message: `确定将买家「${conv.buyer_name}」加入本店黑名单吗？`,
        detail: "拉黑后系统将自动拦截该买家的进线回复并标记风险状态，可随时解除。",
        confirmText: "确认拉黑",
        danger: true,
      });
      if (!ok) {
        if ($("toggle-buyer-blacklist")) $("toggle-buyer-blacklist").checked = current;
        return;
      }
    }

    try {
      const encodedName = encodeURIComponent(conv.buyer_name);
      const saved = await apiRequest(`/api/buyers/${conv.account_id}/${encodedName}`, {
        method: "PUT",
        body: { is_blacklisted: next },
      });
      state.activeBuyerProfile = saved;
      await loadConversations();
      renderInspectorBuyer();
      showToast(next ? `已将「${conv.buyer_name}」加入黑名单` : `已解除「${conv.buyer_name}」黑名单`, "success");
    } catch (err) {
      if ($("toggle-buyer-blacklist")) $("toggle-buyer-blacklist").checked = current;
      showToast(`更新黑名单失败：${err.message}`, "error");
    }
  }

  async function saveActiveBuyerProfile() {
    const conv = findConversationById(state.activeConversationId);
    if (!conv) return;

    const notes = $("buyer-notes-input").value.trim();
    const isBlacklisted = Boolean($("toggle-buyer-blacklist").checked);

    await withButtonLoading($("btn-save-buyer-profile"), "保存中...", async () => {
      try {
        const encodedName = encodeURIComponent(conv.buyer_name);
        const saved = await apiRequest(`/api/buyers/${conv.account_id}/${encodedName}`, {
          method: "PUT",
          body: {
            tags: state.activeBuyerTags,
            notes,
            is_blacklisted: isBlacklisted,
          },
        });
        state.activeBuyerProfile = saved;
        state.activeBuyerTags = Array.isArray(saved?.tags) ? [...saved.tags] : state.activeBuyerTags;
        await loadConversations();
        renderInspectorBuyer();
        showToast("买家画像与备注已保存", "success");
      } catch (err) {
        showToast(`保存买家画像失败：${err.message}`, "error");
      }
    });
  }

  function addBuyerTagFromInput() {
    const input = $("buyer-tag-input");
    if (!input) return;
    const raw = input.value.trim();
    if (!raw) return;
    const parts = raw
      .split(/[,，、\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    let added = 0;
    parts.forEach((tag) => {
      if (!state.activeBuyerTags.includes(tag)) {
        state.activeBuyerTags.push(tag);
        added += 1;
      }
    });
    input.value = "";
    renderBuyerTagsCloud();
    if (added > 0) {
      showToast("已添加标签，点击「保存买家画像」持久化", "info");
    }
  }

  async function handleRedeliverConversation() {
    const conv = findConversationById(state.activeConversationId);
    if (!conv) return;
    if (!conv.product_id) {
      showToast("当前会话未关联商品，无法执行补发", "error");
      return;
    }

    const ok = await showConfirm({
      title: "确认手动补发自动发货内容",
      message: `确定向买家「${conv.buyer_name}」补发商品「${conv.product_title || `#${conv.product_id}`}」的发货文案吗？`,
      detail: "此操作将绕过自动防重发限制，立即向该会话下发一条发货卡片并记录审计日志。",
      confirmText: "确认补发",
      danger: false,
    });
    if (!ok) return;

    await withButtonLoading($("btn-conv-redeliver"), "补发中...", async () => {
      try {
        await apiRequest(`/api/conversations/${conv.id}/redeliver`, { method: "POST" });
        await Promise.all([
          loadMessages(conv.id, { markRead: false, forceScroll: true }),
          loadConversations(),
          loadStats(),
        ]);
        showToast("已手动补发自动发货内容", "success");
      } catch (err) {
        showToast(`手动补发失败：${err.message}`, "error");
      }
    });
  }

  async function handleExportConversation() {
    const conv = findConversationById(state.activeConversationId);
    if (!conv) return;

    await withButtonLoading($("btn-conv-export"), "导出中...", async () => {
      try {
        const data = await apiRequest(`/api/conversations/${conv.id}/export`);
        const safeBuyer = String(conv.buyer_name || "buyer").replace(/[^\w\u4e00-\u9fa5-]+/g, "_");
        triggerJsonDownload(data, `conversation-${conv.id}-${safeBuyer}-${formatTimestampForFile()}.json`);
        showToast("会话记录 JSON 已导出", "success");
      } catch (err) {
        showToast(`导出会话失败：${err.message}`, "error");
      }
    });
  }

  // ===== 订单全流程弹窗与操作 =====
  function openOrderModal(order = null, prefill = {}) {
    syncAccountSelectors();
    if (order) {
      $("order-modal-title").textContent = `编辑订单：${order.order_no}`;
      $("ord-id").value = String(order.id);
      $("ord-conversation-id").value = order.conversation_id ? String(order.conversation_id) : "";
      $("ord-account").value = String(order.account_id);
      syncProductSelectors();
      $("ord-buyer").value = order.buyer_name || "";
      $("ord-product").value = order.product_id ? String(order.product_id) : "";
      $("ord-title").value = order.product_title || "";
      $("ord-orig-price").value = order.original_price ?? "";
      $("ord-pay-price").value = order.final_price ?? "";
      $("ord-status").value = order.status || "pending_payment";
      $("ord-remark").value = order.remark || "";
    } else {
      $("order-modal-title").textContent = "新建订单";
      $("ord-id").value = "";
      $("ord-conversation-id").value = prefill.conversation_id ? String(prefill.conversation_id) : "";
      if (prefill.account_id) {
        $("ord-account").value = String(prefill.account_id);
      } else if (state.accounts.length > 0) {
        $("ord-account").value = String(state.accounts[0].id);
      }
      syncProductSelectors();
      $("ord-buyer").value = prefill.buyer_name || "";
      const prod = prefill.product_id ? findProductById(prefill.product_id) : null;
      $("ord-product").value = prod ? String(prod.id) : "";
      $("ord-title").value = prod ? prod.title : prefill.product_title || "";
      $("ord-orig-price").value = prod ? prod.price : "99.00";
      $("ord-pay-price").value = prod ? prod.price : "99.00";
      $("ord-status").value = "pending_payment";
      $("ord-remark").value = "";
    }
    openModal("order-modal");
  }

  async function handleOrderFormSubmit(e) {
    e.preventDefault();
    const id = $("ord-id").value.trim();
    const convIdVal = $("ord-conversation-id").value.trim();
    const prodIdVal = $("ord-product").value.trim();
    const origPrice = Number($("ord-orig-price").value);
    const payPrice = Number($("ord-pay-price").value);

    if (!Number.isFinite(origPrice) || origPrice < 0 || !Number.isFinite(payPrice) || payPrice < 0) {
      showToast("订单金额必须为大于等于 0 的有效数字", "error");
      return;
    }

    const payload = {
      account_id: Number($("ord-account").value),
      buyer_name: $("ord-buyer").value.trim(),
      product_title: $("ord-title").value.trim(),
      original_price: origPrice,
      final_price: payPrice,
      status: $("ord-status").value,
      remark: $("ord-remark").value.trim(),
    };
    if (convIdVal) payload.conversation_id = Number(convIdVal);
    if (prodIdVal) payload.product_id = Number(prodIdVal);

    await withButtonLoading($("btn-submit-order"), "保存中...", async () => {
      try {
        if (id) {
          await apiRequest(`/api/orders/${id}`, { method: "PATCH", body: payload });
          showToast("订单已更新", "success");
        } else {
          await apiRequest("/api/orders", { method: "POST", body: payload });
          showToast("新订单已创建", "success");
        }
        closeModal("order-modal");
        await refreshAfterOrderMutation();
      } catch (err) {
        showToast(`保存订单失败：${err.message}`, "error");
      }
    });
  }

  function openChangePriceModal(order) {
    if (!order) return;
    $("cp-order-id").value = String(order.id);
    $("cp-order-no-display").textContent = order.order_no;
    $("cp-orig-price-display").textContent = `¥${formatMoney(order.final_price)}`;
    $("cp-new-price").value = formatMoney(order.final_price);
    $("cp-reason").value = "";
    openModal("change-price-modal");
    setTimeout(() => $("cp-new-price").focus(), 40);
  }

  async function handleChangePriceSubmit(e) {
    e.preventDefault();
    const id = $("cp-order-id").value;
    const finalPrice = Number($("cp-new-price").value);
    const reason = $("cp-reason").value.trim();
    if (!Number.isFinite(finalPrice) || finalPrice <= 0) {
      showToast("改价金额必须大于 0", "error");
      return;
    }

    await withButtonLoading($("btn-submit-change-price"), "改价中...", async () => {
      try {
        await apiRequest(`/api/orders/${id}/change-price`, {
          method: "POST",
          body: { final_price: finalPrice, reason: reason || undefined },
        });
        closeModal("change-price-modal");
        await refreshAfterOrderMutation();
        showToast(`订单已改价为 ¥${formatMoney(finalPrice)} 并推送聊天卡片`, "success");
      } catch (err) {
        showToast(`订单改价失败：${err.message}`, "error");
      }
    });
  }

  function openShipOrderModal(order) {
    if (!order) return;
    $("ship-order-id").value = String(order.id);
    $("ship-order-no-display").textContent = order.order_no;
    $("ship-mode").value = "express";
    $("ship-express-fields").classList.remove("hidden");
    $("ship-express-company").value = order.express_company || "顺丰速运";
    $("ship-tracking-no").value = order.tracking_no || "";
    $("ship-note").value = "";
    $("ship-send-im").checked = true;
    openModal("ship-order-modal");
  }

  async function handleShipOrderSubmit(e) {
    e.preventDefault();
    const id = $("ship-order-id").value;
    const isVirtual = $("ship-mode").value === "virtual";
    const company = $("ship-express-company").value.trim();
    const tracking = $("ship-tracking-no").value.trim();
    const note = $("ship-note").value.trim();

    if (!isVirtual && (!company || !tracking)) {
      showToast("物流发货请填写快递公司与快递单号（虚拟商品可切换无需寄件）", "error");
      return;
    }

    await withButtonLoading($("btn-submit-ship"), "发货中...", async () => {
      try {
        await apiRequest(`/api/orders/${id}/ship`, {
          method: "POST",
          body: {
            is_virtual: isVirtual,
            express_company: isVirtual ? "无需寄件/虚拟发货" : company,
            tracking_no: isVirtual ? tracking || undefined : tracking,
            delivery_note: note || undefined,
          },
        });
        closeModal("ship-order-modal");
        await refreshAfterOrderMutation();
        showToast("订单已发货并推送发货卡片", "success");
      } catch (err) {
        showToast(`订单发货失败：${err.message}`, "error");
      }
    });
  }

  function openRefundOrderModal(order) {
    if (!order) return;
    $("refund-order-id").value = String(order.id);
    $("refund-order-no-display").textContent = order.order_no;
    $("refund-action-type").value = order.status === "refunding" ? "agree" : "request";
    $("refund-note").value = "";
    openModal("refund-order-modal");
  }

  async function handleRefundOrderSubmit(e) {
    e.preventDefault();
    const id = $("refund-order-id").value;
    const action = $("refund-action-type").value;
    const reason = $("refund-note").value.trim();

    await withButtonLoading($("btn-submit-refund"), "提交中...", async () => {
      try {
        await apiRequest(`/api/orders/${id}/refund-action`, {
          method: "POST",
          body: { action, reason: reason || undefined },
        });
        closeModal("refund-order-modal");
        await refreshAfterOrderMutation();
        showToast("退款处理已提交并同步聊天通知", "success");
      } catch (err) {
        showToast(`处理退款失败：${err.message}`, "error");
      }
    });
  }

  function openRateOrderModal(order) {
    if (!order) return;
    $("rate-order-id").value = String(order.id);
    $("rate-order-no-display").textContent = order.order_no;
    $("rate-score").value = "good";
    $("rate-comment").value = "非常爽快的神仙买家，沟通愉快确认收货迅速，欢迎下次再来！";
    openModal("rate-order-modal");
  }

  async function handleRateOrderSubmit(e) {
    e.preventDefault();
    const id = $("rate-order-id").value;
    const rating = $("rate-score").value;
    const comment = $("rate-comment").value.trim();

    await withButtonLoading($("btn-submit-rate"), "提交中...", async () => {
      try {
        await apiRequest(`/api/orders/${id}/rate`, {
          method: "POST",
          body: { rating, comment },
        });
        closeModal("rate-order-modal");
        await refreshAfterOrderMutation();
        showToast("订单评价已完成", "success");
      } catch (err) {
        showToast(`提交评价失败：${err.message}`, "error");
      }
    });
  }

  async function handleRemindPayOrder(order) {
    if (!order) return;
    const ok = await showConfirm({
      title: "确认向买家发送催付提醒",
      message: `确定向买家「${order.buyer_name}」发送订单 ${order.order_no}（¥${formatMoney(order.final_price)}）的催付消息吗？`,
      confirmText: "发送催付",
      danger: false,
    });
    if (!ok) return;

    try {
      await apiRequest(`/api/orders/${order.id}/remind-pay`, { method: "POST", body: {} });
      await refreshAfterOrderMutation();
      showToast("催付消息已发送至买家聊天窗口", "success");
    } catch (err) {
      showToast(`发送催付失败：${err.message}`, "error");
    }
  }

  async function handleOrderAction(action, id) {
    const order = findOrderById(id);
    if (!order) return;

    if (action === "change-price") {
      openChangePriceModal(order);
    } else if (action === "ship") {
      openShipOrderModal(order);
    } else if (action === "remind-pay") {
      await handleRemindPayOrder(order);
    } else if (action === "refund") {
      openRefundOrderModal(order);
    } else if (action === "rate") {
      openRateOrderModal(order);
    } else if (action === "edit") {
      openOrderModal(order);
    } else if (action === "delete") {
      const ok = await showConfirm({
        title: "确认删除订单",
        message: `确定永久删除订单「${order.order_no}」吗？`,
        detail: "删除后将重新统计买家历史订单数与累计消费金额。",
        confirmText: "确认删除",
        danger: true,
      });
      if (!ok) return;
      try {
        await apiRequest(`/api/orders/${order.id}`, { method: "DELETE" });
        await refreshAfterOrderMutation();
        showToast("订单已删除", "success");
      } catch (err) {
        showToast(`删除订单失败：${err.message}`, "error");
      }
    }
  }

  async function refreshAfterOrderMutation() {
    const tasks = [loadOrders(), loadConversations(), loadStats()];
    if (state.activeTab === "analytics") tasks.push(loadAnalytics());
    await Promise.all(tasks);
    if (state.activeConversationId) {
      const conv = findConversationById(state.activeConversationId);
      await Promise.all([
        loadMessages(state.activeConversationId, { markRead: false, forceScroll: true }),
        loadActiveBuyerContext(conv),
      ]);
    }
  }

  // ===== 自动回复规则 CRUD =====
  function openRuleModal(rule = null) {
    syncAccountSelectors();
    if (rule) {
      $("rule-modal-title").textContent = `编辑规则：${rule.name}`;
      $("rule-id").value = String(rule.id);
      $("rule-name").value = rule.name || "";
      $("rule-type").value = rule.rule_type || "keyword";
      $("rule-match-mode").value = rule.match_mode || "contains";
      $("rule-priority").value = rule.priority ?? 10;
      $("rule-keywords").value = Array.isArray(rule.keywords) ? rule.keywords.join(", ") : "";
      const scope = Array.isArray(rule.account_scope) && rule.account_scope.length ? String(rule.account_scope[0]) : "";
      $("rule-account-scope").value = scope;
      const parts = String(rule.active_hours || "").split("-");
      $("rule-active-start").value = parts.length === 2 ? parts[0].trim() : "";
      $("rule-active-end").value = parts.length === 2 ? parts[1].trim() : "";
      $("rule-reply-content").value = rule.reply_content || "";
      $("rule-enabled").checked = Boolean(rule.enabled);
    } else {
      $("rule-modal-title").textContent = "新增自动回复规则";
      $("rule-id").value = "";
      $("rule-name").value = "";
      $("rule-type").value = "keyword";
      $("rule-match-mode").value = "contains";
      $("rule-priority").value = "10";
      $("rule-keywords").value = "";
      $("rule-account-scope").value = "";
      $("rule-active-start").value = "";
      $("rule-active-end").value = "";
      $("rule-reply-content").value = "";
      $("rule-enabled").checked = true;
    }
    openModal("rule-modal");
  }

  async function handleRuleSubmit(e) {
    e.preventDefault();
    const id = $("rule-id").value.trim();
    const rawKeywords = $("rule-keywords").value.trim();
    const keywords = rawKeywords
      ? rawKeywords
          .split(/[,，;\n\r]+/)
          .map((s) => s.trim())
          .filter(Boolean)
      : [];

    const scopeVal = $("rule-account-scope").value;
    const accountScope = scopeVal ? [Number(scopeVal)] : [];

    const startTime = $("rule-active-start").value.trim();
    const endTime = $("rule-active-end").value.trim();
    const activeHours = startTime && endTime ? `${startTime}-${endTime}` : "";

    const payload = {
      name: $("rule-name").value.trim(),
      rule_type: $("rule-type").value,
      match_mode: $("rule-match-mode").value,
      priority: Number($("rule-priority").value) || 10,
      keywords,
      account_scope: accountScope,
      active_hours: activeHours,
      reply_content: $("rule-reply-content").value.trim(),
      enabled: $("rule-enabled").checked,
    };

    await withButtonLoading($("btn-submit-rule"), "保存中...", async () => {
      try {
        if (id) {
          await apiRequest(`/api/auto-reply-rules/${id}`, { method: "PATCH", body: payload });
          showToast("自动回复规则已更新", "success");
        } else {
          await apiRequest("/api/auto-reply-rules", { method: "POST", body: payload });
          showToast("已新增自动回复规则", "success");
        }
        closeModal("rule-modal");
        await loadAutoReplyRules();
      } catch (err) {
        showToast(`保存规则失败：${err.message}`, "error");
      }
    });
  }

  // ===== 快捷话术 CRUD & 导入导出 =====
  function openQuickReplyModal(qr = null, defaultGroup = "") {
    if (qr) {
      $("qr-modal-title").textContent = "编辑快捷话术";
      $("qr-id").value = String(qr.id);
      $("qr-group-name").value = qr.group_name || "";
      $("qr-shortcut").value = qr.shortcut || "";
      $("qr-title").value = qr.title || "";
      $("qr-sort-order").value = qr.sort_order ?? 10;
      $("qr-content").value = qr.content || "";
    } else {
      $("qr-modal-title").textContent = "新增快捷话术";
      $("qr-id").value = "";
      $("qr-group-name").value = defaultGroup || state.qrGroupFilter || "售前咨询";
      $("qr-shortcut").value = "";
      $("qr-title").value = "";
      $("qr-sort-order").value = "10";
      $("qr-content").value = "";
    }
    openModal("qr-modal");
    setTimeout(() => {
      if (defaultGroup === "__NEW__") {
        $("qr-group-name").value = "";
        $("qr-group-name").focus();
      } else {
        $("qr-title").focus();
      }
    }, 40);
  }

  async function handleQuickReplySubmit(e) {
    e.preventDefault();
    const id = $("qr-id").value.trim();
    let shortcut = $("qr-shortcut").value.trim();
    if (shortcut && !shortcut.startsWith("/")) {
      shortcut = `/${shortcut}`;
    }

    const payload = {
      group_name: $("qr-group-name").value.trim() || "默认分组",
      title: $("qr-title").value.trim(),
      content: $("qr-content").value.trim(),
      shortcut,
      sort_order: Number($("qr-sort-order").value) || 0,
    };

    await withButtonLoading($("btn-submit-qr"), "保存中...", async () => {
      try {
        if (id) {
          await apiRequest(`/api/quick-replies/${id}`, { method: "PATCH", body: payload });
          showToast("快捷话术已更新", "success");
        } else {
          await apiRequest("/api/quick-replies", { method: "POST", body: payload });
          showToast("已新增快捷话术", "success");
        }
        closeModal("qr-modal");
        await loadQuickReplies();
      } catch (err) {
        showToast(`保存话术失败：${err.message}`, "error");
      }
    });
  }

  async function handleExportQuickReplies() {
    await withButtonLoading($("btn-export-qr"), "导出中...", async () => {
      try {
        const data = await apiRequest("/api/quick-replies/export");
        triggerJsonDownload(data, `quick-replies-${formatTimestampForFile()}.json`);
        showToast("快捷话术库 JSON 已导出", "success");
      } catch (err) {
        showToast(`导出话术失败：${err.message}`, "error");
      }
    });
  }

  function handleImportQuickRepliesFile(file) {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = async () => {
      try {
        const parsed = JSON.parse(String(reader.result || ""));
        const items = Array.isArray(parsed)
          ? parsed
          : Array.isArray(parsed?.items)
          ? parsed.items
          : [];
        if (!items.length) {
          throw new Error("未在 JSON 文件中找到有效话术条目（需数组或 { items: [...] }）");
        }

        const ok = await showConfirm({
          title: "确认导入快捷话术",
          message: `检测到 ${items.length} 条快捷话术，确定追加导入到话术库吗？`,
          confirmText: "确认导入",
          danger: false,
        });
        if (!ok) return;

        const normalized = items.map((item) => ({
          group_name: String(item.group_name || "导入分组"),
          title: String(item.title || "未命名话术"),
          content: String(item.content || ""),
          shortcut: item.shortcut ? String(item.shortcut) : "",
          sort_order: Number(item.sort_order) || 10,
        }));

        const res = await apiRequest("/api/quick-replies/import", {
          method: "POST",
          body: { items: normalized, replace_existing: false },
        });
        await loadQuickReplies();
        showToast(`已成功导入 ${res?.imported ?? normalized.length} 条快捷话术`, "success");
      } catch (err) {
        showToast(`导入话术失败：${err.message}`, "error");
      } finally {
        $("qr-import-file").value = "";
      }
    };
    reader.readAsText(file, "utf-8");
  }

  // ===== 沙箱演练交互 =====
  async function handleSimulateSubmit(e) {
    e.preventDefault();
    const accountId = Number($("sim-account").value);
    const buyerName = $("sim-buyer").value.trim() || "测试买家";
    const content = $("sim-content").value.trim();
    const productVal = $("sim-product").value;

    if (!accountId || !content) {
      showToast("请选择账号并输入演练买家消息", "error");
      return;
    }

    await withButtonLoading($("btn-sim-send"), "推演中...", async () => {
      try {
        const payload = {
          account_id: accountId,
          buyer_name: buyerName,
          content,
          skip_delay: true,
        };
        if (productVal) payload.product_id = Number(productVal);

        const res = await apiRequest("/api/simulate/incoming", {
          method: "POST",
          body: payload,
        });

        $("sim-content").value = "";
        const convId =
          (res && res.conversation && res.conversation.id) ||
          (res && res.conversation_id) ||
          null;

        closeSandboxDrawer();
        if (state.activeTab !== "chat") {
          switchTab("chat");
        }
        await Promise.all([loadConversations(), loadStats()]);
        if (convId) {
          await selectConversation(convId);
        } else if (state.conversations.length > 0) {
          await selectConversation(state.conversations[0].id);
        }

        if (res && res.blocked_by_blacklist) {
          showToast("演练消息已触发黑名单自动拦截", "info");
        } else if (res && res.matched_rule && res.matched_rule.name) {
          showToast(`已命中自动规则「${res.matched_rule.name}」并回复`, "success");
        } else {
          showToast("沙箱演练消息已处理", "success");
        }
      } catch (err) {
        showToast(`沙箱发送失败：${err.message}`, "error");
      }
    });
  }

  async function handleSimulateCreateOrder() {
    const accountId = Number($("sim-account").value);
    const buyerName = $("sim-buyer").value.trim() || "买家_小陈";
    const productVal = $("sim-product").value;
    const prod = productVal ? findProductById(productVal) : null;

    if (!accountId) {
      showToast("请先选择接待闲鱼店铺", "error");
      return;
    }

    await withButtonLoading($("btn-sim-create-order"), "建单中...", async () => {
      try {
        const order = await apiRequest("/api/orders", {
          method: "POST",
          body: {
            account_id: accountId,
            buyer_name: buyerName,
            product_id: prod ? prod.id : undefined,
            product_title: prod ? prod.title : "闲鱼演示虚拟商品",
            original_price: prod ? prod.price : 49.9,
            final_price: prod ? prod.price : 49.9,
            status: "pending_payment",
            remark: "沙箱演练模拟拍下",
          },
        });
        closeSandboxDrawer();
        await Promise.all([loadOrders(), loadConversations(), loadStats()]);
        switchTab("chat");
        switchInspectorTab("orders");
        if (order && order.conversation_id) {
          await selectConversation(order.conversation_id);
        }
        showToast(`已模拟创建待付款订单 ${order?.order_no || ""}`, "success");
      } catch (err) {
        showToast(`模拟建单失败：${err.message}`, "error");
      }
    });
  }

  // ===== 商品交互与表单实时校验 =====
  function validateProductForm() {
    const priceInput = $("prod-price");
    const minPriceInput = $("prod-min-price");
    const stockInput = $("prod-stock");
    const coinInput = $("prod-coin-discount");
    const errEl = $("prod-price-error");

    const price = Number(priceInput.value);
    const minPrice = Number(minPriceInput.value);
    const stock = Number(stockInput.value);
    const coin = coinInput ? Number(coinInput.value) : 0;

    let errorMsg = "";
    if (!Number.isFinite(price) || price < 0) {
      errorMsg = "商品标价必须为大于等于 0 的有效数字";
    } else if (!Number.isFinite(minPrice) || minPrice < 0) {
      errorMsg = "砍价底线价必须为大于等于 0 的有效数字";
    } else if (minPrice > price) {
      errorMsg = `砍价底线价 (¥${formatMoney(minPrice)}) 不能高于商品标价 (¥${formatMoney(price)})`;
    } else if (!Number.isFinite(stock) || stock < 0 || !Number.isInteger(stock)) {
      errorMsg = "库存数量必须为大于等于 0 的整数";
    } else if (!Number.isFinite(coin) || coin < 0 || coin > 30 || !Number.isInteger(coin)) {
      errorMsg = "闲鱼币抵扣比例须为 0 ~ 30 之间的整数";
    }

    const invalidPrice = Boolean(errorMsg && errorMsg.includes("价"));
    const invalidStock = Boolean(errorMsg && errorMsg.includes("库存"));
    const invalidCoin = Boolean(errorMsg && errorMsg.includes("闲鱼币"));

    priceInput.classList.toggle("is-invalid", invalidPrice);
    minPriceInput.classList.toggle("is-invalid", invalidPrice);
    stockInput.classList.toggle("is-invalid", invalidStock);
    if (coinInput) coinInput.classList.toggle("is-invalid", invalidCoin);

    if (errorMsg) {
      errEl.textContent = errorMsg;
      errEl.classList.remove("hidden");
      return false;
    }
    errEl.classList.add("hidden");
    return true;
  }

  function openProductModal(product = null) {
    syncAccountSelectors();
    if (product) {
      $("product-modal-title").textContent = "编辑商品";
      $("prod-id").value = String(product.id);
      $("prod-account").value = String(product.account_id);
      $("prod-title").value = product.title || "";
      $("prod-price").value = product.price ?? "";
      $("prod-min-price").value = product.min_price ?? "";
      $("prod-stock").value = product.stock ?? 99;
      $("prod-status").value = product.status || "active";
      if ($("prod-coin-discount")) $("prod-coin-discount").value = String(product.xianyu_coin_discount ?? 0);
      if ($("prod-auto-polish")) $("prod-auto-polish").checked = product.auto_polish !== false;
      $("prod-description").value = product.description || "";
      $("prod-delivery").value = product.delivery_content || "";
    } else {
      $("product-modal-title").textContent = "新增商品";
      $("prod-id").value = "";
      if (state.accounts.length > 0) {
        $("prod-account").value = String(state.accounts[0].id);
      }
      $("prod-title").value = "";
      $("prod-price").value = "19.9";
      $("prod-min-price").value = "15.0";
      $("prod-stock").value = "99";
      $("prod-status").value = "active";
      if ($("prod-coin-discount")) {
        $("prod-coin-discount").value = String(state.marketingConfig?.default_coin_discount ?? 0);
      }
      if ($("prod-auto-polish")) $("prod-auto-polish").checked = true;
      $("prod-description").value = "";
      $("prod-delivery").value = "";
    }
    validateProductForm();
    openModal("product-modal");
  }

  async function handleProductSubmit(e) {
    e.preventDefault();
    if (!validateProductForm()) return;

    const id = $("prod-id").value.trim();
    const payload = {
      account_id: Number($("prod-account").value),
      title: $("prod-title").value.trim(),
      price: Number($("prod-price").value),
      min_price: Number($("prod-min-price").value),
      stock: Number($("prod-stock").value) || 0,
      status: $("prod-status").value,
      auto_polish: $("prod-auto-polish") ? $("prod-auto-polish").checked : true,
      xianyu_coin_discount: $("prod-coin-discount") ? Math.round(Number($("prod-coin-discount").value) || 0) : 0,
      description: $("prod-description").value.trim(),
      delivery_content: $("prod-delivery").value.trim(),
    };

    await withButtonLoading($("btn-submit-product"), "保存中...", async () => {
      try {
        if (id) {
          await apiRequest(`/api/products/${id}`, { method: "PATCH", body: payload });
          showToast("商品已更新", "success");
        } else {
          await apiRequest("/api/products", { method: "POST", body: payload });
          showToast("已新增商品", "success");
        }
        closeModal("product-modal");
        await Promise.all([loadProducts(), loadMarketingStats().catch(() => {})]);
      } catch (err) {
        showToast(`保存商品失败：${err.message}`, "error");
      }
    });
  }

  async function handleProductsTableClick(e) {
    const btn = e.target.closest("[data-prod-action]");
    if (!btn) return;
    const id = btn.dataset.id;
    const action = btn.dataset.prodAction;
    const prod = findProductById(id);

    if (action === "polish") {
      await handlePolishSingleProduct(id, btn, false);
      return;
    }

    if (action === "edit") {
      if (prod) openProductModal(prod);
      return;
    }

    if (action === "delete") {
      const ok = await showConfirm({
        title: "确认删除商品",
        message: `确定永久删除商品「${prod ? prod.title : `#${id}`}」吗？`,
        detail: "删除后已绑定该商品的历史会话将失去商品底价与自动发货文案联动。",
        confirmText: "确认删除",
        danger: true,
      });
      if (!ok) return;

      await withButtonLoading(btn, "删除中...", async () => {
        try {
          await apiRequest(`/api/products/${id}`, { method: "DELETE" });
          showToast("商品已删除", "success");
          await loadProducts();
        } catch (err) {
          showToast(`删除商品失败：${err.message}`, "error");
        }
      });
    }
  }

  // ===== 防封合规交互 =====
  async function handleComplianceSubmit(e) {
    e.preventDefault();
    const payload = {
      enabled: $("comp-enabled").checked,
      mode: $("comp-mode").value,
      replacement: $("comp-replacement").value.trim() || "***",
      custom_words: state.compliance.custom_words,
      builtin_words: state.compliance.builtin_words,
    };

    await withButtonLoading($("btn-save-compliance"), "保存中...", async () => {
      try {
        const saved = await apiRequest("/api/compliance/rules", {
          method: "PUT",
          body: payload,
        });
        if (saved && typeof saved === "object") {
          state.compliance = {
            enabled: Boolean(saved.enabled),
            mode: saved.mode || "replace",
            replacement: saved.replacement ?? "***",
            custom_words: Array.isArray(saved.custom_words) ? saved.custom_words : payload.custom_words,
            builtin_words: Array.isArray(saved.builtin_words) ? saved.builtin_words : payload.builtin_words,
          };
        } else {
          state.compliance = payload;
        }
        renderCompliance();
        showToast("防封合规规则已保存并生效", "success");
      } catch (err) {
        showToast(`保存合规规则失败：${err.message}`, "error");
      }
    });
  }

  async function handleComplianceCheckSubmit(e) {
    e.preventDefault();
    const text = $("comp-check-text").value.trim();
    if (!text) return;

    await withButtonLoading($("btn-run-compliance-check"), "检测中...", async () => {
      try {
        const res = await apiRequest("/api/compliance/check", {
          method: "POST",
          body: { text },
        });
        $("compliance-check-result").classList.remove("hidden");

        const statusBadge = $("comp-res-status");
        const hitCountEl = $("comp-res-hit-count");
        const hitsWrap = $("comp-res-hits-wrap");
        const hitsEl = $("comp-res-hits");
        const cleanEl = $("comp-res-clean");

        const hits = Array.isArray(res.hits) ? res.hits : [];
        if (res.filtered) {
          statusBadge.textContent = "命中违规敏感词";
          statusBadge.className = "badge badge-red";
          hitCountEl.textContent = `共拦截 ${hits.length} 项风控词`;
          hitsWrap.classList.remove("hidden");
          hitsEl.innerHTML = hits
            .map((w) => `<span class="word-tag hit-tag">${escapeHtml(w)}</span>`)
            .join("");
        } else {
          statusBadge.textContent = "合规安全 · 可正常发送";
          statusBadge.className = "badge badge-green";
          hitCountEl.textContent = "未命中任何站外引流敏感词";
          hitsWrap.classList.add("hidden");
          hitsEl.innerHTML = "";
        }

        cleanEl.textContent = res.clean_text || "(空文本)";
      } catch (err) {
        showToast(`合规检测失败：${err.message}`, "error");
      }
    });
  }

  // ===== AI 配置与客户端设置表单提交 =====
  async function handleClientSettingsSubmit(e) {
    e.preventDefault();
    const vol = Math.max(0, Math.min(100, Number($("cs-sound-volume").value) || 0)) / 100;
    const nightStart = $("cs-night-start").value || "23:00";
    const nightEnd = $("cs-night-end").value || "08:00";
    const desktopNotify = $("cs-desktop-notify").checked;
    if (desktopNotify) maybeRequestNotificationPermission();

    await withButtonLoading($("btn-save-client-settings"), "保存中...", async () => {
      try {
        await saveClientSettingsPayload(
          {
            sound_enabled: $("cs-sound-enabled").checked,
            sound_volume: Number(vol.toFixed(2)),
            desktop_notify: desktopNotify,
            always_on_top: $("cs-always-on-top").checked,
            auto_mark_read: $("cs-auto-mark-read").checked,
            auto_remind_pay: $("cs-auto-remind-pay").checked,
            auto_evaluate: $("cs-auto-rate").checked,
            send_hotkey: $("cs-send-shortcut").value === "ctrl_enter" ? "ctrl_enter" : "enter",
            night_duty_range: `${nightStart}-${nightEnd}`,
          },
          "客户端体验设置已保存并同步生效"
        );
      } catch (err) {
        showToast(`保存客户端设置失败：${err.message}`, "error");
      }
    });
  }

  function validateAIConfigForm() {
    const baseUrl = $("ai-base-url").value.trim();
    const minDelay = Number($("ai-min-delay").value);
    const maxDelay = Number($("ai-max-delay").value);
    const timeoutSecs = Number($("ai-timeout-secs").value);
    const errEl = $("ai-form-error");

    let msg = "";
    if (!/^https?:\/\/.+/i.test(baseUrl)) {
      msg = "API Base URL 必须以 http:// 或 https:// 开头";
    } else if (!Number.isFinite(minDelay) || minDelay < 0 || minDelay > 60) {
      msg = "最小延迟须在 0 ~ 60 秒之间";
    } else if (!Number.isFinite(maxDelay) || maxDelay < minDelay || maxDelay > 60) {
      msg = "最大延迟须大于等于最小延迟且不超过 60 秒";
    } else if (!Number.isFinite(timeoutSecs) || timeoutSecs < 3 || timeoutSecs > 120) {
      msg = "请求超时时间须在 3 ~ 120 秒之间";
    }

    if (msg) {
      errEl.textContent = msg;
      errEl.classList.remove("hidden");
      return false;
    }
    errEl.classList.add("hidden");
    return true;
  }

  async function handleAIConfigSubmit(e) {
    e.preventDefault();
    if (!validateAIConfigForm()) return;

    const payload = {
      provider: $("ai-provider").value.trim() || "custom",
      base_url: $("ai-base-url").value.trim(),
      api_key: $("ai-api-key").value.trim(),
      model: $("ai-model").value.trim(),
      system_prompt: $("ai-system-prompt").value.trim(),
      min_delay_sec: Number($("ai-min-delay").value) || 0,
      max_delay_sec: Number($("ai-max-delay").value) || 0,
      timeout_secs: Math.round(Number($("ai-timeout-secs").value) || 25),
      auto_deliver_enabled: $("ai-auto-deliver").checked,
    };

    await withButtonLoading($("btn-save-ai"), "保存中...", async () => {
      try {
        const saved = await apiRequest("/api/ai/config", {
          method: "PUT",
          body: payload,
        });
        state.aiConfig = saved || state.aiConfig;
        renderAIConfig();
        showToast(
          payload.api_key ? "AI 配置与新 API Key 已保存" : "AI 配置已保存（原 API Key 已保留）",
          "success"
        );
      } catch (err) {
        showToast(`保存 AI 配置失败：${err.message}`, "error");
      }
    });
  }

  async function handleAITestSubmit(e) {
    e.preventDefault();
    const buyerMessage = $("ai-test-message").value.trim();
    if (!buyerMessage) return;

    const productVal = $("ai-test-product").value;
    const payload = {
      buyer_message: buyerMessage,
      account_name: state.accounts[0]?.name || "闲鱼1号",
    };
    if (productVal) payload.product_id = Number(productVal);

    const formBaseUrl = $("ai-base-url").value.trim();
    const formApiKey = $("ai-api-key").value.trim();
    const formModel = $("ai-model").value.trim();
    if (formBaseUrl) payload.base_url = formBaseUrl;
    if (formApiKey) payload.api_key = formApiKey;
    if (formModel) payload.model = formModel;

    await withButtonLoading($("btn-run-ai-test"), "推理测试中...", async () => {
      try {
        const res = await apiRequest("/api/ai/test", {
          method: "POST",
          body: payload,
        });

        $("ai-test-result").classList.remove("hidden");
        $("test-res-mode").textContent =
          res.engine_mode === "llm"
            ? `大模型 LLM${res.model_used ? ` (${res.model_used})` : ""}`
            : "内置规则引擎 (rule_fallback)";
        $("test-res-intent").textContent = `意图：${formatIntent(res.intent) || "未知"}`;

        const latencyEl = $("test-res-latency");
        if (typeof res.latency_ms === "number") {
          latencyEl.textContent = `耗时 ${res.latency_ms}ms`;
          latencyEl.classList.remove("hidden");
        } else {
          latencyEl.classList.add("hidden");
        }

        const tokensEl = $("test-res-tokens");
        if (typeof res.total_tokens === "number" && res.total_tokens > 0) {
          tokensEl.textContent = `${res.total_tokens} tok`;
          tokensEl.classList.remove("hidden");
        } else {
          tokensEl.classList.add("hidden");
        }

        $("test-res-deliver").classList.toggle("hidden", !res.should_deliver);
        $("test-res-handoff").classList.toggle("hidden", !res.should_handoff);

        const compEl = $("test-res-compliance");
        const hits = Array.isArray(res.sensitive_hits) ? res.sensitive_hits : [];
        if (res.compliance_filtered || hits.length > 0) {
          compEl.textContent = hits.length
            ? `敏感词已过滤 (${hits.join("、")})`
            : "敏感词已过滤";
          compEl.classList.remove("hidden");
        } else {
          compEl.classList.add("hidden");
        }

        $("test-res-reply").textContent = res.reply || "(空回复)";

        const deliveryWrap = $("test-res-delivery-wrap");
        if (res.delivery_text) {
          deliveryWrap.classList.remove("hidden");
          $("test-res-delivery").textContent = res.delivery_text;
        } else {
          deliveryWrap.classList.add("hidden");
        }

        const errBox = $("test-res-error");
        if (res.error) {
          errBox.classList.remove("hidden");
          errBox.textContent = `降级/调用说明：${res.error}`;
        } else {
          errBox.classList.add("hidden");
        }
      } catch (err) {
        showToast(`AI 测试失败：${err.message}`, "error");
      }
    });
  }

  // ===== 后台 API + Key =====
  async function copyText(text, successMsg = "已复制到剪贴板") {
    if (!text) {
      showToast("暂无可复制内容", "error");
      return;
    }
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        ta.remove();
      }
      showToast(successMsg, "success");
    } catch (_err) {
      showToast("复制失败，请手动选中复制", "error");
    }
  }

  function renderServiceKey() {
    const info = state.serviceKey;
    const input = $("service-api-key-input");
    const sourceBadge = $("service-key-source");
    const rotateBtn = $("btn-rotate-service-key");
    if (!input || !sourceBadge) return;

    const apiKey = (info && info.api_key) || "";
    const source = (info && info.source) || "db";

    input.value = apiKey;
    input.type = state.serviceKeyVisible ? "text" : "password";
    $("btn-toggle-service-key").textContent = state.serviceKeyVisible ? "隐藏" : "显示";

    if (source === "env") {
      sourceBadge.textContent = "来源：环境变量 (XIANYU_SERVICE_API_KEY)";
      sourceBadge.className = "badge badge-amber";
      if (rotateBtn) rotateBtn.title = "当前由环境变量覆写，无法通过接口直接轮换";
    } else {
      sourceBadge.textContent = "来源：本地数据库 (db)";
      sourceBadge.className = "badge badge-blue";
      if (rotateBtn) rotateBtn.title = "立即轮换密钥，旧 Key 将失效";
    }

    renderCurlExamples();
  }

  function renderCurlExamples() {
    const origin = window.location.origin || "http://127.0.0.1:8765";
    const rawKey = (state.serviceKey && state.serviceKey.api_key) || "<YOUR_SERVICE_API_KEY>";
    const displayKey = state.serviceKeyVisible ? rawKey : "<YOUR_SERVICE_API_KEY>";
    const sampleAccId = state.accounts[0]?.id ?? 1;
    const sampleProdId = state.products[0]?.id ?? 1;

    const replyCurl = [
      `curl -X POST "${origin}/api/v1/ai/reply" \\`,
      `  -H "Content-Type: application/json" \\`,
      `  -H "X-API-Key: ${displayKey}" \\`,
      `  -d '{`,
      `    "account_id": ${sampleAccId},`,
      `    "buyer_name": "外部买家_小王",`,
      `    "buyer_message": "老板这个最低多少钱能出？",`,
      `    "product_id": ${sampleProdId},`,
      `    "save_to_conversation": true,`,
      `    "skip_delay": true,`,
      `    "provider": "deepseek",`,
      `    "base_url": "https://api.deepseek.com/v1",`,
      `    "api_key": "sk-your-llm-key",`,
      `    "model": "deepseek-chat"`,
      `  }'`,
    ].join("\n");

    const actionCurl = [
      `# 远程动作（action: update_llm_credentials | toggle_account_ai | reply_and_deliver | polish_all | get_status）`,
      `curl -X POST "${origin}/api/v1/ai/action" \\`,
      `  -H "Content-Type: application/json" \\`,
      `  -H "Authorization: Bearer ${displayKey}" \\`,
      `  -d '{`,
      `    "action": "polish_all"`,
      `  }'`,
    ].join("\n");

    const replyEl = $("curl-reply-code");
    const actionEl = $("curl-action-code");
    if (replyEl) replyEl.textContent = replyCurl;
    if (actionEl) actionEl.textContent = actionCurl;
  }

  async function handleRotateServiceKey() {
    const ok = await showConfirm({
      title: "确认轮换 Service API Key",
      message: "确定立即轮换后台调用密钥吗？",
      detail: "轮换后旧 Service API Key 将即刻失效（所有使用旧 Key 的外部脚本或 Webhook 将返回 401）。",
      confirmText: "确认轮换",
      danger: true,
    });
    if (!ok) return;

    await withButtonLoading($("btn-rotate-service-key"), "轮换中...", async () => {
      try {
        const res = await apiRequest("/api/service-key/rotate", { method: "POST" });
        state.serviceKey = res;
        state.serviceKeyVisible = true;
        renderServiceKey();
        showToast("后台调用 Key 已轮换，旧 Key 已失效", "success");
      } catch (err) {
        showToast(`轮换 Key 失败：${err.message}`, "error");
      }
    });
  }

  // ===== 数据备份与恢复 =====
  function resetBackupModal() {
    state.pendingBackupPayload = null;
    $("backup-file-input").value = "";
    $("backup-file-name").textContent = "点击选择 JSON 备份文件，或拖拽至此处";
    $("backup-file-summary").textContent = "支持由本工作台导出的标准 BackupPayload JSON";
    $("btn-backup-import").disabled = true;
  }

  async function handleBackupExport() {
    await withButtonLoading($("btn-backup-export"), "导出中...", async () => {
      try {
        const data = await apiRequest("/api/backup/export");
        triggerJsonDownload(data, `xianyu-hub-backup-${formatTimestampForFile()}.json`);
        showToast("全量配置快照 JSON 已下载", "success");
      } catch (err) {
        showToast(`导出备份失败：${err.message}`, "error");
      }
    });
  }

  function handleBackupFileSelected(file) {
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      try {
        const parsed = JSON.parse(String(reader.result || ""));
        if (!parsed || typeof parsed !== "object") {
          throw new Error("文件内容不是有效的 JSON 对象");
        }
        state.pendingBackupPayload = parsed;
        const accCount = Array.isArray(parsed.accounts) ? parsed.accounts.length : 0;
        const prodCount = Array.isArray(parsed.products) ? parsed.products.length : 0;
        const ordCount = Array.isArray(parsed.orders) ? parsed.orders.length : 0;
        const ver = parsed.version || "未知版本";
        $("backup-file-name").textContent = file.name;
        $("backup-file-summary").textContent = `版本 ${ver} · 含 ${accCount} 店铺、${prodCount} 商品、${ordCount} 订单及规则/话术/AI配置`;
        $("btn-backup-import").disabled = false;
      } catch (err) {
        state.pendingBackupPayload = null;
        $("backup-file-name").textContent = "文件解析失败，请重新选择";
        $("backup-file-summary").textContent = err.message;
        $("btn-backup-import").disabled = true;
        showToast(`无法解析备份文件：${err.message}`, "error");
      }
    };
    reader.readAsText(file, "utf-8");
  }

  async function handleBackupImport() {
    if (!state.pendingBackupPayload) return;
    const accCount = Array.isArray(state.pendingBackupPayload.accounts)
      ? state.pendingBackupPayload.accounts.length
      : 0;
    const prodCount = Array.isArray(state.pendingBackupPayload.products)
      ? state.pendingBackupPayload.products.length
      : 0;

    const ok = await showConfirm({
      title: "确认导入恢复数据快照",
      message: `确定从所选备份恢复 ${accCount} 个店铺、${prodCount} 个商品及关联业务配置吗？`,
      detail: "恢复过程将写入当前本地数据库并更新订单、话术、自动规则、AI 与防封合规配置。",
      confirmText: "确认导入恢复",
      danger: true,
    });
    if (!ok) return;

    await withButtonLoading($("btn-backup-import"), "恢复导入中...", async () => {
      try {
        await apiRequest("/api/backup/import", {
          method: "POST",
          body: state.pendingBackupPayload,
        });
        closeModal("backup-modal");
        resetBackupModal();
        await refreshAll(false);
        showToast("数据快照恢复导入成功", "success");
      } catch (err) {
        showToast(`导入备份失败：${err.message}`, "error");
      }
    });
  }

  // ===== WebSocket 实时推送 =====
  function setWsBadge(status, text) {
    const el = $("ws-status");
    const txt = $("ws-status-text");
    if (!el || !txt) return;
    el.className = `ws-badge ws-${status}`;
    txt.textContent = text;
  }

  function appendRealtimeAuditLog(logRow) {
    if (!logRow || typeof logRow !== "object") return;
    if (logRow.id && state.auditLogs.some((item) => Number(item.id) === Number(logRow.id))) {
      return;
    }
    state.auditLogs.unshift(logRow);
    if (state.auditLogs.length > 200) {
      state.auditLogs.length = 200;
    }
    renderAuditLogs();
  }

  function connectWebSocket() {
    if (state.wsReconnectTimer) {
      clearTimeout(state.wsReconnectTimer);
      state.wsReconnectTimer = null;
    }

    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const url = `${proto}//${window.location.host}/ws`;
    setWsBadge("connecting", "连接中");

    let ws;
    try {
      ws = new WebSocket(url);
    } catch (_err) {
      setWsBadge("disconnected", "连接失败");
      scheduleReconnect();
      return;
    }

    state.ws = ws;

    ws.addEventListener("open", () => {
      state.wsRetryMs = 1500;
      setWsBadge("connected", "实时在线");
    });

    ws.addEventListener("message", (event) => {
      let msg;
      try {
        msg = JSON.parse(event.data);
      } catch (_err) {
        return;
      }
      const ev = msg && msg.event;
      const payload = msg && msg.data;

      if (ev === "connected") {
        return;
      } else if (ev === "audit_log_created") {
        if (payload && typeof payload === "object") {
          appendRealtimeAuditLog(payload);
        } else {
          scheduleRefresh({ audit: true });
        }
      } else if (ev === "message_created") {
        const sender = payload && (payload.sender_type || payload.message?.sender_type);
        const content = (payload && (payload.content || payload.message?.content)) || "收到新消息";
        const convId = payload && (payload.conversation_id || payload.message?.conversation_id);
        if (sender === "buyer") {
          playDingDongSound(false);
          const buyer = (payload && payload.buyer_name) || "闲鱼买家";
          showDesktopNotification(`新消息 · ${buyer}`, content, convId);
        } else if (sender === "ai" && (payload?.bridge_dispatched || payload?.real_sent)) {
          showToast("AI 自动回复已下发至内置小窗发送", "success");
        }
        scheduleRefresh({ conversations: true, messages: true, analytics: true });
      } else if (ev === "message_recalled") {
        scheduleRefresh({ conversations: true, messages: true });
      } else if (ev === "conversation_updated" || ev === "conversations_unread_cleared") {
        if (
          ev === "conversation_updated" &&
          payload &&
          (payload.source === "real_sync" || typeof payload.synced_count === "number")
        ) {
          const cnt = Number(payload.synced_count ?? payload.count ?? 0);
          showToast(`真实聊天同步完成，已同步 ${cnt} 条会话`, "success");
        }
        scheduleRefresh({ conversations: true, messages: true });
      } else if (ev === "order_updated") {
        scheduleRefresh({ orders: true, conversations: true, messages: true, buyer: true, analytics: true });
      } else if (ev === "quick_replies_updated") {
        scheduleRefresh({ quickReplies: true });
      } else if (ev === "auto_reply_rules_updated") {
        scheduleRefresh({ rules: true });
      } else if (ev === "buyer_profile_updated") {
        scheduleRefresh({ conversations: true, buyer: true });
      } else if (ev === "client_settings_updated" || ev === "window_state_updated") {
        scheduleRefresh({ clientSettings: true });
      } else if (ev === "marketing_updated") {
        scheduleRefresh({ marketing: true, products: true });
      } else if (ev === "publish_queue_updated") {
        if (payload) {
          state.publishQueue = payload;
          renderPublishQueue(payload);
        }
      } else if (ev === "product_updated") {
        if (
          payload &&
          (payload.source === "real_sync" || typeof payload.synced_count === "number")
        ) {
          const cnt = Number(payload.synced_count ?? payload.count ?? 0);
          showToast(`真实商品同步完成，已同步 ${cnt} 件商品`, "success");
        }
        scheduleRefresh({ products: true, marketing: true });
      } else if (ev === "demo_cleared" || ev === "data_cleared") {
        scheduleRefresh({ products: true, conversations: true, marketing: true });
      } else if (ev === "erp_updated") {
        scheduleRefresh({ products: true, orders: true, conversations: true });
      } else if (ev === "account_updated") {
        scheduleRefresh({ accounts: true });
      } else if (ev) {
        scheduleRefresh({ accounts: true, conversations: true });
      }

      if (window.ErpModule && typeof window.ErpModule.handleWsEvent === "function") {
        try {
          window.ErpModule.handleWsEvent(msg);
        } catch (_e) {}
      }
    });

    ws.addEventListener("close", () => {
      setWsBadge("disconnected", "重连中");
      scheduleReconnect();
    });

    ws.addEventListener("error", () => {
      setWsBadge("disconnected", "连接异常");
    });
  }

  function scheduleReconnect() {
    if (state.wsReconnectTimer) return;
    const delay = Math.min(state.wsRetryMs, 10000);
    state.wsRetryMs = Math.min(state.wsRetryMs * 1.5, 10000);
    state.wsReconnectTimer = setTimeout(() => {
      state.wsReconnectTimer = null;
      connectWebSocket();
    }, delay);
  }

  // ===== 全量事件绑定 =====
  function bindEvents() {
    // 全局 ESC 与点击外部关闭气泡浮层
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (closeTopOverlayOnEsc()) {
          e.preventDefault();
        }
      }
    });

    document.addEventListener("click", (e) => {
      const emojiPop = $("emoji-picker-popover");
      const emojiBtn = $("btn-tool-emoji");
      if (
        emojiPop &&
        !emojiPop.classList.contains("hidden") &&
        !emojiPop.contains(e.target) &&
        !(emojiBtn && emojiBtn.contains(e.target))
      ) {
        emojiPop.classList.add("hidden");
      }

      const slashPop = $("slash-suggest-popover");
      const input = $("human-reply-input");
      if (
        state.slashOpen &&
        slashPop &&
        !slashPop.contains(e.target) &&
        e.target !== input
      ) {
        closeSlashSuggest();
      }
    });

    // 确认弹窗
    $("btn-confirm-ok").addEventListener("click", () => resolveConfirm(true));
    $("btn-confirm-cancel").addEventListener("click", () => resolveConfirm(false));
    $("btn-confirm-close").addEventListener("click", () => resolveConfirm(false));
    $("confirm-modal").addEventListener("click", (e) => {
      if (e.target === $("confirm-modal")) resolveConfirm(false);
    });

    // 左侧可折叠分组导航与侧栏收起
    document.querySelectorAll(".nav-item[data-tab]").forEach((btn) => {
      btn.addEventListener("click", () => switchTab(btn.dataset.tab));
    });

    document.querySelectorAll("[data-toggle-group]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const group = btn.closest(".nav-group");
        if (!group) return;
        const collapsed = group.classList.toggle("is-collapsed");
        btn.setAttribute("aria-expanded", collapsed ? "false" : "true");
      });
    });

    const toggleRailBtn = $("btn-toggle-sidebar-rail");
    if (toggleRailBtn) {
      toggleRailBtn.addEventListener("click", () => {
        const rail = $("app-rail");
        if (!rail) return;
        const collapsed = rail.classList.toggle("is-collapsed");
        try {
          localStorage.setItem(STORAGE_KEYS.sidebarCollapsed, String(collapsed));
        } catch (_e) {}
      });
    }

    const railMiniChatBtn = $("btn-rail-mini-chat");
    if (railMiniChatBtn) {
      railMiniChatBtn.addEventListener("click", () => {
        openMiniChatWindow(state.chatAccountFilter || null, railMiniChatBtn);
      });
    }

    // 顶栏按钮与迷你聊单浮窗
    const miniToggleSidebarBtn = $("btn-mini-toggle-sidebar");
    if (miniToggleSidebarBtn) {
      miniToggleSidebarBtn.addEventListener("click", () => {
        document.body.classList.toggle("mini-sidebar-open");
      });
    }

    const openMiniChatBtn = $("btn-open-mini-chat");
    if (openMiniChatBtn) {
      openMiniChatBtn.addEventListener("click", () => {
        openMiniChatWindow(state.chatAccountFilter || null, openMiniChatBtn);
      });
    }

    $("topbar-brand-home").addEventListener("click", () => switchTab("chat"));
    $("topbar-unread-pill").addEventListener("click", () => {
      switchTab("chat");
      state.chatStatusFilter = "unread";
      document.querySelectorAll("#chat-status-filters .filter-chip").forEach((el) => {
        el.classList.toggle("active", el.dataset.chatStatus === "unread");
      });
      renderConversations();
    });

    $("btn-toggle-sound").addEventListener("click", async () => {
      const next = !Boolean(state.clientSettings.sound_enabled);
      try {
        await saveClientSettingsPayload(
          { sound_enabled: next },
          next ? "已开启新消息提示音" : "已静音新消息提示音"
        );
        if (next) playDingDongSound(true);
      } catch (err) {
        showToast(`切换提示音失败：${err.message}`, "error");
      }
    });

    $("btn-toggle-pin-window").addEventListener("click", toggleAlwaysOnTop);
    $("btn-theme-toggle").addEventListener("click", toggleTheme);
    $("btn-global-refresh").addEventListener("click", () =>
      withButtonLoading($("btn-global-refresh"), "", () => refreshAll(true))
    );
    $("btn-open-sandbox-top").addEventListener("click", openSandboxDrawer);
    $("btn-open-sandbox-chat").addEventListener("click", openSandboxDrawer);
    $("btn-close-sandbox").addEventListener("click", closeSandboxDrawer);
    $("btn-cancel-sandbox").addEventListener("click", closeSandboxDrawer);
    $("sandbox-drawer-backdrop").addEventListener("click", closeSandboxDrawer);

    // 备份恢复弹窗
    $("btn-open-backup").addEventListener("click", () => {
      resetBackupModal();
      openModal("backup-modal");
    });
    $("btn-backup-export").addEventListener("click", handleBackupExport);
    $("btn-choose-backup-file").addEventListener("click", (e) => {
      e.stopPropagation();
      $("backup-file-input").click();
    });
    $("backup-drop-zone").addEventListener("click", () => $("backup-file-input").click());
    $("backup-file-input").addEventListener("change", (e) => {
      const file = e.target.files && e.target.files[0];
      if (file) handleBackupFileSelected(file);
    });
    $("backup-drop-zone").addEventListener("dragover", (e) => {
      e.preventDefault();
      $("backup-drop-zone").classList.add("drag-over");
    });
    $("backup-drop-zone").addEventListener("dragleave", () => {
      $("backup-drop-zone").classList.remove("drag-over");
    });
    $("backup-drop-zone").addEventListener("drop", (e) => {
      e.preventDefault();
      $("backup-drop-zone").classList.remove("drag-over");
      const file = e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0];
      if (file) handleBackupFileSelected(file);
    });
    $("btn-backup-import").addEventListener("click", handleBackupImport);

    // 通用业务弹窗关闭
    document.querySelectorAll("[data-close-modal]").forEach((btn) => {
      btn.addEventListener("click", () => closeModal(btn.dataset.closeModal));
    });
    document.querySelectorAll(".modal-backdrop:not(#confirm-modal)").forEach((backdrop) => {
      backdrop.addEventListener("click", (e) => {
        if (e.target === backdrop) backdrop.classList.add("hidden");
      });
    });

    // ===== 聚合客服台事件 =====
    $("chat-shop-strip").addEventListener("click", (e) => {
      const pill = e.target.closest("[data-shop-id]");
      if (!pill) return;
      state.chatAccountFilter = pill.dataset.shopId || "";
      if ($("chat-account-filter")) $("chat-account-filter").value = state.chatAccountFilter;
      renderShopStrip();
      renderConversations();
    });

    const shopNativeWinBtn = $("btn-shop-open-native-window");
    if (shopNativeWinBtn) {
      shopNativeWinBtn.addEventListener("click", () => {
        const conv = findConversationById(state.activeConversationId);
        const targetAccId = state.chatAccountFilter || (conv ? conv.account_id : null) || state.accounts[0]?.id;
        openAccountNativeWindow(targetAccId, shopNativeWinBtn);
      });
    }

    const syncChatsBtn = $("btn-sync-real-chats");
    if (syncChatsBtn) {
      syncChatsBtn.addEventListener("click", () => handleSyncRealChats(syncChatsBtn));
    }

    const clearDemoChatsBtn = $("btn-clear-demo-chats");
    if (clearDemoChatsBtn) {
      clearDemoChatsBtn.addEventListener("click", () =>
        handleClearDemoData(clearDemoChatsBtn, state.chatAccountFilter || null)
      );
    }

    const convNativeWinBtn = $("btn-conv-open-native-window");
    if (convNativeWinBtn) {
      convNativeWinBtn.addEventListener("click", () => {
        const conv = findConversationById(state.activeConversationId);
        if (!conv) return;
        openAccountNativeWindow(conv.account_id, convNativeWinBtn);
      });
    }

    $("chat-account-filter").addEventListener("change", (e) => {
      state.chatAccountFilter = e.target.value;
      renderShopStrip();
      renderConversations();
    });

    $("chat-search-input").addEventListener("input", (e) => {
      state.chatSearch = e.target.value;
      renderConversations();
    });

    $("btn-clear-all-unread").addEventListener("click", handleClearAllUnread);

    $("chat-status-filters").addEventListener("click", (e) => {
      const chip = e.target.closest("[data-chat-status]");
      if (!chip) return;
      state.chatStatusFilter = chip.dataset.chatStatus;
      document.querySelectorAll("#chat-status-filters .filter-chip").forEach((el) => {
        el.classList.toggle("active", el === chip);
      });
      renderConversations();
    });

    $("conversation-list").addEventListener("click", (e) => {
      const item = e.target.closest("[data-conv-id]");
      if (item) selectConversation(item.dataset.convId);
    });

    // 会话顶栏操作
    $("btn-conv-pin").addEventListener("click", async () => {
      const conv = findConversationById(state.activeConversationId);
      if (!conv) return;
      const next = !conv.is_pinned;
      try {
        await apiRequest(`/api/conversations/${conv.id}`, {
          method: "PATCH",
          body: { is_pinned: next },
        });
        await loadConversations();
        showToast(next ? "会话已置顶" : "已取消置顶", "success");
      } catch (err) {
        showToast(`更新置顶失败：${err.message}`, "error");
      }
    });

    $("btn-conv-star").addEventListener("click", async () => {
      const conv = findConversationById(state.activeConversationId);
      if (!conv) return;
      const next = !conv.is_starred;
      try {
        await apiRequest(`/api/conversations/${conv.id}`, {
          method: "PATCH",
          body: { is_starred: next },
        });
        await loadConversations();
        showToast(next ? "会话已标星" : "已取消标星", "success");
      } catch (err) {
        showToast(`更新标星失败：${err.message}`, "error");
      }
    });

    $("btn-conv-transfer").addEventListener("click", openTransferModal);
    $("transfer-form").addEventListener("submit", handleTransferSubmit);

    $("btn-conv-blacklist").addEventListener("click", () => toggleBuyerBlacklistForActive(null));
    $("btn-banner-unblacklist").addEventListener("click", () => toggleBuyerBlacklistForActive(false));

    $("btn-conv-mark-read").addEventListener("click", async () => {
      const conv = findConversationById(state.activeConversationId);
      if (!conv) return;
      const markAsRead = Number(conv.unread_count) > 0 || Boolean(conv.needs_reply);
      try {
        await apiRequest(`/api/conversations/${conv.id}`, {
          method: "PATCH",
          body: markAsRead ? { unread_count: 0, needs_reply: false } : { needs_reply: true },
        });
        await Promise.all([loadConversations(), loadStats()]);
        showToast(markAsRead ? "已标记为已读" : "已重新标为待回复", "success");
      } catch (err) {
        showToast(`更新状态失败：${err.message}`, "error");
      }
    });

    $("toggle-conv-ai").addEventListener("change", async (e) => {
      if (!state.activeConversationId) return;
      const checked = e.target.checked;
      try {
        await apiRequest(`/api/conversations/${state.activeConversationId}`, {
          method: "PATCH",
          body: { ai_enabled: checked },
        });
        await loadConversations();
        showToast(checked ? "本会话已开启 AI 托管" : "本会话已切换为人工模式", "success");
      } catch (err) {
        e.target.checked = !checked;
        showToast(`切换会话 AI 状态失败：${err.message}`, "error");
      }
    });

    $("btn-conv-redeliver").addEventListener("click", handleRedeliverConversation);
    $("btn-conv-export").addEventListener("click", handleExportConversation);

    $("btn-conv-resolve").addEventListener("click", () =>
      withButtonLoading($("btn-conv-resolve"), "处理中...", async () => {
        if (!state.activeConversationId) return;
        try {
          await apiRequest(`/api/conversations/${state.activeConversationId}`, {
            method: "PATCH",
            body: { status: "resolved", unread_count: 0, needs_reply: false },
          });
          await Promise.all([loadConversations(), loadStats()]);
          showToast("会话已标记为已处理", "success");
        } catch (err) {
          showToast(`标记已处理失败：${err.message}`, "error");
        }
      })
    );

    // 咨询商品条快捷操作
    $("btn-ctx-send-card").addEventListener("click", () => {
      const conv = findConversationById(state.activeConversationId);
      if (conv && conv.product_id) sendProductCardById(conv.product_id);
    });

    $("btn-ctx-create-order").addEventListener("click", () => {
      const conv = findConversationById(state.activeConversationId);
      if (!conv) return;
      const pending = state.activeBuyerOrders.find((o) => o.status === "pending_payment");
      if (pending) {
        openChangePriceModal(pending);
      } else {
        openOrderModal(null, {
          account_id: conv.account_id,
          buyer_name: conv.buyer_name,
          product_id: conv.product_id,
          product_title: conv.product_title,
          conversation_id: conv.id,
        });
      }
    });

    // 消息流：撤回 + 智能滚底
    $("message-list").addEventListener("click", (e) => {
      const recallBtn = e.target.closest("[data-recall-msg-id]");
      if (recallBtn) {
        handleRecallMessage(recallBtn.dataset.recallMsgId);
      }
    });

    $("message-list").addEventListener("scroll", () => {
      const stream = $("message-list");
      const scrollBtn = $("btn-scroll-bottom");
      if (scrollBtn && isStreamNearBottom(stream)) {
        scrollBtn.classList.add("hidden");
      }
    });

    $("btn-scroll-bottom").addEventListener("click", () => {
      const stream = $("message-list");
      stream.scrollTop = stream.scrollHeight;
      $("btn-scroll-bottom").classList.add("hidden");
    });

    // 聊天工具栏
    $("btn-tool-emoji").addEventListener("click", (e) => {
      e.stopPropagation();
      closeSlashSuggest();
      $("emoji-picker-popover").classList.toggle("hidden");
    });
    $("btn-close-emoji").addEventListener("click", () => {
      $("emoji-picker-popover").classList.add("hidden");
    });
    $("emoji-picker-grid").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-emoji]");
      if (!btn) return;
      insertTextAtCursor($("human-reply-input"), btn.dataset.emoji);
      $("emoji-picker-popover").classList.add("hidden");
    });

    $("btn-tool-image").addEventListener("click", openSendImageModal);
    $("send-img-file").addEventListener("change", (e) => {
      const file = e.target.files && e.target.files[0];
      if (!file) return;
      if (file.size > 1.5 * 1024 * 1024) {
        showToast("图片体积建议不超过 1.5MB，请压缩后重试", "error");
        e.target.value = "";
        return;
      }
      const reader = new FileReader();
      reader.onload = () => {
        const dataUrl = String(reader.result || "");
        $("send-img-url").value = dataUrl;
        updateImageModalPreview(dataUrl);
      };
      reader.readAsDataURL(file);
    });
    $("send-img-url").addEventListener("input", (e) => updateImageModalPreview(e.target.value));
    $("send-image-form").addEventListener("submit", handleSendImageSubmit);

    $("btn-tool-product").addEventListener("click", () => {
      if (!state.activeConversationId) return;
      state.sendProductSearch = "";
      $("send-product-search").value = "";
      renderSendProductModalList();
      openModal("send-product-modal");
    });
    $("send-product-search").addEventListener("input", (e) => {
      state.sendProductSearch = e.target.value;
      renderSendProductModalList();
    });
    $("send-product-list").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-send-prod-id]");
      if (btn) sendProductCardById(btn.dataset.sendProdId);
    });

    $("btn-tool-quick-reply").addEventListener("click", () => {
      switchInspectorTab("quick-replies");
      toggleChatInspector(true);
      const searchEl = $("inspector-qr-search");
      if (searchEl) setTimeout(() => searchEl.focus(), 50);
    });

    $("btn-tool-change-price").addEventListener("click", () => {
      const pending = state.activeBuyerOrders.find((o) => o.status === "pending_payment");
      if (pending) {
        openChangePriceModal(pending);
      } else {
        showToast("该买家暂无待付款订单，可在右侧订单 Tab 点击「+ 建单」", "info");
        switchInspectorTab("orders");
        toggleChatInspector(true);
      }
    });

    $("btn-tool-remind-pay").addEventListener("click", () => {
      const pending = state.activeBuyerOrders.find((o) => o.status === "pending_payment");
      if (pending) {
        handleRemindPayOrder(pending);
      } else {
        showToast("该买家暂无待付款订单可催付", "info");
      }
    });

    // 输入框斜杠联想 + 快捷键发送
    $("chk-pause-ai-on-human").addEventListener("change", (e) => {
      try {
        localStorage.setItem(STORAGE_KEYS.pauseAiOnHuman, String(e.target.checked));
      } catch (_err) {}
    });

    $("human-reply-form").addEventListener("submit", handleHumanReplySubmit);

    $("human-reply-input").addEventListener("input", updateSlashSuggestFromInput);
    $("human-reply-input").addEventListener("keydown", (e) => {
      if (e.isComposing || e.keyCode === 229) return;

      if (state.slashOpen && state.slashMatches.length > 0) {
        if (e.key === "ArrowDown") {
          e.preventDefault();
          state.slashActiveIndex = (state.slashActiveIndex + 1) % state.slashMatches.length;
          renderSlashSuggestList();
          return;
        }
        if (e.key === "ArrowUp") {
          e.preventDefault();
          state.slashActiveIndex =
            (state.slashActiveIndex - 1 + state.slashMatches.length) % state.slashMatches.length;
          renderSlashSuggestList();
          return;
        }
        if (e.key === "Enter" || e.key === "Tab") {
          e.preventDefault();
          applySlashSelection(state.slashMatches[state.slashActiveIndex]);
          return;
        }
      }

      const hotkey = state.clientSettings.send_hotkey || "enter";
      if (hotkey === "ctrl_enter") {
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          $("human-reply-form").requestSubmit();
        }
      } else {
        if (e.key === "Enter" && !e.shiftKey) {
          e.preventDefault();
          $("human-reply-form").requestSubmit();
        }
      }
    });

    $("slash-suggest-list").addEventListener("click", (e) => {
      const item = e.target.closest("[data-slash-idx]");
      if (!item) return;
      const idx = Number(item.dataset.slashIdx);
      if (state.slashMatches[idx]) applySlashSelection(state.slashMatches[idx]);
    });

    // 右侧 3 Tab 业务助手
    $("btn-toggle-inspector").addEventListener("click", () => toggleChatInspector(null));
    $("btn-close-inspector").addEventListener("click", () => toggleChatInspector(false));
    $("inspector-backdrop").addEventListener("click", () => toggleChatInspector(false));

    $("inspector-tabs").addEventListener("click", (e) => {
      const tab = e.target.closest("[data-inspector-tab]");
      if (tab) switchInspectorTab(tab.dataset.inspectorTab);
    });

    $("inspector-order-filter").addEventListener("change", (e) => {
      state.inspectorOrderFilter = e.target.value;
      renderInspectorOrders();
    });

    $("btn-inspector-new-order").addEventListener("click", () => {
      const conv = findConversationById(state.activeConversationId);
      openOrderModal(
        null,
        conv
          ? {
              account_id: conv.account_id,
              buyer_name: conv.buyer_name,
              product_id: conv.product_id,
              product_title: conv.product_title,
              conversation_id: conv.id,
            }
          : {}
      );
    });

    $("btn-inspector-refresh-orders").addEventListener("click", () => {
      const conv = findConversationById(state.activeConversationId);
      if (conv) loadActiveBuyerContext(conv);
    });

    $("inspector-orders-list").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-order-action]");
      if (btn) handleOrderAction(btn.dataset.orderAction, btn.dataset.id);
    });

    $("inspector-qr-search").addEventListener("input", (e) => {
      state.inspectorQrSearch = e.target.value;
      renderInspectorQuickReplies();
    });
    $("inspector-qr-group").addEventListener("change", (e) => {
      state.inspectorQrGroup = e.target.value;
      renderInspectorQuickReplies();
    });
    $("btn-inspector-add-qr").addEventListener("click", () => openQuickReplyModal(null));

    $("quick-reply-list").addEventListener("click", (e) => {
      const directBtn = e.target.closest("[data-qr-direct-send]");
      if (directBtn) {
        e.stopPropagation();
        const qr = findQuickReplyById(directBtn.dataset.qrDirectSend);
        if (!qr) return;
        sendRichMessage({ content: qr.content, msg_type: "text" }, "快捷话术已发送")
          .then((ok) => {
            if (ok) trackQuickReplyUse(qr.id);
          })
          .catch((err) => showToast(`发送话术失败：${err.message}`, "error"));
        return;
      }

      const card = e.target.closest("[data-qr-card-id]");
      if (!card) return;
      const qr = findQuickReplyById(card.dataset.qrCardId);
      if (!qr) return;
      if (!state.activeConversationId) {
        showToast("请先选择一个会话再使用快捷话术", "error");
        return;
      }
      const input = $("human-reply-input");
      input.value = qr.content;
      input.focus();
      trackQuickReplyUse(qr.id);
    });

    $("quick-reply-list").addEventListener("dblclick", (e) => {
      const card = e.target.closest("[data-qr-card-id]");
      if (!card) return;
      const qr = findQuickReplyById(card.dataset.qrCardId);
      if (!qr || !state.activeConversationId) return;
      sendRichMessage({ content: qr.content, msg_type: "text" }, "快捷话术已直接发送")
        .then((ok) => {
          if (ok) trackQuickReplyUse(qr.id);
        })
        .catch((err) => showToast(`发送话术失败：${err.message}`, "error"));
    });

    $("btn-inspector-send-product").addEventListener("click", () => {
      const conv = findConversationById(state.activeConversationId);
      if (conv && conv.product_id) sendProductCardById(conv.product_id);
    });
    $("btn-inspector-redeliver").addEventListener("click", handleRedeliverConversation);

    $("toggle-buyer-blacklist").addEventListener("change", (e) => {
      toggleBuyerBlacklistForActive(e.target.checked);
    });
    $("btn-add-buyer-tag").addEventListener("click", addBuyerTagFromInput);
    $("buyer-tag-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        addBuyerTagFromInput();
      }
    });
    $("buyer-tags-list").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-remove-buyer-tag]");
      if (!btn) return;
      const idx = Number(btn.dataset.removeBuyerTag);
      if (Number.isInteger(idx) && idx >= 0 && idx < state.activeBuyerTags.length) {
        state.activeBuyerTags.splice(idx, 1);
        renderBuyerTagsCloud();
      }
    });
    $("btn-save-buyer-profile").addEventListener("click", saveActiveBuyerProfile);

    // ===== 订单管理中心事件 =====
    $("order-search-input").addEventListener("input", (e) => {
      state.orderSearch = e.target.value;
      renderOrdersPage();
    });
    $("order-account-filter").addEventListener("change", (e) => {
      state.orderAccountFilter = e.target.value;
      renderOrdersPage();
    });
    $("btn-refresh-orders").addEventListener("click", () =>
      withButtonLoading($("btn-refresh-orders"), "刷新中...", async () => {
        await loadOrders();
        showToast("订单列表已刷新", "success");
      })
    );
    $("btn-add-order").addEventListener("click", () => openOrderModal(null));
    $("order-status-tabs").addEventListener("click", (e) => {
      const tab = e.target.closest("[data-order-status]");
      if (!tab) return;
      state.orderStatusFilter = tab.dataset.orderStatus;
      document.querySelectorAll("#order-status-tabs .status-tab").forEach((el) => {
        el.classList.toggle("active", el === tab);
      });
      renderOrdersPage();
    });
    $("orders-table-body").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-order-action]");
      if (btn) handleOrderAction(btn.dataset.orderAction, btn.dataset.id);
    });

    $("ord-account").addEventListener("change", syncProductSelectors);
    $("ord-product").addEventListener("change", (e) => {
      const prod = findProductById(e.target.value);
      if (!prod) return;
      $("ord-title").value = prod.title;
      $("ord-orig-price").value = prod.price;
      $("ord-pay-price").value = prod.price;
    });
    $("order-form").addEventListener("submit", handleOrderFormSubmit);
    $("change-price-form").addEventListener("submit", handleChangePriceSubmit);
    $("ship-mode").addEventListener("change", (e) => {
      $("ship-express-fields").classList.toggle("hidden", e.target.value === "virtual");
    });
    $("ship-order-form").addEventListener("submit", handleShipOrderSubmit);
    $("refund-order-form").addEventListener("submit", handleRefundOrderSubmit);
    $("rate-order-form").addEventListener("submit", handleRateOrderSubmit);

    // ===== 账号矩阵事件 =====
    $("account-search-input").addEventListener("input", (e) => {
      state.accountSearch = e.target.value;
      renderAccounts();
    });
    $("btn-add-account").addEventListener("click", () => openAccountModal(null));
    $("btn-start-all-browsers").addEventListener("click", () =>
      withButtonLoading($("btn-start-all-browsers"), "打开中...", async () => {
        try {
          await apiRequest("/api/accounts/browser/start-all", { method: "POST" });
          showToast("已触发打开全部闲鱼应用内置小窗", "success");
          await Promise.all([loadAccounts(), loadStats()]);
        } catch (err) {
          showToast(`一键打开内置小窗失败：${err.message}`, "error");
        }
      })
    );
    $("btn-stop-all-browsers").addEventListener("click", async () => {
      const ok = await showConfirm({
        title: "确认关闭全部内置小窗",
        message: "确定关闭当前运行中的全部闲鱼应用内置独立小窗吗？",
        detail: "每个账号的独立 WKWebView 持久化沙箱数据会自动保存，下次打开无需重复扫码登录。",
        confirmText: "一键关闭全部小窗",
        danger: true,
      });
      if (!ok) return;

      await withButtonLoading($("btn-stop-all-browsers"), "关闭中...", async () => {
        try {
          await apiRequest("/api/accounts/browser/stop-all", { method: "POST" });
          showToast("已关闭全部闲鱼应用内置小窗", "success");
          await Promise.all([loadAccounts(), loadStats()]);
        } catch (err) {
          showToast(`一键关闭内置小窗失败：${err.message}`, "error");
        }
      });
    });
    $("accounts-grid").addEventListener("click", handleAccountGridClick);
    $("accounts-grid").addEventListener("change", handleAccountGridChange);
    $("account-form").addEventListener("submit", handleAccountSubmit);

    // ===== 商品管理事件 =====
    $("product-search-input").addEventListener("input", (e) => {
      state.productSearch = e.target.value;
      renderProducts();
    });
    $("product-account-filter").addEventListener("change", (e) => {
      state.productAccountFilter = e.target.value;
      renderProducts();
    });
    $("product-status-filter").addEventListener("change", (e) => {
      state.productStatusFilter = e.target.value;
      renderProducts();
    });
    const syncProdsBtn = $("btn-sync-real-products");
    if (syncProdsBtn) {
      syncProdsBtn.addEventListener("click", () => handleSyncRealProducts(syncProdsBtn));
    }
    const clearDemoProdsBtn = $("btn-clear-demo-products");
    if (clearDemoProdsBtn) {
      clearDemoProdsBtn.addEventListener("click", () =>
        handleClearDemoData(clearDemoProdsBtn, state.productAccountFilter || null)
      );
    }
    $("btn-add-product").addEventListener("click", () => openProductModal(null));
    $("prod-price").addEventListener("input", validateProductForm);
    $("prod-min-price").addEventListener("input", validateProductForm);
    $("prod-stock").addEventListener("input", validateProductForm);
    if ($("prod-coin-discount")) {
      $("prod-coin-discount").addEventListener("input", validateProductForm);
    }
    $("product-form").addEventListener("submit", handleProductSubmit);
    $("products-table-body").addEventListener("click", handleProductsTableClick);

    // ===== 营销与擦亮中心事件 =====
    $("mkt-account-filter").addEventListener("change", (e) => {
      state.marketingAccountFilter = e.target.value;
      renderMarketingProductsTable();
      loadPolishLogs().catch(() => {});
    });
    $("btn-refresh-marketing").addEventListener("click", () =>
      withButtonLoading($("btn-refresh-marketing"), "刷新中...", async () => {
        await Promise.all([loadProducts(), loadMarketingAll()]);
        showToast("营销与擦亮数据已刷新", "success");
      })
    );
    $("btn-mkt-polish-batch").addEventListener("click", () => handlePolishBatch(false));
    $("btn-mkt-polish-force").addEventListener("click", () => handlePolishBatch(true));
    $("mkt-config-form").addEventListener("submit", (e) => {
      e.preventDefault();
      saveMarketingConfig($("btn-save-mkt-config"), "定时擦亮配置已保存并生效");
    });
    $("mkt-products-table-body").addEventListener("click", (e) => {
      const polishBtn = e.target.closest("[data-mkt-polish-id]");
      if (polishBtn) {
        handlePolishSingleProduct(polishBtn.dataset.mktPolishId, polishBtn, false);
        return;
      }
      const forceBtn = e.target.closest("[data-mkt-polish-force-id]");
      if (forceBtn) {
        handlePolishSingleProduct(forceBtn.dataset.mktPolishForceId, forceBtn, true);
      }
    });
    $("mkt-products-table-body").addEventListener("change", async (e) => {
      const toggle = e.target.closest("[data-mkt-prod-auto-polish]");
      if (!toggle) return;
      const prodId = toggle.dataset.mktProdAutoPolish;
      const enabled = toggle.checked;
      try {
        await apiRequest(`/api/products/${prodId}`, {
          method: "PATCH",
          body: { auto_polish: enabled },
        });
        await Promise.all([loadProducts(), loadMarketingStats().catch(() => {})]);
        showToast(enabled ? "已开启该商品自动擦亮" : "已关闭该商品自动擦亮", "success");
      } catch (err) {
        toggle.checked = !enabled;
        showToast(`切换自动擦亮失败：${err.message}`, "error");
      }
    });
    $("btn-save-mkt-receipt-tpl").addEventListener("click", () =>
      saveMarketingConfig($("btn-save-mkt-receipt-tpl"), "提醒收货配置与模板已保存")
    );
    $("mkt-remind-receipt-form").addEventListener("submit", handleRemindReceiptSubmit);
    $("btn-save-mkt-flower-tpl").addEventListener("click", () =>
      saveMarketingConfig($("btn-save-mkt-flower-tpl"), "求小红花配置与模板已保存")
    );
    $("mkt-request-flower-form").addEventListener("submit", handleRequestFlowerSubmit);
    $("mkt-bp-mode").addEventListener("change", updateBatchPriceModeHint);
    document.querySelectorAll("[data-bp-preset]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const [mode, val] = String(chip.dataset.bpPreset || "").split(":");
        if (mode && $("mkt-bp-mode")) $("mkt-bp-mode").value = mode;
        if (val !== undefined && $("mkt-bp-value")) $("mkt-bp-value").value = val;
        updateBatchPriceModeHint();
      });
    });
    $("mkt-batch-price-form").addEventListener("submit", handleBatchPriceSubmit);
    $("btn-mkt-refresh-logs").addEventListener("click", () =>
      withButtonLoading($("btn-mkt-refresh-logs"), "刷新中...", async () => {
        await loadPolishLogs();
        showToast("擦亮执行记录已刷新", "success");
      })
    );
    $("btn-mkt-clear-logs").addEventListener("click", handleClearPolishLogs);

    // ===== 自动回复规则事件 =====
    $("rule-search-input").addEventListener("input", (e) => {
      state.ruleSearch = e.target.value;
      renderRulesPage();
    });
    $("rule-account-filter").addEventListener("change", (e) => {
      state.ruleAccountFilter = e.target.value;
      renderRulesPage();
    });
    $("btn-refresh-rules").addEventListener("click", () =>
      withButtonLoading($("btn-refresh-rules"), "刷新中...", async () => {
        await loadAutoReplyRules();
        showToast("自动回复规则已刷新", "success");
      })
    );
    $("btn-add-rule").addEventListener("click", () => openRuleModal(null));
    $("rules-type-tabs").addEventListener("click", (e) => {
      const tab = e.target.closest("[data-rule-type]");
      if (!tab) return;
      state.ruleTypeFilter = tab.dataset.ruleType;
      document.querySelectorAll("#rules-type-tabs .status-tab").forEach((el) => {
        el.classList.toggle("active", el === tab);
      });
      renderRulesPage();
    });
    $("rules-table-body").addEventListener("change", async (e) => {
      const input = e.target.closest("[data-rule-toggle]");
      if (!input) return;
      const id = input.dataset.ruleToggle;
      const enabled = input.checked;
      try {
        await apiRequest(`/api/auto-reply-rules/${id}`, {
          method: "PATCH",
          body: { enabled },
        });
        await loadAutoReplyRules();
        showToast(enabled ? "规则已启用" : "规则已停用", "success");
      } catch (err) {
        input.checked = !enabled;
        showToast(`更新规则状态失败：${err.message}`, "error");
      }
    });
    $("rules-table-body").addEventListener("click", async (e) => {
      const btn = e.target.closest("[data-rule-action]");
      if (!btn) return;
      const id = btn.dataset.id;
      const action = btn.dataset.ruleAction;
      const rule = findRuleById(id);
      if (action === "edit" && rule) {
        openRuleModal(rule);
      } else if (action === "delete") {
        const ok = await showConfirm({
          title: "确认删除自动回复规则",
          message: `确定永久删除规则「${rule ? rule.name : `#${id}`}」吗？`,
          confirmText: "确认删除",
          danger: true,
        });
        if (!ok) return;
        try {
          await apiRequest(`/api/auto-reply-rules/${id}`, { method: "DELETE" });
          await loadAutoReplyRules();
          showToast("自动回复规则已删除", "success");
        } catch (err) {
          showToast(`删除规则失败：${err.message}`, "error");
        }
      }
    });
    $("rule-form").addEventListener("submit", handleRuleSubmit);

    // ===== 快捷话术库事件 =====
    $("qr-search-input").addEventListener("input", (e) => {
      state.qrSearch = e.target.value;
      renderQuickRepliesPage();
    });
    $("btn-add-qr").addEventListener("click", () => openQuickReplyModal(null));
    $("btn-add-qr-group").addEventListener("click", () => openQuickReplyModal(null, "__NEW__"));
    $("btn-export-qr").addEventListener("click", handleExportQuickReplies);
    $("btn-import-qr").addEventListener("click", () => $("qr-import-file").click());
    $("qr-import-file").addEventListener("change", (e) => {
      const file = e.target.files && e.target.files[0];
      if (file) handleImportQuickRepliesFile(file);
    });
    $("qr-groups-list").addEventListener("click", (e) => {
      const item = e.target.closest("[data-qr-group]");
      if (!item) return;
      state.qrGroupFilter = item.dataset.qrGroup;
      renderQuickRepliesPage();
    });
    $("qr-table-body").addEventListener("click", async (e) => {
      const btn = e.target.closest("[data-qr-action]");
      if (!btn) return;
      const id = btn.dataset.id;
      const action = btn.dataset.qrAction;
      const qr = findQuickReplyById(id);
      if (action === "edit" && qr) {
        openQuickReplyModal(qr);
      } else if (action === "delete") {
        const ok = await showConfirm({
          title: "确认删除快捷话术",
          message: `确定删除话术「${qr ? qr.title : `#${id}`}」吗？`,
          confirmText: "确认删除",
          danger: true,
        });
        if (!ok) return;
        try {
          await apiRequest(`/api/quick-replies/${id}`, { method: "DELETE" });
          await loadQuickReplies();
          showToast("快捷话术已删除", "success");
        } catch (err) {
          showToast(`删除话术失败：${err.message}`, "error");
        }
      }
    });
    $("qr-form").addEventListener("submit", handleQuickReplySubmit);

    // ===== 沙箱演练事件 =====
    $("sim-account").addEventListener("change", syncProductSelectors);
    document.querySelectorAll("[data-sim-text]").forEach((btn) => {
      btn.addEventListener("click", () => {
        $("sim-content").value = btn.dataset.simText;
        $("sim-content").focus();
      });
    });
    $("sim-form").addEventListener("submit", handleSimulateSubmit);
    $("btn-sim-create-order").addEventListener("click", handleSimulateCreateOrder);

    // ===== 防封合规事件 =====
    $("btn-reload-compliance").addEventListener("click", () =>
      withButtonLoading($("btn-reload-compliance"), "加载中...", async () => {
        try {
          await loadComplianceConfig();
          showToast("合规规则已重新加载", "success");
        } catch (err) {
          showToast(`加载合规规则失败：${err.message}`, "error");
        }
      })
    );
    $("btn-add-custom-word").addEventListener("click", addCustomWordsFromInput);
    $("comp-custom-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        addCustomWordsFromInput();
      }
    });
    $("comp-custom-list").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-remove-word-idx]");
      if (!btn) return;
      const idx = Number(btn.dataset.removeWordIdx);
      if (Number.isInteger(idx) && idx >= 0 && idx < state.compliance.custom_words.length) {
        state.compliance.custom_words.splice(idx, 1);
        renderCompliance();
      }
    });
    $("btn-clear-custom-words").addEventListener("click", async () => {
      if (!state.compliance.custom_words.length) return;
      const ok = await showConfirm({
        title: "清空自定义敏感词",
        message: `确定清空全部 ${state.compliance.custom_words.length} 个自定义敏感词吗？`,
        detail: "内置闲鱼防封词库不受影响；清空后需点击「保存合规规则」提交生效。",
        confirmText: "确认清空",
        danger: true,
      });
      if (!ok) return;
      state.compliance.custom_words = [];
      renderCompliance();
    });
    $("compliance-form").addEventListener("submit", handleComplianceSubmit);
    document.querySelectorAll("[data-comp-sample]").forEach((btn) => {
      btn.addEventListener("click", () => {
        $("comp-check-text").value = btn.dataset.compSample;
      });
    });
    $("compliance-check-form").addEventListener("submit", handleComplianceCheckSubmit);

    // ===== 审计日志事件 =====
    $("audit-search-input").addEventListener("input", (e) => {
      state.auditSearch = e.target.value;
      renderAuditLogs();
    });
    $("audit-category-filter").addEventListener("change", (e) => {
      state.auditCategoryFilter = e.target.value;
      loadAuditLogs().catch((err) => showToast(`查询审计日志失败：${err.message}`, "error"));
    });
    $("audit-level-filter").addEventListener("change", (e) => {
      state.auditLevelFilter = e.target.value;
      loadAuditLogs().catch((err) => showToast(`查询审计日志失败：${err.message}`, "error"));
    });
    $("btn-refresh-audit").addEventListener("click", () =>
      withButtonLoading($("btn-refresh-audit"), "刷新中...", async () => {
        try {
          await loadAuditLogs();
          showToast("审计日志已刷新", "success");
        } catch (err) {
          showToast(`刷新审计日志失败：${err.message}`, "error");
        }
      })
    );
    $("btn-clear-audit").addEventListener("click", async () => {
      const ok = await showConfirm({
        title: "确认清空运行审计日志",
        message: "确定清空本地数据库中的全部审计日志记录吗？",
        detail: "清空后历史 AI 耗时、敏感词拦截与鉴权审计记录将无法恢复。",
        confirmText: "确认清空",
        danger: true,
      });
      if (!ok) return;

      await withButtonLoading($("btn-clear-audit"), "清空中...", async () => {
        try {
          await apiRequest("/api/audit-logs", { method: "DELETE" });
          state.auditLogs = [];
          state.expandedAuditIds.clear();
          renderAuditLogs();
          showToast("审计日志已清空", "success");
        } catch (err) {
          showToast(`清空审计日志失败：${err.message}`, "error");
        }
      });
    });
    $("audit-table-body").addEventListener("click", (e) => {
      const btn = e.target.closest("[data-audit-toggle]");
      if (!btn) return;
      const id = Number(btn.dataset.auditToggle);
      if (state.expandedAuditIds.has(id)) {
        state.expandedAuditIds.delete(id);
      } else {
        state.expandedAuditIds.add(id);
      }
      renderAuditLogs();
    });

    // ===== 运营统计看板事件 =====
    $("analytics-account-filter").addEventListener("change", (e) => {
      state.analyticsAccountFilter = e.target.value;
      renderAnalyticsPage();
    });
    $("btn-refresh-analytics").addEventListener("click", () =>
      withButtonLoading($("btn-refresh-analytics"), "刷新中...", async () => {
        try {
          await loadAnalytics();
          showToast("运营统计数据已更新", "success");
        } catch (err) {
          showToast(`加载统计看板失败：${err.message}`, "error");
        }
      })
    );

    // ===== 客户端设置 & AI 大模型 & 后台 API 事件 =====
    $("cs-sound-volume").addEventListener("input", (e) => {
      const pct = Number(e.target.value) || 0;
      $("cs-sound-volume-val").textContent = `${pct}%`;
      state.clientSettings.sound_volume = pct / 100;
    });
    $("btn-test-sound").addEventListener("click", () => {
      playDingDongSound(true);
      showToast("已播放清脆“叮咚”消息提示音", "info");
    });
    $("cs-desktop-notify").addEventListener("change", (e) => {
      if (e.target.checked) maybeRequestNotificationPermission();
    });
    $("cs-always-on-top").addEventListener("change", async (e) => {
      const desired = e.target.checked;
      try {
        const res = await apiRequest("/api/window/always-on-top", {
          method: "POST",
          body: { always_on_top: desired },
        });
        state.clientSettings.always_on_top = Boolean(res?.always_on_top ?? desired);
        renderClientSettings();
        showToast(desired ? "已开启原生窗口置顶" : "已取消窗口置顶", "success");
      } catch (err) {
        e.target.checked = !desired;
        showToast(`切换置顶失败：${err.message}`, "error");
      }
    });
    $("client-settings-form").addEventListener("submit", handleClientSettingsSubmit);

    document.querySelectorAll("[data-ai-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const preset = AI_PRESETS[btn.dataset.aiPreset];
        if (!preset) return;
        $("ai-provider").value = preset.provider;
        $("ai-provider-badge").textContent = preset.provider;
        $("ai-base-url").value = preset.base_url;
        $("ai-model").value = preset.model;
        validateAIConfigForm();
        showToast(`已填充 ${btn.textContent.trim()} 预设，记得保存配置`, "info");
      });
    });

    $("btn-toggle-key").addEventListener("click", () => {
      const input = $("ai-api-key");
      const hidden = input.type === "password";
      input.type = hidden ? "text" : "password";
      $("btn-toggle-key").textContent = hidden ? "隐藏" : "显示";
    });

    ["ai-base-url", "ai-min-delay", "ai-max-delay", "ai-timeout-secs"].forEach((id) => {
      $(id).addEventListener("input", validateAIConfigForm);
    });
    $("ai-config-form").addEventListener("submit", handleAIConfigSubmit);

    document.querySelectorAll("[data-ai-test-text]").forEach((btn) => {
      btn.addEventListener("click", () => {
        $("ai-test-message").value = btn.dataset.aiTestText;
      });
    });
    $("ai-test-form").addEventListener("submit", handleAITestSubmit);

    $("btn-toggle-service-key").addEventListener("click", () => {
      state.serviceKeyVisible = !state.serviceKeyVisible;
      renderServiceKey();
    });
    $("btn-copy-service-key").addEventListener("click", () => {
      const key = (state.serviceKey && state.serviceKey.api_key) || "";
      copyText(key, "Service API Key 已复制");
    });
    $("btn-rotate-service-key").addEventListener("click", handleRotateServiceKey);

    document.querySelectorAll("[data-copy-target]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const el = $(btn.dataset.copyTarget);
        if (!el) return;
        const rawKey = (state.serviceKey && state.serviceKey.api_key) || "<YOUR_SERVICE_API_KEY>";
        const text = el.textContent.replaceAll("<YOUR_SERVICE_API_KEY>", rawKey);
        copyText(text, "curl 示例命令已复制（含当前 Key）");
      });
    });
  }

  // ===== 定时 / 随机间隔自动上架队列 =====
  let publishQueuePollTimer = null;

  function renderPublishQueue(q) {
    const summaryEl = $("pubq-summary");
    const listEl = $("pubq-items-list");
    if (!summaryEl || !listEl || !q) return;

    const minInput = $("pubq-min-sec");
    const maxInput = $("pubq-max-sec");
    const autoSub = $("pubq-auto-submit");
    if (q.config) {
      if (minInput && document.activeElement !== minInput) minInput.value = q.config.interval_min_sec;
      if (maxInput && document.activeElement !== maxInput) maxInput.value = q.config.interval_max_sec;
      if (autoSub && document.activeElement !== autoSub) autoSub.checked = Boolean(q.config.auto_submit);
    }

    const total = Array.isArray(q.items) ? q.items.length : 0;
    const statusLabel = q.running
      ? q.paused
        ? "已暂停"
        : q.next_wait_secs !== null && q.next_wait_secs !== undefined
        ? `运行中 · 距下一条发送还剩 ${q.next_wait_secs} 秒`
        : "运行中 · 正在处理当前条"
      : total > 0
      ? "队列已完成 / 已停止"
      : "未启动队列 · 支持自定义防风控最小/最大间隔秒数";
    summaryEl.textContent = `${statusLabel}（共 ${total} 条｜已发 ${q.published_count || 0}｜待人工确认 ${q.needs_manual_count || 0}｜排队 ${q.queued_count || 0}｜失败 ${q.failed_count || 0}）`;

    const pauseBtn = $("btn-pubq-pause");
    if (pauseBtn) pauseBtn.textContent = q.paused ? "继续队列" : "暂停";

    if (!total) {
      listEl.innerHTML = "";
      return;
    }

    const badgeMap = {
      queued: ["排队中", "badge-muted"],
      publishing: ["发送中", "badge-warning"],
      published: ["已发布", "badge-success"],
      needs_manual: ["待小窗确认", "badge-warning"],
      failed: ["失败", "badge-danger"],
      cancelled: ["已取消", "badge-muted"],
    };

    listEl.innerHTML = q.items
      .map((it, idx) => {
        const [label, cls] = badgeMap[it.status] || [it.status, "badge-muted"];
        return `<div style="display:flex;align-items:center;justify-content:space-between;gap:10px;padding:6px 10px;border:1px solid var(--border-color);border-radius:8px;font-size:12px;">
          <div style="min-width:0;flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
            <strong>#${idx + 1}</strong> ${escapeHtml(it.title)} <span class="text-muted">¥${Number(it.price || 0).toFixed(2)}</span>
            <div class="text-muted" style="font-size:11px;margin-top:2px;">${escapeHtml(it.message || "")}</div>
          </div>
          <span class="badge ${cls}">${label}</span>
        </div>`;
      })
      .join("");
  }

  async function loadPublishQueue() {
    try {
      const q = await apiRequest("/api/publish-queue");
      state.publishQueue = q;
      renderPublishQueue(q);
    } catch (_e) {}
  }

  function bindPublishQueueEvents() {
    const startBtn = $("btn-pubq-start");
    if (!startBtn) return;
    startBtn.addEventListener("click", async () => {
      const accountId = Number($("product-account-filter")?.value || state.accounts?.[0]?.id || 1);
      const minSec = Number($("pubq-min-sec")?.value || 180);
      const maxSec = Number($("pubq-max-sec")?.value || 360);
      const autoSubmit = Boolean($("pubq-auto-submit")?.checked);
      try {
        const q = await apiRequest("/api/publish-queue/start", {
          method: "POST",
          body: {
            account_id: accountId,
            interval_min_sec: minSec,
            interval_max_sec: maxSec,
            auto_submit: autoSubmit,
            start_immediately: true,
          },
        });
        state.publishQueue = q;
        renderPublishQueue(q);
        showToast(`已启动间隔上架队列，共 ${q.items.length} 件商品，马上发送第 1 条`, "success");
      } catch (err) {
        showToast(`启动间隔上架失败：${err.message}`, "error");
      }
    });

    $("btn-pubq-pause")?.addEventListener("click", async () => {
      const paused = Boolean(state.publishQueue?.paused);
      try {
        const q = await apiRequest(paused ? "/api/publish-queue/resume" : "/api/publish-queue/pause", {
          method: "POST",
        });
        state.publishQueue = q;
        renderPublishQueue(q);
        showToast(paused ? "队列已恢复继续间隔发送" : "队列已暂停", "info");
      } catch (err) {
        showToast(`操作失败：${err.message}`, "error");
      }
    });

    $("btn-pubq-trigger")?.addEventListener("click", async () => {
      try {
        const q = await apiRequest("/api/publish-queue/trigger-now", { method: "POST" });
        state.publishQueue = q;
        renderPublishQueue(q);
        showToast("已跳过倒计时，立即发送下一条待上架商品", "success");
      } catch (err) {
        showToast(`立即发送失败：${err.message}`, "error");
      }
    });

    $("btn-pubq-cancel")?.addEventListener("click", async () => {
      try {
        const q = await apiRequest("/api/publish-queue/cancel", { method: "POST" });
        state.publishQueue = q;
        renderPublishQueue(q);
        showToast("已停止间隔上架队列", "info");
      } catch (err) {
        showToast(`停止失败：${err.message}`, "error");
      }
    });

    if (!publishQueuePollTimer) {
      publishQueuePollTimer = setInterval(() => {
        if (state.publishQueue && state.publishQueue.running && !state.publishQueue.paused) {
          loadPublishQueue();
        }
      }, 2000);
    }
  }

  // ===== 暴露公共能力给独立扩展模块 (web/erp.js) =====
  window.showToast = showToast;
  window.showConfirm = showConfirm;
  window.refreshAllData = refreshAll;
  window.apiRequest = apiRequest;
  window.switchAppTab = switchTab;

  // ===== 启动初始化 =====
  async function init() {
    initPreferences();
    bindEvents();
    bindPublishQueueEvents();
    updateBatchPriceModeHint();
    await refreshAll(false);
    await loadPublishQueue();
    connectWebSocket();
  }

  document.addEventListener("DOMContentLoaded", init);
})();
