(function () {
  'use strict';

  function base64UrlDecode(token) {
    var b64 = token.replace(/-/g, '+').replace(/_/g, '/');
    while (b64.length % 4 !== 0) {
      b64 += '=';
    }
    var binary = atob(b64);
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new TextDecoder('utf-8').decode(bytes);
  }

  function showToast(message) {
    var toast = document.getElementById('toast');
    if (!toast) return;
    toast.textContent = message;
    toast.hidden = false;
    window.clearTimeout(showToast._timer);
    showToast._timer = window.setTimeout(function () {
      toast.hidden = true;
    }, 3200);
  }

  function copyText(text, okMessage) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        function () {
          showToast(okMessage);
        },
        function () {
          fallbackCopy(text, okMessage);
        }
      );
      return;
    }
    fallbackCopy(text, okMessage);
  }

  function fallbackCopy(text, okMessage) {
    var area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    try {
      document.execCommand('copy');
      showToast(okMessage);
    } catch (_err) {
      showToast('Не удалось скопировать — выделите ссылку вручную');
    }
    document.body.removeChild(area);
  }

  function detectAndHighlightOS() {
    var ua = (navigator.userAgent || '').toLowerCase();
    var target = null;
    if (ua.indexOf('android') !== -1) {
      target = 'android';
    } else if (ua.indexOf('linux') !== -1 && ua.indexOf('android') === -1) {
      target = 'linux';
    } else if (ua.indexOf('win') !== -1) {
      target = 'windows';
    }
    if (!target) return;
    var card = document.querySelector('[data-os="' + target + '"]');
    if (card) {
      card.classList.add('is-detected');
    }
  }

  function initShareFlow() {
    var hash = window.location.hash || '';
    var search = new URLSearchParams(window.location.search);
    var token = null;
    var payload = null;

    if (hash.indexOf('#share=') === 0) {
      token = hash.slice('#share='.length).split('&')[0];
      try {
        payload = JSON.parse(base64UrlDecode(token));
      } catch (_err) {
        payload = null;
      }
    } else if (search.get('sub')) {
      payload = {
        v: 1,
        title: search.get('name') || 'Подписка AIDA67',
        kind: 'sub',
        url: search.get('sub'),
      };
    }

    if (!payload || !payload.url) return;

    var banner = document.getElementById('share-banner');
    var titleEl = document.getElementById('share-title');
    var descEl = document.getElementById('share-desc');
    var openBtn = document.getElementById('open-app-btn');
    var copyBtn = document.getElementById('copy-sub-btn');
    var qrCanvas = document.getElementById('share-qr');

    var deepLink = token
      ? 'aida67://share/' + token
      : 'aida67://import?url=' +
        encodeURIComponent(payload.url) +
        '&name=' +
        encodeURIComponent(payload.title || 'Подписка AIDA67');

    var safeTitle = (payload.title || 'Подписка AIDA67').trim();
    if (titleEl) {
      titleEl.textContent = 'Подписка: ' + safeTitle;
    }
    if (descEl) {
      var kindLabel = payload.kind === 'uri' ? 'сервер VPN' : 'подписку VPN';
      descEl.textContent =
        'Нажми кнопку — откроется AIDA67 и автоматически добавит ' +
        kindLabel +
        '. Ссылка читается локально в браузере и не отправляется на GitHub.';
    }
    if (openBtn) {
      openBtn.setAttribute('href', deepLink);
    }
    if (copyBtn) {
      copyBtn.onclick = function () {
        copyText(payload.url, 'Ссылка подписки скопирована');
      };
    }
    if (qrCanvas && window.AidaQR && typeof window.AidaQR.draw === 'function') {
      try {
        window.AidaQR.draw(qrCanvas, window.location.href);
      } catch (_err) {
        // Long subscription URLs can exceed compact QR capacity; hide gracefully if needed.
        qrCanvas.parentElement.hidden = true;
      }
    }
    if (banner) {
      banner.hidden = false;
    }
  }

  function initLinuxCopy() {
    var btn = document.getElementById('copy-cmd-btn');
    var code = document.getElementById('linux-cmd');
    if (!btn || !code) return;
    btn.addEventListener('click', function () {
      copyText(code.textContent.trim(), 'Команда установки скопирована');
    });
  }

  detectAndHighlightOS();
  initShareFlow();
  initLinuxCopy();
  window.addEventListener('hashchange', initShareFlow);
})();
