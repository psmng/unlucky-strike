// Prepares photos in the browser before upload (gallery upload page and the
// admin gallery post form). By default (keepOriginal) photos go up as they
// are; HEIC is converted to JPEG where the browser can read it. When asked
// to shrink, phone photos (3-15 MB) become JPEG of at most 2560 px on the
// long edge, 5-10x faster over mobile data. Small images, GIFs and anything
// the browser cannot decode are always sent as they are. The server checks
// every file again and removes GPS location when it stores it.
// Exposes window.PhotoPrep = { prepare, readExifDate, formatBytes, isHeif }.
(function () {
  "use strict";

  var MAX_EDGE = 2560;
  var QUALITY = 0.85;
  // Below this size and edge, the original is kept as is.
  var KEEP_UNDER = 1.5 * 1024 * 1024;
  // PNGs (screenshots) are kept unless they are really large.
  var KEEP_PNG_UNDER = 8 * 1024 * 1024;

  function formatBytes(n) {
    if (n < 1024 * 1024) { return Math.max(1, Math.round(n / 1024)) + "KB"; }
    return (n / 1024 / 1024).toFixed(1) + "MB";
  }

  function isHeif(file) {
    return /hei[cf]|avif/i.test(file.type) || /\.(heic|heif|avif)$/i.test(file.name);
  }

  // Decode through an <img>: browsers apply the EXIF orientation to it and
  // to canvas drawImage, so the result is the right way up.
  function decode(file) {
    return new Promise(function (resolve, reject) {
      var url = URL.createObjectURL(file);
      var img = new Image();
      img.onload = function () { resolve({ img: img, url: url }); };
      img.onerror = function () { URL.revokeObjectURL(url); reject(new Error("decode")); };
      img.src = url;
    });
  }

  function toJpeg(img, width, height) {
    return new Promise(function (resolve) {
      var canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      var ctx = canvas.getContext("2d");
      ctx.fillStyle = "#fff";
      ctx.fillRect(0, 0, width, height);
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(img, 0, 0, width, height);
      canvas.toBlob(function (blob) {
        // Free the canvas memory at once (iOS keeps a small total budget).
        canvas.width = 0;
        canvas.height = 0;
        resolve(blob);
      }, "image/jpeg", QUALITY);
    });
  }

  function jpegName(name) {
    var base = name.replace(/\.[^.]*$/, "") || "photo";
    return base + ".jpg";
  }

  // Resolves to { file, changed, error }. `error` is set when the file
  // cannot be uploaded at all (not an image, or HEIC the browser cannot read).
  function prepare(file, options) {
    var keepOriginal = options && options.keepOriginal;
    var isImage = /^image\//.test(file.type) || /\.(jpe?g|png|gif|webp|bmp|hei[cf]|avif)$/i.test(file.name);
    if (!isImage) {
      return Promise.resolve({ file: file, changed: false, error: "사진 파일이 아닙니다." });
    }
    if (/gif$/i.test(file.type) || /\.gif$/i.test(file.name)) {
      return Promise.resolve({ file: file, changed: false });
    }
    var heif = isHeif(file);
    if (keepOriginal && !heif) {
      return Promise.resolve({ file: file, changed: false });
    }
    return decode(file).then(function (d) {
      var w = d.img.naturalWidth;
      var h = d.img.naturalHeight;
      var png = /png$/i.test(file.type);
      var small = file.size <= (png ? KEEP_PNG_UNDER : KEEP_UNDER) && Math.max(w, h) <= MAX_EDGE;
      if (!heif && (small || keepOriginal || !w || !h)) {
        URL.revokeObjectURL(d.url);
        return { file: file, changed: false };
      }
      var scale = keepOriginal ? 1 : Math.min(1, MAX_EDGE / Math.max(w, h));
      var tw = Math.max(1, Math.round(w * scale));
      var th = Math.max(1, Math.round(h * scale));
      return toJpeg(d.img, tw, th).then(function (blob) {
        URL.revokeObjectURL(d.url);
        if (!blob || (!heif && blob.size >= file.size)) {
          return { file: file, changed: false };
        }
        var out = new File([blob], jpegName(file.name), { type: "image/jpeg", lastModified: file.lastModified });
        return { file: out, changed: true };
      });
    }, function () {
      if (heif) {
        return {
          file: file, changed: false,
          error: "이 브라우저에서는 HEIC 사진을 읽을 수 없습니다. 카메라 설정에서 '높은 호환성'(JPG)으로 바꾸거나 JPG로 저장해 올리세요."
        };
      }
      // Unknown to the browser; let the server decide.
      return { file: file, changed: false };
    });
  }

  // "YYYY-MM-DD" from a JPEG's EXIF DateTimeOriginal (or DateTime), else null.
  function readExifDate(file) {
    if (!/jpe?g$/i.test(file.type) && !/\.jpe?g$/i.test(file.name)) { return Promise.resolve(null); }
    var blob = file.slice(0, 256 * 1024);
    var read = blob.arrayBuffer ? blob.arrayBuffer() : new Promise(function (resolve, reject) {
      var r = new FileReader();
      r.onload = function () { resolve(r.result); };
      r.onerror = reject;
      r.readAsArrayBuffer(blob);
    });
    return read.then(parseExifDate, function () { return null; });
  }

  function parseExifDate(buffer) {
    try {
      var v = new DataView(buffer);
      if (v.getUint16(0) !== 0xffd8) { return null; }
      var pos = 2;
      while (pos + 4 < v.byteLength) {
        var marker = v.getUint16(pos);
        var size = v.getUint16(pos + 2);
        if (marker === 0xffe1 && v.getUint32(pos + 4) === 0x45786966) { // "Exif"
          return dateFromTiff(v, pos + 10);
        }
        if ((marker & 0xff00) !== 0xff00 || marker === 0xffda) { return null; }
        pos += 2 + size;
      }
    } catch (e) { /* truncated or odd file */ }
    return null;
  }

  function dateFromTiff(v, start) {
    var little = v.getUint16(start) === 0x4949;
    function u16(p) { return v.getUint16(start + p, little); }
    function u32(p) { return v.getUint32(start + p, little); }
    function find(ifd, tag) {
      var n = u16(ifd);
      for (var i = 0; i < n; i++) {
        var e = ifd + 2 + i * 12;
        if (u16(e) === tag) { return e; }
      }
      return -1;
    }
    function ascii(entry) {
      var count = u32(entry + 4);
      var off = count > 4 ? u32(entry + 8) : entry + 8;
      var s = "";
      for (var i = 0; i < Math.min(count, 19); i++) { s += String.fromCharCode(v.getUint8(start + off + i)); }
      return s;
    }
    var ifd0 = u32(4);
    var candidates = [];
    var exifPtr = find(ifd0, 0x8769);
    if (exifPtr >= 0) {
      var exif = u32(exifPtr + 8);
      var dto = find(exif, 0x9003);
      if (dto >= 0) { candidates.push(ascii(dto)); }
    }
    var dt = find(ifd0, 0x0132);
    if (dt >= 0) { candidates.push(ascii(dt)); }
    for (var i = 0; i < candidates.length; i++) {
      var m = /^(\d{4}):(\d{2}):(\d{2})/.exec(candidates[i]);
      if (m && m[1] !== "0000") { return m[1] + "-" + m[2] + "-" + m[3]; }
    }
    return null;
  }

  window.PhotoPrep = { prepare: prepare, readExifDate: readExifDate, formatBytes: formatBytes, isHeif: isHeif };
})();
