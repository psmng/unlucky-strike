/* 징크스 연구소: share a jinx verdict or a birthday result. Everything else is server-rendered. */
(function () {
  "use strict";

  var button = document.getElementById("jx-copy");
  var status = document.getElementById("jx-status");
  if (!button) return;

  function track(action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "jinx-lab", action: action });
  }
  function say(text) {
    if (status) status.textContent = text;
  }

  button.addEventListener("click", function () {
    var url = location.origin + location.pathname;
    var text = button.getAttribute("data-text") || document.title;
    if (navigator.share) {
      navigator.share({ title: "징크스 연구소", text: text, url: url }).then(function () { track("share"); }).catch(function () {});
      return;
    }
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text + " " + url).then(function () {
        say("링크를 복사했습니다.");
        track("share");
      }, function () { say("주소창의 링크를 복사해 주세요."); });
    } else {
      say("주소창의 링크를 복사해 주세요.");
    }
  });
})();
