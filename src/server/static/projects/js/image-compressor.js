(function () {
  "use strict";

  const fileInput = document.getElementById("image-files");
  const dropZone = document.getElementById("drop-zone");
  const processButton = document.getElementById("process-images");
  const results = document.getElementById("image-results");
  const resizeMode = document.getElementById("resize-mode");
  const quality = document.getElementById("quality");
  const qualityOutput = document.getElementById("quality-output");
  let selectedFiles = [];

  function formatBytes(bytes) {
    if (!bytes) return "0 B";
    const units = ["B", "KB", "MB", "GB"];
    const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
    return (bytes / Math.pow(1024, power)).toFixed(power ? 1 : 0) + " " + units[power];
  }

  function extensionFor(mime) {
    return mime === "image/jpeg" ? "jpg" : mime === "image/png" ? "png" : "webp";
  }

  function updateResizeFields() {
    document.getElementById("percent-field").hidden = resizeMode.value !== "percent";
    document.getElementById("width-field").hidden = resizeMode.value !== "width" && resizeMode.value !== "exact";
    document.getElementById("height-field").hidden = resizeMode.value !== "height" && resizeMode.value !== "exact";
  }

  function setFiles(files) {
    selectedFiles = Array.from(files).filter(file =>
      ["image/jpeg", "image/png", "image/webp"].includes(file.type)
    );
    results.innerHTML = "";
    processButton.disabled = selectedFiles.length === 0;
    if (selectedFiles.length) {
      const names = selectedFiles.map(file => file.name).join(", ");
      results.innerHTML = '<div class="image-result-card"><div><strong>선택됨</strong><p>' +
        selectedFiles.length + "개 파일<br>" + formatBytes(selectedFiles.reduce((sum, file) => sum + file.size, 0)) +
        "</p></div></div>";
      results.title = names;
    } else {
      results.textContent = "지원되지 않는 파일이거나 이미지가 선택되지 않았습니다.";
    }
  }

  function loadImage(file) {
    return new Promise((resolve, reject) => {
      const url = URL.createObjectURL(file);
      const image = new Image();
      image.onload = () => resolve({ image, url });
      image.onerror = () => {
        URL.revokeObjectURL(url);
        reject(new Error("이미지를 읽을 수 없습니다: " + file.name));
      };
      image.src = url;
    });
  }

  function targetSize(image) {
    const mode = resizeMode.value;
    const percent = Math.max(1, Number(document.getElementById("resize-percent").value) || 100);
    const width = Math.max(1, Number(document.getElementById("resize-width").value) || image.naturalWidth);
    const height = Math.max(1, Number(document.getElementById("resize-height").value) || image.naturalHeight);

    if (mode === "percent") return { width: Math.round(image.naturalWidth * percent / 100), height: Math.round(image.naturalHeight * percent / 100) };
    if (mode === "width") return { width: Math.min(width, 12000), height: Math.round(image.naturalHeight * Math.min(width, 12000) / image.naturalWidth) };
    if (mode === "height") return { width: Math.round(image.naturalWidth * Math.min(height, 12000) / image.naturalHeight), height: Math.min(height, 12000) };
    if (mode === "exact") return { width: Math.min(width, 12000), height: Math.min(height, 12000) };
    return { width: image.naturalWidth, height: image.naturalHeight };
  }

  function canvasToBlob(canvas, mime, qualityValue) {
    return new Promise((resolve, reject) => {
      canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error("변환을 지원하지 않는 형식입니다.")), mime, qualityValue);
    });
  }

  async function processFile(file) {
    const { image, url } = await loadImage(file);
    try {
      const sourceWidth = image.naturalWidth;
      const sourceHeight = image.naturalHeight;
      const size = targetSize(image);
      const rotation = Number(document.getElementById("rotation").value);
      const flip = document.getElementById("flip").value;
      const rotated = rotation === 90 || rotation === 270;
      const outputWidth = rotated ? size.height : size.width;
      const outputHeight = rotated ? size.width : size.height;
      const canvas = document.createElement("canvas");
      canvas.width = outputWidth;
      canvas.height = outputHeight;
      const context = canvas.getContext("2d", { alpha: true });
      const format = document.getElementById("output-format").value;

      if (format === "image/jpeg") {
        context.fillStyle = document.getElementById("background-color").value;
        context.fillRect(0, 0, outputWidth, outputHeight);
      }

      context.save();
      context.translate(outputWidth / 2, outputHeight / 2);
      context.rotate(rotation * Math.PI / 180);
      if (flip === "horizontal" || flip === "both") context.scale(-1, 1);
      if (flip === "vertical" || flip === "both") context.scale(1, -1);
      context.drawImage(image, -size.width / 2, -size.height / 2, size.width, size.height);
      context.restore();

      const qualityValue = Number(quality.value) / 100;
      const blob = await canvasToBlob(canvas, format, format === "image/png" ? undefined : qualityValue);
      const extension = extensionFor(format);
      const baseName = file.name.replace(/\.[^.]+$/, "") || "image";
      const outputName = baseName + "-converted-" + outputWidth + "x" + outputHeight + "." + extension;
      return { file, blob, url, outputName, sourceWidth, sourceHeight, outputWidth, outputHeight };
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  async function processAll() {
    if (!selectedFiles.length) return;
    processButton.disabled = true;
    processButton.textContent = "변환 중...";
    results.innerHTML = "";

    for (const file of selectedFiles) {
      const card = document.createElement("div");
      card.className = "image-result-card";
      card.innerHTML = "<strong>처리 중...</strong>";
      results.appendChild(card);
      try {
        const result = await processFile(file);
        const resultUrl = URL.createObjectURL(result.blob);
        const saved = result.file.size - result.blob.size;
        card.innerHTML =
          '<img src="' + resultUrl + '" alt=""><div class="image-result-meta">' +
          "<strong>" + escapeHtml(result.outputName) + "</strong>" +
          "<p>" + result.sourceWidth + "×" + result.sourceHeight + " → " +
          result.outputWidth + "×" + result.outputHeight + "<br>" +
          formatBytes(result.file.size) + " → " + formatBytes(result.blob.size) + "<br>" +
          '<span class="' + (saved >= 0 ? "saved-positive" : "saved-negative") + '">' +
          (saved >= 0 ? "-" : "+") + formatBytes(Math.abs(saved)) + "</span></p>" +
          '<a class="arcade-play-link" href="' + resultUrl + '" download="' +
          escapeHtml(result.outputName) + '">다운로드</a></div>';
      } catch (error) {
        card.innerHTML = "<strong>변환 실패</strong><p>" + escapeHtml(error.message) + "</p>";
      }
    }
    processButton.disabled = false;
    processButton.textContent = "모든 이미지 변환";
  }

  function escapeHtml(value) {
    const element = document.createElement("div");
    element.textContent = String(value);
    return element.innerHTML;
  }

  fileInput.addEventListener("change", event => setFiles(event.target.files));
  resizeMode.addEventListener("change", updateResizeFields);
  quality.addEventListener("input", () => qualityOutput.textContent = quality.value + "%");
  processButton.addEventListener("click", processAll);

  ["dragenter", "dragover"].forEach(name => dropZone.addEventListener(name, event => {
    event.preventDefault();
    dropZone.classList.add("is-dragging");
  }));
  ["dragleave", "drop"].forEach(name => dropZone.addEventListener(name, event => {
    event.preventDefault();
    dropZone.classList.remove("is-dragging");
  }));
  dropZone.addEventListener("drop", event => setFiles(event.dataTransfer.files));
  updateResizeFields();
})();
