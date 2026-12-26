// /admin/<resource>/add/ and /change/: TinyMCE editor, slug from title,
// character counters, category filter, Cmd/Ctrl+S to save and a warning
// before leaving with unsaved changes.
// License: PolyForm-Noncommercial-1.0.0 OR GPL-2.0-or-later (this file runs
// together with TinyMCE, which is GPL-2.0-or-later).
(function () {
  "use strict";

  var form = document.getElementById("adm-form");
  if (!form) { return; }
  var csrfInput = form.querySelector('input[name="csrfmiddlewaretoken"]');
  var csrf = csrfInput ? csrfInput.value : "";
  var dirty = false;
  var submitting = false;

  function markDirty() { dirty = true; }

  function saveAndContinue() {
    var button = form.querySelector('button[name="_continue"]');
    if (!button || submitting) { return; }
    if (form.requestSubmit) { form.requestSubmit(button); } else { button.click(); }
  }

  // TinyMCE (only loaded when the form has an HTML field).
  var html = form.querySelector("textarea.adm-html");
  if (html && window.tinymce) {
    window.tinymce.init({
      target: html,
      license_key: "gpl",
      language: "ko_KR",
      language_url: html.getAttribute("data-lang-url"),
      height: 640,
      min_height: 360,
      resize: true,
      toolbar_sticky: true,
      menubar: "edit insert format table",
      plugins: "link image lists table code codesample autolink media fullscreen",
      toolbar: "undo redo | blocks | bold italic underline | bullist numlist | link image media table | codesample code | fullscreen",
      convert_urls: false,
      promotion: false,
      branding: false,
      image_dimensions: false,
      setup: function (editor) {
        editor.on("dirty input change", markDirty);
        editor.addShortcut("meta+s", "저장하고 계속 편집", saveAndContinue);
      },
      images_upload_handler: function (blobInfo) {
        var data = new FormData();
        data.append("file", blobInfo.blob(), blobInfo.filename());
        return fetch(html.getAttribute("data-upload-url"), {
          method: "POST", body: data, credentials: "same-origin", headers: { "X-CSRFToken": csrf }
        }).then(function (r) {
          if (!r.ok) {
            return r.text().then(function (t) {
              var msg = t && t.length < 300 && t.indexOf("<") === -1 ? t : "HTTP " + r.status;
              throw new Error("업로드 실패: " + msg);
            });
          }
          return r.json();
        }).then(function (json) { return json.location; });
      }
    });
  }

  // Gallery post photos: originals are sent (HEIC converted where the
  // browser can; photo-prep.js), and the date taken comes from EXIF. The
  // server removes GPS location on save.
  var newImages = document.getElementById("id_new_images");
  var preparing = null;
  if (newImages && window.PhotoPrep && window.DataTransfer) {
    var prepStatus = document.createElement("span");
    prepStatus.className = "adm-help";
    prepStatus.setAttribute("aria-live", "polite");
    newImages.insertAdjacentElement("afterend", prepStatus);
    var newTaken = document.getElementById("id_new_taken_date");
    newImages.addEventListener("change", function () {
      var files = Array.prototype.slice.call(newImages.files || []);
      if (!files.length) { prepStatus.textContent = ""; return; }
      if (newTaken && !newTaken.value) {
        window.PhotoPrep.readExifDate(files[0]).then(function (d) { if (d && !newTaken.value) { newTaken.value = d; } });
      }
      var out = [];
      var after = 0;
      var problems = [];
      preparing = files.reduce(function (chain, file, i) {
        return chain.then(function () {
          prepStatus.textContent = "사진 준비 중 " + (i + 1) + "/" + files.length;
          return window.PhotoPrep.prepare(file, { keepOriginal: true }).then(function (r) {
            if (r.error) { problems.push(file.name + ": " + r.error); return; }
            after += r.file.size;
            out.push(r.file);
          }, function () { out.push(file); });
        });
      }, Promise.resolve()).then(function () {
        var dt = new DataTransfer();
        out.forEach(function (f) { dt.items.add(f); });
        newImages.files = dt.files;
        prepStatus.textContent = out.length + "장 준비됨 (" + window.PhotoPrep.formatBytes(after) + ", 위치 정보는 저장할 때 지움)" +
          (problems.length ? " · 제외: " + problems.join(" / ") : "");
        preparing = null;
      });
    });
  }

  // Slug follows the title on new items until it is edited by hand.
  var title = document.getElementById("id_title");
  var slug = document.getElementById("id_slug");
  if (title && slug && !slug.value) {
    title.addEventListener("input", function () {
      if (slug.dataset.touched) { return; }
      slug.value = title.value.trim().toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/[\s_-]+/g, "-").replace(/^-|-$/g, "");
    });
    slug.addEventListener("input", function () { slug.dataset.touched = "1"; });
  }

  // "12 / 255" under text inputs with a length limit.
  form.querySelectorAll("input[data-count]").forEach(function (input) {
    var out = document.createElement("span");
    out.className = "adm-counter";
    out.setAttribute("aria-live", "polite");
    input.insertAdjacentElement("afterend", out);
    function update() {
      var n = Array.from(input.value).length;
      out.textContent = n + " / " + input.maxLength;
    }
    input.addEventListener("input", update);
    update();
  });

  // Filter long checkbox lists (blog categories).
  form.querySelectorAll(".adm-check-filter").forEach(function (box) {
    var items = box.parentNode.querySelectorAll("li");
    box.addEventListener("input", function () {
      var q = box.value.trim().toLowerCase();
      items.forEach(function (li) {
        var checked = li.querySelector("input:checked");
        li.hidden = q !== "" && !checked && li.textContent.toLowerCase().indexOf(q) === -1;
      });
    });
    box.addEventListener("keydown", function (e) { if (e.key === "Enter") { e.preventDefault(); } });
  });

  form.addEventListener("input", function (e) {
    if (!e.target.classList.contains("adm-check-filter")) { markDirty(); }
  });
  form.addEventListener("change", function (e) {
    if (!e.target.classList.contains("adm-check-filter")) { markDirty(); }
  });

  document.addEventListener("keydown", function (e) {
    if ((e.metaKey || e.ctrlKey) && !e.altKey && (e.key === "s" || e.key === "S")) {
      e.preventDefault();
      saveAndContinue();
    }
  });

  form.addEventListener("submit", function (e) {
    if (submitting) { e.preventDefault(); return; }
    if (preparing) {
      // Send once the photos are ready, with the button that was pressed.
      e.preventDefault();
      var submitter = e.submitter;
      preparing.then(function () {
        if (form.requestSubmit) { form.requestSubmit(submitter || undefined); } else { form.submit(); }
      });
      return;
    }
    submitting = true;
    form.classList.add("is-saving");
  });

  window.addEventListener("beforeunload", function (e) {
    if (dirty && !submitting) {
      e.preventDefault();
      e.returnValue = "";
    }
  });
})();
