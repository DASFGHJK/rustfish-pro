/* Goofish / Xianyu Native WKWebView Bidirectional Bridge (Zero External Dependencies)
 * Injected via wry WebViewBuilder::with_initialization_script on account windows.
 * Activates only on goofish.com / taobao.com origins.
 */
(function () {
  'use strict';

  try {
    var host = String((window.location && window.location.hostname) || '').toLowerCase();
    if (!/(^|\.)(goofish|taobao)\.com$/.test(host)) {
      return;
    }
    if (window.__XYHUB_BRIDGE_INSTALLED__ || window.__XGJ_BRIDGE_INSTALLED__) {
      return;
    }
    window.__XYHUB_BRIDGE_INSTALLED__ = true;
    window.__XGJ_BRIDGE_INSTALLED__ = true;
  } catch (_guardErr) {
    return;
  }

  var MTOP_APP_KEY = '34839810';
  var MTOP_ACCOUNT_SITE = 'xianyu';

  var state = {
    loginInfo: {
      logged_in: false,
      nick: '',
      uid: '',
      avatar: '',
      lastReportedKey: '',
      lastReportedAt: 0
    },
    productCache: Object.create(null),
    sessionMetaMap: Object.create(null),
    wsConvCache: Object.create(null),
    wsMsgCache: Object.create(null),
    wsReqMap: Object.create(null),
    wsReqOrder: [],
    seenLiveMessages: Object.create(null),
    convLastSummary: Object.create(null),
    convLastUnread: Object.create(null),
    imBaselineReady: false,
    productReportTimer: null,
    chatReportTimer: null,
    imObserver: null,
    imMutationTimer: null
  };

  function postToRust(obj) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(JSON.stringify(obj));
        return true;
      }
    } catch (_e) {}
    return false;
  }

  function safeStr(val) {
    if (val === null || val === undefined) return '';
    return String(val).trim();
  }

  function getCookie(name) {
    try {
      var raw = String(document.cookie || '');
      if (!raw) return '';
      var parts = raw.split(';');
      for (var i = 0; i < parts.length; i++) {
        var idx = parts[i].indexOf('=');
        if (idx <= 0) continue;
        var k = parts[i].slice(0, idx).trim();
        if (k === name) {
          return decodeURIComponent(parts[i].slice(idx + 1).trim());
        }
      }
    } catch (_e) {}
    return '';
  }

  function sleep(ms) {
    return new Promise(function (resolve) {
      setTimeout(resolve, ms);
    });
  }

  // Lightweight RFC 1321 MD5 (UTF-8 aware) for fallback direct mtop signing
  function md5(input) {
    function utf8Encode(str) {
      try {
        return unescape(encodeURIComponent(str));
      } catch (_e) {
        return str;
      }
    }
    function add(x, y) {
      var lsw = (x & 0xffff) + (y & 0xffff);
      var msw = (x >> 16) + (y >> 16) + (lsw >> 16);
      return (msw << 16) | (lsw & 0xffff);
    }
    function rol(num, cnt) {
      return (num << cnt) | (num >>> (32 - cnt));
    }
    function cmn(q, a, b, x, s, t) {
      return add(rol(add(add(a, q), add(x, t)), s), b);
    }
    function ff(a, b, c, d, x, s, t) {
      return cmn((b & c) | (~b & d), a, b, x, s, t);
    }
    function gg(a, b, c, d, x, s, t) {
      return cmn((b & d) | (c & ~d), a, b, x, s, t);
    }
    function hh(a, b, c, d, x, s, t) {
      return cmn(b ^ c ^ d, a, b, x, s, t);
    }
    function ii(a, b, c, d, x, s, t) {
      return cmn(c ^ (b | ~d), a, b, x, s, t);
    }

    var s = utf8Encode(String(input || ''));
    var n = s.length;
    var words = [];
    var i;
    for (i = 0; i < n; i++) {
      words[i >> 2] |= (s.charCodeAt(i) & 0xff) << ((i % 4) * 8);
    }
    words[n >> 2] |= 0x80 << ((n % 4) * 8);
    var totalWords = (((n + 8) >> 6) + 1) * 16;
    while (words.length < totalWords) words.push(0);
    words[totalWords - 2] = (n * 8) & 0xffffffff;
    words[totalWords - 1] = Math.floor((n * 8) / 0x100000000);

    var a = 0x67452301;
    var b = 0xefcdab89;
    var c = 0x98badcfe;
    var d = 0x10325476;

    for (i = 0; i < totalWords; i += 16) {
      var oa = a, ob = b, oc = c, od = d;
      a = ff(a, b, c, d, words[i + 0], 7, 0xd76aa478);
      d = ff(d, a, b, c, words[i + 1], 12, 0xe8c7b756);
      c = ff(c, d, a, b, words[i + 2], 17, 0x242070db);
      b = ff(b, c, d, a, words[i + 3], 22, 0xc1bdceee);
      a = ff(a, b, c, d, words[i + 4], 7, 0xf57c0faf);
      d = ff(d, a, b, c, words[i + 5], 12, 0x4787c62a);
      c = ff(c, d, a, b, words[i + 6], 17, 0xa8304613);
      b = ff(b, c, d, a, words[i + 7], 22, 0xfd469501);
      a = ff(a, b, c, d, words[i + 8], 7, 0x698098d8);
      d = ff(d, a, b, c, words[i + 9], 12, 0x8b44f7af);
      c = ff(c, d, a, b, words[i + 10], 17, 0xffff5bb1);
      b = ff(b, c, d, a, words[i + 11], 22, 0x895cd7be);
      a = ff(a, b, c, d, words[i + 12], 7, 0x6b901122);
      d = ff(d, a, b, c, words[i + 13], 12, 0xfd987193);
      c = ff(c, d, a, b, words[i + 14], 17, 0xa679438e);
      b = ff(b, c, d, a, words[i + 15], 22, 0x49b40821);

      a = gg(a, b, c, d, words[i + 1], 5, 0xf61e2562);
      d = gg(d, a, b, c, words[i + 6], 9, 0xc040b340);
      c = gg(c, d, a, b, words[i + 11], 14, 0x265e5a51);
      b = gg(b, c, d, a, words[i + 0], 20, 0xe9b6c7aa);
      a = gg(a, b, c, d, words[i + 5], 5, 0xd62f105d);
      d = gg(d, a, b, c, words[i + 10], 9, 0x02441453);
      c = gg(c, d, a, b, words[i + 15], 14, 0xd8a1e681);
      b = gg(b, c, d, a, words[i + 4], 20, 0xe7d3fbc8);
      a = gg(a, b, c, d, words[i + 9], 5, 0x21e1cde6);
      d = gg(d, a, b, c, words[i + 14], 9, 0xc33707d6);
      c = gg(c, d, a, b, words[i + 3], 14, 0xf4d50d87);
      b = gg(b, c, d, a, words[i + 8], 20, 0x455a14ed);
      a = gg(a, b, c, d, words[i + 13], 5, 0xa9e3e905);
      d = gg(d, a, b, c, words[i + 2], 9, 0xfcefa3f8);
      c = gg(c, d, a, b, words[i + 7], 14, 0x676f02d9);
      b = gg(b, c, d, a, words[i + 12], 20, 0x8d2a4c8a);

      a = hh(a, b, c, d, words[i + 5], 4, 0xfffa3942);
      d = hh(d, a, b, c, words[i + 8], 11, 0x8771f681);
      c = hh(c, d, a, b, words[i + 11], 16, 0x6d9d6122);
      b = hh(b, c, d, a, words[i + 14], 23, 0xfde5380c);
      a = hh(a, b, c, d, words[i + 1], 4, 0xa4beea44);
      d = hh(d, a, b, c, words[i + 4], 11, 0x4bdecfa9);
      c = hh(c, d, a, b, words[i + 7], 16, 0xf6bb4b60);
      b = hh(b, c, d, a, words[i + 10], 23, 0xbebfbc70);
      a = hh(a, b, c, d, words[i + 13], 4, 0x289b7ec6);
      d = hh(d, a, b, c, words[i + 0], 11, 0xeaa127fa);
      c = hh(c, d, a, b, words[i + 3], 16, 0xd4ef3085);
      b = hh(b, c, d, a, words[i + 6], 23, 0x04881d05);
      a = hh(a, b, c, d, words[i + 9], 4, 0xd9d4d039);
      d = hh(d, a, b, c, words[i + 12], 11, 0xe6db99e5);
      c = hh(c, d, a, b, words[i + 15], 16, 0x1fa27cf8);
      b = hh(b, c, d, a, words[i + 2], 23, 0xc4ac5665);

      a = ii(a, b, c, d, words[i + 0], 6, 0xf4292244);
      d = ii(d, a, b, c, words[i + 7], 10, 0x432aff97);
      c = ii(c, d, a, b, words[i + 14], 15, 0xab9423a7);
      b = ii(b, c, d, a, words[i + 5], 21, 0xfc93a039);
      a = ii(a, b, c, d, words[i + 12], 6, 0x655b59c3);
      d = ii(d, a, b, c, words[i + 3], 10, 0x8f0ccc92);
      c = ii(c, d, a, b, words[i + 10], 15, 0xffeff47d);
      b = ii(b, c, d, a, words[i + 1], 21, 0x85845dd1);
      a = ii(a, b, c, d, words[i + 8], 6, 0x6fa87e4f);
      d = ii(d, a, b, c, words[i + 15], 10, 0xfe2ce6e0);
      c = ii(c, d, a, b, words[i + 6], 15, 0xa3014314);
      b = ii(b, c, d, a, words[i + 13], 21, 0x4e0811a1);
      a = ii(a, b, c, d, words[i + 4], 6, 0xf7537e82);
      d = ii(d, a, b, c, words[i + 11], 10, 0xbd3af235);
      c = ii(c, d, a, b, words[i + 2], 15, 0x2ad7d2bb);
      b = ii(b, c, d, a, words[i + 9], 21, 0xeb86d391);

      a = add(a, oa);
      b = add(b, ob);
      c = add(c, oc);
      d = add(d, od);
    }

    var hexChars = '0123456789abcdef';
    function toHex(num) {
      var out = '';
      for (var j = 0; j < 4; j++) {
        var byteVal = (num >>> (j * 8)) & 0xff;
        out += hexChars.charAt((byteVal >>> 4) & 0x0f) + hexChars.charAt(byteVal & 0x0f);
      }
      return out;
    }
    return toHex(a) + toHex(b) + toHex(c) + toHex(d);
  }

  function reportLoginState(force) {
    try {
      var uid = state.loginInfo.uid || getCookie('unb') || '';
      var nick = state.loginInfo.nick || '';
      var avatar = state.loginInfo.avatar || '';
      var loggedIn = !!(state.loginInfo.logged_in || (uid && getCookie('_m_h5_tk')) || nick);
      var url = String((window.location && window.location.href) || '');
      var key = [loggedIn ? '1' : '0', uid, nick, url.split('?')[0]].join('|');
      var now = Date.now();
      if (!force && key === state.loginInfo.lastReportedKey && now - state.loginInfo.lastReportedAt < 10000) {
        return;
      }
      if (!loggedIn && !force) {
        return;
      }
      state.loginInfo.logged_in = loggedIn;
      state.loginInfo.uid = uid;
      state.loginInfo.lastReportedKey = key;
      state.loginInfo.lastReportedAt = now;
      postToRust({
        type: 'login_state',
        logged_in: loggedIn,
        nick: nick,
        uid: uid,
        avatar: avatar,
        url: url
      });
    } catch (_e) {}
  }

  function parsePriceNumber(card) {
    try {
      if (card && Array.isArray(card.priceInfo)) {
        var joined = '';
        for (var i = 0; i < card.priceInfo.length; i++) {
          var seg = card.priceInfo[i];
          if (seg && seg.text !== undefined && seg.text !== null) {
            var txt = String(seg.text);
            if (/^[0-9.]+$/.test(txt.trim())) {
              joined += txt.trim();
            } else if (seg.type === 'integer' || seg.type === 'decimal' || seg.type === 'point') {
              joined += txt.trim();
            }
          }
        }
        var parsedArr = parseFloat(joined.replace(/[^\d.]/g, ''));
        if (!isNaN(parsedArr) && isFinite(parsedArr)) {
          return parsedArr;
        }
      }
      var candidates = [
        card && card.detailParams && card.detailParams.soldPrice,
        card && card.detailParams && card.detailParams.price,
        card && card.price,
        card && card.soldPrice,
        card && card.oriPrice
      ];
      for (var j = 0; j < candidates.length; j++) {
        if (candidates[j] !== undefined && candidates[j] !== null && candidates[j] !== '') {
          var v = parseFloat(String(candidates[j]).replace(/[^\d.]/g, ''));
          if (!isNaN(v) && isFinite(v)) {
            return v;
          }
        }
      }
    } catch (_e) {}
    return 0;
  }

  function normalizeItemStatus(rawStatus) {
    if (rawStatus === 0 || rawStatus === '0') return 'active';
    if (rawStatus === 1 || rawStatus === '1') return 'paused';
    var s = safeStr(rawStatus).toLowerCase();
    if (!s || s === 'active' || s === 'on_sale' || s === 'onsale' || s.indexOf('在售') >= 0) {
      return 'active';
    }
    if (
      s === 'sold' ||
      s === 'paused' ||
      s === 'offline' ||
      s === 'down' ||
      s === 'deleted' ||
      s === '2' ||
      s === '3' ||
      s.indexOf('已售') >= 0 ||
      s.indexOf('下架') >= 0 ||
      s.indexOf('卖出') >= 0
    ) {
      return 'paused';
    }
    return 'active';
  }

  function normalizeProductCard(rawItem) {
    if (!rawItem || typeof rawItem !== 'object') return null;
    var c = rawItem.cardData && typeof rawItem.cardData === 'object' ? rawItem.cardData : rawItem;
    var detail = c.detailParams && typeof c.detailParams === 'object' ? c.detailParams : {};
    var id = safeStr(c.id || c.itemId || detail.itemId || rawItem.itemId || rawItem.id);
    var title = safeStr(c.title || detail.title || c.itemTitle || rawItem.title);
    if (!id || !title) return null;

    var picUrl = safeStr(
      (c.picInfo && c.picInfo.picUrl) ||
        c.picUrl ||
        detail.picUrl ||
        c.mainPic ||
        (Array.isArray(c.imageInfos) && c.imageInfos[0] && c.imageInfos[0].url) ||
        ''
    );
    if (picUrl && picUrl.indexOf('//') === 0) {
      picUrl = 'https:' + picUrl;
    }

    var stockNum = parseInt(c.quantity || c.stock || '1', 10);
    if (isNaN(stockNum) || stockNum < 0) stockNum = 1;

    var desc = safeStr(c.desc || c.description || c.subTitle || '');
    var status = normalizeItemStatus(
      c.itemStatus !== undefined ? c.itemStatus : c.status !== undefined ? c.status : detail.itemStatus
    );

    return {
      external_item_id: id,
      title: title,
      price: parsePriceNumber(c),
      stock: stockNum,
      description: desc || undefined,
      pic_url: picUrl || undefined,
      status: status
    };
  }

  function extractProductsFromMtopJson(json) {
    var out = [];
    try {
      var data = json && json.data ? json.data : null;
      if (!data || typeof data !== 'object') return out;
      var list =
        (Array.isArray(data.cardList) && data.cardList) ||
        (Array.isArray(data.items) && data.items) ||
        (Array.isArray(data.list) && data.list) ||
        (Array.isArray(data.itemList) && data.itemList) ||
        (data.result && Array.isArray(data.result.list) && data.result.list) ||
        [];
      for (var i = 0; i < list.length; i++) {
        var norm = normalizeProductCard(list[i]);
        if (norm) {
          state.productCache[norm.external_item_id] = norm;
          out.push(norm);
        }
      }
    } catch (_e) {}
    return out;
  }

  function scheduleProductReport(clearDemo) {
    if (state.productReportTimer) {
      clearTimeout(state.productReportTimer);
    }
    state.productReportTimer = setTimeout(function () {
      state.productReportTimer = null;
      var items = Object.keys(state.productCache).map(function (k) {
        return state.productCache[k];
      });
      if (items.length > 0) {
        postToRust({
          type: 'sync_products_result',
          clear_demo: !!clearDemo,
          items: items
        });
      }
    }, 350);
  }

  function handleMtopResponse(url, text) {
    try {
      if (!text || text.length < 2) return;
      var trimmed = text.trim();
      if (trimmed.charAt(0) !== '{') {
        var lp = trimmed.indexOf('(');
        var rp = trimmed.lastIndexOf(')');
        if (lp > 0 && rp > lp) {
          trimmed = trimmed.slice(lp + 1, rp);
        }
      }
      var json = JSON.parse(trimmed);
      if (!json || typeof json !== 'object') return;
      var lowUrl = String(url || '').toLowerCase();
      var ret0 = Array.isArray(json.ret) && json.ret[0] ? String(json.ret[0]) : '';

      // 1. Login / user identity APIs
      if (
        lowUrl.indexOf('user.page.nav') >= 0 ||
        lowUrl.indexOf('user.page.head') >= 0 ||
        lowUrl.indexOf('idle.user.simple') >= 0
      ) {
        var base =
          (json.data && json.data.module && json.data.module.base) ||
          (json.data && json.data.base) ||
          json.data ||
          {};
        var nick = safeStr(base.displayName || base.displayNick || base.nick || base.userNick || '');
        var avatar = safeStr(base.avatar || base.headPic || '');
        var uid = safeStr(getCookie('unb') || base.userId || base.kcUserId || '');
        if (nick || uid) {
          state.loginInfo.logged_in = true;
          if (nick) state.loginInfo.nick = nick;
          if (uid) state.loginInfo.uid = uid;
          if (avatar) state.loginInfo.avatar = avatar;
          reportLoginState(false);
        } else if (ret0.indexOf('FAIL_SYS_SESSION_EXPIRED') >= 0 && !getCookie('unb')) {
          state.loginInfo.logged_in = false;
        }
      }

      // 2. Seller published products APIs
      if (
        lowUrl.indexOf('xyh.item.list') >= 0 ||
        lowUrl.indexOf('user.publish.items') >= 0 ||
        lowUrl.indexOf('item.management.query') >= 0
      ) {
        var items = extractProductsFromMtopJson(json);
        if (items.length > 0) {
          scheduleProductReport(false);
        }
      }

      // 3. IM session head info / customer panel
      if (
        lowUrl.indexOf('message.headinfo') >= 0 ||
        lowUrl.indexOf('user.panel.customer') >= 0
      ) {
        var d = json.data || {};
        var sid = safeStr(d.sessionId || d.cid || (d.session && d.session.sessionId) || '');
        var buyerName = safeStr(
          d.peerUserNick ||
            d.buyerNick ||
            d.nick ||
            (d.peerUser && (d.peerUser.displayName || d.peerUser.nick)) ||
            (d.userInfo && (d.userInfo.displayName || d.userInfo.nick)) ||
            ''
        );
        var itemId = safeStr(
          d.itemId || (d.itemInfo && (d.itemInfo.itemId || d.itemInfo.id)) || ''
        );
        var itemTitle = safeStr(
          d.itemTitle || (d.itemInfo && d.itemInfo.title) || ''
        );
        if (sid || buyerName) {
          var metaKey = sid || buyerName;
          var prev = state.sessionMetaMap[metaKey] || {};
          state.sessionMetaMap[metaKey] = {
            sessionId: sid || prev.sessionId || '',
            buyerName: buyerName || prev.buyerName || '',
            itemId: itemId || prev.itemId || '',
            itemTitle: itemTitle || prev.itemTitle || ''
          };
          if (buyerName && sid) {
            state.sessionMetaMap[buyerName] = state.sessionMetaMap[metaKey];
          }
        }
      }
    } catch (_e) {}
  }

  function isTargetMtopUrl(url) {
    var u = String(url || '').toLowerCase();
    return (
      u.indexOf('h5api.m.goofish.com/h5/') >= 0 ||
      u.indexOf('acs.m.goofish.com/h5/') >= 0 ||
      u.indexOf('h5api.m.taobao.com/h5/') >= 0
    );
  }

  // Channel A1: Transparent window.fetch hook
  var origFetch = typeof window.fetch === 'function' ? window.fetch.bind(window) : null;
  if (origFetch) {
    try {
      window.fetch = function (input, init) {
        var reqUrl = '';
        try {
          reqUrl = typeof input === 'string' ? input : (input && input.url) || '';
        } catch (_u) {}
        var promise = origFetch.apply(window, arguments);
        if (isTargetMtopUrl(reqUrl) && promise && typeof promise.then === 'function') {
          promise
            .then(function (response) {
              try {
                if (response && typeof response.clone === 'function') {
                  response
                    .clone()
                    .text()
                    .then(function (bodyText) {
                      handleMtopResponse(reqUrl, bodyText);
                    })
                    .catch(function () {});
                }
              } catch (_ce) {}
              return response;
            })
            .catch(function () {});
        }
        return promise;
      };
    } catch (_fe) {}
  }

  // Channel A2: Transparent XMLHttpRequest hook
  try {
    var origXhrOpen = XMLHttpRequest.prototype.open;
    var origXhrSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (method, url) {
      try {
        this.__xyhub_url = String(url || '');
      } catch (_oe) {}
      return origXhrOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function () {
      try {
        var targetUrl = this.__xyhub_url || '';
        if (isTargetMtopUrl(targetUrl)) {
          this.addEventListener('load', function () {
            try {
              if (this.responseType === '' || this.responseType === 'text') {
                handleMtopResponse(targetUrl, this.responseText);
              }
            } catch (_le) {}
          });
        }
      } catch (_se) {}
      return origXhrSend.apply(this, arguments);
    };
  } catch (_xe) {}

  // Channel A3: Transparent DingTalk LWP WebSocket hook
  function handleWsConversationList(body) {
    try {
      var list =
        (Array.isArray(body) && body) ||
        (body && Array.isArray(body.conversations) && body.conversations) ||
        (body && Array.isArray(body.list) && body.list) ||
        [];
      var updated = false;
      for (var i = 0; i < list.length; i++) {
        var item = list[i];
        if (!item || typeof item !== 'object') continue;
        var base = item.baseConversation || item.conversation || item;
        var cid = safeStr(base.cid || item.cid || base.sessionId || item.sessionId || '');
        if (!cid) continue;
        var meta = state.sessionMetaMap[cid] || {};
        var ext = base.extension || item.extension || {};
        var buyerName = safeStr(
          meta.buyerName ||
            base.title ||
            ext.peerNick ||
            ext.buyerNick ||
            (item.peerUser && (item.peerUser.nick || item.peerUser.displayName)) ||
            ''
        );
        var lastMsgObj = base.lastMessage || item.lastMessage || {};
        var lastText = safeStr(
          (lastMsgObj.content && lastMsgObj.content.text && lastMsgObj.content.text.content) ||
            lastMsgObj.summary ||
            base.summary ||
            ''
        );
        var unread = parseInt(item.unreadCount || base.unreadCount || '0', 10);
        if (isNaN(unread) || unread < 0) unread = 0;
        var prev = state.wsConvCache[cid] || {};
        state.wsConvCache[cid] = {
          external_session_id: cid,
          buyer_name: buyerName || prev.buyer_name || cid,
          item_id: safeStr(meta.itemId || ext.itemId || prev.item_id || ''),
          item_title: safeStr(meta.itemTitle || ext.itemTitle || prev.item_title || ''),
          last_message: lastText || prev.last_message || '',
          unread_count: unread,
          messages: state.wsMsgCache[cid] || prev.messages || []
        };
        updated = true;
      }
      if (updated) {
        scheduleChatReport(false);
      }
    } catch (_e) {}
  }

  function handleWsMessageList(reqBody, respBody) {
    try {
      var cid = '';
      if (Array.isArray(reqBody) && reqBody[0]) {
        cid = safeStr(typeof reqBody[0] === 'string' ? reqBody[0] : reqBody[0].cid || '');
      }
      var list =
        (Array.isArray(respBody) && respBody) ||
        (respBody && Array.isArray(respBody.messages) && respBody.messages) ||
        (respBody && Array.isArray(respBody.list) && respBody.list) ||
        [];
      var myUid = state.loginInfo.uid || getCookie('unb') || '';
      var parsed = [];
      for (var i = 0; i < list.length; i++) {
        var m = list[i];
        if (!m || typeof m !== 'object') continue;
        var base = m.baseMessage || m;
        var mCid = safeStr(base.cid || m.cid || cid);
        if (!cid && mCid) cid = mCid;
        var contentObj = base.content || m.content || {};
        var text = safeStr(
          (contentObj.text && contentObj.text.content) ||
            contentObj.summary ||
            base.summary ||
            (typeof contentObj === 'string' ? contentObj : '')
        );
        if (!text) continue;
        var senderId = safeStr(base.senderId || m.senderId || '');
        var senderType = myUid && senderId && senderId.indexOf(myUid) >= 0 ? 'seller' : 'buyer';
        var ts = base.createAt || base.createdAt || m.createAt || null;
        var iso = ts ? new Date(Number(ts)).toISOString() : undefined;
        parsed.push({
          sender_type: senderType,
          content: text,
          msg_type: 'text',
          created_at: iso
        });
      }
      if (cid && parsed.length > 0) {
        state.wsMsgCache[cid] = parsed.slice(-50);
        if (state.wsConvCache[cid]) {
          state.wsConvCache[cid].messages = state.wsMsgCache[cid];
        }
        scheduleChatReport(false);
      }
    } catch (_e) {}
  }

  function scheduleChatReport(clearDemo) {
    if (state.chatReportTimer) {
      clearTimeout(state.chatReportTimer);
    }
    state.chatReportTimer = setTimeout(function () {
      state.chatReportTimer = null;
      var convs = collectMergedConversations();
      if (convs.length > 0) {
        postToRust({
          type: 'sync_conversations_result',
          clear_demo: !!clearDemo,
          conversations: convs
        });
      }
    }, 450);
  }

  try {
    var OrigWebSocket = window.WebSocket;
    if (typeof OrigWebSocket === 'function') {
      var WrappedWebSocket = function (url, protocols) {
        var ws =
          arguments.length > 1
            ? new OrigWebSocket(url, protocols)
            : new OrigWebSocket(url);
        var urlStr = String(url || '');
        if (urlStr.toLowerCase().indexOf('wss-goofish.dingtalk.com') >= 0) {
          try {
            var origSend = ws.send.bind(ws);
            ws.send = function (data) {
              try {
                if (typeof data === 'string' && data.charAt(0) === '{') {
                  var req = JSON.parse(data);
                  var mid = req && req.headers && req.headers.mid ? String(req.headers.mid) : '';
                  var lwp = req && req.lwp ? String(req.lwp) : '';
                  if (mid && lwp) {
                    state.wsReqMap[mid] = { lwp: lwp, body: req.body };
                    state.wsReqOrder.push(mid);
                    if (state.wsReqOrder.length > 200) {
                      var oldest = state.wsReqOrder.shift();
                      delete state.wsReqMap[oldest];
                    }
                  }
                }
              } catch (_wsSendErr) {}
              return origSend(data);
            };

            ws.addEventListener('message', function (ev) {
              try {
                if (typeof ev.data !== 'string' || ev.data.charAt(0) !== '{') return;
                var frame = JSON.parse(ev.data);
                if (!frame || typeof frame !== 'object') return;
                var mid = frame.headers && frame.headers.mid ? String(frame.headers.mid) : '';
                var lwp = frame.lwp ? String(frame.lwp) : '';
                if (mid && state.wsReqMap[mid]) {
                  var reqMeta = state.wsReqMap[mid];
                  delete state.wsReqMap[mid];
                  if (
                    reqMeta.lwp.indexOf('/r/Conversation/listNewest') >= 0 ||
                    reqMeta.lwp.indexOf('/r/Conversation/listTop') >= 0
                  ) {
                    handleWsConversationList(frame.body);
                  } else if (reqMeta.lwp.indexOf('/r/MessageManager/listUserMessages') >= 0) {
                    handleWsMessageList(reqMeta.body, frame.body);
                  }
                }
                if (
                  lwp === '/s/sync' ||
                  lwp === '/s/sync_failover' ||
                  lwp === '/s/para'
                ) {
                  // Trigger DOM delta scan after React renders incoming push frame
                  setTimeout(function () {
                    scanImForLiveMessages();
                  }, 350);
                }
              } catch (_wsMsgErr) {}
            });
          } catch (_wsHookErr) {}
        }
        return ws;
      };
      WrappedWebSocket.prototype = OrigWebSocket.prototype;
      WrappedWebSocket.CONNECTING = OrigWebSocket.CONNECTING;
      WrappedWebSocket.OPEN = OrigWebSocket.OPEN;
      WrappedWebSocket.CLOSING = OrigWebSocket.CLOSING;
      WrappedWebSocket.CLOSED = OrigWebSocket.CLOSED;
      window.WebSocket = WrappedWebSocket;
    }
  } catch (_wse) {}

  // Unified mtop caller: prefers page-native window.lib.mtop, falls back to signed fetch
  async function callMtop(api, v, dataObj, extraOpts) {
    var version = v || '1.0';
    var payload = dataObj || {};
    try {
      if (window.lib && window.lib.mtop && typeof window.lib.mtop.request === 'function') {
        var reqOpts = Object.assign(
          {
            api: api,
            v: version,
            data: payload,
            type: 'POST',
            appKey: MTOP_APP_KEY,
            accountSite: MTOP_ACCOUNT_SITE,
            dataType: 'json',
            H5Request: true
          },
          extraOpts || {}
        );
        return await window.lib.mtop.request(reqOpts);
      }
    } catch (mtopErr) {
      // If native mtop returned a structured ret error, propagate it instead of masking
      if (mtopErr && Array.isArray(mtopErr.ret)) {
        return mtopErr;
      }
    }

    // Fallback: direct signed mtop fetch with _m_h5_tk cookie
    if (!origFetch) {
      throw new Error('fetch unavailable');
    }
    var h5tk = getCookie('_m_h5_tk');
    var token = h5tk ? h5tk.split('_')[0] : '';
    var t = String(Date.now());
    var dataStr = JSON.stringify(payload);
    var sign = md5(token + '&' + t + '&' + MTOP_APP_KEY + '&' + dataStr);
    var apiLower = String(api).toLowerCase();
    var qs =
      'jsv=2.7.2&appKey=' +
      encodeURIComponent(MTOP_APP_KEY) +
      '&t=' +
      encodeURIComponent(t) +
      '&sign=' +
      encodeURIComponent(sign) +
      '&api=' +
      encodeURIComponent(api) +
      '&v=' +
      encodeURIComponent(version) +
      '&type=originaljson&dataType=json&accountSite=' +
      encodeURIComponent(MTOP_ACCOUNT_SITE);
    var endpoint = 'https://h5api.m.goofish.com/h5/' + apiLower + '/' + version + '/?' + qs;
    var res = await origFetch(endpoint, {
      method: 'POST',
      credentials: 'include',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded'
      },
      body: 'data=' + encodeURIComponent(dataStr)
    });
    var json = await res.json();
    return json;
  }

  function extractDomProducts() {
    var list = [];
    var seen = Object.create(null);
    try {
      var cards = document.querySelectorAll('[class*="cardWarp--"], a[href*="/item?id="]');
      for (var i = 0; i < cards.length; i++) {
        var el = cards[i];
        var anchor = el.tagName === 'A' ? el : el.querySelector('a[href*="/item?id="]');
        var href = anchor ? String(anchor.getAttribute('href') || '') : '';
        var match = href.match(/[?&]id=(\d+)/);
        var itemId = match ? match[1] : '';
        if (!itemId || seen[itemId]) continue;
        seen[itemId] = true;

        var titleEl =
          el.querySelector('[class*="title"], [class*="row1"], [title]') || anchor || el;
        var title = safeStr(
          (titleEl && (titleEl.getAttribute('title') || titleEl.textContent)) || ''
        );
        if (!title) continue;

        var priceText = '';
        var priceEl = el.querySelector('[class*="price"]');
        if (priceEl) priceText = safeStr(priceEl.textContent);
        var priceVal = parseFloat(priceText.replace(/[^\d.]/g, ''));
        if (isNaN(priceVal) || !isFinite(priceVal)) priceVal = 0;

        var imgEl = el.querySelector('img');
        var picUrl = safeStr((imgEl && (imgEl.getAttribute('src') || imgEl.dataset.src)) || '');
        if (picUrl && picUrl.indexOf('//') === 0) picUrl = 'https:' + picUrl;

        var statusEl = el.querySelector('[class*="itemStatus--"]');
        var status = normalizeItemStatus(statusEl ? statusEl.textContent : 'active');

        var item = {
          external_item_id: itemId,
          title: title.slice(0, 120),
          price: priceVal,
          stock: 1,
          pic_url: picUrl || undefined,
          status: status
        };
        state.productCache[itemId] = item;
        list.push(item);
      }
    } catch (_e) {}
    return list;
  }

  function extractActiveMessagesFromDom() {
    var msgs = [];
    try {
      var rows = document.querySelectorAll('[class*="message-row--"]');
      for (var i = 0; i < rows.length; i++) {
        var row = rows[i];
        var leftEl = row.querySelector('[class*="message-text-left--"]');
        var rightEl = row.querySelector('[class*="message-text-right--"]');
        var senderType = '';
        var text = '';
        if (leftEl) {
          senderType = 'buyer';
          text = safeStr(leftEl.innerText || leftEl.textContent);
        } else if (rightEl) {
          senderType = 'seller';
          text = safeStr(rightEl.innerText || rightEl.textContent);
        } else {
          var genericBubble = row.querySelector('[class*="message-text--"]');
          if (genericBubble) {
            text = safeStr(genericBubble.innerText || genericBubble.textContent);
            var cls = String(genericBubble.className || '') + ' ' + String(row.className || '');
            senderType = cls.indexOf('right') >= 0 ? 'seller' : 'buyer';
          }
        }
        if (!text) continue;
        msgs.push({
          sender_type: senderType || 'buyer',
          content: text,
          msg_type: 'text'
        });
      }
    } catch (_e) {}
    return msgs;
  }

  function extractSessionIdFromElement(el, buyerName) {
    try {
      var direct =
        el.getAttribute('data-session-id') ||
        el.getAttribute('data-cid') ||
        el.getAttribute('data-id') ||
        '';
      if (direct) return safeStr(direct);

      // Inspect React fiber props if present for real cid/sessionId
      var keys = Object.keys(el);
      for (var i = 0; i < keys.length; i++) {
        if (keys[i].indexOf('__reactProps') === 0 || keys[i].indexOf('__reactFiber') === 0) {
          var node = el[keys[i]];
          var depth = 0;
          while (node && depth < 6) {
            var props = node.memoizedProps || node;
            if (props && typeof props === 'object') {
              var cand =
                props.sessionId ||
                props.cid ||
                (props.conversation && (props.conversation.cid || props.conversation.sessionId)) ||
                (props.data && (props.data.cid || props.data.sessionId)) ||
                (props.item && (props.item.cid || props.item.sessionId));
              if (cand) return safeStr(cand);
            }
            node = node.return;
            depth++;
          }
        }
      }
    } catch (_e) {}

    if (buyerName && state.sessionMetaMap[buyerName] && state.sessionMetaMap[buyerName].sessionId) {
      return state.sessionMetaMap[buyerName].sessionId;
    }
    var wsKeys = Object.keys(state.wsConvCache);
    for (var j = 0; j < wsKeys.length; j++) {
      if (state.wsConvCache[wsKeys[j]].buyer_name === buyerName) {
        return wsKeys[j];
      }
    }
    return buyerName ? 'dom_' + buyerName : '';
  }

  function extractDomConversations() {
    var convs = [];
    try {
      var items = document.querySelectorAll('[class*="conversation-item--"]');
      var activeMessages = extractActiveMessagesFromDom();
      for (var i = 0; i < items.length; i++) {
        var el = items[i];
        var titleEl = el.querySelector('[class*="title--"], [class*="name--"]');
        var buyerName = safeStr(titleEl ? titleEl.textContent : '');
        if (!buyerName) continue;

        var summaryEl = el.querySelector('[class*="summary--"], [class*="desc--"], [class*="last-msg"]');
        var lastMessage = safeStr(summaryEl ? summaryEl.textContent : '');

        var unreadEl = el.querySelector('[class*="unread"], .ant-badge-count');
        var unreadCount = 0;
        if (unreadEl) {
          var parsedUnread = parseInt(safeStr(unreadEl.textContent).replace(/[^\d]/g, ''), 10);
          if (!isNaN(parsedUnread) && parsedUnread > 0) unreadCount = parsedUnread;
        }

        var isActive = String(el.className || '').indexOf('conversation-item-active--') >= 0;
        var sid = extractSessionIdFromElement(el, buyerName);
        var meta = state.sessionMetaMap[sid] || state.sessionMetaMap[buyerName] || {};

        var msgs = isActive && activeMessages.length > 0 ? activeMessages : state.wsMsgCache[sid] || [];
        if (msgs.length === 0 && lastMessage) {
          msgs = [
            {
              sender_type: 'buyer',
              content: lastMessage,
              msg_type: 'text'
            }
          ];
        }

        convs.push({
          external_session_id: sid || 'dom_' + buyerName,
          buyer_name: buyerName,
          item_id: meta.itemId || undefined,
          item_title: meta.itemTitle || undefined,
          last_message: lastMessage || (msgs.length ? msgs[msgs.length - 1].content : ''),
          unread_count: unreadCount,
          messages: msgs
        });
      }
    } catch (_e) {}
    return convs;
  }

  function collectMergedConversations() {
    var byKey = Object.create(null);
    var wsKeys = Object.keys(state.wsConvCache);
    for (var i = 0; i < wsKeys.length; i++) {
      var wc = state.wsConvCache[wsKeys[i]];
      byKey[wc.external_session_id] = Object.assign({}, wc);
    }
    var domConvs = extractDomConversations();
    for (var j = 0; j < domConvs.length; j++) {
      var dc = domConvs[j];
      var existing = byKey[dc.external_session_id];
      if (!existing) {
        // Also merge by buyer_name if WS cached under a real cid
        var matchedCid = null;
        var keys = Object.keys(byKey);
        for (var k = 0; k < keys.length; k++) {
          if (byKey[keys[k]].buyer_name === dc.buyer_name) {
            matchedCid = keys[k];
            break;
          }
        }
        if (matchedCid) {
          existing = byKey[matchedCid];
        }
      }
      if (existing) {
        if (!existing.buyer_name || existing.buyer_name === existing.external_session_id) {
          existing.buyer_name = dc.buyer_name;
        }
        if (dc.last_message) existing.last_message = dc.last_message;
        if (dc.unread_count > existing.unread_count) existing.unread_count = dc.unread_count;
        if (dc.messages && dc.messages.length >= (existing.messages ? existing.messages.length : 0)) {
          existing.messages = dc.messages;
        }
        if (dc.item_id && !existing.item_id) existing.item_id = dc.item_id;
        if (dc.item_title && !existing.item_title) existing.item_title = dc.item_title;
      } else {
        byKey[dc.external_session_id] = dc;
      }
    }
    return Object.keys(byKey).map(function (k) {
      return byKey[k];
    });
  }

  function markLiveMessageSeen(buyerName, content) {
    var key = buyerName + '::' + content;
    var now = Date.now();
    var prevTs = state.seenLiveMessages[key] || 0;
    if (now - prevTs < 30000) {
      return false;
    }
    state.seenLiveMessages[key] = now;
    // Prune stale entries
    var keys = Object.keys(state.seenLiveMessages);
    if (keys.length > 300) {
      for (var i = 0; i < keys.length; i++) {
        if (now - state.seenLiveMessages[keys[i]] > 120000) {
          delete state.seenLiveMessages[keys[i]];
        }
      }
    }
    return true;
  }

  function getActiveConversationInfo() {
    try {
      var activeEl = document.querySelector('[class*="conversation-item-active--"]');
      if (!activeEl) return null;
      var titleEl = activeEl.querySelector('[class*="title--"], [class*="name--"]');
      var buyerName = safeStr(titleEl ? titleEl.textContent : '');
      if (!buyerName) return null;
      var sid = extractSessionIdFromElement(activeEl, buyerName);
      var meta = state.sessionMetaMap[sid] || state.sessionMetaMap[buyerName] || {};
      return {
        session_id: sid || 'dom_' + buyerName,
        buyer_name: buyerName,
        item_id: meta.itemId || '',
        item_title: meta.itemTitle || ''
      };
    } catch (_e) {
      return null;
    }
  }

  function scanImForLiveMessages() {
    try {
      var pathname = String((window.location && window.location.pathname) || '').toLowerCase();
      if (pathname.indexOf('/im') !== 0) {
        return;
      }

      var activeInfo = getActiveConversationInfo();
      var activeMsgs = extractActiveMessagesFromDom();
      var domConvs = extractDomConversations();

      if (!state.imBaselineReady) {
        // Record initial DOM state as baseline so historical bubbles are not re-fired as new messages
        if (activeInfo) {
          for (var i = 0; i < activeMsgs.length; i++) {
            if (activeMsgs[i].sender_type === 'buyer') {
              state.seenLiveMessages[activeInfo.buyer_name + '::' + activeMsgs[i].content] = Date.now();
            }
          }
        }
        for (var j = 0; j < domConvs.length; j++) {
          var c0 = domConvs[j];
          state.convLastSummary[c0.buyer_name] = c0.last_message || '';
          state.convLastUnread[c0.buyer_name] = c0.unread_count || 0;
          if (c0.last_message) {
            state.seenLiveMessages[c0.buyer_name + '::' + c0.last_message] = Date.now();
          }
        }
        if (domConvs.length > 0 || activeMsgs.length > 0) {
          state.imBaselineReady = true;
        }
        return;
      }

      // 1. Check active chat window for newly appended buyer bubbles
      if (activeInfo && activeMsgs.length > 0) {
        var tailStart = Math.max(0, activeMsgs.length - 3);
        for (var a = tailStart; a < activeMsgs.length; a++) {
          var msg = activeMsgs[a];
          if (msg.sender_type === 'buyer' && msg.content) {
            if (markLiveMessageSeen(activeInfo.buyer_name, msg.content)) {
              postToRust({
                type: 'incoming_live_message',
                session_id: activeInfo.session_id,
                buyer_name: activeInfo.buyer_name,
                content: msg.content,
                item_id: activeInfo.item_id || undefined,
                item_title: activeInfo.item_title || undefined,
                msg_type: 'text'
              });
            }
          }
        }
      }

      // 2. Check non-active sidebar items for unread increase / new buyer summary
      for (var k = 0; k < domConvs.length; k++) {
        var conv = domConvs[k];
        var prevSummary = state.convLastSummary[conv.buyer_name];
        var prevUnread = state.convLastUnread[conv.buyer_name] || 0;
        state.convLastSummary[conv.buyer_name] = conv.last_message || '';
        state.convLastUnread[conv.buyer_name] = conv.unread_count || 0;

        var isActiveBuyer = activeInfo && activeInfo.buyer_name === conv.buyer_name;
        if (
          !isActiveBuyer &&
          conv.last_message &&
          conv.unread_count > prevUnread &&
          conv.last_message !== prevSummary
        ) {
          if (markLiveMessageSeen(conv.buyer_name, conv.last_message)) {
            postToRust({
              type: 'incoming_live_message',
              session_id: conv.external_session_id,
              buyer_name: conv.buyer_name,
              content: conv.last_message,
              item_id: conv.item_id || undefined,
              item_title: conv.item_title || undefined,
              msg_type: 'text'
            });
          }
        }
      }
    } catch (_e) {}
  }

  function startImObserver() {
    try {
      if (state.imObserver || !document.body) return;
      state.imObserver = new MutationObserver(function () {
        if (state.imMutationTimer) return;
        state.imMutationTimer = setTimeout(function () {
          state.imMutationTimer = null;
          scanImForLiveMessages();
        }, 300);
      });
      state.imObserver.observe(document.body, {
        childList: true,
        subtree: true,
        characterData: true
      });
    } catch (_e) {}
  }

  // Channel B: Active command executor
  async function checkLogin(force) {
    try {
      var unb = getCookie('unb');
      if (unb) {
        state.loginInfo.uid = unb;
      }
      try {
        var res = await callMtop('mtop.idle.web.user.page.nav', '1.0', {});
        var base =
          (res && res.data && res.data.module && res.data.module.base) ||
          (res && res.data && res.data.base) ||
          {};
        var nick = safeStr(base.displayName || base.displayNick || base.nick || '');
        var avatar = safeStr(base.avatar || '');
        if (nick) {
          state.loginInfo.logged_in = true;
          state.loginInfo.nick = nick;
          if (avatar) state.loginInfo.avatar = avatar;
          reportLoginState(!!force);
          return true;
        }
      } catch (_mtopErr) {}

      // Cookie fallback check
      if (unb && getCookie('_m_h5_tk')) {
        state.loginInfo.logged_in = true;
        reportLoginState(!!force);
        return true;
      }

      if (force) {
        reportLoginState(true);
      }
      return state.loginInfo.logged_in;
    } catch (_e) {
      return false;
    }
  }

  async function syncProducts(clearDemo) {
    var shouldClear = !!clearDemo;
    var collected = Object.create(null);

    function mergeItem(item) {
      if (item && item.external_item_id) {
        collected[item.external_item_id] = item;
        state.productCache[item.external_item_id] = item;
      }
    }

    try {
      var uid = state.loginInfo.uid || getCookie('unb') || '';
      if (!uid) {
        await checkLogin(false);
        uid = state.loginInfo.uid || getCookie('unb') || '';
      }

      if (uid) {
        var pageNumber = 1;
        var maxPages = 5;
        while (pageNumber <= maxPages) {
          try {
            var res = await callMtop('mtop.idle.web.xyh.item.list', '1.0', {
              needGroupInfo: false,
              pageNumber: pageNumber,
              userId: String(uid),
              pageSize: 20
            });
            var pageItems = extractProductsFromMtopJson(res);
            for (var i = 0; i < pageItems.length; i++) {
              mergeItem(pageItems[i]);
            }
            var hasNext = !!(res && res.data && res.data.nextPage);
            if (!hasNext || pageItems.length === 0) {
              break;
            }
            pageNumber++;
            await sleep(180);
          } catch (_pageErr) {
            break;
          }
        }
      }

      // Merge Channel A intercepted cache
      var cachedKeys = Object.keys(state.productCache);
      for (var c = 0; c < cachedKeys.length; c++) {
        mergeItem(state.productCache[cachedKeys[c]]);
      }

      // Merge DOM fallback items
      var domItems = extractDomProducts();
      for (var d = 0; d < domItems.length; d++) {
        mergeItem(domItems[d]);
      }

      var finalItems = Object.keys(collected).map(function (k) {
        return collected[k];
      });

      postToRust({
        type: 'sync_products_result',
        clear_demo: shouldClear,
        items: finalItems
      });
      return finalItems;
    } catch (_e) {
      var fallback = Object.keys(state.productCache).map(function (k) {
        return state.productCache[k];
      });
      postToRust({
        type: 'sync_products_result',
        clear_demo: shouldClear,
        items: fallback
      });
      return fallback;
    }
  }

  async function syncChats(clearDemo) {
    var shouldClear = !!clearDemo;
    try {
      var convs = collectMergedConversations();
      postToRust({
        type: 'sync_conversations_result',
        clear_demo: shouldClear,
        conversations: convs
      });
      return convs;
    } catch (_e) {
      postToRust({
        type: 'sync_conversations_result',
        clear_demo: shouldClear,
        conversations: []
      });
      return [];
    }
  }

  async function syncAll(clearDemo) {
    await checkLogin(true);
    await syncProducts(clearDemo);
    await syncChats(clearDemo);
    return true;
  }

  async function selectConversationByBuyer(sessionId, buyerName) {
    var targetBuyer = safeStr(buyerName);
    var targetSid = safeStr(sessionId);
    var active = getActiveConversationInfo();
    if (
      active &&
      ((targetSid && active.session_id === targetSid) ||
        (targetBuyer && active.buyer_name === targetBuyer))
    ) {
      return true;
    }

    var cards = document.querySelectorAll('[class*="conversation-item--"]');
    for (var i = 0; i < cards.length; i++) {
      var card = cards[i];
      var titleEl = card.querySelector('[class*="title--"], [class*="name--"]');
      var name = safeStr(titleEl ? titleEl.textContent : '');
      var sid = extractSessionIdFromElement(card, name);
      if ((targetSid && sid === targetSid) || (targetBuyer && name === targetBuyer)) {
        card.click();
        await sleep(300);
        return true;
      }
    }
    return false;
  }

  function findChatInput() {
    var selectors = [
      'textarea.ant-input',
      'textarea[class*="textarea"]',
      'textarea[class*="input"]',
      'textarea',
      '[contenteditable="true"]'
    ];
    for (var i = 0; i < selectors.length; i++) {
      var el = document.querySelector(selectors[i]);
      if (el && el.offsetParent !== null) {
        return el;
      }
    }
    for (var j = 0; j < selectors.length; j++) {
      var fallback = document.querySelector(selectors[j]);
      if (fallback) return fallback;
    }
    return null;
  }

  function findSendButton() {
    var buttons = document.querySelectorAll('button, [role="button"], [class*="send"]');
    for (var i = 0; i < buttons.length; i++) {
      var btn = buttons[i];
      if (btn.disabled) continue;
      var txt = safeStr(btn.textContent);
      if (txt === '发送' || txt === '发送消息') {
        return btn;
      }
    }
    for (var j = 0; j < buttons.length; j++) {
      var b = buttons[j];
      if (b.disabled) continue;
      var cls = String(b.className || '').toLowerCase();
      if (cls.indexOf('send') >= 0 && (b.tagName === 'BUTTON' || b.getAttribute('role') === 'button')) {
        return b;
      }
    }
    return null;
  }

  async function sendMessage(params) {
    var opts = params && typeof params === 'object' ? params : {};
    var sessionId = safeStr(opts.session_id || '');
    var buyerName = safeStr(opts.buyer_name || '');
    var content = String(opts.content || '').trim();

    if (!content) {
      postToRust({
        type: 'send_message_result',
        ok: false,
        session_id: sessionId || undefined,
        buyer_name: buyerName,
        detail: '消息内容为空，未发送'
      });
      return false;
    }

    var pathname = String((window.location && window.location.pathname) || '').toLowerCase();
    if (pathname.indexOf('/im') !== 0) {
      postToRust({
        type: 'send_message_result',
        ok: false,
        session_id: sessionId || undefined,
        buyer_name: buyerName,
        detail: '内置小窗当前不在 goofish.com/im 聊天页，请切回聊天页后重试'
      });
      return false;
    }

    try {
      if (buyerName || sessionId) {
        var matched = await selectConversationByBuyer(sessionId, buyerName);
        if (!matched) {
          postToRust({
            type: 'send_message_result',
            ok: false,
            session_id: sessionId || undefined,
            buyer_name: buyerName,
            detail: '未在左侧会话列表中找到买家「' + (buyerName || sessionId) + '」'
          });
          return false;
        }
      }

      var inputEl = findChatInput();
      if (!inputEl) {
        postToRust({
          type: 'send_message_result',
          ok: false,
          session_id: sessionId || undefined,
          buyer_name: buyerName,
          detail: '未找到 goofish.com/im 聊天输入框'
        });
        return false;
      }

      inputEl.focus();
      if (inputEl.tagName === 'TEXTAREA' || inputEl.tagName === 'INPUT') {
        var proto =
          inputEl.tagName === 'TEXTAREA'
            ? HTMLTextAreaElement.prototype
            : HTMLInputElement.prototype;
        var descriptor = Object.getOwnPropertyDescriptor(proto, 'value');
        if (descriptor && typeof descriptor.set === 'function') {
          descriptor.set.call(inputEl, content);
        } else {
          inputEl.value = content;
        }
        inputEl.dispatchEvent(new Event('input', { bubbles: true }));
        inputEl.dispatchEvent(new Event('change', { bubbles: true }));
      } else {
        inputEl.textContent = content;
        inputEl.dispatchEvent(
          new InputEvent('input', {
            bubbles: true,
            inputType: 'insertText',
            data: content
          })
        );
      }

      await sleep(80);
      var sendBtn = findSendButton();
      if (sendBtn) {
        sendBtn.click();
      } else {
        inputEl.dispatchEvent(
          new KeyboardEvent('keydown', {
            key: 'Enter',
            code: 'Enter',
            keyCode: 13,
            which: 13,
            bubbles: true,
            cancelable: true
          })
        );
      }

      await sleep(320);
      var remainingVal =
        inputEl.tagName === 'TEXTAREA' || inputEl.tagName === 'INPUT'
          ? safeStr(inputEl.value)
          : safeStr(inputEl.textContent);

      // If send button didn't clear the box, send Enter key as backup
      if (remainingVal === content && sendBtn) {
        inputEl.dispatchEvent(
          new KeyboardEvent('keydown', {
            key: 'Enter',
            code: 'Enter',
            keyCode: 13,
            which: 13,
            bubbles: true,
            cancelable: true
          })
        );
        await sleep(250);
        remainingVal =
          inputEl.tagName === 'TEXTAREA' || inputEl.tagName === 'INPUT'
            ? safeStr(inputEl.value)
            : safeStr(inputEl.textContent);
      }

      var ok = remainingVal !== content;
      postToRust({
        type: 'send_message_result',
        ok: ok,
        session_id: sessionId || undefined,
        buyer_name: buyerName,
        detail: ok
          ? '已通过内置小窗发送至闲鱼买家「' + (buyerName || sessionId) + '」'
          : '已填充内容但发送未确认清空输入框，请检查内置小窗聊天状态'
      });
      return ok;
    } catch (err) {
      postToRust({
        type: 'send_message_result',
        ok: false,
        session_id: sessionId || undefined,
        buyer_name: buyerName,
        detail: '发送消息异常：' + safeStr(err && err.message ? err.message : err)
      });
      return false;
    }
  }

  async function polishProduct(params) {
    var opts = params && typeof params === 'object' ? params : {};
    var productId = opts.product_id !== undefined ? Number(opts.product_id) : undefined;
    var externalItemId = safeStr(opts.external_item_id || opts.item_id || '');

    if (!externalItemId) {
      postToRust({
        type: 'polish_result',
        ok: false,
        product_id: productId,
        external_item_id: externalItemId,
        message: '缺少真实闲鱼商品 external_item_id，无法执行实盘擦亮'
      });
      return false;
    }

    var candidateApis = [
      'mtop.taobao.idle.item.polish',
      'mtop.taobao.idle.item.update.polish',
      'mtop.idle.item.polish'
    ];
    var lastRetMsg = '';

    for (var i = 0; i < candidateApis.length; i++) {
      var apiName = candidateApis[i];
      try {
        var res = await callMtop(apiName, '1.0', { itemId: String(externalItemId) });
        var ret0 = Array.isArray(res && res.ret) && res.ret[0] ? String(res.ret[0]) : '';
        lastRetMsg = ret0 || lastRetMsg;

        if (ret0.indexOf('SUCCESS::') === 0) {
          postToRust({
            type: 'polish_result',
            ok: true,
            product_id: productId,
            external_item_id: externalItemId,
            message: '实盘擦亮成功 (' + apiName + '): ' + ret0
          });
          return true;
        }

        // Only continue fallback when API does not exist; stop immediately on business/session errors
        if (
          ret0.indexOf('FAIL_SYS_API_NOT_FOUND') >= 0 ||
          ret0.indexOf('API_NOT_EXIST') >= 0 ||
          ret0.indexOf('FAIL_SYS_SERVICE_NOT_EXISTS') >= 0
        ) {
          continue;
        }

        if (ret0) {
          postToRust({
            type: 'polish_result',
            ok: false,
            product_id: productId,
            external_item_id: externalItemId,
            message: '闲鱼返回擦亮失败 (' + apiName + '): ' + ret0
          });
          return false;
        }
      } catch (err) {
        lastRetMsg = safeStr(err && err.message ? err.message : err);
      }
    }

    // Fallback: if on seller console page with an explicit polish button for this item
    try {
      var hostLower = String((window.location && window.location.hostname) || '').toLowerCase();
      if (hostLower.indexOf('seller.goofish.com') >= 0) {
        var btns = document.querySelectorAll('button, a, [role="button"]');
        for (var b = 0; b < btns.length; b++) {
          var btn = btns[b];
          var txt = safeStr(btn.textContent);
          if (txt === '擦亮' && btn.closest && btn.closest('tr, [class*="item"]')) {
            var rowText = safeStr(btn.closest('tr, [class*="item"]').textContent);
            if (rowText.indexOf(externalItemId) >= 0) {
              btn.click();
              postToRust({
                type: 'polish_result',
                ok: true,
                product_id: productId,
                external_item_id: externalItemId,
                message: '已点击卖家后台商品擦亮按钮'
              });
              return true;
            }
          }
        }
      }
    } catch (_domErr) {}

    postToRust({
      type: 'polish_result',
      ok: false,
      product_id: productId,
      external_item_id: externalItemId,
      message:
        '实盘擦亮接口未返回成功' + (lastRetMsg ? '：' + lastRetMsg : '（请确认内置小窗已登录）')
    });
    return false;
  }

  function setNativeInputValue(el, value) {
    if (!el) return false;
    try {
      el.focus();
      var proto =
        el.tagName === 'TEXTAREA'
          ? window.HTMLTextAreaElement && window.HTMLTextAreaElement.prototype
          : window.HTMLInputElement && window.HTMLInputElement.prototype;
      var desc = proto ? Object.getOwnPropertyDescriptor(proto, 'value') : null;
      if (desc && typeof desc.set === 'function') {
        desc.set.call(el, String(value));
      } else if ('value' in el) {
        el.value = String(value);
      } else {
        el.textContent = String(value);
      }
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
      el.dispatchEvent(new Event('blur', { bubbles: true }));
      return true;
    } catch (_e) {
      return false;
    }
  }

  function injectBase64Image(fileInput, base64Data, fileName) {
    if (!fileInput || !base64Data) return false;
    try {
      var bin = window.atob(base64Data);
      var bytes = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) {
        bytes[i] = bin.charCodeAt(i);
      }
      var file = new File([bytes], fileName || 'cover.png', { type: 'image/png' });
      var dt = new DataTransfer();
      dt.items.add(file);
      fileInput.files = dt.files;
      fileInput.dispatchEvent(new Event('input', { bubbles: true }));
      fileInput.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    } catch (_e) {
      return false;
    }
  }

  async function publishProduct(params) {
    var opts = params && typeof params === 'object' ? params : {};
    var taskId = opts.task_id !== undefined ? Number(opts.task_id) : undefined;
    var productId = opts.product_id !== undefined ? Number(opts.product_id) : undefined;
    var targetUrl = safeStr(opts.publish_url || 'https://www.goofish.com/publish');
    var curHref = String((window.location && window.location.href) || '');

    // 若当前不在闲鱼发布页，先暂存待发布任务并自动跳转到 /publish，页面加载后由 bootstrap 自动续传
    if (curHref.indexOf('/publish') < 0) {
      try {
        sessionStorage.setItem('__XYHUB_PENDING_PUBLISH__', JSON.stringify(opts));
      } catch (_s) {}
      window.location.href = targetUrl;
      return true;
    }

    try {
      sessionStorage.removeItem('__XYHUB_PENDING_PUBLISH__');
    } catch (_r) {}

    try {
      // 1. 等待发布页表单元素就绪（最多 12 秒）
      var descEl = null;
      var fileInput = null;
      for (var wait = 0; wait < 24; wait++) {
        descEl =
          document.querySelector('textarea') ||
          document.querySelector('[contenteditable="true"][role="textbox"]') ||
          document.querySelector('[contenteditable="true"]');
        fileInput = document.querySelector('input[type="file"]');
        if (descEl || fileInput) break;
        await sleep(500);
      }

      if (!descEl && !fileInput) {
        postToRust({
          type: 'publish_result',
          ok: false,
          needs_manual: true,
          task_id: taskId,
          product_id: productId,
          message: '当前页面未检测到闲鱼发布表单（可能需登录或风控验证），请在内置小窗确认'
        });
        return false;
      }

      // 2. 自动注入高清主图 PNG
      var imageInjected = false;
      if (fileInput && opts.image_base64) {
        imageInjected = injectBase64Image(fileInput, opts.image_base64, opts.image_name || 'cover.png');
        await sleep(1600);
      }

      // 3. 自动填入完整标题 + 详情文案
      var fullText =
        safeStr(opts.title) + (opts.description ? '\n\n' + safeStr(opts.description) : '');
      var textFilled = false;
      if (descEl) {
        if (descEl.tagName === 'TEXTAREA' || descEl.tagName === 'INPUT') {
          textFilled = setNativeInputValue(descEl, fullText);
        } else {
          descEl.focus();
          descEl.textContent = fullText;
          descEl.dispatchEvent(new Event('input', { bubbles: true }));
          textFilled = true;
        }
      }
      await sleep(500);

      // 4. 自动填入价格
      var priceFilled = false;
      var priceStr =
        opts.price !== undefined && opts.price !== null ? String(Number(opts.price)) : '';
      if (priceStr) {
        var inputs = document.querySelectorAll('input');
        for (var k = 0; k < inputs.length; k++) {
          var inp = inputs[k];
          var ph = safeStr(inp.getAttribute('placeholder'));
          var nm = safeStr(inp.getAttribute('name'));
          var cls = safeStr(inp.className);
          var tp = safeStr(inp.getAttribute('type'));
          if (tp === 'file' || tp === 'checkbox' || tp === 'radio' || tp === 'hidden') continue;
          if (
            ph.indexOf('价') >= 0 ||
            ph.indexOf('0.00') >= 0 ||
            nm.toLowerCase().indexOf('price') >= 0 ||
            cls.toLowerCase().indexOf('price') >= 0
          ) {
            priceFilled = setNativeInputValue(inp, priceStr);
            if (priceFilled) break;
          }
        }
      }
      await sleep(800);

      // 5. 先检测当前分类是否被闲鱼网页端限制发布（防止重复点击刷屏红字 Toast）
      var bodyTextBefore = safeStr(document.body && document.body.innerText);
      var webUnsupportedBefore =
        bodyTextBefore.indexOf('网页版暂不支持发布此分类') >= 0 ||
        bodyTextBefore.indexOf('当前分类不支持网页端发布') >= 0;

      if (webUnsupportedBefore) {
        postToRust({
          type: 'publish_result',
          ok: false,
          needs_manual: true,
          pause_queue: true,
          task_id: taskId,
          product_id: productId,
          message:
            '主图、文案与价格已自动填好，但闲鱼网页端限制该虚拟类目直接提交：请在内置小窗点右下角二维码用闲鱼App扫码 2 秒继续发布（或点分类旁 × 切换网页支持类目后点发布）'
        });
        return false;
      }

      // 6. 若开启 auto_submit 则尝试点击「发布」按钮（单次点击，绝不循环刷屏）
      var submitted = false;
      var webUnsupportedAfter = false;
      if (opts.auto_submit) {
        var allBtns = document.querySelectorAll('button, [role="button"], div');
        var pubBtn = null;
        for (var j = 0; j < allBtns.length; j++) {
          var b = allBtns[j];
          var t = safeStr(b.textContent);
          if (t === '发布' || t === '确认发布' || t === '立即发布') {
            var rect = b.getBoundingClientRect ? b.getBoundingClientRect() : null;
            if (rect && rect.width > 30 && rect.height > 20) {
              pubBtn = b;
              break;
            }
          }
        }
        if (pubBtn) {
          pubBtn.click();
          await sleep(2200);
          var afterText = safeStr(document.body && document.body.innerText);
          webUnsupportedAfter =
            afterText.indexOf('网页版暂不支持发布此分类') >= 0 ||
            afterText.indexOf('当前分类不支持网页端发布') >= 0;
          var afterHref = String((window.location && window.location.href) || '');
          var hasCaptcha = !!document.querySelector(
            '[id*="baxia"], [class*="baxia"], [class*="nc_wrapper"], iframe[src*="captcha"]'
          );
          if (!webUnsupportedAfter && !hasCaptcha && afterHref.indexOf('/publish') < 0) {
            submitted = true;
          }
        }
      }

      if (submitted) {
        postToRust({
          type: 'publish_result',
          ok: true,
          needs_manual: false,
          task_id: taskId,
          product_id: productId,
          message:
            '已自动完成填图(' +
            (imageInjected ? '✓' : '-') +
            ')、文案(' +
            (textFilled ? '✓' : '-') +
            ')、价格(' +
            (priceFilled ? '✓' : '-') +
            ')并提交发布'
        });
        return true;
      }

      postToRust({
        type: 'publish_result',
        ok: false,
        needs_manual: true,
        pause_queue: webUnsupportedAfter,
        task_id: taskId,
        product_id: productId,
        message: webUnsupportedAfter
          ? '主图、文案与价格已自动填好，但闲鱼网页端限制该虚拟类目直接提交：请在内置小窗扫码继续发布或切换类目后点击发布（队列已自动暂停防冲掉表单）'
          : '已自动填充主图(' +
            (imageInjected ? '成功' : '待传') +
            ')、文案(' +
            (textFilled ? '成功' : '待填') +
            ')、价格(' +
            (priceFilled ? '成功' : '待填') +
            ')，请在内置小窗确认类目/所在地或滑块后点击发布'
      });
      return false;
    } catch (err) {
      postToRust({
        type: 'publish_result',
        ok: false,
        needs_manual: false,
        task_id: taskId,
        product_id: productId,
        message: '发布页自动填充异常：' + safeStr(err && err.message ? err.message : err)
      });
      return false;
    }
  }

  var bridgeController = {
    version: '1.1.0',
    checkLogin: checkLogin,
    syncProducts: syncProducts,
    syncChats: syncChats,
    syncAll: syncAll,
    publishProduct: publishProduct,
    sendMessage: function (arg1, arg2, arg3) {
      if (arg1 && typeof arg1 === 'object') {
        return sendMessage(arg1);
      }
      return sendMessage({
        session_id: arg1,
        buyer_name: arg2,
        content: arg3
      });
    },
    polishProduct: function (arg1, arg2) {
      if (arg1 && typeof arg1 === 'object') {
        return polishProduct(arg1);
      }
      return polishProduct({
        product_id: arg1,
        external_item_id: arg2
      });
    },
    getDebugState: function () {
      return {
        loginInfo: state.loginInfo,
        cachedProducts: Object.keys(state.productCache).length,
        cachedWsConvs: Object.keys(state.wsConvCache).length
      };
    }
  };

  window.__XYHUB_BRIDGE__ = bridgeController;
  window.__xgjBridge = bridgeController;

  // Bootstrap lifecycle hooks
  function bootstrap() {
    try {
      startImObserver();
      setTimeout(function () {
        checkLogin(false);
        scanImForLiveMessages();
        // 跨页跳转后自动续传待发布商品任务
        try {
          var pendingRaw = sessionStorage.getItem('__XYHUB_PENDING_PUBLISH__');
          if (pendingRaw && String((window.location && window.location.href) || '').indexOf('/publish') >= 0) {
            var pending = JSON.parse(pendingRaw);
            publishProduct(pending);
          }
        } catch (_pubErr) {}
      }, 1500);
      setInterval(function () {
        checkLogin(false);
        scanImForLiveMessages();
      }, 15000);
      window.addEventListener('hashchange', function () {
        state.imBaselineReady = false;
        setTimeout(function () {
          checkLogin(false);
          scanImForLiveMessages();
        }, 600);
      });
      window.addEventListener('popstate', function () {
        state.imBaselineReady = false;
        setTimeout(function () {
          checkLogin(false);
          scanImForLiveMessages();
        }, 600);
      });
    } catch (_bootErr) {}
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', bootstrap, { once: true });
  } else {
    bootstrap();
  }
})();
