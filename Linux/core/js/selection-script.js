(function () {
  if (window.__officeSelection) return;
  window.__officeSelection = true;
  function read() {
    var el = document.activeElement;
    if (el && el.tagName === 'INPUT' && el.type === 'password') return '';
    if (el && (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT')) {
      try {
        var from = el.selectionStart, to = el.selectionEnd;
        if (typeof from === 'number' && typeof to === 'number' && to > from) return el.value.slice(from, to);
      } catch (e) {}
    }
    var s = document.getSelection();
    return s ? s.toString() : '';
  }
  document.addEventListener('contextmenu', function (e) {
    // A right-click of yours only: a page can dispatch one itself.
    if (!e.isTrusted) return;
    var relay = window.webkit && webkit.messageHandlers && webkit.messageHandlers.officeSelection;
    if (!relay) return;
    var text = read();
    // An address is short; a page selected whole is not one.
    relay.postMessage({ text: text.length > 2048 ? '' : text });
  }, true);
})();
