(() => {
  "use strict";

  const REFUND_STATUS_META = {
    pending: { label: "待处理", badge: "badge-amber" },
    return_requested: { label: "待买家退货", badge: "badge-blue" },
    agreed: { label: "已同意", badge: "badge-green" },
    rejected: { label: "已拒绝", badge: "badge-red" },
    closed: { label: "已关闭", badge: "badge-gray" },
  };

  const REFUND_TYPE_LABELS = {
    refund_only: "仅退款",
    return_refund: "退货退款",
  };

  const WORRY_FREE_STRATEGY_LABELS = {
    fixed: "固定售价",
    follow_market: "跟随市价",
    step_down: "阶梯降价",
    margin_guard: "保底毛利",
  };

  const FLASH_STATUS_META = {
    scheduled: { label: "待开始", badge: "badge-blue" },
    active: { label: "进行中", badge: "badge-green" },
    paused: { label: "已暂停", badge: "badge-amber" },
    ended: { label: "已结束", badge: "badge-gray" },
  };

  const CARD_STATUS_META = {
    available: { label: "可用", badge: "badge-green" },
    used: { label: "已发放", badge: "badge-blue" },
    trashed: { label: "回收站", badge: "badge-red" },
  };

  const OPEN_SCOPES = [
    { key: "orders:read", label: "订单读取" },
    { key: "orders:write", label: "订单与售后写入" },
    { key: "products:read", label: "商品读取" },
    { key: "products:write", label: "商品/搬家/铺货写入" },
    { key: "cards:read", label: "卡密库存读取" },
    { key: "cards:write", label: "卡密导入与管理" },
    { key: "cards:dispatch", label: "卡密原子发卡" },
    { key: "reports:read", label: "财务报表读取" },
    { key: "ai:invoke", label: "AI 客服调用" },
  ];

  const TEMPLATE_VARS = [
    { token: "{buyer_name}", label: "买家昵称" },
    { token: "{product_title}", label: "商品标题" },
    { token: "{order_no}", label: "订单号" },
    { token: "{card_code}", label: "激活码内容" },
  ];

  const erpState = {
    currentView: "refunds",
    cardsSubTab: "cards-types",
    openSubTab: "open-apps",
    renderSeq: 0,
    wsDebounceTimer: null,

    accounts: [],
    products: [],
    orders: [],

    // 1. 售后
    refunds: [],
    refundFilterTab: "all",
    refundAccountId: "",
    refundKeyword: "",

    // 2. 搬家
    migrateSourceAccountId: "",
    migrateSelectedProductIds: new Set(),
    migrateTargetAccountIds: new Set(),
    migratePrefix: "",
    migrateSuffix: "",
    migratePriceMode: "keep",
    migratePriceValue: 0,
    migrateLogs: [],

    // 3. 限购
    purchaseLimits: [],
    limitAccountFilter: "",
    limitEnabledFilter: "",

    // 4. 财务报表
    reportAccountId: "",
    reportDays: 30,
    financeReport: null,

    // 5. 黑名单
    blacklistedBuyers: [],
    blacklistAccountId: "",
    blacklistKeyword: "",

    // 6. 无忧卖
    worryFreeRules: [],
    worryFreeAccountFilter: "",

    // 7. 限时售
    flashSales: [],
    flashAccountFilter: "",
    flashStatusFilter: "",

    // 8. 激活码仓库
    cardTypes: [],
    cardCodes: [],
    cardBundles: [],
    cardTemplates: [],
    cardLogs: [],
    cardRecycleCodes: [],
    cardCodeFilterTypeId: "",
    cardCodeFilterStatus: "available",
    cardCodeKeyword: "",
    cardLogFilterTypeId: "",
    cardLogKeyword: "",
    cardImportTypeId: "",
    cardDispatchMode: "type",
    cardLastDispatch: null,
    editingTemplateId: null,

    // 9 & 10. 闲鱼分销
    distSources: [],
    distSourceCategory: "",
    distSourceKeyword: "",
    distSupplies: [],
    distSupplyAccountFilter: "",

    // 11. 开放平台
    openApps: [],
    openDocs: null,
    openLogs: [],
    openLogLevel: "",
    openLogKeyword: "",
    openLogExpandedIds: new Set(),
    openWebhook: null,
    openWebhookTestResult: null,
    openIpWhitelist: null,
  };

  // ==================== 基础通用工具 ====================

  function rootEl() {
    return document.getElementById("erp-root");
  }

  function esc(val) {
    if (val === null || val === undefined) return "";
    return String(val)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function money(n) {
    const v = Number(n);
    return Number.isFinite(v) ? v.toFixed(2) : "0.00";
  }

  function fmtPct(v) {
    const n = Number(v);
    if (!Number.isFinite(n)) return "0.0%";
    const pct = n > 0 && n <= 1 ? n * 100 : n;
    return `${pct.toFixed(1)}%`;
  }

  function fmtTime(iso) {
    if (!iso) return "-";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return String(iso).slice(0, 19).replace("T", " ");
    const p = (x) => String(x).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
  }

  function toast(msg, type = "info") {
    if (typeof window.showToast === "function") {
      window.showToast(msg, type);
      return;
    }
    let box = document.getElementById("toast-container");
    if (!box) {
      box = document.createElement("div");
      box.id = "toast-container";
      box.className = "toast-container";
      document.body.appendChild(box);
    }
    const el = document.createElement("div");
    el.className = `toast ${type === "success" ? "toast-success" : type === "error" ? "toast-error" : ""}`;
    el.textContent = msg;
    box.appendChild(el);
    setTimeout(() => {
      el.remove();
    }, 3200);
  }

  async function copyText(text, successMsg = "已复制到剪贴板") {
    const str = String(text || "");
    if (!str) {
      toast("没有可复制的内容", "error");
      return;
    }
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(str);
      } else {
        const ta = document.createElement("textarea");
        ta.value = str;
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        document.execCommand("copy");
        ta.remove();
      }
      toast(successMsg, "success");
    } catch (_err) {
      toast("复制失败，请手动选中复制", "error");
    }
  }

  async function api(path, options = {}) {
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
      } catch (_e) {
        data = { raw: text };
      }
    }
    if (!res.ok) {
      const detail = (data && (data.error || data.detail || data.message)) || `请求失败 (${res.status})`;
      throw new Error(typeof detail === "string" ? detail : JSON.stringify(detail));
    }
    return data;
  }

  function qs(params) {
    const usp = new URLSearchParams();
    Object.entries(params || {}).forEach(([k, v]) => {
      if (v !== undefined && v !== null && String(v).trim() !== "") {
        usp.set(k, String(v).trim());
      }
    });
    const s = usp.toString();
    return s ? `?${s}` : "";
  }

  function notifyHostRefresh() {
    if (typeof window.refreshAllData === "function") {
      try {
        window.refreshAllData();
      } catch (_e) {}
    }
  }

  function accountNameById(id) {
    const found = erpState.accounts.find((a) => Number(a.id) === Number(id));
    return found ? found.name : id ? `店铺 #${id}` : "全部店铺";
  }

  function accountOptionsHtml(selectedId = "", includeAllLabel = "全部店铺") {
    const list = [];
    if (includeAllLabel !== null) {
      list.push(`<option value="">${esc(includeAllLabel)}</option>`);
    }
    erpState.accounts.forEach((a) => {
      const sel = String(a.id) === String(selectedId) ? "selected" : "";
      list.push(`<option value="${a.id}" ${sel}>${esc(a.name)}</option>`);
    });
    return list.join("");
  }

  function productOptionsHtml(selectedId = "", accountId = "", includeAllLabel = "全部商品（不限单品）") {
    const list = [];
    if (includeAllLabel !== null) {
      list.push(`<option value="">${esc(includeAllLabel)}</option>`);
    }
    erpState.products
      .filter((p) => !accountId || Number(p.account_id) === Number(accountId))
      .forEach((p) => {
        const sel = String(p.id) === String(selectedId) ? "selected" : "";
        list.push(
          `<option value="${p.id}" ${sel}>[${esc(accountNameById(p.account_id))}] ${esc(p.title)} (¥${money(p.price)})</option>`
        );
      });
    return list.join("");
  }

  // ==================== 自定义 Modal & Confirm（零原生弹窗） ====================

  function closeErpModal() {
    const existing = document.getElementById("erp-dynamic-modal");
    if (existing) existing.remove();
  }

  function openErpModal({ title, bodyHtml, footerHtml = "", size = "", onMount = null }) {
    closeErpModal();
    const wrap = document.createElement("div");
    wrap.id = "erp-dynamic-modal";
    wrap.className = "erp-modal-backdrop";
    const sizeCls = size === "lg" ? "erp-modal-lg" : size === "sm" ? "erp-modal-sm" : "";
    wrap.innerHTML = `
      <div class="erp-modal-card ${sizeCls}" role="dialog" aria-modal="true">
        <div class="erp-modal-head">
          <h3>${esc(title)}</h3>
          <button type="button" class="modal-close" data-erp-modal-close aria-label="关闭">&times;</button>
        </div>
        <div class="erp-modal-body">${bodyHtml}</div>
        ${footerHtml ? `<div class="erp-modal-foot">${footerHtml}</div>` : ""}
      </div>
    `;
    wrap.addEventListener("click", (e) => {
      if (e.target === wrap || e.target.closest("[data-erp-modal-close]")) {
        closeErpModal();
      }
    });
    document.body.appendChild(wrap);
    if (typeof onMount === "function") {
      onMount(wrap, closeErpModal);
    }
    return wrap;
  }

  async function confirmDialog({ title, message, detail = "", confirmText = "确认", danger = false }) {
    if (typeof window.showConfirm === "function") {
      return Boolean(await window.showConfirm({ title, message, detail, confirmText, danger }));
    }
    return new Promise((resolve) => {
      let settled = false;
      const done = (val) => {
        if (settled) return;
        settled = true;
        closeErpModal();
        resolve(val);
      };
      const wrap = openErpModal({
        title: title || "确认操作",
        size: "sm",
        bodyHtml: `
          <p class="confirm-message">${esc(message || "确定执行该操作吗？")}</p>
          ${detail ? `<div class="confirm-detail ${danger ? "" : "info-detail"}">${esc(detail)}</div>` : ""}
        `,
        footerHtml: `
          <button type="button" class="btn btn-ghost btn-sm" data-confirm-no>取消</button>
          <button type="button" class="btn ${danger ? "btn-danger" : "btn-primary"} btn-sm" data-confirm-yes>${esc(confirmText)}</button>
        `,
      });
      wrap.querySelector("[data-confirm-no]")?.addEventListener("click", () => done(false));
      wrap.querySelector("[data-confirm-yes]")?.addEventListener("click", () => done(true));
      wrap.querySelector("[data-erp-modal-close]")?.addEventListener("click", () => done(false));
      wrap.addEventListener("click", (e) => {
        if (e.target === wrap) done(false);
      });
    });
  }

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      closeErpModal();
    }
  });

  // ==================== 基础主数据加载 ====================

  async function ensureCoreData(force = false) {
    if (!force && erpState.accounts.length > 0 && erpState.products.length > 0) return;
    const [accounts, products] = await Promise.all([
      api("/api/accounts").catch(() => []),
      api("/api/products").catch(() => []),
    ]);
    erpState.accounts = Array.isArray(accounts) ? accounts : [];
    erpState.products = Array.isArray(products) ? products : [];
  }

  // ==================== 1. 销售管理 · 售后中心 (refunds) ====================

  async function renderRefundsView() {
    await ensureCoreData();
    const params = {};
    if (erpState.refundAccountId) params.account_id = erpState.refundAccountId;
    if (erpState.refundKeyword) params.keyword = erpState.refundKeyword;
    if (["pending", "return_requested", "agreed", "rejected", "closed"].includes(erpState.refundFilterTab)) {
      params.status = erpState.refundFilterTab;
    } else if (["refund_only", "return_refund"].includes(erpState.refundFilterTab)) {
      params.refund_type = erpState.refundFilterTab;
    }

    const [allRefunds, filtered] = await Promise.all([
      api("/api/erp/refunds"),
      Object.keys(params).length ? api(`/api/erp/refunds${qs(params)}`) : Promise.resolve(null),
    ]);
    const fullList = Array.isArray(allRefunds) ? allRefunds : [];
    erpState.refunds = filtered !== null ? (Array.isArray(filtered) ? filtered : []) : fullList;

    const cnt = {
      all: fullList.length,
      pending: fullList.filter((r) => r.status === "pending").length,
      return_requested: fullList.filter((r) => r.status === "return_requested").length,
      refund_only: fullList.filter((r) => r.refund_type === "refund_only").length,
      return_refund: fullList.filter((r) => r.refund_type === "return_refund").length,
      agreed: fullList.filter((r) => r.status === "agreed").length,
      rejected: fullList.filter((r) => r.status === "rejected").length,
    };
    const pendingAmt = fullList
      .filter((r) => r.status === "pending" || r.status === "return_requested")
      .reduce((s, r) => s + Number(r.refund_amount || 0), 0);
    const agreedAmt = fullList
      .filter((r) => r.status === "agreed")
      .reduce((s, r) => s + Number(r.refund_amount || 0), 0);

    const tabs = [
      { key: "all", label: "全部售后", num: cnt.all },
      { key: "pending", label: "待处理", num: cnt.pending },
      { key: "return_requested", label: "待退货", num: cnt.return_requested },
      { key: "refund_only", label: "仅退款", num: cnt.refund_only },
      { key: "return_refund", label: "退货退款", num: cnt.return_refund },
      { key: "agreed", label: "已同意", num: cnt.agreed },
      { key: "rejected", label: "已拒绝", num: cnt.rejected },
    ];

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>售后中心</h2>
            <p>集中处理全部闲鱼店铺的仅退款、退货退款工单，支持填写退货地址并联动更新订单状态</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-accent btn-sm" id="erp-btn-new-refund">+ 新建售后单</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-refunds">刷新</button>
          </div>
        </div>

        <div class="erp-kpi-grid">
          <div class="erp-kpi-card kpi-amber">
            <span class="erp-kpi-label">待处理售后</span>
            <strong class="erp-kpi-val">${cnt.pending + cnt.return_requested}</strong>
            <span class="erp-kpi-sub">待审核 ${cnt.pending} · 待退货 ${cnt.return_requested}</span>
          </div>
          <div class="erp-kpi-card kpi-red">
            <span class="erp-kpi-label">待处理金额</span>
            <strong class="erp-kpi-val">¥${money(pendingAmt)}</strong>
            <span class="erp-kpi-sub">需尽快核实避免平台介入</span>
          </div>
          <div class="erp-kpi-card kpi-green">
            <span class="erp-kpi-label">已同意退款</span>
            <strong class="erp-kpi-val">¥${money(agreedAmt)}</strong>
            <span class="erp-kpi-sub">共 ${cnt.agreed} 笔完成退款</span>
          </div>
          <div class="erp-kpi-card kpi-blue">
            <span class="erp-kpi-label">累计工单数</span>
            <strong class="erp-kpi-val">${cnt.all}</strong>
            <span class="erp-kpi-sub">仅退款 ${cnt.refund_only} · 退货退款 ${cnt.return_refund}</span>
          </div>
        </div>

        <div class="status-tab-bar" id="erp-refund-tabs">
          ${tabs
            .map(
              (t) => `
            <button type="button" class="status-tab ${erpState.refundFilterTab === t.key ? "active" : ""}" data-refund-tab="${t.key}">
              <span>${esc(t.label)}</span>
              <span class="tab-num">${t.num}</span>
            </button>`
            )
            .join("")}
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-refund-account" class="form-select form-select-sm">${accountOptionsHtml(erpState.refundAccountId, "全部店铺")}</select>
            <input id="erp-refund-keyword" class="form-input form-input-sm" type="search" placeholder="搜索售后单号 / 订单号 / 买家 / 商品..." value="${esc(erpState.refundKeyword)}" />
            <button type="button" class="btn btn-primary btn-sm" id="erp-refund-search-btn">筛选</button>
          </div>
          <span class="muted small">当前展示 ${erpState.refunds.length} 条工单</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>售后单号 / 订单号</th>
                <th>店铺与买家</th>
                <th>商品与申请原因</th>
                <th>类型 / 金额</th>
                <th>状态</th>
                <th>退货地址 / 卖家备注</th>
                <th class="col-actions-wide">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.refunds.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">暂无符合条件的售后工单</td></tr>`
                  : erpState.refunds
                      .map((r) => {
                        const st = REFUND_STATUS_META[r.status] || { label: r.status, badge: "badge-gray" };
                        const typeLabel = REFUND_TYPE_LABELS[r.refund_type] || r.refund_type;
                        const canAct = r.status === "pending" || r.status === "return_requested";
                        return `
                        <tr>
                          <td>
                            <div class="erp-mono"><strong>${esc(r.refund_no)}</strong></div>
                            <div class="muted small erp-mono">${esc(r.order_no || "未关联订单")}</div>
                            <div class="muted small">${fmtTime(r.created_at)}</div>
                          </td>
                          <td>
                            <div><span class="badge badge-gray">${esc(r.account_name || accountNameById(r.account_id))}</span></div>
                            <div style="margin-top:4px;font-weight:600;">${esc(r.buyer_name)}</div>
                          </td>
                          <td>
                            <div class="prod-title-cell">${esc(r.product_title)}</div>
                            <div class="muted small">原因：${esc(r.reason)}</div>
                          </td>
                          <td class="erp-num">
                            <div><span class="badge ${r.refund_type === "return_refund" ? "badge-purple" : "badge-amber"}">${esc(typeLabel)}</span></div>
                            <div class="erp-text-danger" style="margin-top:4px;">¥${money(r.refund_amount)}</div>
                          </td>
                          <td><span class="badge ${st.badge}">${esc(st.label)}</span></td>
                          <td>
                            ${r.return_address ? `<div class="small"><strong>退货地址：</strong>${esc(r.return_address)}</div>` : ""}
                            ${r.seller_note ? `<div class="muted small">备注：${esc(r.seller_note)}</div>` : (!r.return_address ? `<span class="muted small">-</span>` : "")}
                          </td>
                          <td>
                            <div class="table-actions">
                              ${
                                canAct
                                  ? `
                                <button type="button" class="btn btn-success btn-xs" data-refund-action="agree" data-id="${r.id}">同意退款</button>
                                <button type="button" class="btn btn-outline-danger btn-xs" data-refund-action="reject" data-id="${r.id}">拒绝</button>
                                ${
                                  r.refund_type === "return_refund"
                                    ? `<button type="button" class="btn btn-outline btn-xs" data-refund-action="set_return_address" data-id="${r.id}">退货地址</button>`
                                    : ""
                                }
                                <button type="button" class="btn btn-ghost btn-xs" data-refund-action="close" data-id="${r.id}">关闭</button>`
                                  : `<span class="muted small">已完结</span>`
                              }
                            </div>
                          </td>
                        </tr>`;
                      })
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelectorAll("[data-refund-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        erpState.refundFilterTab = btn.dataset.refundTab;
        renderRefundsView();
      });
    });
    root.querySelector("#erp-refund-account")?.addEventListener("change", (e) => {
      erpState.refundAccountId = e.target.value;
      renderRefundsView();
    });
    const runSearch = () => {
      erpState.refundKeyword = (root.querySelector("#erp-refund-keyword")?.value || "").trim();
      renderRefundsView();
    };
    root.querySelector("#erp-refund-search-btn")?.addEventListener("click", runSearch);
    root.querySelector("#erp-refund-keyword")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") runSearch();
    });
    root.querySelector("#erp-btn-refresh-refunds")?.addEventListener("click", () => renderRefundsView());
    root.querySelector("#erp-btn-new-refund")?.addEventListener("click", openCreateRefundModal);

    root.querySelectorAll("[data-refund-action]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.id);
        const action = btn.dataset.refundAction;
        const item = erpState.refunds.find((x) => Number(x.id) === id);
        if (!item) return;
        openRefundActionModal(item, action);
      });
    });
  }

  async function openCreateRefundModal() {
    await ensureCoreData();
    const orders = await api("/api/orders").catch(() => []);
    erpState.orders = Array.isArray(orders) ? orders : [];

    const orderOpts = [
      `<option value="">手动录入（不关联已有订单）</option>`,
      ...erpState.orders.map(
        (o) =>
          `<option value="${o.id}">${esc(o.order_no)} · ${esc(o.buyer_name)} · ${esc(o.product_title)} (¥${money(o.final_price)})</option>`
      ),
    ].join("");

    openErpModal({
      title: "新建售后工单",
      bodyHtml: `
        <form id="erp-create-refund-form" class="form-stack">
          <div class="form-group">
            <label>快捷关联已有订单（自动回填店铺、买家与金额）</label>
            <select id="rf-order-id" class="form-select">${orderOpts}</select>
          </div>
          <div class="form-grid">
            <div class="form-group">
              <label>所属店铺 *</label>
              <select id="rf-account-id" class="form-select">${accountOptionsHtml(erpState.accounts[0]?.id || "", null)}</select>
            </div>
            <div class="form-group">
              <label>售后类型 *</label>
              <select id="rf-type" class="form-select">
                <option value="refund_only">仅退款</option>
                <option value="return_refund">退货退款</option>
              </select>
            </div>
            <div class="form-group">
              <label>买家昵称 *</label>
              <input id="rf-buyer" class="form-input" placeholder="如：数码控阿杰" required />
            </div>
            <div class="form-group">
              <label>退款金额 (¥) *</label>
              <input id="rf-amount" class="form-input" type="number" step="0.01" min="0" value="0.00" required />
            </div>
            <div class="form-group full-width">
              <label>商品标题 *</label>
              <input id="rf-product" class="form-input" placeholder="售后涉及商品标题" required />
            </div>
            <div class="form-group full-width">
              <label>订单号（可选）</label>
              <input id="rf-order-no" class="form-input" placeholder="如：XY202612250001" />
            </div>
            <div class="form-group full-width">
              <label>退款原因 *</label>
              <textarea id="rf-reason" class="form-textarea" rows="2" placeholder="如：买家反馈拍错版本 / 商品描述不符" required></textarea>
            </div>
            <div class="form-group full-width">
              <label>退货收件地址（退货退款可填）</label>
              <input id="rf-address" class="form-input" placeholder="省市区详细地址、收件人及电话" />
            </div>
            <div class="form-group full-width">
              <label>卖家内部备注</label>
              <input id="rf-note" class="form-input" placeholder="内部跟进记录" />
            </div>
          </div>
        </form>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="erp-submit-refund-btn">创建售后单</button>
      `,
      onMount: (modal, close) => {
        const orderSel = modal.querySelector("#rf-order-id");
        orderSel?.addEventListener("change", () => {
          const ord = erpState.orders.find((o) => String(o.id) === String(orderSel.value));
          if (!ord) return;
          modal.querySelector("#rf-account-id").value = String(ord.account_id);
          modal.querySelector("#rf-buyer").value = ord.buyer_name || "";
          modal.querySelector("#rf-product").value = ord.product_title || "";
          modal.querySelector("#rf-order-no").value = ord.order_no || "";
          modal.querySelector("#rf-amount").value = money(ord.final_price);
        });
        modal.querySelector("#erp-submit-refund-btn")?.addEventListener("click", async () => {
          const reason = (modal.querySelector("#rf-reason").value || "").trim();
          const buyer = (modal.querySelector("#rf-buyer").value || "").trim();
          const productTitle = (modal.querySelector("#rf-product").value || "").trim();
          if (!reason) return toast("请填写退款原因", "error");
          const orderIdVal = modal.querySelector("#rf-order-id").value;
          if (!orderIdVal && (!buyer || !productTitle)) {
            return toast("未关联订单时，请填写买家昵称与商品标题", "error");
          }
          try {
            await api("/api/erp/refunds", {
              method: "POST",
              body: {
                order_id: orderIdVal ? Number(orderIdVal) : null,
                order_no: (modal.querySelector("#rf-order-no").value || "").trim() || null,
                account_id: Number(modal.querySelector("#rf-account-id").value) || null,
                buyer_name: buyer || null,
                product_title: productTitle || null,
                refund_type: modal.querySelector("#rf-type").value,
                refund_amount: Number(modal.querySelector("#rf-amount").value) || 0,
                reason,
                return_address: (modal.querySelector("#rf-address").value || "").trim() || null,
                seller_note: (modal.querySelector("#rf-note").value || "").trim() || null,
              },
            });
            close();
            toast("售后工单已创建", "success");
            notifyHostRefresh();
            renderRefundsView();
          } catch (err) {
            toast(`创建售后单失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  function openRefundActionModal(refund, action) {
    const titleMap = {
      agree: "同意退款",
      reject: "拒绝售后申请",
      set_return_address: "填写退货收件地址",
      close: "关闭售后工单",
    };
    const needAddress = action === "set_return_address";
    const needReason = action === "reject";
    openErpModal({
      title: `${titleMap[action] || "处理售后"} · ${refund.refund_no}`,
      size: "sm",
      bodyHtml: `
        <div class="erp-result-box">
          <div><strong>买家：</strong>${esc(refund.buyer_name)} · <strong>金额：</strong><span class="erp-text-danger">¥${money(refund.refund_amount)}</span></div>
          <div class="muted small" style="margin-top:4px;">商品：${esc(refund.product_title)}</div>
          <div class="muted small">原因：${esc(refund.reason)}</div>
        </div>
        <div class="form-stack">
          ${
            needAddress
              ? `
            <div class="form-group">
              <label>退货收件地址（含收件人与联系电话）*</label>
              <textarea id="rfa-address" class="form-textarea" rows="3" placeholder="例如：浙江省杭州市余杭区文一西路969号 闲鱼仓收 13800138000">${esc(refund.return_address || "")}</textarea>
            </div>`
              : ""
          }
          ${
            needReason
              ? `
            <div class="form-group">
              <label>拒绝原因 *</label>
              <textarea id="rfa-reason" class="form-textarea" rows="2" placeholder="请说明拒绝依据（如：虚拟卡密已核销不支持无理由退款）"></textarea>
            </div>`
              : ""
          }
          <div class="form-group">
            <label>卖家处理备注</label>
            <input id="rfa-note" class="form-input" value="${esc(refund.seller_note || "")}" placeholder="可选备注，记录至审计日志" />
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn ${action === "reject" ? "btn-danger" : "btn-primary"} btn-sm" id="erp-confirm-refund-action">确认提交</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#erp-confirm-refund-action")?.addEventListener("click", async () => {
          const payload = {
            action,
            seller_note: (modal.querySelector("#rfa-note")?.value || "").trim() || null,
          };
          if (needAddress) {
            const addr = (modal.querySelector("#rfa-address")?.value || "").trim();
            if (!addr) return toast("请填写退货地址", "error");
            payload.return_address = addr;
          }
          if (needReason) {
            const rs = (modal.querySelector("#rfa-reason")?.value || "").trim();
            if (!rs) return toast("请填写拒绝原因", "error");
            payload.reason = rs;
          }
          try {
            await api(`/api/erp/refunds/${refund.id}/action`, { method: "POST", body: payload });
            close();
            toast(`已执行「${titleMap[action]}」`, "success");
            notifyHostRefresh();
            renderRefundsView();
          } catch (err) {
            toast(`操作失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 2. 销售管理 · 商品搬家 (migrate) ====================

  async function renderMigrateView() {
    await ensureCoreData(true);
    const logs = await api("/api/erp/migrate/logs?limit=30").catch(() => []);
    erpState.migrateLogs = Array.isArray(logs) ? logs : [];

    if (!erpState.migrateSourceAccountId && erpState.accounts.length > 0) {
      erpState.migrateSourceAccountId = String(erpState.accounts[0].id);
    }
    const sourceProducts = erpState.products.filter(
      (p) => String(p.account_id) === String(erpState.migrateSourceAccountId)
    );
    const validProdIds = new Set(sourceProducts.map((p) => Number(p.id)));
    erpState.migrateSelectedProductIds.forEach((id) => {
      if (!validProdIds.has(id)) erpState.migrateSelectedProductIds.delete(id);
    });

    const targetAccounts = erpState.accounts.filter(
      (a) => String(a.id) !== String(erpState.migrateSourceAccountId)
    );
    const validTargetIds = new Set(targetAccounts.map((a) => Number(a.id)));
    erpState.migrateTargetAccountIds.forEach((id) => {
      if (!validTargetIds.has(id)) erpState.migrateTargetAccountIds.delete(id);
    });

    const selectedProdCount = erpState.migrateSelectedProductIds.size;
    const selectedTargetCount = erpState.migrateTargetAccountIds.size;
    const estTotal = selectedProdCount * selectedTargetCount;

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>跨店商品搬家</h2>
            <p>一键将源店铺优质商品批量去重复制到多个目标闲鱼店铺，支持标题前后缀防重与价格上浮/下调</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-migrate">刷新商品与日志</button>
          </div>
        </div>

        <div class="erp-migrate-grid">
          <div class="erp-card">
            <div class="erp-card-head">
              <h3><span class="erp-step-badge">1</span>选择源店铺与商品</h3>
              <div class="erp-filter-group">
                <button type="button" class="btn btn-ghost btn-xs" id="erp-mig-sel-all-prod">全选</button>
                <button type="button" class="btn btn-ghost btn-xs" id="erp-mig-clr-prod">清空</button>
              </div>
            </div>
            <div class="form-group">
              <label>源店铺</label>
              <select id="erp-mig-source-acc" class="form-select form-select-sm">
                ${accountOptionsHtml(erpState.migrateSourceAccountId, null)}
              </select>
            </div>
            <div class="erp-checklist" id="erp-mig-prod-list">
              ${
                sourceProducts.length === 0
                  ? `<div class="erp-empty">该店铺暂无可搬家商品</div>`
                  : sourceProducts
                      .map((p) => {
                        const checked = erpState.migrateSelectedProductIds.has(Number(p.id));
                        return `
                        <label class="erp-check-item ${checked ? "selected" : ""}">
                          <input type="checkbox" data-mig-prod="${p.id}" ${checked ? "checked" : ""} />
                          <div class="erp-check-item-main">
                            <div class="erp-check-item-title">${esc(p.title)}</div>
                            <div class="erp-check-item-meta">
                              <span>售价 ¥${money(p.price)}</span>
                              <span>底价 ¥${money(p.min_price)}</span>
                              <span>库存 ${p.stock}</span>
                            </div>
                          </div>
                        </label>`;
                      })
                      .join("")
              }
            </div>
          </div>

          <div class="erp-card">
            <div class="erp-card-head">
              <h3><span class="erp-step-badge">2</span>多选目标闲鱼店铺</h3>
              <button type="button" class="btn btn-ghost btn-xs" id="erp-mig-sel-all-target">全选他店</button>
            </div>
            <div class="erp-checklist" id="erp-mig-target-list">
              ${
                targetAccounts.length === 0
                  ? `<div class="erp-empty">没有其他目标店铺，请先在店铺管理中添加更多闲鱼号</div>`
                  : targetAccounts
                      .map((a) => {
                        const checked = erpState.migrateTargetAccountIds.has(Number(a.id));
                        return `
                        <label class="erp-check-item ${checked ? "selected" : ""}">
                          <input type="checkbox" data-mig-target="${a.id}" ${checked ? "checked" : ""} />
                          <div class="erp-check-item-main">
                            <div class="erp-check-item-title">${esc(a.name)}</div>
                            <div class="erp-check-item-meta">
                              <span>槽位 #${a.slot_index}</span>
                              <span>${esc(a.remark || "正常运营")}</span>
                            </div>
                          </div>
                        </label>`;
                      })
                      .join("")
              }
            </div>
          </div>

          <div class="erp-card">
            <div class="erp-card-head">
              <h3><span class="erp-step-badge">3</span>防重与调价策略</h3>
            </div>
            <div class="form-stack">
              <div class="form-group">
                <label>标题前缀（防重加标）</label>
                <input id="erp-mig-prefix" class="form-input form-input-sm" value="${esc(erpState.migratePrefix)}" placeholder="如：【爆款】或 [现货]" />
              </div>
              <div class="form-group">
                <label>标题后缀（防重加标）</label>
                <input id="erp-mig-suffix" class="form-input form-input-sm" value="${esc(erpState.migrateSuffix)}" placeholder="如：-拍下秒发" />
              </div>
              <div class="form-grid">
                <div class="form-group">
                  <label>价格策略</label>
                  <select id="erp-mig-price-mode" class="form-select form-select-sm">
                    <option value="keep" ${erpState.migratePriceMode === "keep" ? "selected" : ""}>保持原价</option>
                    <option value="percent" ${erpState.migratePriceMode === "percent" ? "selected" : ""}>百分比调整 (%)</option>
                    <option value="delta" ${erpState.migratePriceMode === "delta" ? "selected" : ""}>固定金额增减 (¥)</option>
                  </select>
                </div>
                <div class="form-group">
                  <label>调整数值（负数为降价）</label>
                  <input id="erp-mig-price-val" class="form-input form-input-sm" type="number" step="0.5" value="${esc(erpState.migratePriceValue)}" ${erpState.migratePriceMode === "keep" ? "disabled" : ""} />
                </div>
              </div>
              <div class="erp-result-box is-warning">
                <div>已选 <strong>${selectedProdCount}</strong> 件商品 &times; <strong>${selectedTargetCount}</strong> 个目标店铺</div>
                <div class="small" style="margin-top:3px;">预计执行 <strong>${estTotal}</strong> 次搬家复制（同目标店同名商品自动去重跳过）</div>
              </div>
              <button type="button" class="btn btn-accent full-w" id="erp-mig-run-btn" ${estTotal === 0 ? "disabled" : ""}>
                一键批量搬家 (${estTotal})
              </button>
            </div>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>搬家历史日志</h3>
            <span class="erp-card-sub">共 ${erpState.migrateLogs.length} 次搬家记录</span>
          </div>
          <div class="table-wrap-inner">
            <table class="data-table">
              <thead>
                <tr>
                  <th>时间</th>
                  <th>源店铺</th>
                  <th>目标店铺数</th>
                  <th>标题前后缀 / 调价</th>
                  <th>结果统计</th>
                  <th class="col-actions">详情</th>
                </tr>
              </thead>
              <tbody>
                ${
                  erpState.migrateLogs.length === 0
                    ? `<tr><td colspan="6" class="empty-cell">暂无商品搬家记录</td></tr>`
                    : erpState.migrateLogs
                        .map((log) => {
                          const priceDesc =
                            log.price_mode === "percent"
                              ? `调价 ${log.price_value >= 0 ? "+" : ""}${log.price_value}%`
                              : log.price_mode === "delta"
                              ? `调价 ${log.price_value >= 0 ? "+" : ""}¥${money(log.price_value)}`
                              : "保持原价";
                          return `
                          <tr>
                            <td class="small muted erp-num">${fmtTime(log.created_at)}</td>
                            <td><strong>${esc(log.source_account_name || accountNameById(log.source_account_id))}</strong></td>
                            <td class="erp-num">${(log.target_account_ids || []).length} 个店铺</td>
                            <td class="small">
                              ${log.title_prefix ? `<span class="badge badge-amber">前:${esc(log.title_prefix)}</span> ` : ""}
                              ${log.title_suffix ? `<span class="badge badge-amber">后:${esc(log.title_suffix)}</span> ` : ""}
                              <span class="badge badge-blue">${esc(priceDesc)}</span>
                            </td>
                            <td class="erp-num">
                              <span class="badge badge-green">成功 ${log.copied_count}</span>
                              <span class="badge badge-gray">跳过 ${log.skipped_count}</span>
                            </td>
                            <td>
                              <button type="button" class="btn btn-outline btn-xs" data-mig-log-id="${log.id}">查看明细</button>
                            </td>
                          </tr>`;
                        })
                        .join("")
                }
              </tbody>
            </table>
          </div>
        </div>
      </div>
    `;

    root.querySelector("#erp-btn-refresh-migrate")?.addEventListener("click", () => renderMigrateView());
    root.querySelector("#erp-mig-source-acc")?.addEventListener("change", (e) => {
      erpState.migrateSourceAccountId = e.target.value;
      erpState.migrateSelectedProductIds.clear();
      renderMigrateView();
    });
    root.querySelector("#erp-mig-sel-all-prod")?.addEventListener("click", () => {
      sourceProducts.forEach((p) => erpState.migrateSelectedProductIds.add(Number(p.id)));
      renderMigrateView();
    });
    root.querySelector("#erp-mig-clr-prod")?.addEventListener("click", () => {
      erpState.migrateSelectedProductIds.clear();
      renderMigrateView();
    });
    root.querySelector("#erp-mig-sel-all-target")?.addEventListener("click", () => {
      targetAccounts.forEach((a) => erpState.migrateTargetAccountIds.add(Number(a.id)));
      renderMigrateView();
    });
    root.querySelectorAll("[data-mig-prod]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const id = Number(cb.dataset.migProd);
        if (cb.checked) erpState.migrateSelectedProductIds.add(id);
        else erpState.migrateSelectedProductIds.delete(id);
        renderMigrateView();
      });
    });
    root.querySelectorAll("[data-mig-target]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const id = Number(cb.dataset.migTarget);
        if (cb.checked) erpState.migrateTargetAccountIds.add(id);
        else erpState.migrateTargetAccountIds.delete(id);
        renderMigrateView();
      });
    });
    root.querySelector("#erp-mig-prefix")?.addEventListener("input", (e) => {
      erpState.migratePrefix = e.target.value;
    });
    root.querySelector("#erp-mig-suffix")?.addEventListener("input", (e) => {
      erpState.migrateSuffix = e.target.value;
    });
    root.querySelector("#erp-mig-price-mode")?.addEventListener("change", (e) => {
      erpState.migratePriceMode = e.target.value;
      renderMigrateView();
    });
    root.querySelector("#erp-mig-price-val")?.addEventListener("input", (e) => {
      erpState.migratePriceValue = Number(e.target.value) || 0;
    });

    root.querySelector("#erp-mig-run-btn")?.addEventListener("click", async () => {
      const productIds = Array.from(erpState.migrateSelectedProductIds);
      const targetIds = Array.from(erpState.migrateTargetAccountIds);
      if (productIds.length === 0 || targetIds.length === 0) {
        return toast("请先勾选源商品和目标店铺", "error");
      }
      try {
        const res = await api("/api/erp/migrate/products", {
          method: "POST",
          body: {
            source_account_id: Number(erpState.migrateSourceAccountId),
            target_account_ids: targetIds,
            product_ids: productIds,
            title_prefix: erpState.migratePrefix.trim() || null,
            title_suffix: erpState.migrateSuffix.trim() || null,
            price_mode: erpState.migratePriceMode,
            price_value: erpState.migratePriceMode === "keep" ? 0 : Number(erpState.migratePriceValue) || 0,
          },
        });
        toast(`搬家完成：成功复制 ${res.copied_count} 件，去重跳过 ${res.skipped_count} 件`, "success");
        notifyHostRefresh();
        renderMigrateView();
      } catch (err) {
        toast(`商品搬家失败：${err.message}`, "error");
      }
    });

    root.querySelectorAll("[data-mig-log-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const log = erpState.migrateLogs.find((x) => String(x.id) === String(btn.dataset.migLogId));
        if (!log) return;
        const rows = (log.items || [])
          .map(
            (it) => `
          <tr>
            <td>${esc(it.target_account_name)}</td>
            <td>${esc(it.title)}</td>
            <td class="erp-num">¥${money(it.price)}</td>
            <td><span class="badge ${it.status === "copied" ? "badge-green" : "badge-gray"}">${it.status === "copied" ? "已复制" : "跳过"}</span></td>
            <td class="small muted">${esc(it.reason || (it.new_product_id ? `新商品 #${it.new_product_id}` : "-"))}</td>
          </tr>`
          )
          .join("");
        openErpModal({
          title: `搬家明细 #${log.id} · ${log.source_account_name}`,
          size: "lg",
          bodyHtml: `
            <div class="table-wrap-inner">
              <table class="data-table">
                <thead><tr><th>目标店铺</th><th>搬家后标题</th><th>定价</th><th>状态</th><th>说明</th></tr></thead>
                <tbody>${rows || `<tr><td colspan="5" class="empty-cell">无明细</td></tr>`}</tbody>
              </table>
            </div>
          `,
          footerHtml: `<button type="button" class="btn btn-primary btn-sm" data-erp-modal-close>知道了</button>`,
        });
      });
    });
  }

  // ==================== 3. 常用功能 · 限购管理 (purchase-limits) ====================

  async function renderPurchaseLimitsView() {
    await ensureCoreData();
    const list = await api(
      `/api/erp/purchase-limits${qs({
        account_id: erpState.limitAccountFilter,
        enabled: erpState.limitEnabledFilter,
      })}`
    );
    erpState.purchaseLimits = Array.isArray(list) ? list : [];

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>限购管理</h2>
            <p>防止羊毛党与恶意扫货，按店铺或指定商品配置每人限购件数、单日上限及黑名单自动禁买</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-accent btn-sm" id="erp-btn-add-limit">+ 新增限购规则</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-limits">刷新</button>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-limit-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.limitAccountFilter, "全部店铺")}</select>
            <select id="erp-limit-enabled" class="form-select form-select-sm">
              <option value="" ${erpState.limitEnabledFilter === "" ? "selected" : ""}>全部状态</option>
              <option value="true" ${erpState.limitEnabledFilter === "true" ? "selected" : ""}>仅已启用</option>
              <option value="false" ${erpState.limitEnabledFilter === "false" ? "selected" : ""}>仅已停用</option>
            </select>
          </div>
          <span class="muted small">共 ${erpState.purchaseLimits.length} 条限购规则</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>规则名称</th>
                <th>适用店铺 / 商品</th>
                <th>每人限购</th>
                <th>单日总限购</th>
                <th>黑名单禁买</th>
                <th>状态</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.purchaseLimits.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">暂无限购规则，点击右上角新增</td></tr>`
                  : erpState.purchaseLimits
                      .map(
                        (r) => `
                    <tr>
                      <td>
                        <strong>${esc(r.name)}</strong>
                        ${r.note ? `<div class="muted small">${esc(r.note)}</div>` : ""}
                      </td>
                      <td>
                        <div><span class="badge badge-gray">${esc(r.account_name || "全部店铺")}</span></div>
                        <div class="small muted" style="margin-top:3px;">${esc(r.product_title || "全店所有商品")}</div>
                      </td>
                      <td class="erp-num"><strong>${r.max_per_buyer}</strong> 件/人</td>
                      <td class="erp-num">${r.daily_limit > 0 ? `<strong>${r.daily_limit}</strong> 件/天` : `<span class="muted">不限</span>`}</td>
                      <td>${r.block_blacklisted ? `<span class="badge badge-red">已禁止黑名单</span>` : `<span class="badge badge-gray">未启用</span>`}</td>
                      <td>
                        <label class="toggle-inline toggle-compact">
                          <input type="checkbox" data-limit-toggle="${r.id}" ${r.enabled ? "checked" : ""} />
                          <span class="toggle-track"></span>
                        </label>
                      </td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-outline btn-xs" data-limit-edit="${r.id}">编辑</button>
                          <button type="button" class="btn btn-outline-danger btn-xs" data-limit-del="${r.id}">删除</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelector("#erp-limit-acc")?.addEventListener("change", (e) => {
      erpState.limitAccountFilter = e.target.value;
      renderPurchaseLimitsView();
    });
    root.querySelector("#erp-limit-enabled")?.addEventListener("change", (e) => {
      erpState.limitEnabledFilter = e.target.value;
      renderPurchaseLimitsView();
    });
    root.querySelector("#erp-btn-refresh-limits")?.addEventListener("click", () => renderPurchaseLimitsView());
    root.querySelector("#erp-btn-add-limit")?.addEventListener("click", () => openPurchaseLimitModal(null));

    root.querySelectorAll("[data-limit-toggle]").forEach((cb) => {
      cb.addEventListener("change", async () => {
        try {
          await api(`/api/erp/purchase-limits/${cb.dataset.limitToggle}`, {
            method: "PATCH",
            body: { enabled: cb.checked },
          });
          toast(cb.checked ? "限购规则已启用" : "限购规则已停用", "success");
        } catch (err) {
          cb.checked = !cb.checked;
          toast(`切换失败：${err.message}`, "error");
        }
      });
    });

    root.querySelectorAll("[data-limit-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const item = erpState.purchaseLimits.find((x) => String(x.id) === String(btn.dataset.limitEdit));
        if (item) openPurchaseLimitModal(item);
      });
    });

    root.querySelectorAll("[data-limit-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const ok = await confirmDialog({
          title: "删除限购规则",
          message: "确定删除这条限购规则吗？",
          confirmText: "确认删除",
          danger: true,
        });
        if (!ok) return;
        try {
          await api(`/api/erp/purchase-limits/${btn.dataset.limitDel}`, { method: "DELETE" });
          toast("限购规则已删除", "success");
          renderPurchaseLimitsView();
        } catch (err) {
          toast(`删除失败：${err.message}`, "error");
        }
      });
    });
  }

  function openPurchaseLimitModal(existing) {
    const isEdit = Boolean(existing);
    openErpModal({
      title: isEdit ? `编辑限购规则 · ${existing.name}` : "新增限购规则",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group full-width">
            <label>规则名称 *</label>
            <input id="pl-name" class="form-input" value="${esc(existing?.name || "")}" placeholder="如：特惠虚拟卡每人限购1单" />
          </div>
          <div class="form-group">
            <label>适用店铺（留空表示全店）</label>
            <select id="pl-acc" class="form-select">${accountOptionsHtml(existing?.account_id ?? "", "全部店铺")}</select>
          </div>
          <div class="form-group">
            <label>适用商品（留空表示全部）</label>
            <select id="pl-prod" class="form-select">${productOptionsHtml(existing?.product_id ?? "", existing?.account_id ?? "", "全部商品")}</select>
          </div>
          <div class="form-group">
            <label>每人限购件数 *</label>
            <input id="pl-max" class="form-input" type="number" min="1" value="${existing?.max_per_buyer ?? 1}" />
          </div>
          <div class="form-group">
            <label>单日总限购（0 为不限）</label>
            <input id="pl-daily" class="form-input" type="number" min="0" value="${existing?.daily_limit ?? 0}" />
          </div>
          <div class="form-group full-width">
            <label class="erp-checkbox-pill">
              <input id="pl-block-bl" type="checkbox" ${(existing?.block_blacklisted ?? true) ? "checked" : ""} />
              <span>自动拦截黑名单买家拍下该商品</span>
            </label>
          </div>
          <div class="form-group full-width">
            <label>规则说明</label>
            <input id="pl-note" class="form-input" value="${esc(existing?.note || "")}" placeholder="可选备注" />
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="pl-save-btn">${isEdit ? "保存修改" : "立即创建"}</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#pl-acc")?.addEventListener("change", (e) => {
          modal.querySelector("#pl-prod").innerHTML = productOptionsHtml("", e.target.value, "全部商品");
        });
        modal.querySelector("#pl-save-btn")?.addEventListener("click", async () => {
          const name = (modal.querySelector("#pl-name").value || "").trim();
          const maxPerBuyer = Number(modal.querySelector("#pl-max").value);
          if (!name) return toast("请输入规则名称", "error");
          if (!Number.isInteger(maxPerBuyer) || maxPerBuyer < 1) return toast("每人限购件数须为大于等于 1 的整数", "error");
          const accVal = modal.querySelector("#pl-acc").value;
          const prodVal = modal.querySelector("#pl-prod").value;
          const body = {
            name,
            account_id: accVal ? Number(accVal) : null,
            product_id: prodVal ? Number(prodVal) : null,
            max_per_buyer: maxPerBuyer,
            daily_limit: Math.max(0, Number(modal.querySelector("#pl-daily").value) || 0),
            block_blacklisted: Boolean(modal.querySelector("#pl-block-bl").checked),
            enabled: existing ? existing.enabled : true,
            note: (modal.querySelector("#pl-note").value || "").trim(),
          };
          try {
            if (isEdit) {
              await api(`/api/erp/purchase-limits/${existing.id}`, { method: "PATCH", body });
              toast("限购规则已更新", "success");
            } else {
              await api("/api/erp/purchase-limits", { method: "POST", body });
              toast("限购规则已创建", "success");
            }
            close();
            renderPurchaseLimitsView();
          } catch (err) {
            toast(`保存失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 4. 常用功能 · 经营财务报表 (reports) ====================

  async function renderReportsView() {
    await ensureCoreData();
    const queryStr = qs({ account_id: erpState.reportAccountId, days: erpState.reportDays });
    const report = await api(`/api/erp/reports/finance${queryStr}`);
    erpState.financeReport = report;

    const daily = Array.isArray(report?.daily) ? report.daily : [];
    const byShop = Array.isArray(report?.by_shop) ? report.by_shop : [];
    const chartPoints = daily.slice(-14);
    const maxVal = Math.max(
      1,
      ...chartPoints.map((d) => Math.max(Number(d.gmv || 0), Number(d.net_revenue || 0), Number(d.refund_amount || 0)))
    );

    const csvUrl = `/api/erp/reports/finance.csv${queryStr}`;
    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>经营财务报表</h2>
            <p>聚合统计全店或单店 GMV、退款额、净收入、客单价与日趋势，支持一键导出 UTF-8 CSV 对账表</p>
          </div>
          <div class="erp-header-actions">
            <select id="erp-rep-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.reportAccountId, "全部店铺汇总")}</select>
            <select id="erp-rep-days" class="form-select form-select-sm">
              <option value="7" ${erpState.reportDays === 7 ? "selected" : ""}>近 7 天</option>
              <option value="14" ${erpState.reportDays === 14 ? "selected" : ""}>近 14 天</option>
              <option value="30" ${erpState.reportDays === 30 ? "selected" : ""}>近 30 天</option>
              <option value="90" ${erpState.reportDays === 90 ? "selected" : ""}>近 90 天</option>
            </select>
            <a class="btn btn-accent btn-sm" href="${esc(csvUrl)}" download="finance-report-${erpState.reportDays}d.csv" id="erp-btn-export-csv">导出 CSV 财务报表</a>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-rep">刷新</button>
          </div>
        </div>

        <div class="erp-kpi-grid">
          <div class="erp-kpi-card kpi-blue">
            <span class="erp-kpi-label">总 GMV（成交额）</span>
            <strong class="erp-kpi-val">¥${money(report.gmv)}</strong>
            <span class="erp-kpi-sub">近 ${report.days} 天付款订单 ${report.paid_orders} 笔</span>
          </div>
          <div class="erp-kpi-card kpi-red">
            <span class="erp-kpi-label">退款总额</span>
            <strong class="erp-kpi-val">¥${money(report.refund_amount)}</strong>
            <span class="erp-kpi-sub">售后退款 ${report.refund_orders} 笔</span>
          </div>
          <div class="erp-kpi-card kpi-green">
            <span class="erp-kpi-label">实际净收入</span>
            <strong class="erp-kpi-val">¥${money(report.net_revenue)}</strong>
            <span class="erp-kpi-sub">已完成订单 ${report.completed_orders} 笔</span>
          </div>
          <div class="erp-kpi-card kpi-yellow">
            <span class="erp-kpi-label">客单价 (AOV)</span>
            <strong class="erp-kpi-val">¥${money(report.avg_order_value)}</strong>
            <span class="erp-kpi-sub">总订单数 ${report.total_orders} 笔</span>
          </div>
          <div class="erp-kpi-card kpi-purple">
            <span class="erp-kpi-label">询单转化率</span>
            <strong class="erp-kpi-val">${fmtPct(report.conversion_rate)}</strong>
            <span class="erp-kpi-sub">累计询单会话 ${report.total_conversations} 个</span>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>日经营收支趋势柱状图（近 ${chartPoints.length} 天）</h3>
            <div class="erp-chart-legend">
              <span><i class="erp-legend-dot dot-gmv"></i>GMV</span>
              <span><i class="erp-legend-dot dot-net"></i>净收入</span>
              <span><i class="erp-legend-dot dot-refund"></i>退款额</span>
            </div>
          </div>
          <div class="erp-bar-chart">
            ${
              chartPoints.length === 0
                ? `<div class="erp-empty full-w">暂无趋势数据</div>`
                : chartPoints
                    .map((d) => {
                      const hGmv = Math.max(3, Math.round((Number(d.gmv || 0) / maxVal) * 100));
                      const hNet = Math.max(3, Math.round((Math.max(0, Number(d.net_revenue || 0)) / maxVal) * 100));
                      const hRef = Number(d.refund_amount || 0) > 0 ? Math.max(4, Math.round((Number(d.refund_amount || 0) / maxVal) * 100)) : 0;
                      const shortDate = String(d.date || "").slice(5);
                      const tip = `${d.date} | 订单:${d.order_count} | GMV:¥${money(d.gmv)} | 退款:¥${money(d.refund_amount)} | 净收入:¥${money(d.net_revenue)}`;
                      return `
                      <div class="erp-bar-col" title="${esc(tip)}">
                        <span class="erp-bar-val">${Number(d.gmv || 0) > 0 ? `¥${Math.round(d.gmv)}` : ""}</span>
                        <div class="erp-bar-pair">
                          <div class="erp-bar-stick bar-gmv" style="height:${hGmv}%"></div>
                          <div class="erp-bar-stick bar-net" style="height:${hNet}%"></div>
                          ${hRef > 0 ? `<div class="erp-bar-stick bar-refund" style="height:${hRef}%"></div>` : ""}
                        </div>
                        <span class="erp-bar-label">${esc(shortDate)}</span>
                      </div>`;
                    })
                    .join("")
            }
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>按店铺财务明细表</h3>
            <span class="erp-card-sub">统计生成时间：${fmtTime(report.generated_at)}</span>
          </div>
          <div class="table-wrap-inner">
            <table class="data-table">
              <thead>
                <tr>
                  <th>店铺名称</th>
                  <th>订单数 / 付款</th>
                  <th>退款笔数</th>
                  <th>GMV</th>
                  <th>退款金额</th>
                  <th>净收入</th>
                  <th>客单价</th>
                  <th>询单转化率</th>
                </tr>
              </thead>
              <tbody>
                ${
                  byShop.length === 0
                    ? `<tr><td colspan="8" class="empty-cell">暂无店铺财务数据</td></tr>`
                    : byShop
                        .map(
                          (s) => `
                      <tr>
                        <td><strong>${esc(s.account_name)}</strong></td>
                        <td class="erp-num">${s.order_count} / ${s.paid_order_count}</td>
                        <td class="erp-num">${s.refund_count}</td>
                        <td class="erp-num"><strong>¥${money(s.gmv)}</strong></td>
                        <td class="erp-num erp-text-danger">¥${money(s.refund_amount)}</td>
                        <td class="erp-num erp-text-success">¥${money(s.net_revenue)}</td>
                        <td class="erp-num">¥${money(s.avg_order_value)}</td>
                        <td class="erp-num">${fmtPct(s.conversion_rate)} <span class="muted small">(${s.conversation_count}单)</span></td>
                      </tr>`
                        )
                        .join("")
                }
              </tbody>
            </table>
          </div>
        </div>
      </div>
    `;

    root.querySelector("#erp-rep-acc")?.addEventListener("change", (e) => {
      erpState.reportAccountId = e.target.value;
      renderReportsView();
    });
    root.querySelector("#erp-rep-days")?.addEventListener("change", (e) => {
      erpState.reportDays = Number(e.target.value) || 30;
      renderReportsView();
    });
    root.querySelector("#erp-btn-refresh-rep")?.addEventListener("click", () => renderReportsView());
  }

  // ==================== 5. 常用功能 · 黑名单中心 (blacklist) ====================

  async function renderBlacklistView() {
    await ensureCoreData();
    const list = await api(
      `/api/buyers${qs({
        blacklisted_only: true,
        account_id: erpState.blacklistAccountId,
        keyword: erpState.blacklistKeyword,
      })}`
    );
    erpState.blacklistedBuyers = Array.isArray(list) ? list : [];

    const shopSet = new Set(erpState.blacklistedBuyers.map((b) => b.account_id));
    const totalOrders = erpState.blacklistedBuyers.reduce((s, b) => s + Number(b.order_count || 0), 0);

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>黑名单中心</h2>
            <p>全店统一管理风险买家、恶意退款与薅羊毛账号，联动限购与客服自动识别提醒</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-danger btn-sm" id="erp-btn-add-blacklist">+ 添加黑名单买家</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-bl">刷新</button>
          </div>
        </div>

        <div class="erp-kpi-grid">
          <div class="erp-kpi-card kpi-red">
            <span class="erp-kpi-label">黑名单买家数</span>
            <strong class="erp-kpi-val">${erpState.blacklistedBuyers.length}</strong>
            <span class="erp-kpi-sub">跨店铺统一风控名单</span>
          </div>
          <div class="erp-kpi-card kpi-amber">
            <span class="erp-kpi-label">涉及店铺数</span>
            <strong class="erp-kpi-val">${shopSet.size}</strong>
            <span class="erp-kpi-sub">可在各店限购规则中自动拦截</span>
          </div>
          <div class="erp-kpi-card kpi-blue">
            <span class="erp-kpi-label">关联历史订单</span>
            <strong class="erp-kpi-val">${totalOrders}</strong>
            <span class="erp-kpi-sub">风险账号历史成交记录</span>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-bl-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.blacklistAccountId, "全部店铺")}</select>
            <input id="erp-bl-kw" class="form-input form-input-sm" type="search" placeholder="搜索买家昵称 / 备注 / 标签..." value="${esc(erpState.blacklistKeyword)}" />
            <button type="button" class="btn btn-primary btn-sm" id="erp-bl-search-btn">搜索</button>
          </div>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>所属店铺</th>
                <th>买家昵称</th>
                <th>风险标签</th>
                <th>拉黑原因 / 备注</th>
                <th>历史成交</th>
                <th>更新时间</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.blacklistedBuyers.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">当前暂无黑名单买家</td></tr>`
                  : erpState.blacklistedBuyers
                      .map(
                        (b, idx) => `
                    <tr>
                      <td><span class="badge badge-gray">${esc(b.account_name || accountNameById(b.account_id))}</span></td>
                      <td><strong>${esc(b.buyer_name)}</strong></td>
                      <td>
                        <div class="erp-badge-list">
                          ${(b.tags || []).length ? (b.tags || []).map((t) => `<span class="badge badge-red">${esc(t)}</span>`).join("") : `<span class="muted small">-</span>`}
                        </div>
                      </td>
                      <td class="small">${esc(b.notes || "-")}</td>
                      <td class="erp-num small">${b.order_count || 0} 单 / ¥${money(b.total_spent)}</td>
                      <td class="small muted">${fmtTime(b.updated_at)}</td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-outline btn-xs" data-bl-edit="${idx}">备注</button>
                          <button type="button" class="btn btn-success btn-xs" data-bl-unblock="${idx}">解除拉黑</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelector("#erp-bl-acc")?.addEventListener("change", (e) => {
      erpState.blacklistAccountId = e.target.value;
      renderBlacklistView();
    });
    const doSearch = () => {
      erpState.blacklistKeyword = (root.querySelector("#erp-bl-kw")?.value || "").trim();
      renderBlacklistView();
    };
    root.querySelector("#erp-bl-search-btn")?.addEventListener("click", doSearch);
    root.querySelector("#erp-bl-kw")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") doSearch();
    });
    root.querySelector("#erp-btn-refresh-bl")?.addEventListener("click", () => renderBlacklistView());
    root.querySelector("#erp-btn-add-blacklist")?.addEventListener("click", () => openBlacklistModal(null));

    root.querySelectorAll("[data-bl-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const b = erpState.blacklistedBuyers[Number(btn.dataset.blEdit)];
        if (b) openBlacklistModal(b);
      });
    });

    root.querySelectorAll("[data-bl-unblock]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const b = erpState.blacklistedBuyers[Number(btn.dataset.blUnblock)];
        if (!b) return;
        const ok = await confirmDialog({
          title: "解除买家拉黑",
          message: `确定将买家「${b.buyer_name}」移出黑名单吗？`,
          confirmText: "解除拉黑",
          danger: false,
        });
        if (!ok) return;
        try {
          await api(`/api/buyers/${b.account_id}/${encodeURIComponent(b.buyer_name)}`, {
            method: "PUT",
            body: { tags: b.tags || [], notes: b.notes || "", is_blacklisted: false },
          });
          toast(`已解除「${b.buyer_name}」黑名单状态`, "success");
          notifyHostRefresh();
          renderBlacklistView();
        } catch (err) {
          toast(`解除拉黑失败：${err.message}`, "error");
        }
      });
    });
  }

  function openBlacklistModal(existing) {
    const isEdit = Boolean(existing);
    openErpModal({
      title: isEdit ? `编辑黑名单备注 · ${existing.buyer_name}` : "添加黑名单买家",
      size: "sm",
      bodyHtml: `
        <div class="form-stack">
          <div class="form-group">
            <label>所属店铺 *</label>
            <select id="bl-acc" class="form-select" ${isEdit ? "disabled" : ""}>
              ${accountOptionsHtml(existing?.account_id ?? erpState.accounts[0]?.id ?? "", null)}
            </select>
          </div>
          <div class="form-group">
            <label>买家昵称 *</label>
            <input id="bl-buyer" class="form-input" value="${esc(existing?.buyer_name || "")}" ${isEdit ? "disabled" : ""} placeholder="输入闲鱼买家昵称" />
          </div>
          <div class="form-group">
            <label>风险标签（逗号分隔）</label>
            <input id="bl-tags" class="form-input" value="${esc((existing?.tags || ["风险买家"]).join(", "))}" placeholder="如：恶意退款, 职业差评师" />
          </div>
          <div class="form-group">
            <label>拉黑原因 / 备注</label>
            <textarea id="bl-notes" class="form-textarea" rows="3" placeholder="记录拉黑具体事由">${esc(existing?.notes || "")}</textarea>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-danger btn-sm" id="bl-save-btn">${isEdit ? "保存备注" : "确认拉黑"}</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#bl-save-btn")?.addEventListener("click", async () => {
          const accountId = Number(modal.querySelector("#bl-acc").value);
          const buyerName = (modal.querySelector("#bl-buyer").value || "").trim();
          if (!accountId || !buyerName) return toast("请选择店铺并填写买家昵称", "error");
          const tags = (modal.querySelector("#bl-tags").value || "")
            .split(/[,，]/)
            .map((s) => s.trim())
            .filter(Boolean);
          const notes = (modal.querySelector("#bl-notes").value || "").trim();
          try {
            await api(`/api/buyers/${accountId}/${encodeURIComponent(buyerName)}`, {
              method: "PUT",
              body: { tags, notes, is_blacklisted: true },
            });
            close();
            toast(isEdit ? "黑名单备注已更新" : `已将「${buyerName}」加入黑名单`, "success");
            notifyHostRefresh();
            renderBlacklistView();
          } catch (err) {
            toast(`保存失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 6. 常用功能 · 无忧卖 (worry-free) ====================

  async function renderWorryFreeView() {
    await ensureCoreData();
    const list = await api(`/api/erp/worry-free${qs({ account_id: erpState.worryFreeAccountFilter })}`);
    erpState.worryFreeRules = Array.isArray(list) ? list : [];

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>无忧卖托管中心</h2>
            <p>低库存自动补货、售罄自动重上架、价格底线保护，打造 24 小时免值守自动化出单</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-accent btn-sm" id="erp-btn-add-wf">+ 新增无忧卖规则</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-wf">刷新</button>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-wf-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.worryFreeAccountFilter, "全部店铺")}</select>
          </div>
          <span class="muted small">共 ${erpState.worryFreeRules.length} 条托管规则</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>店铺与托管商品</th>
                <th>自动补货库存配置</th>
                <th>自动化开关</th>
                <th>托管调价策略</th>
                <th>价格保护区间</th>
                <th>启用</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.worryFreeRules.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">暂无无忧卖托管规则</td></tr>`
                  : erpState.worryFreeRules
                      .map(
                        (r) => `
                    <tr>
                      <td>
                        <div><span class="badge badge-gray">${esc(r.account_name || accountNameById(r.account_id))}</span></div>
                        <div class="prod-title-cell" style="margin-top:4px;">${esc(r.product_title || "全店通用托管")}</div>
                      </td>
                      <td class="erp-num small">
                        <div>补货目标：<strong>${r.target_stock}</strong> 件</div>
                        <div class="muted">低库存阈值：&le; ${r.low_stock_threshold} 件触发</div>
                      </td>
                      <td>
                        <div class="erp-badge-list">
                          <span class="badge ${r.auto_restock ? "badge-green" : "badge-gray"}">自动补货:${r.auto_restock ? "开" : "关"}</span>
                          <span class="badge ${r.auto_relist ? "badge-blue" : "badge-gray"}">自动重上架:${r.auto_relist ? "开" : "关"}</span>
                        </div>
                      </td>
                      <td><span class="badge badge-amber">${esc(WORRY_FREE_STRATEGY_LABELS[r.price_strategy] || r.price_strategy)}</span></td>
                      <td class="erp-num small">¥${money(r.min_price_floor)} ~ ${r.max_price_ceiling > 0 ? `¥${money(r.max_price_ceiling)}` : "不限"}</td>
                      <td>
                        <label class="toggle-inline toggle-compact">
                          <input type="checkbox" data-wf-toggle="${r.id}" ${r.enabled ? "checked" : ""} />
                          <span class="toggle-track"></span>
                        </label>
                      </td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-outline btn-xs" data-wf-edit="${r.id}">编辑</button>
                          <button type="button" class="btn btn-outline-danger btn-xs" data-wf-del="${r.id}">删除</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelector("#erp-wf-acc")?.addEventListener("change", (e) => {
      erpState.worryFreeAccountFilter = e.target.value;
      renderWorryFreeView();
    });
    root.querySelector("#erp-btn-refresh-wf")?.addEventListener("click", () => renderWorryFreeView());
    root.querySelector("#erp-btn-add-wf")?.addEventListener("click", () => openWorryFreeModal(null));

    root.querySelectorAll("[data-wf-toggle]").forEach((cb) => {
      cb.addEventListener("change", async () => {
        try {
          await api(`/api/erp/worry-free/${cb.dataset.wfToggle}`, { method: "PATCH", body: { enabled: cb.checked } });
          toast(cb.checked ? "无忧卖规则已开启" : "无忧卖规则已暂停", "success");
        } catch (err) {
          cb.checked = !cb.checked;
          toast(`操作失败：${err.message}`, "error");
        }
      });
    });

    root.querySelectorAll("[data-wf-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const item = erpState.worryFreeRules.find((x) => String(x.id) === String(btn.dataset.wfEdit));
        if (item) openWorryFreeModal(item);
      });
    });

    root.querySelectorAll("[data-wf-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const ok = await confirmDialog({
          title: "删除无忧卖规则",
          message: "确定删除该无忧卖托管规则吗？",
          confirmText: "确认删除",
          danger: true,
        });
        if (!ok) return;
        try {
          await api(`/api/erp/worry-free/${btn.dataset.wfDel}`, { method: "DELETE" });
          toast("已删除无忧卖规则", "success");
          renderWorryFreeView();
        } catch (err) {
          toast(`删除失败：${err.message}`, "error");
        }
      });
    });
  }

  function openWorryFreeModal(existing) {
    const isEdit = Boolean(existing);
    const initAcc = existing?.account_id ?? erpState.accounts[0]?.id ?? "";
    openErpModal({
      title: isEdit ? "编辑无忧卖托管规则" : "新增无忧卖托管规则",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group">
            <label>所属店铺 *</label>
            <select id="wf-acc" class="form-select">${accountOptionsHtml(initAcc, null)}</select>
          </div>
          <div class="form-group">
            <label>托管商品（留空表示全店）</label>
            <select id="wf-prod" class="form-select">${productOptionsHtml(existing?.product_id ?? "", initAcc, "全店通用托管")}</select>
          </div>
          <div class="form-group">
            <label>自动补货目标库存 *</label>
            <input id="wf-target" class="form-input" type="number" min="1" value="${existing?.target_stock ?? 50}" />
          </div>
          <div class="form-group">
            <label>低库存触发阈值 *</label>
            <input id="wf-low" class="form-input" type="number" min="0" value="${existing?.low_stock_threshold ?? 5}" />
          </div>
          <div class="form-group">
            <label>托管调价策略</label>
            <select id="wf-strategy" class="form-select">
              ${Object.entries(WORRY_FREE_STRATEGY_LABELS)
                .map(([k, v]) => `<option value="${k}" ${(existing?.price_strategy || "fixed") === k ? "selected" : ""}>${esc(v)}</option>`)
                .join("")}
            </select>
          </div>
          <div class="form-group">
            <label>最低保护底价 (¥)</label>
            <input id="wf-min" class="form-input" type="number" step="0.01" min="0" value="${existing?.min_price_floor ?? 0}" />
          </div>
          <div class="form-group">
            <label>最高价格上限 (¥，0 为不限)</label>
            <input id="wf-max" class="form-input" type="number" step="0.01" min="0" value="${existing?.max_price_ceiling ?? 0}" />
          </div>
          <div class="form-group align-end">
            <label class="erp-checkbox-pill"><input id="wf-restock" type="checkbox" ${(existing?.auto_restock ?? true) ? "checked" : ""} /><span>开启自动补货</span></label>
          </div>
          <div class="form-group full-width">
            <label class="erp-checkbox-pill"><input id="wf-relist" type="checkbox" ${(existing?.auto_relist ?? true) ? "checked" : ""} /><span>售罄或下架后自动重新上架</span></label>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="wf-save-btn">${isEdit ? "保存修改" : "保存规则"}</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#wf-acc")?.addEventListener("change", (e) => {
          modal.querySelector("#wf-prod").innerHTML = productOptionsHtml("", e.target.value, "全店通用托管");
        });
        modal.querySelector("#wf-save-btn")?.addEventListener("click", async () => {
          const accountId = Number(modal.querySelector("#wf-acc").value);
          const prodVal = modal.querySelector("#wf-prod").value;
          const targetStock = Number(modal.querySelector("#wf-target").value);
          const lowStock = Number(modal.querySelector("#wf-low").value);
          if (!accountId) return toast("请选择店铺", "error");
          if (targetStock < 1) return toast("目标库存必须大于等于 1", "error");
          if (lowStock >= targetStock) return toast("低库存阈值应小于目标补货库存", "error");
          const body = {
            account_id: accountId,
            product_id: prodVal ? Number(prodVal) : null,
            target_stock: targetStock,
            low_stock_threshold: lowStock,
            auto_restock: Boolean(modal.querySelector("#wf-restock").checked),
            auto_relist: Boolean(modal.querySelector("#wf-relist").checked),
            price_strategy: modal.querySelector("#wf-strategy").value,
            min_price_floor: Number(modal.querySelector("#wf-min").value) || 0,
            max_price_ceiling: Number(modal.querySelector("#wf-max").value) || 0,
            enabled: existing ? existing.enabled : true,
          };
          try {
            if (isEdit) {
              await api(`/api/erp/worry-free/${existing.id}`, { method: "PATCH", body });
              toast("无忧卖规则已更新", "success");
            } else {
              await api("/api/erp/worry-free", { method: "POST", body });
              toast("无忧卖规则已创建", "success");
            }
            close();
            renderWorryFreeView();
          } catch (err) {
            toast(`保存失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 7. 常用功能 · 限时售 (flash-sales) ====================

  async function renderFlashSalesView() {
    await ensureCoreData();
    const list = await api(
      `/api/erp/flash-sales${qs({
        account_id: erpState.flashAccountFilter,
        status: erpState.flashStatusFilter,
      })}`
    );
    erpState.flashSales = Array.isArray(list) ? list : [];

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>限时售活动中心</h2>
            <p>配置闲鱼限时特惠秒杀、限量份数与定时自动上下架，快速拉升店铺曝光和转化</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-accent btn-sm" id="erp-btn-add-flash">+ 创建限时售活动</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-flash">刷新</button>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-fl-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.flashAccountFilter, "全部店铺")}</select>
            <select id="erp-fl-status" class="form-select form-select-sm">
              <option value="" ${erpState.flashStatusFilter === "" ? "selected" : ""}>全部状态</option>
              <option value="active" ${erpState.flashStatusFilter === "active" ? "selected" : ""}>进行中</option>
              <option value="scheduled" ${erpState.flashStatusFilter === "scheduled" ? "selected" : ""}>待开始</option>
              <option value="paused" ${erpState.flashStatusFilter === "paused" ? "selected" : ""}>已暂停</option>
              <option value="ended" ${erpState.flashStatusFilter === "ended" ? "selected" : ""}>已结束</option>
            </select>
          </div>
          <span class="muted small">共 ${erpState.flashSales.length} 场限时售活动</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>活动名称与商品</th>
                <th>特惠价 / 原价</th>
                <th>活动时间段</th>
                <th>限量进度</th>
                <th>定时上下架</th>
                <th>状态</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.flashSales.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">暂无限时售活动</td></tr>`
                  : erpState.flashSales
                      .map((f) => {
                        const st = FLASH_STATUS_META[f.status] || { label: f.status, badge: "badge-gray" };
                        const pct = f.quota > 0 ? Math.min(100, Math.round((f.sold_count / f.quota) * 100)) : 0;
                        const discount =
                          f.original_price > 0 ? ((f.flash_price / f.original_price) * 10).toFixed(1) : "10.0";
                        return `
                        <tr>
                          <td>
                            <strong>${esc(f.title)}</strong>
                            <div class="small muted" style="margin-top:2px;">
                              <span class="badge badge-gray">${esc(f.account_name || accountNameById(f.account_id))}</span>
                              ${esc(f.product_title)}
                            </div>
                          </td>
                          <td class="erp-num">
                            <span class="erp-text-danger">¥${money(f.flash_price)}</span>
                            <span class="muted small" style="text-decoration:line-through;margin-left:4px;">¥${money(f.original_price)}</span>
                            <div style="margin-top:2px;"><span class="badge badge-amber">${discount} 折</span></div>
                          </td>
                          <td class="small erp-num">
                            <div>起：${fmtTime(f.start_time)}</div>
                            <div class="muted">止：${fmtTime(f.end_time)}</div>
                          </td>
                          <td>
                            <div class="erp-stock-bar">
                              <div class="erp-stock-track"><div class="erp-stock-avail" style="width:${pct}%"></div></div>
                              <div class="erp-stock-nums"><span>已售 <strong>${f.sold_count}</strong> / ${f.quota} 份</span></div>
                            </div>
                          </td>
                          <td>${f.auto_schedule ? `<span class="badge badge-green">定时自动</span>` : `<span class="badge badge-gray">手动</span>`}</td>
                          <td>
                            <div style="display:flex;align-items:center;gap:6px;">
                              <span class="badge ${st.badge}">${esc(st.label)}</span>
                              <label class="toggle-inline toggle-compact">
                                <input type="checkbox" data-fl-toggle="${f.id}" ${f.enabled ? "checked" : ""} />
                                <span class="toggle-track"></span>
                              </label>
                            </div>
                          </td>
                          <td>
                            <div class="table-actions">
                              <button type="button" class="btn btn-outline btn-xs" data-fl-edit="${f.id}">编辑</button>
                              <button type="button" class="btn btn-outline-danger btn-xs" data-fl-del="${f.id}">删除</button>
                            </div>
                          </td>
                        </tr>`;
                      })
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelector("#erp-fl-acc")?.addEventListener("change", (e) => {
      erpState.flashAccountFilter = e.target.value;
      renderFlashSalesView();
    });
    root.querySelector("#erp-fl-status")?.addEventListener("change", (e) => {
      erpState.flashStatusFilter = e.target.value;
      renderFlashSalesView();
    });
    root.querySelector("#erp-btn-refresh-flash")?.addEventListener("click", () => renderFlashSalesView());
    root.querySelector("#erp-btn-add-flash")?.addEventListener("click", () => openFlashSaleModal(null));

    root.querySelectorAll("[data-fl-toggle]").forEach((cb) => {
      cb.addEventListener("change", async () => {
        try {
          await api(`/api/erp/flash-sales/${cb.dataset.flToggle}`, {
            method: "PATCH",
            body: { enabled: cb.checked, status: cb.checked ? "active" : "paused" },
          });
          toast(cb.checked ? "限时售已开启" : "限时售已暂停", "success");
          renderFlashSalesView();
        } catch (err) {
          cb.checked = !cb.checked;
          toast(`操作失败：${err.message}`, "error");
        }
      });
    });

    root.querySelectorAll("[data-fl-edit]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const item = erpState.flashSales.find((x) => String(x.id) === String(btn.dataset.flEdit));
        if (item) openFlashSaleModal(item);
      });
    });

    root.querySelectorAll("[data-fl-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const ok = await confirmDialog({
          title: "删除限时售活动",
          message: "确定删除该限时售活动吗？",
          confirmText: "确认删除",
          danger: true,
        });
        if (!ok) return;
        try {
          await api(`/api/erp/flash-sales/${btn.dataset.flDel}`, { method: "DELETE" });
          toast("已删除限时售活动", "success");
          renderFlashSalesView();
        } catch (err) {
          toast(`删除失败：${err.message}`, "error");
        }
      });
    });
  }

  function toDatetimeLocal(iso, fallbackOffsetHours = 0) {
    const d = iso ? new Date(iso) : new Date(Date.now() + fallbackOffsetHours * 3600 * 1000);
    if (Number.isNaN(d.getTime())) return "";
    const p = (x) => String(x).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
  }

  function openFlashSaleModal(existing) {
    const isEdit = Boolean(existing);
    const initAcc = existing?.account_id ?? erpState.accounts[0]?.id ?? "";
    openErpModal({
      title: isEdit ? `编辑限时售 · ${existing.title}` : "创建限时售活动",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group full-width">
            <label>活动名称 *</label>
            <input id="fl-title" class="form-input" value="${esc(existing?.title || "")}" placeholder="如：周末晚8点限时秒杀" />
          </div>
          <div class="form-group">
            <label>所属店铺 *</label>
            <select id="fl-acc" class="form-select" ${isEdit ? "disabled" : ""}>${accountOptionsHtml(initAcc, null)}</select>
          </div>
          <div class="form-group">
            <label>参与商品 *</label>
            <select id="fl-prod" class="form-select" ${isEdit ? "disabled" : ""}>${productOptionsHtml(existing?.product_id ?? "", initAcc, null)}</select>
          </div>
          <div class="form-group">
            <label>限时特惠价 (¥) *</label>
            <input id="fl-price" class="form-input" type="number" step="0.01" min="0.01" value="${existing?.flash_price ?? 9.9}" />
          </div>
          <div class="form-group">
            <label>限量份数 *</label>
            <input id="fl-quota" class="form-input" type="number" min="1" value="${existing?.quota ?? 20}" />
          </div>
          <div class="form-group">
            <label>开始时间 *</label>
            <input id="fl-start" class="form-input" type="datetime-local" value="${esc(toDatetimeLocal(existing?.start_time, 0))}" />
          </div>
          <div class="form-group">
            <label>结束时间 *</label>
            <input id="fl-end" class="form-input" type="datetime-local" value="${esc(toDatetimeLocal(existing?.end_time, 24))}" />
          </div>
          <div class="form-group full-width">
            <label class="erp-checkbox-pill">
              <input id="fl-auto-sch" type="checkbox" ${(existing?.auto_schedule ?? true) ? "checked" : ""} />
              <span>开启到点自动上架特惠价、结束自动恢复原价</span>
            </label>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="fl-save-btn">${isEdit ? "保存修改" : "创建活动"}</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#fl-acc")?.addEventListener("change", (e) => {
          modal.querySelector("#fl-prod").innerHTML = productOptionsHtml("", e.target.value, null);
        });
        modal.querySelector("#fl-save-btn")?.addEventListener("click", async () => {
          const startRaw = modal.querySelector("#fl-start").value;
          const endRaw = modal.querySelector("#fl-end").value;
          if (!startRaw || !endRaw) return toast("请选择开始与结束时间", "error");
          const startIso = new Date(startRaw).toISOString();
          const endIso = new Date(endRaw).toISOString();
          if (new Date(endIso) <= new Date(startIso)) return toast("结束时间必须晚于开始时间", "error");

          const flashPrice = Number(modal.querySelector("#fl-price").value);
          const quota = Number(modal.querySelector("#fl-quota").value);
          if (!(flashPrice > 0)) return toast("限时特惠价必须大于 0", "error");
          if (!Number.isInteger(quota) || quota < 1) return toast("限量份数必须为正整数", "error");

          try {
            if (isEdit) {
              await api(`/api/erp/flash-sales/${existing.id}`, {
                method: "PATCH",
                body: {
                  title: (modal.querySelector("#fl-title").value || "").trim() || existing.title,
                  flash_price: flashPrice,
                  start_time: startIso,
                  end_time: endIso,
                  quota,
                  auto_schedule: Boolean(modal.querySelector("#fl-auto-sch").checked),
                },
              });
              toast("限时售活动已更新", "success");
            } else {
              const accountId = Number(modal.querySelector("#fl-acc").value);
              const productId = Number(modal.querySelector("#fl-prod").value);
              if (!accountId || !productId) return toast("请选择店铺与商品", "error");
              await api("/api/erp/flash-sales", {
                method: "POST",
                body: {
                  title: (modal.querySelector("#fl-title").value || "").trim() || null,
                  account_id: accountId,
                  product_id: productId,
                  flash_price: flashPrice,
                  start_time: startIso,
                  end_time: endIso,
                  quota,
                  auto_schedule: Boolean(modal.querySelector("#fl-auto-sch").checked),
                  enabled: true,
                },
              });
              toast("限时售活动已创建", "success");
            }
            close();
            renderFlashSalesView();
          } catch (err) {
            toast(`保存失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 8. 激活码仓库 (cards / cards-* 6 子 Tab) ====================

  async function renderCardsView(subView = "cards-types") {
    const validSubs = ["cards-types", "cards-dispatch", "cards-bundles", "cards-templates", "cards-logs", "cards-recycle"];
    erpState.cardsSubTab = validSubs.includes(subView) ? subView : "cards-types";

    await ensureCoreData();
    const [types, bundles, templates, recycleList] = await Promise.all([
      api("/api/erp/cards/types").catch(() => []),
      api("/api/erp/cards/bundles").catch(() => []),
      api("/api/erp/cards/templates").catch(() => []),
      api("/api/erp/cards/codes?status=trashed&limit=200").catch(() => []),
    ]);
    erpState.cardTypes = Array.isArray(types) ? types : [];
    erpState.cardBundles = Array.isArray(bundles) ? bundles : [];
    erpState.cardTemplates = Array.isArray(templates) ? templates : [];
    erpState.cardRecycleCodes = Array.isArray(recycleList) ? recycleList : [];

    if (erpState.cardsSubTab === "cards-dispatch") {
      const codes = await api(
        `/api/erp/cards/codes${qs({
          card_type_id: erpState.cardCodeFilterTypeId,
          status: erpState.cardCodeFilterStatus,
          keyword: erpState.cardCodeKeyword,
          limit: 150,
        })}`
      ).catch(() => []);
      erpState.cardCodes = Array.isArray(codes) ? codes : [];
    } else if (erpState.cardsSubTab === "cards-logs") {
      const logs = await api(
        `/api/erp/cards/logs${qs({
          card_type_id: erpState.cardLogFilterTypeId,
          keyword: erpState.cardLogKeyword,
          limit: 100,
        })}`
      ).catch(() => []);
      erpState.cardLogs = Array.isArray(logs) ? logs : [];
    }

    const totalAvail = erpState.cardTypes.reduce((s, t) => s + Number(t.available || 0), 0);
    const subTabs = [
      { key: "cards-types", label: "卡种管理", count: erpState.cardTypes.length },
      { key: "cards-dispatch", label: "发货与激活码池", count: totalAvail },
      { key: "cards-bundles", label: "组合套餐", count: erpState.cardBundles.length },
      { key: "cards-templates", label: "发货模板", count: erpState.cardTemplates.length },
      { key: "cards-logs", label: "发卡记录", count: erpState.cardLogs.length || "" },
      { key: "cards-recycle", label: "回收站", count: erpState.cardRecycleCodes.length },
    ];

    const root = rootEl();
    if (!root) return;

    let bodyHtml = "";
    if (erpState.cardsSubTab === "cards-types") bodyHtml = buildCardsTypesHtml();
    else if (erpState.cardsSubTab === "cards-dispatch") bodyHtml = buildCardsDispatchHtml();
    else if (erpState.cardsSubTab === "cards-bundles") bodyHtml = buildCardsBundlesHtml();
    else if (erpState.cardsSubTab === "cards-templates") bodyHtml = buildCardsTemplatesHtml();
    else if (erpState.cardsSubTab === "cards-logs") bodyHtml = buildCardsLogsHtml();
    else bodyHtml = buildCardsRecycleHtml();

    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>激活码仓库</h2>
            <p>支持多卡种管理、批量去重导码、SQLite 事务原子扣发、多卡组合套餐、模板变量渲染与回收站恢复</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-outline btn-sm" id="erp-cards-refresh-btn">刷新仓库</button>
          </div>
        </div>

        <div class="erp-subtabs" role="tablist">
          ${subTabs
            .map(
              (t) => `
            <button type="button" class="erp-subtab ${erpState.cardsSubTab === t.key ? "active" : ""}" data-cards-sub="${t.key}">
              <span>${esc(t.label)}</span>
              ${t.count !== "" ? `<span class="erp-subtab-count">${t.count}</span>` : ""}
            </button>`
            )
            .join("")}
        </div>

        <div id="erp-cards-sub-body">${bodyHtml}</div>
      </div>
    `;

    root.querySelectorAll("[data-cards-sub]").forEach((btn) => {
      btn.addEventListener("click", () => {
        erpState.currentView = btn.dataset.cardsSub;
        renderCardsView(btn.dataset.cardsSub);
      });
    });
    root.querySelector("#erp-cards-refresh-btn")?.addEventListener("click", () => renderCardsView(erpState.cardsSubTab));

    bindCardsSubEvents(root);
  }

  function buildCardsTypesHtml() {
    const totalAll = erpState.cardTypes.reduce((s, t) => s + Number(t.total_count || 0), 0);
    const totalAvail = erpState.cardTypes.reduce((s, t) => s + Number(t.available || 0), 0);
    const totalUsed = erpState.cardTypes.reduce((s, t) => s + Number(t.used || 0), 0);
    const totalTrash = erpState.cardTypes.reduce((s, t) => s + Number(t.trashed || 0), 0);

    return `
      <div class="erp-container">
        <div class="erp-kpi-grid">
          <div class="erp-kpi-card kpi-blue"><span class="erp-kpi-label">卡种总数</span><strong class="erp-kpi-val">${erpState.cardTypes.length}</strong><span class="erp-kpi-sub">累计库存 ${totalAll} 枚</span></div>
          <div class="erp-kpi-card kpi-green"><span class="erp-kpi-label">当前可用</span><strong class="erp-kpi-val">${totalAvail}</strong><span class="erp-kpi-sub">可立即原子扣发</span></div>
          <div class="erp-kpi-card kpi-yellow"><span class="erp-kpi-label">累计已发</span><strong class="erp-kpi-val">${totalUsed}</strong><span class="erp-kpi-sub">已发货绑定买家订单</span></div>
          <div class="erp-kpi-card kpi-red"><span class="erp-kpi-label">回收站作废</span><strong class="erp-kpi-val">${totalTrash}</strong><span class="erp-kpi-sub">支持一键还原或清空</span></div>
        </div>

        <div class="erp-filter-bar">
          <span class="muted small">点击右侧按钮管理卡种或快速导入激活码</span>
          <button type="button" class="btn btn-accent btn-sm" id="erp-card-add-type">+ 新建卡种</button>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>卡种名称 / 分类</th>
                <th>关联商品</th>
                <th>面值 / 售价</th>
                <th>库存状态条（可用 / 已发 / 回收）</th>
                <th class="col-actions-wide">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.cardTypes.length === 0
                  ? `<tr><td colspan="5" class="empty-cell">暂无卡种，请先新建卡种</td></tr>`
                  : erpState.cardTypes
                      .map((t) => {
                        const tot = Math.max(1, Number(t.total_count || 0));
                        const pAvail = Math.round((Number(t.available || 0) / tot) * 100);
                        const pUsed = Math.round((Number(t.used || 0) / tot) * 100);
                        const pTrash = Math.round((Number(t.trashed || 0) / tot) * 100);
                        return `
                        <tr>
                          <td>
                            <strong>${esc(t.name)}</strong>
                            <div><span class="badge badge-gray">${esc(t.category || "默认分类")}</span></div>
                            ${t.description ? `<div class="muted small" style="margin-top:2px;">${esc(t.description)}</div>` : ""}
                          </td>
                          <td class="small">${t.product_title ? esc(t.product_title) : `<span class="muted">未绑定商品</span>`}</td>
                          <td class="erp-num"><strong>¥${money(t.price)}</strong></td>
                          <td>
                            <div class="erp-stock-bar">
                              <div class="erp-stock-track">
                                <div class="erp-stock-avail" style="width:${pAvail}%" title="可用 ${t.available}"></div>
                                <div class="erp-stock-used" style="width:${pUsed}%" title="已发 ${t.used}"></div>
                                <div class="erp-stock-trash" style="width:${pTrash}%" title="回收站 ${t.trashed}"></div>
                              </div>
                              <div class="erp-stock-nums">
                                <span class="erp-text-success">可用 ${t.available}</span>
                                <span>已发 ${t.used}</span>
                                <span class="erp-text-danger">回收 ${t.trashed}</span>
                              </div>
                            </div>
                          </td>
                          <td>
                            <div class="table-actions">
                              <button type="button" class="btn btn-accent btn-xs" data-ct-go-import="${t.id}">导入/发卡</button>
                              <button type="button" class="btn btn-outline btn-xs" data-ct-edit="${t.id}">编辑</button>
                              <button type="button" class="btn btn-outline-danger btn-xs" data-ct-del="${t.id}">删除</button>
                            </div>
                          </td>
                        </tr>`;
                      })
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function buildCardsDispatchHtml() {
    const typeOpts = erpState.cardTypes
      .map(
        (t) =>
          `<option value="${t.id}" ${String(erpState.cardImportTypeId || erpState.cardTypes[0]?.id) === String(t.id) ? "selected" : ""}>${esc(t.name)}（可用 ${t.available}）</option>`
      )
      .join("");
    const bundleOpts = erpState.cardBundles
      .map((b) => `<option value="${b.id}">${esc(b.name)}（含 ${(b.items || []).length} 种卡）</option>`)
      .join("");
    const tplOpts = [
      `<option value="">使用默认发货模板</option>`,
      ...erpState.cardTemplates.map((t) => `<option value="${t.id}">${esc(t.name)}${t.is_default ? " (默认)" : ""}</option>`),
    ].join("");
    const filterTypeOpts = [
      `<option value="">全部卡种</option>`,
      ...erpState.cardTypes.map(
        (t) => `<option value="${t.id}" ${String(erpState.cardCodeFilterTypeId) === String(t.id) ? "selected" : ""}>${esc(t.name)}</option>`
      ),
    ].join("");

    return `
      <div class="erp-container">
        <div class="erp-split-equal">
          <div class="erp-card">
            <div class="erp-card-head">
              <h3>批量粘贴逐行导入激活码</h3>
              <span class="erp-card-sub">自动过滤空行与重复码</span>
            </div>
            <div class="form-stack">
              <div class="form-grid">
                <div class="form-group">
                  <label>目标卡种 *</label>
                  <select id="cd-import-type" class="form-select form-select-sm">${typeOpts || `<option value="">请先创建卡种</option>`}</select>
                </div>
                <div class="form-group">
                  <label>批次号（可选）</label>
                  <input id="cd-import-batch" class="form-input form-input-sm" placeholder="留空自动生成批次号" />
                </div>
              </div>
              <div class="form-group">
                <label>逐行粘贴激活码（每行一条）*</label>
                <textarea id="cd-import-lines" class="form-textarea erp-mono" rows="5" placeholder="VIP-2026-AAAA-0001&#10;VIP-2026-BBBB-0002&#10;VIP-2026-CCCC-0003"></textarea>
              </div>
              <button type="button" class="btn btn-primary btn-sm" id="cd-import-submit">批量导入激活码</button>
            </div>
          </div>

          <div class="erp-card">
            <div class="erp-card-head">
              <h3>一键测试原子发卡</h3>
              <span class="erp-card-sub">SQLite 事务原子扣减防超发</span>
            </div>
            <div class="form-stack">
              <div class="form-grid">
                <div class="form-group">
                  <label>发卡方式</label>
                  <select id="cd-disp-mode" class="form-select form-select-sm">
                    <option value="type" ${erpState.cardDispatchMode === "type" ? "selected" : ""}>单卡种扣发</option>
                    <option value="bundle" ${erpState.cardDispatchMode === "bundle" ? "selected" : ""}>组合套餐扣发</option>
                  </select>
                </div>
                <div class="form-group">
                  <label>${erpState.cardDispatchMode === "bundle" ? "选择组合套餐 *" : "选择卡种 *"}</label>
                  ${
                    erpState.cardDispatchMode === "bundle"
                      ? `<select id="cd-disp-bundle" class="form-select form-select-sm">${bundleOpts || `<option value="">暂无组合套餐</option>`}</select>`
                      : `<select id="cd-disp-type" class="form-select form-select-sm">${typeOpts || `<option value="">请先创建卡种</option>`}</select>`
                  }
                </div>
                <div class="form-group">
                  <label>买家昵称 *</label>
                  <input id="cd-disp-buyer" class="form-input form-input-sm" value="测试买家小陈" />
                </div>
                <div class="form-group">
                  <label>数量 / 订单号</label>
                  <div class="input-with-btn">
                    <input id="cd-disp-qty" class="form-input form-input-sm" type="number" min="1" max="50" value="1" style="max-width:72px;" ${erpState.cardDispatchMode === "bundle" ? "disabled" : ""} />
                    <input id="cd-disp-order" class="form-input form-input-sm" placeholder="订单号(选填)" />
                  </div>
                </div>
                <div class="form-group full-width">
                  <label>套用发货模板</label>
                  <select id="cd-disp-tpl" class="form-select form-select-sm">${tplOpts}</select>
                </div>
              </div>
              <button type="button" class="btn btn-accent btn-sm" id="cd-disp-submit">执行原子发卡</button>
              ${
                erpState.cardLastDispatch
                  ? `
                <div class="erp-result-box is-success">
                  <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px;">
                    <strong>发卡成功 · ${(erpState.cardLastDispatch.card_codes || []).length} 枚</strong>
                    <button type="button" class="btn btn-outline btn-xs" id="cd-copy-last-disp">复制发卡文案</button>
                  </div>
                  <div class="erp-template-preview">${esc(erpState.cardLastDispatch.rendered_text)}</div>
                </div>`
                  : ""
              }
            </div>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>激活码池明细</h3>
            <div class="erp-filter-group">
              <select id="cd-pool-type" class="form-select form-select-sm">${filterTypeOpts}</select>
              <select id="cd-pool-status" class="form-select form-select-sm">
                <option value="available" ${erpState.cardCodeFilterStatus === "available" ? "selected" : ""}>可用库存</option>
                <option value="used" ${erpState.cardCodeFilterStatus === "used" ? "selected" : ""}>已发放</option>
                <option value="" ${erpState.cardCodeFilterStatus === "" ? "selected" : ""}>全部状态</option>
              </select>
              <input id="cd-pool-kw" class="form-input form-input-sm" type="search" placeholder="搜索码值/批次/买家..." value="${esc(erpState.cardCodeKeyword)}" />
              <button type="button" class="btn btn-primary btn-sm" id="cd-pool-search">查询</button>
            </div>
          </div>
          <div class="table-wrap-inner">
            <table class="data-table">
              <thead>
                <tr>
                  <th>卡种</th>
                  <th>激活码</th>
                  <th>批次号</th>
                  <th>状态</th>
                  <th>归属买家 / 订单号</th>
                  <th>时间</th>
                  <th class="col-actions">操作</th>
                </tr>
              </thead>
              <tbody>
                ${
                  erpState.cardCodes.length === 0
                    ? `<tr><td colspan="7" class="empty-cell">当前筛选条件下无激活码</td></tr>`
                    : erpState.cardCodes
                        .map((c) => {
                          const st = CARD_STATUS_META[c.status] || { label: c.status, badge: "badge-gray" };
                          return `
                          <tr>
                            <td><strong>${esc(c.card_type_name)}</strong></td>
                            <td><span class="erp-code-pill">${esc(c.code)}</span></td>
                            <td class="small muted erp-mono">${esc(c.batch_no || "-")}</td>
                            <td><span class="badge ${st.badge}">${esc(st.label)}</span></td>
                            <td class="small">${c.buyer_name ? `${esc(c.buyer_name)} · <span class="erp-mono">${esc(c.order_no || "-")}</span>` : `<span class="muted">-</span>`}</td>
                            <td class="small muted">${fmtTime(c.dispatched_at || c.created_at)}</td>
                            <td>
                              <div class="table-actions">
                                <button type="button" class="btn btn-ghost btn-xs" data-copy-code="${esc(c.code)}">复制</button>
                                ${
                                  c.status !== "trashed"
                                    ? `<button type="button" class="btn btn-outline-danger btn-xs" data-trash-code="${c.id}">作废</button>`
                                    : ""
                                }
                              </div>
                            </td>
                          </tr>`;
                        })
                        .join("")
                }
              </tbody>
            </table>
          </div>
        </div>
      </div>
    `;
  }

  function buildCardsBundlesHtml() {
    return `
      <div class="erp-container">
        <div class="erp-filter-bar">
          <span class="muted small">组合套餐可将多个卡种打包发货，买家下单一次扣发整套激活码</span>
          <button type="button" class="btn btn-accent btn-sm" id="erp-bundle-add-btn">+ 新建组合套餐</button>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>套餐名称</th>
                <th>关联商品</th>
                <th>包含卡种明细（所需数量 / 当前可用）</th>
                <th>创建时间</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.cardBundles.length === 0
                  ? `<tr><td colspan="5" class="empty-cell">暂无组合套餐</td></tr>`
                  : erpState.cardBundles
                      .map(
                        (b) => `
                    <tr>
                      <td>
                        <strong>${esc(b.name)}</strong>
                        ${b.description ? `<div class="muted small">${esc(b.description)}</div>` : ""}
                      </td>
                      <td class="small">${b.product_title ? esc(b.product_title) : `<span class="muted">通用套餐</span>`}</td>
                      <td>
                        <div class="erp-badge-list">
                          ${(b.items || [])
                            .map(
                              (it) =>
                                `<span class="badge ${it.available >= it.quantity ? "badge-green" : "badge-red"}">${esc(it.card_type_name)} &times;${it.quantity}（余 ${it.available}）</span>`
                            )
                            .join("")}
                        </div>
                      </td>
                      <td class="small muted">${fmtTime(b.created_at)}</td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-accent btn-xs" data-bundle-dispatch="${b.id}">去发卡</button>
                          <button type="button" class="btn btn-outline-danger btn-xs" data-bundle-del="${b.id}">删除</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function renderTemplatePreview(content) {
    return String(content || "")
      .replaceAll("{buyer_name}", "数码控阿杰")
      .replaceAll("{product_title}", "WPS 超级会员年卡兑换码")
      .replaceAll("{order_no}", "XY202612258888")
      .replaceAll("{card_code}", "VIP-2026-DEMO-8888");
  }

  function buildCardsTemplatesHtml() {
    const editing =
      erpState.cardTemplates.find((t) => Number(t.id) === Number(erpState.editingTemplateId)) || null;
    const initName = editing ? editing.name : "";
    const initContent = editing
      ? editing.content
      : "亲爱的 {buyer_name}，感谢购买【{product_title}】（订单号：{order_no}）！\n您的激活码如下：\n{card_code}\n如有问题随时联系客服~";
    const initDefault = editing ? editing.is_default : false;

    return `
      <div class="erp-split-grid">
        <div class="erp-card">
          <div class="erp-card-head">
            <h3>已有发货模板</h3>
            <button type="button" class="btn btn-ghost btn-xs" id="erp-tpl-new-btn">+ 新建模板</button>
          </div>
          <div class="form-stack">
            ${
              erpState.cardTemplates.length === 0
                ? `<div class="erp-empty">暂无模板，请在右侧新建</div>`
                : erpState.cardTemplates
                    .map(
                      (t) => `
                  <div class="erp-result-box ${editing && editing.id === t.id ? "is-warning" : ""}">
                    <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px;">
                      <div>
                        <strong>${esc(t.name)}</strong>
                        ${t.is_default ? `<span class="badge badge-green" style="margin-left:6px;">默认模板</span>` : ""}
                      </div>
                      <div class="table-actions">
                        <button type="button" class="btn btn-outline btn-xs" data-tpl-edit="${t.id}">编辑</button>
                        <button type="button" class="btn btn-outline-danger btn-xs" data-tpl-del="${t.id}">删除</button>
                      </div>
                    </div>
                    <div class="small muted" style="white-space:pre-wrap;">${esc(t.content)}</div>
                  </div>`
                    )
                    .join("")
            }
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>${editing ? `编辑模板 · ${esc(editing.name)}` : "新建发货模板"}</h3>
            <span class="erp-card-sub">点击下方变量芯片快速插入光标处</span>
          </div>
          <div class="form-stack">
            <div class="form-group">
              <label>模板名称 *</label>
              <input id="tpl-name" class="form-input" value="${esc(initName)}" placeholder="如：虚拟会员标准发卡模板" />
            </div>
            <div class="form-group">
              <label>插入动态变量</label>
              <div class="erp-chip-bar">
                ${TEMPLATE_VARS.map(
                  (v) =>
                    `<button type="button" class="erp-var-chip" data-insert-var="${esc(v.token)}" title="插入 ${esc(v.label)}">${esc(v.token)}</button>`
                ).join("")}
              </div>
            </div>
            <div class="form-group">
              <label>模板正文 *</label>
              <textarea id="tpl-content" class="form-textarea" rows="5">${esc(initContent)}</textarea>
            </div>
            <label class="erp-checkbox-pill">
              <input id="tpl-default" type="checkbox" ${initDefault ? "checked" : ""} />
              <span>设为仓库默认发货模板</span>
            </label>
            <div class="form-group">
              <label>实时渲染预览</label>
              <div class="erp-template-preview" id="tpl-live-preview">${esc(renderTemplatePreview(initContent))}</div>
            </div>
            <div class="form-actions">
              ${editing ? `<button type="button" class="btn btn-ghost btn-sm" id="tpl-cancel-edit">取消编辑</button>` : ""}
              <button type="button" class="btn btn-primary btn-sm" id="tpl-save-btn">${editing ? "保存模板修改" : "保存为新模板"}</button>
            </div>
          </div>
        </div>
      </div>
    `;
  }

  function buildCardsLogsHtml() {
    const filterTypeOpts = [
      `<option value="">全部卡种</option>`,
      ...erpState.cardTypes.map(
        (t) => `<option value="${t.id}" ${String(erpState.cardLogFilterTypeId) === String(t.id) ? "selected" : ""}>${esc(t.name)}</option>`
      ),
    ].join("");

    return `
      <div class="erp-container">
        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="cl-type-filter" class="form-select form-select-sm">${filterTypeOpts}</select>
            <input id="cl-kw" class="form-input form-input-sm" type="search" placeholder="搜索买家 / 订单号 / 激活码..." value="${esc(erpState.cardLogKeyword)}" />
            <button type="button" class="btn btn-primary btn-sm" id="cl-search-btn">筛选</button>
          </div>
          <span class="muted small">共 ${erpState.cardLogs.length} 条发卡流水</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>时间</th>
                <th>卡种 / 套餐</th>
                <th>买家与订单号</th>
                <th>发出激活码</th>
                <th>重发次数</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.cardLogs.length === 0
                  ? `<tr><td colspan="6" class="empty-cell">暂无发卡记录</td></tr>`
                  : erpState.cardLogs
                      .map(
                        (log) => `
                    <tr>
                      <td class="small muted erp-num">${fmtTime(log.created_at)}</td>
                      <td>
                        <strong>${esc(log.card_type_name)}</strong>
                        ${log.product_title ? `<div class="muted small">${esc(log.product_title)}</div>` : ""}
                      </td>
                      <td>
                        <div><strong>${esc(log.buyer_name)}</strong></div>
                        <div class="small muted erp-mono">${esc(log.order_no || "-")}</div>
                      </td>
                      <td>
                        <div class="erp-badge-list">
                          ${(log.card_codes || []).map((c) => `<span class="erp-code-pill">${esc(c)}</span>`).join("")}
                        </div>
                      </td>
                      <td class="erp-num">
                        <span class="badge ${log.resend_count > 0 ? "badge-amber" : "badge-gray"}">重发 ${log.resend_count || 0} 次</span>
                      </td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-outline btn-xs" data-log-preview="${log.id}">文案</button>
                          <button type="button" class="btn btn-accent btn-xs" data-log-resend="${log.id}">一键重发</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function buildCardsRecycleHtml() {
    return `
      <div class="erp-container">
        <div class="erp-filter-bar">
          <span class="muted small">回收站共 <strong>${erpState.cardRecycleCodes.length}</strong> 条作废激活码，可一键还原回可用库存或彻底销毁</span>
          <button type="button" class="btn btn-danger btn-sm" id="erp-recycle-empty-btn" ${erpState.cardRecycleCodes.length === 0 ? "disabled" : ""}>一键清空回收站</button>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>所属卡种</th>
                <th>激活码</th>
                <th>批次号</th>
                <th>作废时间</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.cardRecycleCodes.length === 0
                  ? `<tr><td colspan="5" class="empty-cell">回收站是空的</td></tr>`
                  : erpState.cardRecycleCodes
                      .map(
                        (c) => `
                    <tr>
                      <td><strong>${esc(c.card_type_name)}</strong></td>
                      <td><span class="erp-code-pill">${esc(c.code)}</span></td>
                      <td class="small muted erp-mono">${esc(c.batch_no || "-")}</td>
                      <td class="small muted">${fmtTime(c.trashed_at || c.created_at)}</td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-success btn-xs" data-rec-restore="${c.id}">一键还原</button>
                          <button type="button" class="btn btn-outline-danger btn-xs" data-rec-purge="${c.id}">彻底删除</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function bindCardsSubEvents(root) {
    const sub = erpState.cardsSubTab;

    if (sub === "cards-types") {
      root.querySelector("#erp-card-add-type")?.addEventListener("click", () => openCardTypeModal(null));
      root.querySelectorAll("[data-ct-go-import]").forEach((btn) => {
        btn.addEventListener("click", () => {
          erpState.cardImportTypeId = btn.dataset.ctGoImport;
          erpState.cardCodeFilterTypeId = btn.dataset.ctGoImport;
          erpState.currentView = "cards-dispatch";
          renderCardsView("cards-dispatch");
        });
      });
      root.querySelectorAll("[data-ct-edit]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const t = erpState.cardTypes.find((x) => String(x.id) === String(btn.dataset.ctEdit));
          if (t) openCardTypeModal(t);
        });
      });
      root.querySelectorAll("[data-ct-del]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "删除卡种",
            message: "删除卡种将一并清理其关联的激活码池，确定继续吗？",
            confirmText: "确认删除",
            danger: true,
          });
          if (!ok) return;
          try {
            await api(`/api/erp/cards/types/${btn.dataset.ctDel}`, { method: "DELETE" });
            toast("卡种已删除", "success");
            renderCardsView("cards-types");
          } catch (err) {
            toast(`删除失败：${err.message}`, "error");
          }
        });
      });
    } else if (sub === "cards-dispatch") {
      root.querySelector("#cd-import-type")?.addEventListener("change", (e) => {
        erpState.cardImportTypeId = e.target.value;
      });
      root.querySelector("#cd-import-submit")?.addEventListener("click", async () => {
        const typeId = Number(root.querySelector("#cd-import-type")?.value);
        const rawLines = (root.querySelector("#cd-import-lines")?.value || "").trim();
        const batchNo = (root.querySelector("#cd-import-batch")?.value || "").trim();
        if (!typeId) return toast("请先选择卡种", "error");
        if (!rawLines) return toast("请粘贴至少一行激活码", "error");
        try {
          const res = await api("/api/erp/cards/codes/batch-import", {
            method: "POST",
            body: { card_type_id: typeId, raw_lines: rawLines, batch_no: batchNo || null },
          });
          toast(`导入完成：成功 ${res.imported_count} 枚，去重跳过 ${res.duplicate_count} 枚`, "success");
          renderCardsView("cards-dispatch");
        } catch (err) {
          toast(`批量导入失败：${err.message}`, "error");
        }
      });

      root.querySelector("#cd-disp-mode")?.addEventListener("change", (e) => {
        erpState.cardDispatchMode = e.target.value;
        renderCardsView("cards-dispatch");
      });
      root.querySelector("#cd-disp-submit")?.addEventListener("click", async () => {
        const buyer = (root.querySelector("#cd-disp-buyer")?.value || "").trim();
        if (!buyer) return toast("请输入买家昵称", "error");
        const orderNo = (root.querySelector("#cd-disp-order")?.value || "").trim();
        const tplVal = root.querySelector("#cd-disp-tpl")?.value;
        const body = {
          buyer_name: buyer,
          order_no: orderNo || null,
          template_id: tplVal ? Number(tplVal) : null,
        };
        if (erpState.cardDispatchMode === "bundle") {
          const bid = Number(root.querySelector("#cd-disp-bundle")?.value);
          if (!bid) return toast("请选择组合套餐", "error");
          body.bundle_id = bid;
        } else {
          const tid = Number(root.querySelector("#cd-disp-type")?.value);
          if (!tid) return toast("请选择卡种", "error");
          body.card_type_id = tid;
          body.quantity = Math.max(1, Number(root.querySelector("#cd-disp-qty")?.value) || 1);
        }
        try {
          const log = await api("/api/erp/cards/dispatch", { method: "POST", body });
          erpState.cardLastDispatch = log;
          toast(`原子发卡成功，已扣发 ${(log.card_codes || []).length} 枚激活码`, "success");
          renderCardsView("cards-dispatch");
        } catch (err) {
          toast(`发卡失败：${err.message}`, "error");
        }
      });

      root.querySelector("#cd-copy-last-disp")?.addEventListener("click", () => {
        if (erpState.cardLastDispatch) {
          copyText(erpState.cardLastDispatch.rendered_text, "发卡文案已复制");
        }
      });

      root.querySelector("#cd-pool-type")?.addEventListener("change", (e) => {
        erpState.cardCodeFilterTypeId = e.target.value;
        renderCardsView("cards-dispatch");
      });
      root.querySelector("#cd-pool-status")?.addEventListener("change", (e) => {
        erpState.cardCodeFilterStatus = e.target.value;
        renderCardsView("cards-dispatch");
      });
      const searchCodes = () => {
        erpState.cardCodeKeyword = (root.querySelector("#cd-pool-kw")?.value || "").trim();
        renderCardsView("cards-dispatch");
      };
      root.querySelector("#cd-pool-search")?.addEventListener("click", searchCodes);
      root.querySelector("#cd-pool-kw")?.addEventListener("keydown", (e) => {
        if (e.key === "Enter") searchCodes();
      });

      root.querySelectorAll("[data-copy-code]").forEach((btn) => {
        btn.addEventListener("click", () => copyText(btn.dataset.copyCode, "激活码已复制"));
      });
      root.querySelectorAll("[data-trash-code]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          try {
            await api(`/api/erp/cards/codes/${btn.dataset.trashCode}`, { method: "DELETE" });
            toast("已移入回收站", "success");
            renderCardsView("cards-dispatch");
          } catch (err) {
            toast(`操作失败：${err.message}`, "error");
          }
        });
      });
    } else if (sub === "cards-bundles") {
      root.querySelector("#erp-bundle-add-btn")?.addEventListener("click", openCreateBundleModal);
      root.querySelectorAll("[data-bundle-dispatch]").forEach((btn) => {
        btn.addEventListener("click", () => {
          erpState.cardDispatchMode = "bundle";
          erpState.currentView = "cards-dispatch";
          renderCardsView("cards-dispatch");
        });
      });
      root.querySelectorAll("[data-bundle-del]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "删除组合套餐",
            message: "确定删除这个组合套餐吗？（不会删除已导入的卡密库存）",
            confirmText: "确认删除",
            danger: true,
          });
          if (!ok) return;
          try {
            await api(`/api/erp/cards/bundles/${btn.dataset.bundleDel}`, { method: "DELETE" });
            toast("组合套餐已删除", "success");
            renderCardsView("cards-bundles");
          } catch (err) {
            toast(`删除失败：${err.message}`, "error");
          }
        });
      });
    } else if (sub === "cards-templates") {
      const ta = root.querySelector("#tpl-content");
      const previewEl = root.querySelector("#tpl-live-preview");
      ta?.addEventListener("input", () => {
        if (previewEl) previewEl.textContent = renderTemplatePreview(ta.value);
      });
      root.querySelectorAll("[data-insert-var]").forEach((btn) => {
        btn.addEventListener("click", () => {
          if (!ta) return;
          const token = btn.dataset.insertVar;
          const start = ta.selectionStart ?? ta.value.length;
          const end = ta.selectionEnd ?? ta.value.length;
          ta.value = ta.value.slice(0, start) + token + ta.value.slice(end);
          ta.focus();
          ta.selectionStart = ta.selectionEnd = start + token.length;
          if (previewEl) previewEl.textContent = renderTemplatePreview(ta.value);
        });
      });
      root.querySelector("#erp-tpl-new-btn")?.addEventListener("click", () => {
        erpState.editingTemplateId = null;
        renderCardsView("cards-templates");
      });
      root.querySelector("#tpl-cancel-edit")?.addEventListener("click", () => {
        erpState.editingTemplateId = null;
        renderCardsView("cards-templates");
      });
      root.querySelectorAll("[data-tpl-edit]").forEach((btn) => {
        btn.addEventListener("click", () => {
          erpState.editingTemplateId = Number(btn.dataset.tplEdit);
          renderCardsView("cards-templates");
        });
      });
      root.querySelectorAll("[data-tpl-del]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "删除发货模板",
            message: "确定删除该发货模板吗？",
            confirmText: "确认删除",
            danger: true,
          });
          if (!ok) return;
          try {
            await api(`/api/erp/cards/templates/${btn.dataset.tplDel}`, { method: "DELETE" });
            if (String(erpState.editingTemplateId) === String(btn.dataset.tplDel)) erpState.editingTemplateId = null;
            toast("发货模板已删除", "success");
            renderCardsView("cards-templates");
          } catch (err) {
            toast(`删除失败：${err.message}`, "error");
          }
        });
      });
      root.querySelector("#tpl-save-btn")?.addEventListener("click", async () => {
        const name = (root.querySelector("#tpl-name")?.value || "").trim();
        const content = (root.querySelector("#tpl-content")?.value || "").trim();
        const isDefault = Boolean(root.querySelector("#tpl-default")?.checked);
        if (!name || !content) return toast("请填写模板名称和正文", "error");
        try {
          if (erpState.editingTemplateId) {
            await api(`/api/erp/cards/templates/${erpState.editingTemplateId}`, {
              method: "PATCH",
              body: { name, content, is_default: isDefault },
            });
            toast("发货模板已更新", "success");
          } else {
            await api("/api/erp/cards/templates", {
              method: "POST",
              body: { name, content, is_default: isDefault },
            });
            toast("发货模板已创建", "success");
          }
          erpState.editingTemplateId = null;
          renderCardsView("cards-templates");
        } catch (err) {
          toast(`保存失败：${err.message}`, "error");
        }
      });
    } else if (sub === "cards-logs") {
      root.querySelector("#cl-type-filter")?.addEventListener("change", (e) => {
        erpState.cardLogFilterTypeId = e.target.value;
        renderCardsView("cards-logs");
      });
      const doSearchLogs = () => {
        erpState.cardLogKeyword = (root.querySelector("#cl-kw")?.value || "").trim();
        renderCardsView("cards-logs");
      };
      root.querySelector("#cl-search-btn")?.addEventListener("click", doSearchLogs);
      root.querySelector("#cl-kw")?.addEventListener("keydown", (e) => {
        if (e.key === "Enter") doSearchLogs();
      });
      root.querySelectorAll("[data-log-preview]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const log = erpState.cardLogs.find((x) => String(x.id) === String(btn.dataset.logPreview));
          if (!log) return;
          openErpModal({
            title: `发卡文案 · ${log.buyer_name}`,
            size: "sm",
            bodyHtml: `<div class="erp-template-preview">${esc(log.rendered_text)}</div>`,
            footerHtml: `
              <button type="button" class="btn btn-outline btn-sm" id="cl-modal-copy">复制文案</button>
              <button type="button" class="btn btn-primary btn-sm" data-erp-modal-close>关闭</button>
            `,
            onMount: (m) => {
              m.querySelector("#cl-modal-copy")?.addEventListener("click", () => copyText(log.rendered_text, "发卡文案已复制"));
            },
          });
        });
      });
      root.querySelectorAll("[data-log-resend]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          try {
            const updated = await api(`/api/erp/cards/logs/${btn.dataset.logResend}/resend`, { method: "POST" });
            await copyText(updated.rendered_text || "", `已重发（第 ${updated.resend_count} 次）并复制文案`);
            renderCardsView("cards-logs");
          } catch (err) {
            toast(`重发失败：${err.message}`, "error");
          }
        });
      });
    } else if (sub === "cards-recycle") {
      root.querySelectorAll("[data-rec-restore]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          try {
            await api(`/api/erp/cards/recycle/${btn.dataset.recRestore}/restore`, { method: "POST" });
            toast("激活码已还原至可用库存", "success");
            renderCardsView("cards-recycle");
          } catch (err) {
            toast(`还原失败：${err.message}`, "error");
          }
        });
      });
      root.querySelectorAll("[data-rec-purge]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "彻底删除激活码",
            message: "彻底删除后无法找回，确定继续吗？",
            confirmText: "彻底删除",
            danger: true,
          });
          if (!ok) return;
          try {
            await api(`/api/erp/cards/recycle/${btn.dataset.recPurge}`, { method: "DELETE" });
            toast("已彻底删除", "success");
            renderCardsView("cards-recycle");
          } catch (err) {
            toast(`删除失败：${err.message}`, "error");
          }
        });
      });
      root.querySelector("#erp-recycle-empty-btn")?.addEventListener("click", async () => {
        const ok = await confirmDialog({
          title: "清空回收站",
          message: `确定彻底清空回收站中的全部 ${erpState.cardRecycleCodes.length} 枚作废激活码吗？`,
          confirmText: "全部清空",
          danger: true,
        });
        if (!ok) return;
        try {
          const res = await api("/api/erp/cards/recycle/empty", { method: "DELETE" });
          toast(`已清空回收站，共删除 ${res.deleted_count} 条记录`, "success");
          renderCardsView("cards-recycle");
        } catch (err) {
          toast(`清空失败：${err.message}`, "error");
        }
      });
    }
  }

  function openCardTypeModal(existing) {
    const isEdit = Boolean(existing);
    openErpModal({
      title: isEdit ? `编辑卡种 · ${existing.name}` : "新建卡种",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group full-width">
            <label>卡种名称 *</label>
            <input id="ct-name" class="form-input" value="${esc(existing?.name || "")}" placeholder="如：WPS 超级会员月卡" />
          </div>
          <div class="form-group">
            <label>分类标签</label>
            <input id="ct-cat" class="form-input" value="${esc(existing?.category || "会员卡密")}" placeholder="如：会员卡密 / 软件授权" />
          </div>
          <div class="form-group">
            <label>参考面值 / 售价 (¥)</label>
            <input id="ct-price" class="form-input" type="number" step="0.01" min="0" value="${existing?.price ?? 9.9}" />
          </div>
          <div class="form-group full-width">
            <label>绑定商品（可选）</label>
            <select id="ct-prod" class="form-select">${productOptionsHtml(existing?.product_id ?? "", "", "暂不绑定商品")}</select>
          </div>
          <div class="form-group full-width">
            <label>说明备注</label>
            <textarea id="ct-desc" class="form-textarea" rows="2">${esc(existing?.description || "")}</textarea>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="ct-save-btn">${isEdit ? "保存修改" : "创建卡种"}</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#ct-save-btn")?.addEventListener("click", async () => {
          const name = (modal.querySelector("#ct-name").value || "").trim();
          if (!name) return toast("请输入卡种名称", "error");
          const prodVal = modal.querySelector("#ct-prod").value;
          const body = {
            name,
            category: (modal.querySelector("#ct-cat").value || "").trim() || "默认分类",
            price: Number(modal.querySelector("#ct-price").value) || 0,
            product_id: prodVal ? Number(prodVal) : null,
            description: (modal.querySelector("#ct-desc").value || "").trim(),
          };
          try {
            if (isEdit) {
              await api(`/api/erp/cards/types/${existing.id}`, { method: "PATCH", body });
              toast("卡种已更新", "success");
            } else {
              await api("/api/erp/cards/types", { method: "POST", body });
              toast("卡种已创建", "success");
            }
            close();
            renderCardsView("cards-types");
          } catch (err) {
            toast(`保存失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  function openCreateBundleModal() {
    if (erpState.cardTypes.length === 0) {
      toast("请先创建至少一个卡种", "error");
      return;
    }
    const itemsHtml = erpState.cardTypes
      .map(
        (t) => `
      <div class="erp-check-item">
        <input type="checkbox" data-bnd-type="${t.id}" />
        <div class="erp-check-item-main">
          <div class="erp-check-item-title">${esc(t.name)}</div>
          <div class="erp-check-item-meta"><span>当前可用 ${t.available} 枚</span></div>
        </div>
        <input type="number" min="1" max="20" value="1" data-bnd-qty="${t.id}" class="form-input form-input-xs" style="width:68px;" />
      </div>`
      )
      .join("");

    openErpModal({
      title: "新建多卡组合套餐",
      bodyHtml: `
        <div class="form-stack">
          <div class="form-group">
            <label>套餐名称 *</label>
            <input id="bnd-name" class="form-input" placeholder="如：影音+网盘双会员超值组合" />
          </div>
          <div class="form-group">
            <label>关联商品（可选）</label>
            <select id="bnd-prod" class="form-select">${productOptionsHtml("", "", "暂不绑定商品")}</select>
          </div>
          <div class="form-group">
            <label>勾选包含的卡种及每次扣发数量 *</label>
            <div class="erp-checklist">${itemsHtml}</div>
          </div>
          <div class="form-group">
            <label>套餐备注</label>
            <input id="bnd-desc" class="form-input" placeholder="可选说明" />
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="bnd-save-btn">创建组合套餐</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#bnd-save-btn")?.addEventListener("click", async () => {
          const name = (modal.querySelector("#bnd-name").value || "").trim();
          if (!name) return toast("请输入套餐名称", "error");
          const items = [];
          modal.querySelectorAll("[data-bnd-type]:checked").forEach((cb) => {
            const id = Number(cb.dataset.bndType);
            const qty = Math.max(1, Number(modal.querySelector(`[data-bnd-qty="${id}"]`)?.value) || 1);
            items.push({ card_type_id: id, quantity: qty });
          });
          if (items.length === 0) return toast("请至少勾选 1 个卡种", "error");
          const prodVal = modal.querySelector("#bnd-prod").value;
          try {
            await api("/api/erp/cards/bundles", {
              method: "POST",
              body: {
                name,
                product_id: prodVal ? Number(prodVal) : null,
                items,
                description: (modal.querySelector("#bnd-desc").value || "").trim(),
                enabled: true,
              },
            });
            close();
            toast("组合套餐已创建", "success");
            renderCardsView("cards-bundles");
          } catch (err) {
            toast(`创建失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 9. 闲鱼分销 · 找货 (dist-sources) ====================

  async function renderDistSourcesView() {
    await ensureCoreData();
    const [allSources, filtered] = await Promise.all([
      api("/api/erp/distribution/sources"),
      erpState.distSourceCategory || erpState.distSourceKeyword
        ? api(
            `/api/erp/distribution/sources${qs({
              category: erpState.distSourceCategory,
              keyword: erpState.distSourceKeyword,
            })}`
          )
        : Promise.resolve(null),
    ]);
    const full = Array.isArray(allSources) ? allSources : [];
    erpState.distSources = filtered !== null ? (Array.isArray(filtered) ? filtered : []) : full;

    const categories = Array.from(new Set(full.map((s) => s.category).filter(Boolean)));
    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>闲鱼分销 · 选品找货市场</h2>
            <p>甄选高毛利数字商品与精选货源，支持自定义加价率一键铺货至任意闲鱼店铺商品库</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-outline btn-sm" id="erp-dist-add-source">+ 录入自定义货源</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-dist-refresh">刷新</button>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <button type="button" class="status-tab ${erpState.distSourceCategory === "" ? "active" : ""}" data-dist-cat="">全部货源</button>
            ${categories
              .map(
                (cat) =>
                  `<button type="button" class="status-tab ${erpState.distSourceCategory === cat ? "active" : ""}" data-dist-cat="${esc(cat)}">${esc(cat)}</button>`
              )
              .join("")}
          </div>
          <div class="erp-filter-group">
            <input id="erp-dist-kw" class="form-input form-input-sm" type="search" placeholder="搜索货源标题 / 供应商..." value="${esc(erpState.distSourceKeyword)}" />
            <button type="button" class="btn btn-primary btn-sm" id="erp-dist-search">搜索</button>
          </div>
        </div>

        ${
          erpState.distSources.length === 0
            ? `<div class="erp-empty">暂无匹配的分销货源</div>`
            : `<div class="erp-dist-grid">
                ${erpState.distSources
                  .map((s) => {
                    const estProfit = Math.max(0, Number(s.suggested_price || 0) - Number(s.supply_price || 0));
                    return `
                    <article class="erp-dist-card">
                      <div class="erp-dist-head">
                        <span class="badge badge-amber">${esc(s.category || "精选货源")}</span>
                        <span class="badge badge-blue">${esc(s.image_badge || "热销")}</span>
                      </div>
                      <h4 class="erp-dist-title">${esc(s.title)}</h4>
                      <p class="erp-dist-desc">${esc(s.description || "支持自动发货与稳定售后保障")}</p>
                      <div class="erp-dist-pricing">
                        <div class="erp-dist-price-cell">
                          <span>供货底价</span>
                          <strong class="price-cost">¥${money(s.supply_price)}</strong>
                        </div>
                        <div class="erp-dist-price-cell">
                          <span>建议零售</span>
                          <strong>¥${money(s.suggested_price)}</strong>
                        </div>
                        <div class="erp-dist-price-cell">
                          <span>预估毛利</span>
                          <strong class="price-profit">+¥${money(estProfit)}</strong>
                        </div>
                      </div>
                      <div class="erp-dist-foot">
                        <div class="small muted">
                          <div>${esc(s.supplier_name || "官方严选")}</div>
                          <div class="erp-num">库存 ${s.stock} · 已铺 ${s.picked_count || 0} 次</div>
                        </div>
                        <button type="button" class="btn btn-accent btn-sm" data-dist-pick="${s.id}">一键加价铺货</button>
                      </div>
                    </article>`;
                  })
                  .join("")}
              </div>`
        }
      </div>
    `;

    root.querySelectorAll("[data-dist-cat]").forEach((btn) => {
      btn.addEventListener("click", () => {
        erpState.distSourceCategory = btn.dataset.distCat;
        renderDistSourcesView();
      });
    });
    const doSearch = () => {
      erpState.distSourceKeyword = (root.querySelector("#erp-dist-kw")?.value || "").trim();
      renderDistSourcesView();
    };
    root.querySelector("#erp-dist-search")?.addEventListener("click", doSearch);
    root.querySelector("#erp-dist-kw")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") doSearch();
    });
    root.querySelector("#erp-dist-refresh")?.addEventListener("click", () => renderDistSourcesView());
    root.querySelector("#erp-dist-add-source")?.addEventListener("click", openCreateDistSourceModal);

    root.querySelectorAll("[data-dist-pick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const src = erpState.distSources.find((x) => String(x.id) === String(btn.dataset.distPick));
        if (src) openPickDistModal(src);
      });
    });
  }

  function openPickDistModal(source) {
    const defaultMarkup =
      source.supply_price > 0
        ? Math.max(10, Math.round(((source.suggested_price - source.supply_price) / source.supply_price) * 100))
        : 30;
    const calcPrice = (pct) => Math.max(0.01, Number(source.supply_price || 0) * (1 + Number(pct || 0) / 100));

    openErpModal({
      title: `一键加价铺货 · ${source.title}`,
      bodyHtml: `
        <div class="erp-result-box">
          <div>供货底价：<strong class="erp-text-amber">¥${money(source.supply_price)}</strong> · 建议零售价：<strong>¥${money(source.suggested_price)}</strong></div>
          <div class="small muted" style="margin-top:3px;">供应商：${esc(source.supplier_name || "-")} · 可用库存 ${source.stock} 件</div>
        </div>
        <div class="form-grid">
          <div class="form-group full-width">
            <label>铺货目标闲鱼店铺 *</label>
            <select id="pk-acc" class="form-select">${accountOptionsHtml(erpState.accounts[0]?.id || "", null)}</select>
          </div>
          <div class="form-group">
            <label>加价率 (%)</label>
            <input id="pk-markup" class="form-input" type="number" step="1" min="0" value="${defaultMarkup}" />
          </div>
          <div class="form-group">
            <label>最终售价 (¥，修改则按此定价)</label>
            <input id="pk-sale-price" class="form-input" type="number" step="0.01" min="0.01" value="${money(calcPrice(defaultMarkup))}" />
          </div>
          <div class="form-group full-width">
            <label>自定义商品标题</label>
            <input id="pk-title" class="form-input" value="${esc(source.title)}" />
          </div>
          <div class="form-group">
            <label>上架库存</label>
            <input id="pk-stock" class="form-input" type="number" min="1" value="${Math.min(99, Math.max(1, source.stock || 20))}" />
          </div>
          <div class="form-group align-end">
            <div class="erp-result-box is-success small" id="pk-profit-tip">预计每单净赚 ¥${money(calcPrice(defaultMarkup) - source.supply_price)}</div>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-accent btn-sm" id="pk-confirm-btn">立即铺货到本店商品库</button>
      `,
      onMount: (modal, close) => {
        const markupEl = modal.querySelector("#pk-markup");
        const priceEl = modal.querySelector("#pk-sale-price");
        const tipEl = modal.querySelector("#pk-profit-tip");
        const syncProfit = () => {
          const sp = Number(priceEl.value) || 0;
          tipEl.textContent = `预计每单净赚 ¥${money(sp - Number(source.supply_price || 0))}`;
        };
        markupEl?.addEventListener("input", () => {
          priceEl.value = money(calcPrice(markupEl.value));
          syncProfit();
        });
        priceEl?.addEventListener("input", syncProfit);

        modal.querySelector("#pk-confirm-btn")?.addEventListener("click", async () => {
          const targetAccountId = Number(modal.querySelector("#pk-acc").value);
          const salePrice = Number(priceEl.value);
          if (!targetAccountId) return toast("请选择目标店铺", "error");
          if (!(salePrice > 0)) return toast("售价必须大于 0", "error");
          try {
            const res = await api("/api/erp/distribution/pick", {
              method: "POST",
              body: {
                source_id: source.id,
                target_account_id: targetAccountId,
                markup_percent: Number(markupEl.value) || 0,
                sale_price: salePrice,
                custom_title: (modal.querySelector("#pk-title").value || "").trim() || null,
                stock: Math.max(1, Number(modal.querySelector("#pk-stock").value) || 10),
              },
            });
            close();
            toast(`已成功铺货到「${accountNameById(targetAccountId)}」，商品 #${res.product?.id}`, "success");
            notifyHostRefresh();
            renderDistSourcesView();
          } catch (err) {
            toast(`铺货失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  function openCreateDistSourceModal() {
    openErpModal({
      title: "录入自定义分销货源",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group full-width">
            <label>货源商品标题 *</label>
            <input id="ds-title" class="form-input" placeholder="如：高清视频剪辑素材全套合集" />
          </div>
          <div class="form-group">
            <label>商品分类</label>
            <input id="ds-cat" class="form-input" value="虚拟资源" />
          </div>
          <div class="form-group">
            <label>供应商名称</label>
            <input id="ds-supplier" class="form-input" value="优选合作供应链" />
          </div>
          <div class="form-group">
            <label>供货底价 (¥) *</label>
            <input id="ds-supply-price" class="form-input" type="number" step="0.01" min="0.01" value="9.90" />
          </div>
          <div class="form-group">
            <label>建议零售价 (¥)</label>
            <input id="ds-suggested" class="form-input" type="number" step="0.01" min="0.01" value="19.90" />
          </div>
          <div class="form-group">
            <label>货源库存</label>
            <input id="ds-stock" class="form-input" type="number" min="1" value="500" />
          </div>
          <div class="form-group">
            <label>推荐徽章</label>
            <input id="ds-badge" class="form-input" value="高毛利" />
          </div>
          <div class="form-group full-width">
            <label>自动发货文案</label>
            <input id="ds-delivery" class="form-input" placeholder="拍下自动发送的网盘/兑换说明" />
          </div>
          <div class="form-group full-width">
            <label>货源描述</label>
            <textarea id="ds-desc" class="form-textarea" rows="2"></textarea>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="ds-save-btn">保存货源</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#ds-save-btn")?.addEventListener("click", async () => {
          const title = (modal.querySelector("#ds-title").value || "").trim();
          const supplyPrice = Number(modal.querySelector("#ds-supply-price").value);
          if (!title || !(supplyPrice > 0)) return toast("请填写货源标题与有效供货底价", "error");
          try {
            await api("/api/erp/distribution/sources", {
              method: "POST",
              body: {
                title,
                category: (modal.querySelector("#ds-cat").value || "").trim() || "精选货源",
                supplier_name: (modal.querySelector("#ds-supplier").value || "").trim() || "合作供应链",
                supply_price: supplyPrice,
                suggested_price: Number(modal.querySelector("#ds-suggested").value) || supplyPrice * 1.3,
                stock: Math.max(1, Number(modal.querySelector("#ds-stock").value) || 100),
                image_badge: (modal.querySelector("#ds-badge").value || "").trim() || "热销",
                delivery_content: (modal.querySelector("#ds-delivery").value || "").trim(),
                description: (modal.querySelector("#ds-desc").value || "").trim(),
              },
            });
            close();
            toast("自定义分销货源已录入", "success");
            renderDistSourcesView();
          } catch (err) {
            toast(`录入失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 10. 闲鱼分销 · 供货 (dist-supplies) ====================

  async function renderDistSuppliesView() {
    await ensureCoreData(true);
    const list = await api(`/api/erp/distribution/supplies${qs({ account_id: erpState.distSupplyAccountFilter })}`);
    erpState.distSupplies = Array.isArray(list) ? list : [];

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>闲鱼分销 · 我的供货源</h2>
            <p>将本店高转化商品一键发布到分销供货池，配置供货底价、佣金比例与分销库存</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-accent btn-sm" id="erp-btn-add-supply">+ 发布本店商品为供货源</button>
            <button type="button" class="btn btn-outline btn-sm" id="erp-btn-refresh-supply">刷新</button>
          </div>
        </div>

        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="erp-sup-acc" class="form-select form-select-sm">${accountOptionsHtml(erpState.distSupplyAccountFilter, "全部店铺")}</select>
          </div>
          <span class="muted small">当前供货中 ${erpState.distSupplies.length} 件商品</span>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>所属店铺 / 商品</th>
                <th>本店零售价</th>
                <th>分销供货底价</th>
                <th>佣金率</th>
                <th>可分销库存</th>
                <th>状态</th>
                <th class="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.distSupplies.length === 0
                  ? `<tr><td colspan="7" class="empty-cell">暂无供货商品，点击右上角将本店商品设为供货源</td></tr>`
                  : erpState.distSupplies
                      .map(
                        (s) => `
                    <tr>
                      <td>
                        <div><span class="badge badge-gray">${esc(s.account_name || accountNameById(s.account_id))}</span></div>
                        <div class="prod-title-cell" style="margin-top:4px;">${esc(s.product_title)}</div>
                        ${s.description ? `<div class="muted small">${esc(s.description)}</div>` : ""}
                      </td>
                      <td class="erp-num">¥${money(s.retail_price)}</td>
                      <td class="erp-num erp-text-amber">¥${money(s.supply_price)}</td>
                      <td class="erp-num"><span class="badge badge-green">${Number(s.commission_rate || 0).toFixed(1)}%</span></td>
                      <td class="erp-num">${s.stock}</td>
                      <td><span class="badge badge-green">${esc(s.status === "active" ? "供货中" : s.status)}</span></td>
                      <td>
                        <button type="button" class="btn btn-outline-danger btn-xs" data-sup-del="${s.id}">取消供货</button>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;

    root.querySelector("#erp-sup-acc")?.addEventListener("change", (e) => {
      erpState.distSupplyAccountFilter = e.target.value;
      renderDistSuppliesView();
    });
    root.querySelector("#erp-btn-refresh-supply")?.addEventListener("click", () => renderDistSuppliesView());
    root.querySelector("#erp-btn-add-supply")?.addEventListener("click", openCreateSupplyModal);

    root.querySelectorAll("[data-sup-del]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const ok = await confirmDialog({
          title: "取消分销供货",
          message: "确定将该商品从供货清单中移除吗？",
          confirmText: "确认移除",
          danger: true,
        });
        if (!ok) return;
        try {
          await api(`/api/erp/distribution/supplies/${btn.dataset.supDel}`, { method: "DELETE" });
          toast("已移除供货源", "success");
          renderDistSuppliesView();
        } catch (err) {
          toast(`操作失败：${err.message}`, "error");
        }
      });
    });
  }

  function openCreateSupplyModal() {
    if (erpState.products.length === 0) {
      toast("暂无本店商品可发布，请先在商品管理中添加商品", "error");
      return;
    }
    const firstProd = erpState.products[0];
    openErpModal({
      title: "发布本店商品为分销供货源",
      bodyHtml: `
        <div class="form-grid">
          <div class="form-group full-width">
            <label>选择本店商品 *</label>
            <select id="sup-prod" class="form-select">${productOptionsHtml(firstProd.id, "", null)}</select>
          </div>
          <div class="form-group">
            <label>供货底价 (¥) *</label>
            <input id="sup-price" class="form-input" type="number" step="0.01" min="0.01" value="${money(Math.max(1, firstProd.price * 0.7))}" />
          </div>
          <div class="form-group">
            <label>分销佣金率 (%)</label>
            <input id="sup-comm" class="form-input" type="number" step="0.5" min="0" max="90" value="15" />
          </div>
          <div class="form-group">
            <label>供货库存</label>
            <input id="sup-stock" class="form-input" type="number" min="1" value="${Math.max(1, firstProd.stock || 50)}" />
          </div>
          <div class="form-group full-width">
            <label>供货说明</label>
            <textarea id="sup-desc" class="form-textarea" rows="2" placeholder="如：支持 24 小时自动发货，售后无忧"></textarea>
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="sup-save-btn">发布供货</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#sup-prod")?.addEventListener("change", (e) => {
          const p = erpState.products.find((x) => String(x.id) === String(e.target.value));
          if (!p) return;
          modal.querySelector("#sup-price").value = money(Math.max(0.01, p.price * 0.7));
          modal.querySelector("#sup-stock").value = Math.max(1, p.stock || 50);
        });
        modal.querySelector("#sup-save-btn")?.addEventListener("click", async () => {
          const productId = Number(modal.querySelector("#sup-prod").value);
          const supplyPrice = Number(modal.querySelector("#sup-price").value);
          if (!productId || !(supplyPrice > 0)) return toast("请选择商品并填写有效供货底价", "error");
          try {
            await api("/api/erp/distribution/supplies", {
              method: "POST",
              body: {
                product_id: productId,
                supply_price: supplyPrice,
                commission_rate: Number(modal.querySelector("#sup-comm").value) || 0,
                stock: Math.max(1, Number(modal.querySelector("#sup-stock").value) || 10),
                description: (modal.querySelector("#sup-desc").value || "").trim(),
              },
            });
            close();
            toast("已发布为分销供货源", "success");
            renderDistSuppliesView();
          } catch (err) {
            toast(`发布失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  // ==================== 11. 开放平台 (open-apps/docs/logs/settings/whitelist) ====================

  async function renderOpenPlatformView(subView = "open-apps") {
    const validSubs = ["open-apps", "open-docs", "open-logs", "open-settings", "open-whitelist"];
    erpState.openSubTab = validSubs.includes(subView) ? subView : "open-apps";

    if (erpState.openSubTab === "open-apps") {
      const apps = await api("/api/erp/open/apps").catch(() => []);
      erpState.openApps = Array.isArray(apps) ? apps : [];
    } else if (erpState.openSubTab === "open-docs") {
      erpState.openDocs = await api("/api/erp/open/docs").catch(() => null);
    } else if (erpState.openSubTab === "open-logs") {
      const logs = await api(
        `/api/audit-logs${qs({ category: "external_api", level: erpState.openLogLevel, limit: 150 })}`
      ).catch(() => []);
      erpState.openLogs = Array.isArray(logs) ? logs : [];
    } else if (erpState.openSubTab === "open-settings") {
      erpState.openWebhook = await api("/api/erp/open/webhook").catch(() => null);
    } else if (erpState.openSubTab === "open-whitelist") {
      erpState.openIpWhitelist = await api("/api/erp/open/ip-whitelist").catch(() => null);
    }

    const subTabs = [
      { key: "open-apps", label: "开放应用" },
      { key: "open-docs", label: "API 文档" },
      { key: "open-logs", label: "调用日志" },
      { key: "open-settings", label: "Webhook 设置" },
      { key: "open-whitelist", label: "IP 白名单" },
    ];

    let bodyHtml = "";
    if (erpState.openSubTab === "open-apps") bodyHtml = buildOpenAppsHtml();
    else if (erpState.openSubTab === "open-docs") bodyHtml = buildOpenDocsHtml();
    else if (erpState.openSubTab === "open-logs") bodyHtml = buildOpenLogsHtml();
    else if (erpState.openSubTab === "open-settings") bodyHtml = buildOpenSettingsHtml();
    else bodyHtml = buildOpenWhitelistHtml();

    const root = rootEl();
    if (!root) return;
    root.innerHTML = `
      <div class="erp-container">
        <div class="erp-header">
          <div class="erp-header-title">
            <h2>开放平台</h2>
            <p>面向第三方 ERP、机器人与企业自研系统的应用密钥、交互式 API 文档、Webhook 签名推送与 IP 白名单</p>
          </div>
          <div class="erp-header-actions">
            <button type="button" class="btn btn-outline btn-sm" id="erp-open-refresh-btn">刷新</button>
          </div>
        </div>

        <div class="erp-subtabs" role="tablist">
          ${subTabs
            .map(
              (t) =>
                `<button type="button" class="erp-subtab ${erpState.openSubTab === t.key ? "active" : ""}" data-open-sub="${t.key}">${esc(t.label)}</button>`
            )
            .join("")}
        </div>

        <div>${bodyHtml}</div>
      </div>
    `;

    root.querySelectorAll("[data-open-sub]").forEach((btn) => {
      btn.addEventListener("click", () => {
        erpState.currentView = btn.dataset.openSub;
        renderOpenPlatformView(btn.dataset.openSub);
      });
    });
    root.querySelector("#erp-open-refresh-btn")?.addEventListener("click", () =>
      renderOpenPlatformView(erpState.openSubTab)
    );

    bindOpenPlatformSubEvents(root);
  }

  function buildOpenAppsHtml() {
    return `
      <div class="erp-container">
        <div class="erp-filter-bar">
          <span class="muted small">已创建 <strong>${erpState.openApps.length}</strong> 个开放应用（AppSecret 仅在创建或轮换时明文展示一次）</span>
          <button type="button" class="btn btn-accent btn-sm" id="erp-open-create-app">+ 创建开放应用</button>
        </div>

        <div class="table-card">
          <table class="data-table">
            <thead>
              <tr>
                <th>应用名称</th>
                <th>AppID / AppSecret</th>
                <th>授权权限范围</th>
                <th>调用统计</th>
                <th>启停</th>
                <th class="col-actions-wide">操作</th>
              </tr>
            </thead>
            <tbody>
              ${
                erpState.openApps.length === 0
                  ? `<tr><td colspan="6" class="empty-cell">暂无开放应用，点击右上角创建</td></tr>`
                  : erpState.openApps
                      .map(
                        (a) => `
                    <tr>
                      <td>
                        <strong>${esc(a.name)}</strong>
                        ${a.remark ? `<div class="muted small">${esc(a.remark)}</div>` : ""}
                      </td>
                      <td>
                        <div style="display:flex;align-items:center;gap:6px;">
                          <span class="erp-code-pill">${esc(a.app_id)}</span>
                          <button type="button" class="btn btn-ghost btn-xs" data-copy-appid="${esc(a.app_id)}">复制</button>
                        </div>
                        <div class="muted small erp-mono" style="margin-top:3px;">Secret: ${esc(a.app_secret_masked)}</div>
                      </td>
                      <td>
                        <div class="erp-badge-list">
                          ${(a.scopes || []).map((sc) => `<span class="badge badge-blue">${esc(sc)}</span>`).join("")}
                        </div>
                      </td>
                      <td class="erp-num small">
                        <div>累计 <strong>${a.call_count || 0}</strong> 次</div>
                        <div class="muted">${a.last_called_at ? fmtTime(a.last_called_at) : "尚未调用"}</div>
                      </td>
                      <td>
                        <label class="toggle-inline toggle-compact">
                          <input type="checkbox" data-app-toggle="${a.id}" ${a.enabled ? "checked" : ""} />
                          <span class="toggle-track"></span>
                        </label>
                      </td>
                      <td>
                        <div class="table-actions">
                          <button type="button" class="btn btn-outline btn-xs" data-app-rotate="${a.id}">轮换密钥</button>
                          <button type="button" class="btn btn-outline-danger btn-xs" data-app-del="${a.id}">删除</button>
                        </div>
                      </td>
                    </tr>`
                      )
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function buildOpenDocsHtml() {
    const docs = erpState.openDocs;
    if (!docs) return `<div class="erp-empty">加载开放平台文档失败，请点击刷新重试</div>`;
    const headers = docs.auth?.headers || [];
    const events = docs.webhook_events || [];
    const endpoints = docs.endpoints || [];

    return `
      <div class="erp-container">
        <div class="erp-card">
          <div class="erp-card-head">
            <h3>${esc(docs.title || "开放平台 API 文档")} <span class="badge badge-amber">${esc(docs.version || "v1.0")}</span></h3>
            <span class="erp-code-pill">${esc(docs.base_url || window.location.origin)}</span>
          </div>
          <div class="small muted">鉴权方案：<strong>${esc(docs.auth?.scheme || "")}</strong> · ${esc(docs.auth?.ip_whitelist_note || "")}</div>
          <div class="table-wrap-inner">
            <table class="data-table">
              <thead><tr><th>请求头 Header</th><th>是否必填</th><th>说明</th></tr></thead>
              <tbody>
                ${headers
                  .map(
                    (h) => `
                  <tr>
                    <td><span class="erp-code-pill">${esc(h.name)}</span></td>
                    <td>${h.required ? `<span class="badge badge-red">必填</span>` : `<span class="badge badge-gray">可选</span>`}</td>
                    <td class="small">${esc(h.description)}</td>
                  </tr>`
                  )
                  .join("")}
              </tbody>
            </table>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>核心接口目录与一键复制 cURL</h3>
            <span class="erp-card-sub">共 ${endpoints.length} 个开放端点</span>
          </div>
          <div class="erp-doc-list">
            ${endpoints
              .map((ep, idx) => {
                const mCls = `m-${String(ep.method || "get").toLowerCase()}`;
                return `
                <div class="erp-doc-endpoint">
                  <div class="erp-doc-endpoint-head">
                    <div class="erp-doc-endpoint-left">
                      <span class="erp-method-badge ${mCls}">${esc(ep.method)}</span>
                      <code class="erp-mono"><strong>${esc(ep.path)}</strong></code>
                      <span class="badge badge-gray">${esc(ep.group || "")}</span>
                      ${ep.scope ? `<span class="badge badge-blue">${esc(ep.scope)}</span>` : ""}
                    </div>
                    <button type="button" class="btn btn-outline btn-xs" data-doc-copy-curl="${idx}">复制 curl</button>
                  </div>
                  <div class="erp-doc-endpoint-body">
                    <div class="small">${esc(ep.summary)}</div>
                    <pre class="erp-pre-compact">${esc(ep.sample_curl || "")}</pre>
                  </div>
                </div>`;
              })
              .join("")}
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head"><h3>Webhook 订阅事件清单</h3></div>
          <div class="erp-badge-list">
            ${events.map((ev) => `<span class="chip"><strong class="erp-mono">${esc(ev.event)}</strong> · ${esc(ev.description)}</span>`).join("")}
          </div>
        </div>
      </div>
    `;
  }

  function buildOpenLogsHtml() {
    const kw = erpState.openLogKeyword.toLowerCase();
    const rows = erpState.openLogs.filter((l) => {
      if (!kw) return true;
      return (
        String(l.message || "").toLowerCase().includes(kw) ||
        String(l.detail_json || "").toLowerCase().includes(kw)
      );
    });

    return `
      <div class="erp-container">
        <div class="erp-filter-bar">
          <div class="erp-filter-group">
            <select id="ol-level" class="form-select form-select-sm">
              <option value="" ${erpState.openLogLevel === "" ? "selected" : ""}>全部级别</option>
              <option value="info" ${erpState.openLogLevel === "info" ? "selected" : ""}>Info</option>
              <option value="warn" ${erpState.openLogLevel === "warn" ? "selected" : ""}>Warn</option>
              <option value="error" ${erpState.openLogLevel === "error" ? "selected" : ""}>Error</option>
            </select>
            <input id="ol-kw" class="form-input form-input-sm" type="search" placeholder="搜索应用、Webhook 或错误关键字..." value="${esc(erpState.openLogKeyword)}" />
          </div>
          <span class="muted small">开放平台外部 API 审计流水（共 ${rows.length} 条）</span>
        </div>

        <div class="table-card">
          <table class="data-table audit-table">
            <thead>
              <tr>
                <th>时间</th>
                <th>级别</th>
                <th>调用摘要</th>
                <th class="col-actions">详情</th>
              </tr>
            </thead>
            <tbody>
              ${
                rows.length === 0
                  ? `<tr><td colspan="4" class="empty-cell">暂无开放平台调用日志</td></tr>`
                  : rows
                      .map((l) => {
                        const expanded = erpState.openLogExpandedIds.has(l.id);
                        const lvlBadge =
                          l.level === "error" ? "badge-red" : l.level === "warn" ? "badge-amber" : "badge-blue";
                        return `
                        <tr>
                          <td class="audit-time">${fmtTime(l.created_at)}</td>
                          <td><span class="badge ${lvlBadge}">${esc(l.level || "info")}</span></td>
                          <td class="audit-msg">${esc(l.message)}</td>
                          <td>
                            ${
                              l.detail_json
                                ? `<button type="button" class="btn btn-ghost btn-xs" data-ol-toggle="${l.id}">${expanded ? "收起" : "JSON"}</button>`
                                : `<span class="muted small">-</span>`
                            }
                          </td>
                        </tr>
                        ${
                          expanded && l.detail_json
                            ? `<tr class="audit-detail-row"><td colspan="4"><pre class="audit-detail-pre">${esc(l.detail_json)}</pre></td></tr>`
                            : ""
                        }`;
                      })
                      .join("")
              }
            </tbody>
          </table>
        </div>
      </div>
    `;
  }

  function buildOpenSettingsHtml() {
    const wh = erpState.openWebhook || {
      enabled: false,
      url: "",
      signing_secret_masked: "",
      has_secret: false,
      events: [],
      available_events: [],
      timeout_ms: 5000,
      retry_count: 3,
    };
    const testRes = erpState.openWebhookTestResult;

    return `
      <div class="erp-split-grid">
        <div class="erp-card">
          <div class="erp-card-head">
            <h3>Webhook 回调配置</h3>
            <label class="toggle-inline">
              <input type="checkbox" id="wh-enabled" ${wh.enabled ? "checked" : ""} />
              <span class="toggle-track"></span>
              <span class="toggle-label">${wh.enabled ? "已开启推送" : "已停用"}</span>
            </label>
          </div>
          <div class="form-stack">
            <div class="form-group">
              <label>回调接收 URL（仅支持 http:// 或 https://）*</label>
              <input id="wh-url" class="form-input" value="${esc(wh.url || "")}" placeholder="https://your-server.example.com/xianyu/webhook" />
            </div>
            <div class="form-group">
              <label>HMAC-SHA256 签名密钥（留空保持现有密钥不变）</label>
              <input id="wh-secret" class="form-input erp-mono" type="password" placeholder="${wh.has_secret ? `已配置：${wh.signing_secret_masked}` : "输入自定义签名密钥"}" />
            </div>
            <div class="form-grid">
              <div class="form-group">
                <label>超时时间 (ms)</label>
                <input id="wh-timeout" class="form-input" type="number" min="1000" max="30000" value="${wh.timeout_ms || 5000}" />
              </div>
              <div class="form-group">
                <label>失败重试次数</label>
                <input id="wh-retry" class="form-input" type="number" min="0" max="10" value="${wh.retry_count ?? 3}" />
              </div>
            </div>
            <div class="form-group">
              <label>订阅事件勾选</label>
              <div class="erp-checkbox-grid">
                ${(wh.available_events || [])
                  .map(
                    (ev) => `
                  <label class="erp-checkbox-pill">
                    <input type="checkbox" data-wh-event="${esc(ev)}" ${(wh.events || []).includes(ev) ? "checked" : ""} />
                    <span class="erp-mono small">${esc(ev)}</span>
                  </label>`
                  )
                  .join("")}
              </div>
            </div>
            <div class="form-actions">
              <button type="button" class="btn btn-outline btn-sm" id="wh-test-btn">一键测试回调</button>
              <button type="button" class="btn btn-primary btn-sm" id="wh-save-btn">保存 Webhook 配置</button>
            </div>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>测试回调与 HMAC-SHA256 签名验证</h3>
            <span class="erp-card-sub">安全离线签名演练，不阻塞超时</span>
          </div>
          ${
            testRes
              ? `
            <div class="erp-result-box is-success">
              <div><strong>${esc(testRes.message || "测试成功")}</strong></div>
              <div class="small" style="margin-top:4px;">目标地址：<code>${esc(testRes.target_url)}</code></div>
              <div class="small">事件：<strong>${esc(testRes.event)}</strong> · 算法：<strong>${esc(testRes.signature_algorithm)}</strong></div>
            </div>
            <div class="form-group">
              <label>生成签名请求头</label>
              <pre class="erp-pre-compact">${esc(JSON.stringify(testRes.headers || {}, null, 2))}</pre>
            </div>
            <div class="form-group">
              <label>样例 Payload JSON</label>
              <pre class="erp-pre-compact">${esc(JSON.stringify(testRes.payload || {}, null, 2))}</pre>
            </div>`
              : `<div class="erp-empty">点击左侧「一键测试回调」按钮，立即校验 URL 并生成标准 HMAC-SHA256 签名请求头与样例报文</div>`
          }
        </div>
      </div>
    `;
  }

  function buildOpenWhitelistHtml() {
    const wl = erpState.openIpWhitelist || { enabled: false, ips: [], updated_at: "" };
    const ipsText = (wl.ips || []).join("\n");

    return `
      <div class="erp-split-grid">
        <div class="erp-card">
          <div class="erp-card-head">
            <h3>IP 白名单访问控制</h3>
            <label class="toggle-inline">
              <input type="checkbox" id="ipwl-enabled" ${wl.enabled ? "checked" : ""} />
              <span class="toggle-track"></span>
              <span class="toggle-label">${wl.enabled ? "已开启白名单拦截" : "未开启"}</span>
            </label>
          </div>
          <div class="form-stack">
            <div class="form-group">
              <label>允许调用开放接口的 IP / CIDR 列表（每行一条，支持 IPv4 / IPv6 / CIDR）</label>
              <textarea id="ipwl-lines" class="form-textarea erp-mono" rows="8" placeholder="127.0.0.1&#10;::1&#10;192.168.1.0/24">${esc(ipsText)}</textarea>
            </div>
            <div class="erp-chip-bar">
              <button type="button" class="erp-var-chip" data-ipwl-add="127.0.0.1">+ 127.0.0.1</button>
              <button type="button" class="erp-var-chip" data-ipwl-add="::1">+ ::1</button>
              <button type="button" class="erp-var-chip" data-ipwl-add="192.168.1.0/24">+ 192.168.1.0/24</button>
            </div>
            <div class="form-actions">
              <button type="button" class="btn btn-primary btn-sm" id="ipwl-save-btn">保存白名单配置</button>
            </div>
          </div>
        </div>

        <div class="erp-card">
          <div class="erp-card-head">
            <h3>当前生效白名单</h3>
            <span class="erp-card-sub">更新于 ${fmtTime(wl.updated_at)}</span>
          </div>
          <div class="erp-result-box ${wl.enabled ? "is-success" : ""}">
            当前状态：<strong>${wl.enabled ? "强制校验白名单 IP" : "已关闭（允许任意来源调用）"}</strong>
          </div>
          <div class="erp-badge-list">
            ${
              (wl.ips || []).length === 0
                ? `<span class="muted small">暂未配置白名单 IP</span>`
                : (wl.ips || []).map((ip) => `<span class="erp-code-pill">${esc(ip)}</span>`).join("")
            }
          </div>
        </div>
      </div>
    `;
  }

  function bindOpenPlatformSubEvents(root) {
    const sub = erpState.openSubTab;

    if (sub === "open-apps") {
      root.querySelector("#erp-open-create-app")?.addEventListener("click", openCreateOpenAppModal);
      root.querySelectorAll("[data-copy-appid]").forEach((btn) => {
        btn.addEventListener("click", () => copyText(btn.dataset.copyAppid, "AppID 已复制"));
      });
      root.querySelectorAll("[data-app-toggle]").forEach((cb) => {
        cb.addEventListener("change", async () => {
          try {
            await api(`/api/erp/open/apps/${cb.dataset.appToggle}`, {
              method: "PATCH",
              body: { enabled: cb.checked },
            });
            toast(cb.checked ? "开放应用已启用" : "开放应用已禁用", "success");
          } catch (err) {
            cb.checked = !cb.checked;
            toast(`操作失败：${err.message}`, "error");
          }
        });
      });
      root.querySelectorAll("[data-app-rotate]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "轮换应用密钥",
            message: "轮换后旧 AppSecret 将立即失效，确定生成新密钥吗？",
            confirmText: "确认轮换",
            danger: true,
          });
          if (!ok) return;
          try {
            const res = await api(`/api/erp/open/apps/${btn.dataset.appRotate}`, {
              method: "PATCH",
              body: { rotate_secret: true },
            });
            showAppSecretOnceModal(res.name, res.app_id, res.new_app_secret);
            renderOpenPlatformView("open-apps");
          } catch (err) {
            toast(`轮换失败：${err.message}`, "error");
          }
        });
      });
      root.querySelectorAll("[data-app-del]").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const ok = await confirmDialog({
            title: "删除开放应用",
            message: "删除后使用该 AppID 的外部调用将立刻失效，确定删除吗？",
            confirmText: "确认删除",
            danger: true,
          });
          if (!ok) return;
          try {
            await api(`/api/erp/open/apps/${btn.dataset.appDel}`, { method: "DELETE" });
            toast("开放应用已删除", "success");
            renderOpenPlatformView("open-apps");
          } catch (err) {
            toast(`删除失败：${err.message}`, "error");
          }
        });
      });
    } else if (sub === "open-docs") {
      root.querySelectorAll("[data-doc-copy-curl]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const ep = (erpState.openDocs?.endpoints || [])[Number(btn.dataset.docCopyCurl)];
          if (ep?.sample_curl) copyText(ep.sample_curl, "cURL 示例命令已复制");
        });
      });
    } else if (sub === "open-logs") {
      root.querySelector("#ol-level")?.addEventListener("change", (e) => {
        erpState.openLogLevel = e.target.value;
        renderOpenPlatformView("open-logs");
      });
      root.querySelector("#ol-kw")?.addEventListener("input", (e) => {
        erpState.openLogKeyword = e.target.value;
        renderOpenPlatformView("open-logs");
      });
      root.querySelectorAll("[data-ol-toggle]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const id = Number(btn.dataset.olToggle);
          if (erpState.openLogExpandedIds.has(id)) erpState.openLogExpandedIds.delete(id);
          else erpState.openLogExpandedIds.add(id);
          renderOpenPlatformView("open-logs");
        });
      });
    } else if (sub === "open-settings") {
      const collectWh = () => {
        const events = [];
        root.querySelectorAll("[data-wh-event]:checked").forEach((cb) => events.push(cb.dataset.whEvent));
        return {
          enabled: Boolean(root.querySelector("#wh-enabled")?.checked),
          url: (root.querySelector("#wh-url")?.value || "").trim(),
          signing_secret: (root.querySelector("#wh-secret")?.value || "").trim() || null,
          timeout_ms: Number(root.querySelector("#wh-timeout")?.value) || 5000,
          retry_count: Number(root.querySelector("#wh-retry")?.value) || 0,
          events,
        };
      };
      root.querySelector("#wh-save-btn")?.addEventListener("click", async () => {
        const body = collectWh();
        if (!body.url) return toast("请输入 Webhook 回调 URL", "error");
        try {
          erpState.openWebhook = await api("/api/erp/open/webhook", { method: "PUT", body });
          toast("Webhook 配置已保存", "success");
          renderOpenPlatformView("open-settings");
        } catch (err) {
          toast(`保存失败：${err.message}`, "error");
        }
      });
      root.querySelector("#wh-test-btn")?.addEventListener("click", async () => {
        const body = collectWh();
        try {
          erpState.openWebhookTestResult = await api("/api/erp/open/webhook/test", {
            method: "POST",
            body: {
              event: body.events[0] || "order.paid",
              url: body.url || null,
              signing_secret: body.signing_secret || null,
            },
          });
          toast("Webhook 测试签名生成成功", "success");
          renderOpenPlatformView("open-settings");
        } catch (err) {
          toast(`测试失败：${err.message}`, "error");
        }
      });
    } else if (sub === "open-whitelist") {
      root.querySelectorAll("[data-ipwl-add]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const ta = root.querySelector("#ipwl-lines");
          if (!ta) return;
          const ip = btn.dataset.ipwlAdd;
          const lines = ta.value
            .split(/\r?\n/)
            .map((s) => s.trim())
            .filter(Boolean);
          if (!lines.includes(ip)) lines.push(ip);
          ta.value = lines.join("\n");
        });
      });
      root.querySelector("#ipwl-save-btn")?.addEventListener("click", async () => {
        const enabled = Boolean(root.querySelector("#ipwl-enabled")?.checked);
        const ips = (root.querySelector("#ipwl-lines")?.value || "")
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter(Boolean);
        try {
          erpState.openIpWhitelist = await api("/api/erp/open/ip-whitelist", {
            method: "PUT",
            body: { enabled, ips },
          });
          toast("IP 白名单已保存", "success");
          renderOpenPlatformView("open-whitelist");
        } catch (err) {
          toast(`保存失败：${err.message}`, "error");
        }
      });
    }
  }

  function openCreateOpenAppModal() {
    openErpModal({
      title: "创建开放平台应用",
      bodyHtml: `
        <div class="form-stack">
          <div class="form-group">
            <label>应用名称 *</label>
            <input id="oa-name" class="form-input" placeholder="如：ERP 订单同步与自动发卡机器人" />
          </div>
          <div class="form-group">
            <label>授权权限范围</label>
            <div class="erp-checkbox-grid">
              ${OPEN_SCOPES.map(
                (s) => `
                <label class="erp-checkbox-pill">
                  <input type="checkbox" data-oa-scope="${esc(s.key)}" ${["orders:read", "products:read", "cards:dispatch"].includes(s.key) ? "checked" : ""} />
                  <span>${esc(s.label)}</span>
                </label>`
              ).join("")}
            </div>
          </div>
          <div class="form-group">
            <label>应用备注</label>
            <input id="oa-remark" class="form-input" placeholder="记录对接系统或负责人" />
          </div>
        </div>
      `,
      footerHtml: `
        <button type="button" class="btn btn-ghost btn-sm" data-erp-modal-close>取消</button>
        <button type="button" class="btn btn-primary btn-sm" id="oa-create-btn">立即创建</button>
      `,
      onMount: (modal, close) => {
        modal.querySelector("#oa-create-btn")?.addEventListener("click", async () => {
          const name = (modal.querySelector("#oa-name").value || "").trim();
          if (!name) return toast("请输入应用名称", "error");
          const scopes = [];
          modal.querySelectorAll("[data-oa-scope]:checked").forEach((cb) => scopes.push(cb.dataset.oaScope));
          try {
            const res = await api("/api/erp/open/apps", {
              method: "POST",
              body: {
                name,
                scopes,
                remark: (modal.querySelector("#oa-remark").value || "").trim(),
                enabled: true,
              },
            });
            close();
            showAppSecretOnceModal(res.name, res.app_id, res.app_secret);
            renderOpenPlatformView("open-apps");
          } catch (err) {
            toast(`创建应用失败：${err.message}`, "error");
          }
        });
      },
    });
  }

  function showAppSecretOnceModal(name, appId, appSecret) {
    openErpModal({
      title: `应用凭证（仅本次明文展示）· ${name}`,
      bodyHtml: `
        <div class="erp-secret-banner">
          <div class="erp-secret-banner-title">请立刻复制并妥善保存 AppSecret，关闭弹窗后系统将仅显示脱敏摘要！</div>
          <div class="erp-secret-row">
            <div><span class="muted small">AppID</span><br /><code>${esc(appId)}</code></div>
            <button type="button" class="btn btn-outline btn-xs" id="sec-copy-id">复制 AppID</button>
          </div>
          <div class="erp-secret-row">
            <div><span class="muted small">AppSecret</span><br /><code>${esc(appSecret || "")}</code></div>
            <button type="button" class="btn btn-accent btn-xs" id="sec-copy-secret">复制 AppSecret</button>
          </div>
        </div>
      `,
      footerHtml: `<button type="button" class="btn btn-primary btn-sm" data-erp-modal-close>我已保存</button>`,
      onMount: (m) => {
        m.querySelector("#sec-copy-id")?.addEventListener("click", () => copyText(appId, "AppID 已复制"));
        m.querySelector("#sec-copy-secret")?.addEventListener("click", () => copyText(appSecret, "AppSecret 已复制"));
      },
    });
  }

  // ==================== 统一路由入口与 WS 事件联动 ====================

  async function render(viewName) {
    const target = String(viewName || erpState.currentView || "refunds").replace(/^erp:/, "");
    erpState.currentView = target;
    const seq = ++erpState.renderSeq;
    const root = rootEl();
    if (!root) return;

    if (!root.innerHTML.trim()) {
      root.innerHTML = `<div class="erp-loading">正在加载业务模块...</div>`;
    }

    try {
      if (target === "refunds") await renderRefundsView();
      else if (target === "migrate") await renderMigrateView();
      else if (target === "purchase-limits") await renderPurchaseLimitsView();
      else if (target === "reports") await renderReportsView();
      else if (target === "blacklist") await renderBlacklistView();
      else if (target === "worry-free") await renderWorryFreeView();
      else if (target === "flash-sales") await renderFlashSalesView();
      else if (target === "cards" || target.startsWith("cards-")) {
        await renderCardsView(target === "cards" ? erpState.cardsSubTab : target);
      } else if (target === "dist-sources") await renderDistSourcesView();
      else if (target === "dist-supplies") await renderDistSuppliesView();
      else if (target.startsWith("open-")) await renderOpenPlatformView(target);
      else await renderRefundsView();
    } catch (err) {
      if (seq !== erpState.renderSeq) return;
      root.innerHTML = `
        <div class="erp-empty">
          <div>加载模块「${esc(target)}」失败：${esc(err.message)}</div>
          <div style="margin-top:10px;">
            <button type="button" class="btn btn-primary btn-sm" id="erp-retry-render">重新加载</button>
          </div>
        </div>
      `;
      root.querySelector("#erp-retry-render")?.addEventListener("click", () => render(target));
    }
  }

  function isActivePanel() {
    const panel = document.getElementById("tab-erp-view");
    return Boolean(panel && panel.classList.contains("active"));
  }

  function refreshIfActive() {
    if (!isActivePanel()) return;
    render(erpState.currentView);
  }

  function handleWsEvent(evt) {
    if (!evt || !isActivePanel()) return;
    const type = evt.event || evt.type || "";
    const relevant = ["erp_updated", "order_updated", "product_updated", "buyer_updated", "audit_log_created"];
    if (!relevant.includes(type)) return;
    if (document.getElementById("erp-dynamic-modal")) return;
    clearTimeout(erpState.wsDebounceTimer);
    erpState.wsDebounceTimer = setTimeout(() => {
      refreshIfActive();
    }, 350);
  }

  window.ErpModule = {
    render,
    refreshIfActive,
    handleWsEvent,
  };
})();
