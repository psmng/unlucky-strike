// /gallery/upload/: pick photos (several picks add up), preview and remove
// them, send them at original size (or shrunk in the browser when "용량
// 줄여서 올리기" is on, photo-prep.js), fill the date taken from EXIF, then
// upload with a progress bar. The server removes GPS location on save. Errors stay on the page with
// the selection kept, so a retry is one tap. Without JS the plain form posts.
(function () {
  "use strict";

  var form = document.getElementById("upload-form");
  var input = document.getElementById("id_images");
  var prep = window.PhotoPrep;
  if (!form || !input || !prep || !window.FormData || !window.XMLHttpRequest) { return; }

  var dropzone = document.getElementById("dropzone");
  var list = document.getElementById("photo-list");
  var summary = document.getElementById("photo-summary");
  var shrink = document.getElementById("id_shrink");
  var maxFile = Number(form.getAttribute("data-max-file")) || Infinity;
  var maxTotal = Number(form.getAttribute("data-max-total")) || Infinity;
  var takenDate = document.getElementById("id_taken_date");
  var takenHint = document.getElementById("taken-hint");
  var submit = document.getElementById("upload-submit");
  var progressBox = document.getElementById("upload-progress");
  var progress = progressBox.querySelector("progress");
  var progressText = progressBox.querySelector("output");
  var alertBox = document.getElementById("upload-alert");

  var items = [];
  var nextId = 1;
  var working = null; // Promise of the running preparation queue
  var uploading = false;
  var dateTouched = takenDate.value !== "";
  var wakeLock = null;

  form.classList.add("js-upload");
  input.removeAttribute("required");
  takenDate.addEventListener("input", function () { dateTouched = true; takenHint.hidden = true; });

  function showErrors(messages) {
    alertBox.innerHTML = "";
    messages.forEach(function (m) {
      var p = document.createElement("p");
      p.textContent = m;
      alertBox.appendChild(p);
    });
    alertBox.hidden = messages.length === 0;
    if (messages.length) { alertBox.scrollIntoView({ block: "center", behavior: "smooth" }); }
  }

  function readyItems() {
    return items.filter(function (it) { return it.state === "ready"; });
  }

  function updateSummary() {
    var ready = readyItems();
    var total = ready.reduce(function (n, it) { return n + it.file.size; }, 0);
    var pending = items.filter(function (it) { return it.state === "preparing"; }).length;
    var bad = items.filter(function (it) { return it.state === "error"; }).length;
    var parts = [];
    if (items.length) {
      parts.push("사진 " + ready.length + "장, " + prep.formatBytes(total));
      if (pending) { parts.push(pending + "장 준비 중"); }
      if (bad) { parts.push(bad + "장은 올릴 수 없음"); }
    }
    summary.textContent = parts.join(" · ");
    dropzone.classList.toggle("has-photos", items.length > 0);
  }

  function setCaption(it) {
    var text;
    if (it.state === "preparing") {
      text = "준비 중…";
    } else if (it.state === "error") {
      text = it.message;
    } else if (it.changed) {
      text = prep.formatBytes(it.original.size) + " → " + prep.formatBytes(it.file.size);
    } else {
      text = prep.formatBytes(it.file.size);
    }
    it.caption.textContent = text;
    it.li.classList.toggle("is-error", it.state === "error");
  }

  function addFiles(files) {
    showErrors([]);
    Array.prototype.forEach.call(files, function (file) {
      var it = { id: nextId++, original: file, file: file, state: "preparing", changed: false, message: "" };
      var li = document.createElement("li");
      var thumb = document.createElement("div");
      thumb.className = "thumb";
      var img = document.createElement("img");
      img.alt = "";
      img.width = 96;
      img.height = 96;
      it.url = URL.createObjectURL(file);
      img.src = it.url;
      img.onerror = function () { thumb.classList.add("no-preview"); };
      thumb.appendChild(img);
      var caption = document.createElement("small");
      var remove = document.createElement("button");
      remove.type = "button";
      remove.className = "remove";
      remove.textContent = "×";
      remove.setAttribute("aria-label", file.name + " 빼기");
      remove.addEventListener("click", function () { removeItem(it); });
      li.appendChild(thumb);
      li.appendChild(caption);
      li.appendChild(remove);
      list.appendChild(li);
      it.li = li;
      it.caption = caption;
      items.push(it);
      setCaption(it);
      if (!dateTouched && !takenDate.value) {
        prep.readExifDate(file).then(function (date) {
          if (date && !dateTouched && !takenDate.value) {
            takenDate.value = date;
            takenHint.hidden = false;
          }
        });
      }
    });
    // The same picker can be opened again to add more.
    input.value = "";
    updateSummary();
    runQueue();
  }

  function removeItem(it) {
    if (uploading) { return; }
    items = items.filter(function (x) { return x !== it; });
    URL.revokeObjectURL(it.url);
    it.li.remove();
    updateSummary();
  }

  // One photo at a time: decoding several 12 MP photos at once can run a
  // phone browser out of memory and reload the tab.
  function runQueue() {
    if (working) { return working; }
    working = (function next() {
      var it = items.filter(function (x) { return x.state === "preparing"; })[0];
      if (!it) { working = null; return Promise.resolve(); }
      return prep.prepare(it.original, { keepOriginal: !(shrink && shrink.checked) }).then(function (r) {
        if (items.indexOf(it) !== -1) {
          var error = r.error || (r.file.size > maxFile
            ? "한 장에 " + prep.formatBytes(maxFile) + "까지 올릴 수 있습니다. '용량 줄여서 올리기'를 켜세요." : "");
          it.file = r.file;
          it.changed = r.changed;
          it.state = error ? "error" : "ready";
          it.message = error;
          setCaption(it);
          updateSummary();
        }
        return next();
      }, function () {
        it.file = it.original;
        it.state = "ready";
        setCaption(it);
        return next();
      });
    })();
    return working;
  }

  input.addEventListener("change", function () {
    if (input.files && input.files.length) { addFiles(input.files); }
  });

  if (shrink) {
    shrink.addEventListener("change", function () {
      items.forEach(function (it) {
        if (it.state !== "error") { it.state = "preparing"; setCaption(it); }
      });
      updateSummary();
      runQueue();
    });
  }

  ["dragenter", "dragover"].forEach(function (type) {
    dropzone.addEventListener(type, function (e) { e.preventDefault(); dropzone.classList.add("dragover"); });
  });
  ["dragleave", "drop"].forEach(function (type) {
    dropzone.addEventListener(type, function (e) { e.preventDefault(); dropzone.classList.remove("dragover"); });
  });
  dropzone.addEventListener("drop", function (e) {
    if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length) { addFiles(e.dataTransfer.files); }
  });

  function setUploading(on) {
    uploading = on;
    submit.disabled = on;
    input.disabled = on;
    form.classList.toggle("is-uploading", on);
    progressBox.hidden = !on;
    if (on && navigator.wakeLock && navigator.wakeLock.request) {
      // Keep the phone screen on: a locked screen can pause the upload.
      navigator.wakeLock.request("screen").then(function (l) { wakeLock = l; }, function () {});
    } else if (!on && wakeLock) {
      wakeLock.release().catch(function () {});
      wakeLock = null;
    }
  }

  function messageFor(xhr) {
    var data = null;
    try { data = JSON.parse(xhr.responseText); } catch (e) { /* not JSON */ }
    if (data && data.errors && data.errors.length) { return data.errors; }
    if (xhr.status === 413) { return ["사진이 너무 큽니다. 몇 장씩 나눠서 올리세요."]; }
    if (xhr.status === 502 || xhr.status === 503 || xhr.status === 504) {
      return ["서버가 잠시 응답하지 않습니다(업데이트 중일 수 있습니다). 1분 뒤 다시 올려 주세요."];
    }
    var text = (xhr.responseText || "").trim();
    if (text && text.length < 300 && text.indexOf("<") === -1) { return [text]; }
    return ["업로드하지 못했습니다 (HTTP " + xhr.status + "). 다시 시도하세요."];
  }

  function send() {
    var ready = readyItems();
    if (!ready.length) {
      showErrors([items.length ? "올릴 수 있는 사진이 없습니다." : "사진을 한 장 이상 고르세요."]);
      setUploading(false);
      return;
    }
    var data = new FormData(form);
    data.delete("images");
    ready.forEach(function (it) { data.append("images", it.file, it.file.name); });
    var total = ready.reduce(function (n, it) { return n + it.file.size; }, 0);
    if (total > maxTotal) {
      showErrors(["한 번에 " + prep.formatBytes(maxTotal) + "까지 올릴 수 있습니다(지금 " + prep.formatBytes(total) +
        "). 몇 장씩 나눠 올리거나 '용량 줄여서 올리기'를 켜세요."]);
      setUploading(false);
      return;
    }

    var xhr = new XMLHttpRequest();
    xhr.open("POST", form.getAttribute("action") || window.location.pathname);
    xhr.setRequestHeader("X-Requested-With", "XMLHttpRequest");
    xhr.upload.onprogress = function (e) {
      var sent = e.lengthComputable ? e.loaded / e.total : 0;
      progress.value = Math.round(sent * 100);
      progressText.textContent = sent >= 1
        ? "서버에서 저장하는 중…"
        : "올리는 중 " + Math.round(sent * 100) + "% (" + prep.formatBytes(total * sent) + " / " + prep.formatBytes(total) + ")";
    };
    xhr.onload = function () {
      var data = null;
      try { data = JSON.parse(xhr.responseText); } catch (e) { /* handled below */ }
      if (xhr.status === 200 && data && data.ok && data.url) {
        progressText.textContent = "완료. 게시물로 이동합니다.";
        uploading = false;
        window.location.href = data.url;
        return;
      }
      setUploading(false);
      showErrors(messageFor(xhr));
    };
    xhr.onerror = function () {
      setUploading(false);
      showErrors(["네트워크 연결이 끊겨 업로드하지 못했습니다. 연결 상태를 확인하고 다시 올려 주세요. 고른 사진은 그대로 있습니다."]);
    };
    progress.value = 0;
    progressText.textContent = "올리는 중 0%";
    xhr.send(data);
  }

  form.addEventListener("submit", function (e) {
    e.preventDefault();
    if (uploading) { return; }
    showErrors([]);
    setUploading(true);
    progress.removeAttribute("value");
    progressText.textContent = "사진 준비 중…";
    Promise.resolve(runQueue()).then(send);
  });

  window.addEventListener("beforeunload", function (e) {
    if (uploading) {
      e.preventDefault();
      e.returnValue = "";
    }
  });
})();
