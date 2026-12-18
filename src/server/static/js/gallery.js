// Gallery: photo grid -> post viewer, and the post page itself.
// A tapped tile opens the post like a feed post (swipe or arrow through its
// photos, like, caption, tags, comments). The address changes to the post's
// own URL, so the phone's back button closes the viewer and the link can be
// shared. Without JS the tiles are plain links to the post page.
(function () {
  "use strict";

  var ICON_PREV = "‹";
  var ICON_NEXT = "›";

  function csrf() {
    var m = document.cookie.match(/(?:^|;)\s*csrftoken=([^;]+)/);
    return m ? m[1] : "";
  }

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) { e.className = cls; }
    if (text != null) { e.textContent = text; }
    return e;
  }

  // "2026-12-06T15:00:00+09:00" -> "2026-12-06 15:00"
  function shortTime(iso) {
    return iso ? iso.slice(0, 10) + " " + iso.slice(11, 16) : "";
  }

  // ---------- One post: carousel, like, share ----------

  function setupPost(post) {
    if (post.dataset.ready) { return post._api; }
    post.dataset.ready = "1";
    var media = post.querySelector(".gp-media");
    var track = post.querySelector(".gp-track");
    var slides = track ? track.querySelectorAll(".gp-slide") : [];
    var count = post.querySelector(".gp-count");
    var dots = post.querySelectorAll(".gp-dots span");
    var prev = post.querySelector(".gp-nav.prev");
    var next = post.querySelector(".gp-nav.next");
    var index = 0;

    function update() {
      if (!track) { return; }
      var i = Math.round(track.scrollLeft / Math.max(1, track.clientWidth));
      if (i === index && count && count.dataset.set) { return; }
      index = Math.max(0, Math.min(slides.length - 1, i));
      if (count) { count.textContent = (index + 1) + "/" + slides.length; count.dataset.set = "1"; }
      dots.forEach(function (d, j) { d.classList.toggle("on", j === index); });
      if (prev) { prev.hidden = index === 0; }
      if (next) { next.hidden = index >= slides.length - 1; }
      // Load the next photo early so a swipe never shows a blank.
      var ahead = slides[index + 1] && slides[index + 1].querySelector("img");
      if (ahead) { ahead.loading = "eager"; }
    }

    function go(i) {
      if (!track || i < 0 || i >= slides.length) { return false; }
      track.scrollTo({ left: i * track.clientWidth, behavior: "smooth" });
      return true;
    }

    if (track) {
      var pending = false;
      track.addEventListener("scroll", function () {
        if (pending) { return; }
        pending = true;
        window.requestAnimationFrame(function () { pending = false; update(); });
      }, { passive: true });
      if (prev) { prev.addEventListener("click", function () { go(index - 1); }); }
      if (next) { next.addEventListener("click", function () { go(index + 1); }); }
      dots.forEach(function (d, j) { d.addEventListener("click", function () { go(j); }); });
      // The box takes the first photo's shape, between 4:5 and 1.91:1.
      var first = slides[0] && slides[0].querySelector("img");
      var fit = function () {
        if (!first.naturalWidth) { return; }
        var r = Math.max(0.8, Math.min(1.91, first.naturalWidth / first.naturalHeight));
        media.style.setProperty("--gp-ratio", String(r));
      };
      if (first) {
        if (first.complete) { fit(); } else { first.addEventListener("load", fit); }
      }
      update();
    }

    var like = post.querySelector(".gp-like");
    var likes = post.querySelector(".gp-likes");
    if (like && like.dataset.url) {
      like.addEventListener("click", function () {
        if (like.disabled) { return; }
        like.disabled = true;
        fetch(like.dataset.url, {
          method: "POST",
          credentials: "same-origin",
          headers: { "X-CSRFToken": csrf(), "X-Requested-With": "XMLHttpRequest" }
        }).then(function (r) { return r.json(); }).then(function (data) {
          var on = data.status === "liked";
          like.setAttribute("aria-pressed", on ? "true" : "false");
          like.classList.toggle("on", on);
          if (likes) { likes.textContent = data.likes_count; }
          if (post._onLike) { post._onLike(on, data.likes_count); }
        }).catch(function () {}).then(function () { like.disabled = false; });
      });
    }

    var share = post.querySelector(".gp-share");
    if (share) {
      share.addEventListener("click", function () {
        var url = new URL(share.dataset.url, window.location.href).href;
        if (navigator.share && window.matchMedia("(pointer: coarse)").matches) {
          navigator.share({ url: url, title: document.title }).catch(function () {});
          return;
        }
        var done = function () {
          share.textContent = "복사됨";
          window.setTimeout(function () { share.textContent = "링크 복사"; }, 1500);
        };
        if (navigator.clipboard) { navigator.clipboard.writeText(url).then(done, function () {}); }
      });
    }

    post._api = { go: go, step: function (d) { return go(index + d); } };
    return post._api;
  }

  // ---------- Build a post from the viewer JSON ----------

  function buildPost(data, opts) {
    var post = el("article", "gp-post");
    var head = el("header", "gp-head");
    head.appendChild(el("span", "gp-id", "POST #" + data.id));
    if (data.uploaded_by) { head.appendChild(el("span", "gp-user", data.uploaded_by)); }
    var time = el("time", null, shortTime(data.created_at));
    time.dateTime = data.created_at || "";
    head.appendChild(time);
    if (data.is_public === false) { head.appendChild(el("span", "gp-badge", "비공개")); }
    post.appendChild(head);

    var photos = data.photos || [];
    var media = el("div", "gp-media");
    var track = el("div", "gp-track");
    track.tabIndex = 0;
    track.setAttribute("aria-label", "사진 " + photos.length + "장");
    photos.forEach(function (p, i) {
      var fig = el("figure", "gp-slide");
      var img = document.createElement("img");
      img.alt = (data.caption || "사진") + " (" + (i + 1) + "/" + photos.length + ")";
      img.decoding = "async";
      if (i > 0) { img.loading = "lazy"; }
      // The grid's small copy shows at once; the large one replaces it.
      if (i === 0 && opts && opts.placeholder) {
        img.src = opts.placeholder;
        var big = new Image();
        big.onload = function () { img.src = p.src; };
        big.src = p.src;
      } else {
        img.src = p.src;
      }
      fig.appendChild(img);
      track.appendChild(fig);
    });
    if (!photos.length) { track.appendChild(el("div", "gp-empty", "사진 없음")); }
    media.appendChild(track);
    if (photos.length > 1) {
      var prev = el("button", "gp-nav prev", ICON_PREV);
      prev.type = "button";
      prev.setAttribute("aria-label", "이전 사진");
      var next = el("button", "gp-nav next", ICON_NEXT);
      next.type = "button";
      next.setAttribute("aria-label", "다음 사진");
      media.appendChild(prev);
      media.appendChild(next);
      media.appendChild(el("span", "gp-count", "1/" + photos.length));
    }
    post.appendChild(media);
    if (photos.length > 1) {
      var dots = el("div", "gp-dots");
      dots.setAttribute("aria-hidden", "true");
      photos.forEach(function () { dots.appendChild(el("span")); });
      post.appendChild(dots);
    }

    var actions = el("div", "gp-actions");
    if (opts && opts.signedIn) {
      var like = el("button", "gp-like" + (data.liked ? " on" : ""), "♥ 좋아요");
      like.type = "button";
      like.dataset.url = "/gallery/post/" + data.id + "/like/";
      like.setAttribute("aria-pressed", data.liked ? "true" : "false");
      actions.appendChild(like);
    }
    var share = el("button", "gp-share", "링크 복사");
    share.type = "button";
    share.dataset.url = data.url;
    actions.appendChild(share);
    if (photos[0]) {
      var orig = el("a", "gp-orig", "원본");
      orig.href = photos[0].original;
      orig.target = "_blank";
      orig.rel = "noopener";
      actions.appendChild(orig);
    }
    var likeCount = el("span", "gp-like-count");
    likeCount.appendChild(document.createTextNode("♥ "));
    likeCount.appendChild(el("b", "gp-likes", String(data.likes_count || 0)));
    actions.appendChild(likeCount);
    post.appendChild(actions);

    var body = el("div", "gp-body");
    if (data.caption) { body.appendChild(el("p", "gp-caption", data.caption)); }
    if (data.tags && data.tags.length) {
      var tags = el("p", "gp-tags");
      data.tags.forEach(function (t) {
        var a = el("a", null, "#" + t);
        a.href = "/gallery/tag/" + encodeURIComponent(t) + "/";
        tags.appendChild(a);
        tags.appendChild(document.createTextNode(" "));
      });
      body.appendChild(tags);
    }
    var spec = el("p", "gp-spec");
    var specs = ["사진 " + photos.length + "장"];
    if (data.taken_date) { specs.unshift("촬영 " + data.taken_date); }
    spec.textContent = specs.join(" · ");
    if (data.album && data.album.url) {
      spec.appendChild(document.createTextNode(" · 앨범 "));
      var album = el("a", null, data.album.title || "");
      album.href = data.album.url;
      spec.appendChild(album);
    }
    body.appendChild(spec);
    post.appendChild(body);

    var comments = el("section", "gp-comments");
    comments.setAttribute("aria-label", "댓글");
    var list = data.comments || [];
    comments.appendChild(el("h2", null, "댓글 " + list.length));
    if (list.length) {
      var ul = el("ul");
      list.forEach(function (c) {
        var li = el("li");
        li.appendChild(el("b", null, c.username || "익명"));
        li.appendChild(document.createTextNode(" " + c.text + " "));
        li.appendChild(el("time", null, shortTime(c.created_at)));
        ul.appendChild(li);
      });
      comments.appendChild(ul);
    }
    if (opts && opts.signedIn) {
      var form = el("form", "gp-comment-form");
      form.method = "post";
      form.action = data.url;
      var token = el("input");
      token.type = "hidden";
      token.name = "csrfmiddlewaretoken";
      token.value = csrf();
      var label = el("label", "sr-only", "댓글");
      label.htmlFor = "gp-comment-" + data.id;
      var text = el("input");
      text.type = "text";
      text.name = "text";
      text.id = label.htmlFor;
      text.placeholder = "댓글 달기";
      text.required = true;
      text.maxLength = 1000;
      text.autocomplete = "off";
      var send = el("button", null, "게시");
      send.type = "submit";
      form.appendChild(token);
      form.appendChild(label);
      form.appendChild(text);
      form.appendChild(send);
      comments.appendChild(form);
    }
    post.appendChild(comments);
    return post;
  }

  // ---------- Viewer over the grid ----------

  var viewer = document.getElementById("gp-viewer");
  var grid = document.querySelector(".gp-grid");
  if (viewer && grid) {
    var slot = viewer.querySelector(".gp-slot");
    var closeBtn = viewer.querySelector(".gp-close");
    var prevPost = viewer.querySelector('[data-go="prev"]');
    var nextPost = viewer.querySelector('[data-go="next"]');
    var signedIn = viewer.dataset.auth === "1";
    var tiles = Array.prototype.slice.call(grid.querySelectorAll(".gp-tile"));
    var cache = {};
    var current = -1;
    var api = null;
    var opener = null;
    var listUrl = window.location.pathname + window.location.search;
    var listTitle = document.title;
    var pushed = false;

    var load = function (tile) {
      var url = tile.getAttribute("href");
      if (!cache[url]) {
        cache[url] = fetch(url, { credentials: "same-origin", headers: { "X-Requested-With": "XMLHttpRequest" } })
          .then(function (r) { if (!r.ok) { throw new Error(r.status); } return r.json(); })
          .catch(function (e) { delete cache[url]; throw e; });
      }
      return cache[url];
    };

    var show = function (i, fromHistory) {
      var tile = tiles[i];
      if (!tile) { return; }
      current = i;
      prevPost.disabled = i === 0;
      nextPost.disabled = i === tiles.length - 1;
      slot.textContent = "";
      slot.appendChild(el("p", "gp-loading", "불러오는 중…"));
      var thumb = tile.querySelector("img");
      if (!fromHistory) {
        var state = { gpIndex: i };
        if (pushed) { history.replaceState(state, "", tile.getAttribute("href")); } else { history.pushState(state, "", tile.getAttribute("href")); pushed = true; }
      }
      load(tile).then(function (data) {
        if (current !== i) { return; }
        var post = buildPost(data, { signedIn: signedIn, placeholder: thumb ? thumb.currentSrc || thumb.src : null });
        post._onLike = function (on, n) {
          var c = tile.querySelector(".gp-tile-likes");
          if (c) { c.textContent = n; }
        };
        slot.textContent = "";
        slot.appendChild(post);
        api = setupPost(post);
        document.title = (data.caption ? data.caption.slice(0, 40) + " - " : "") + "갤러리 | Unlucky Strike";
        viewer.querySelector(".gp-frame").scrollTop = 0;
        // Warm the neighbours so the next post opens at once.
        if (tiles[i + 1]) { load(tiles[i + 1]).catch(function () {}); }
      }, function () {
        if (current !== i) { return; }
        slot.textContent = "";
        var p = el("p", "gp-loading", "게시물을 불러오지 못했습니다. ");
        var a = el("a", null, "게시물 페이지로 열기");
        a.href = tile.getAttribute("href");
        p.appendChild(a);
        slot.appendChild(p);
      });
    };

    var open = function (i, fromHistory) {
      if (viewer.hidden) {
        opener = document.activeElement;
        viewer.hidden = false;
        document.documentElement.classList.add("gp-open");
        closeBtn.focus();
      }
      show(i, fromHistory);
    };

    var close = function (fromHistory) {
      if (viewer.hidden) { return; }
      viewer.hidden = true;
      document.documentElement.classList.remove("gp-open");
      slot.textContent = "";
      api = null;
      current = -1;
      document.title = listTitle;
      if (!fromHistory && pushed) {
        pushed = false;
        history.back();
      } else if (fromHistory) {
        pushed = false;
      }
      if (opener && opener.focus) { opener.focus(); }
    };

    tiles.forEach(function (tile, i) {
      tile.addEventListener("click", function (e) {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) { return; }
        e.preventDefault();
        open(i, false);
      });
    });
    closeBtn.addEventListener("click", function () { close(false); });
    prevPost.addEventListener("click", function () { if (current > 0) { show(current - 1, false); } });
    nextPost.addEventListener("click", function () { if (current < tiles.length - 1) { show(current + 1, false); } });
    viewer.addEventListener("click", function (e) { if (e.target === viewer) { close(false); } });
    window.addEventListener("popstate", function (e) {
      var st = e.state;
      if (st && typeof st.gpIndex === "number" && tiles[st.gpIndex]) {
        pushed = true;
        open(st.gpIndex, true);
      } else {
        close(true);
        if (window.location.pathname + window.location.search !== listUrl) { window.location.reload(); }
      }
    });

    document.addEventListener("keydown", function (e) {
      if (viewer.hidden) { return; }
      var typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement && document.activeElement.tagName);
      if (e.key === "Escape") { e.preventDefault(); close(false); return; }
      if (typing) { return; }
      if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        var d = e.key === "ArrowRight" ? 1 : -1;
        e.preventDefault();
        // Photos first, then on to the next post.
        if (e.shiftKey || !api || !api.step(d)) {
          var j = current + d;
          if (tiles[j]) { show(j, false); }
        }
      } else if (e.key === "Tab") {
        // Keep focus inside the viewer.
        var f = viewer.querySelectorAll("button:not([disabled]), a[href], input, [tabindex='0']");
        if (!f.length) { return; }
        var firstF = f[0];
        var lastF = f[f.length - 1];
        if (e.shiftKey && document.activeElement === firstF) { e.preventDefault(); lastF.focus(); }
        else if (!e.shiftKey && document.activeElement === lastF) { e.preventDefault(); firstF.focus(); }
      }
    });
  }

  // ---------- The post page ----------

  var page = document.querySelector(".gp-page .gp-post");
  if (page) {
    var pageApi = setupPost(page);
    document.addEventListener("keydown", function (e) {
      if (/^(INPUT|TEXTAREA)$/.test(document.activeElement && document.activeElement.tagName)) { return; }
      if (e.key === "ArrowRight") { pageApi.step(1); }
      if (e.key === "ArrowLeft") { pageApi.step(-1); }
    });
  }
})();
