import JSZip from "https://cdn.jsdelivr.net/npm/jszip@3.10.1/+esm";

const fileInput = document.getElementById("hwp-file");
const dropZone = document.getElementById("hwp-drop-zone");
const preview = document.getElementById("hwp-preview");
const status = document.getElementById("hwp-status");
const formatSelect = document.getElementById("hwp-output-format");
const downloadButton = document.getElementById("hwp-download");
const printButton = document.getElementById("hwp-print");
const fileInfo = document.getElementById("hwp-file-info");

const MAX_FILE_SIZE = 30 * 1024 * 1024;
const MAX_SECTIONS = 100;
const MAX_TEXT_CHARS = 1000000;

let documentName = "";
let convertedText = "";
let convertedHtml = "";
let convertedMarkdown = "";
let outputUrl = null;

function setStatus(message) {
  status.textContent = message;
}

function formatBytes(bytes) {
  if (!bytes) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return (bytes / Math.pow(1024, power)).toFixed(power ? 1 : 0) + " " + units[power];
}

function escapeHtml(value) {
  const element = document.createElement("div");
  element.textContent = String(value);
  return element.innerHTML;
}

function setFileInfo(size, sections, textLength) {
  const items = fileInfo.querySelectorAll("dd");
  items[0].textContent = documentName || "-";
  items[1].textContent = formatBytes(size);
  items[2].textContent = sections ? String(sections) : "-";
  items[3].textContent = textLength ? textLength.toLocaleString("ko-KR") + " chars" : "-";
}

function localName(node) {
  return node.localName || node.nodeName.split(":").pop();
}

function collectParagraphs(xml) {
  const allNodes = Array.from(xml.getElementsByTagName("*"));
  const paragraphs = allNodes.filter(node => localName(node) === "p");
  const result = [];

  paragraphs.forEach(paragraph => {
    const textNodes = Array.from(paragraph.getElementsByTagName("*"))
      .filter(node => localName(node) === "t")
      .map(node => node.textContent);
    let text = textNodes.join("");

    Array.from(paragraph.getElementsByTagName("*")).forEach(node => {
      if (localName(node) === "lineSeg") text += "\n";
    });

    text = text.replace(/\u00a0/g, " ").replace(/[ \t]+\n/g, "\n").trim();
    if (text) result.push(text);
  });

  if (result.length) return result;

  const textNodes = allNodes.filter(node => localName(node) === "t");
  const fallback = textNodes.map(node => node.textContent).join("\n").trim();
  return fallback ? [fallback] : [];
}

function paragraphsToMarkdown(paragraphs) {
  return paragraphs
    .map((paragraph, index) => {
      const lines = paragraph.split("\n").map(line => line.trim()).filter(Boolean);
      if (!lines.length) return "";
      const first = lines[0];
      if (index === 0 && first.length <= 80) return "# " + first + (lines.length > 1 ? "\n\n" + lines.slice(1).join("\n") : "");
      return lines.join("\n");
    })
    .join("\n\n");
}

function paragraphsToHtml(paragraphs) {
  return paragraphs
    .map(paragraph => "<p>" + escapeHtml(paragraph).replace(/\n/g, "<br>") + "</p>")
    .join("\n");
}

function getSectionFiles(zip) {
  const sections = [];
  zip.forEach((path, entry) => {
    if (entry.dir) return;
    if (/^Contents\/section\d+\.xml$/i.test(path) || /^section\d+\.xml$/i.test(path)) {
      sections.push({ path, entry });
    }
  });
  sections.sort((a, b) => {
    const aIndex = Number(a.path.match(/section(\d+)/i)?.[1] || 0);
    const bIndex = Number(b.path.match(/section(\d+)/i)?.[1] || 0);
    return aIndex - bIndex;
  });
  return sections;
}

function resetOutput() {
  if (outputUrl) {
    URL.revokeObjectURL(outputUrl);
    outputUrl = null;
  }
}

async function loadHwpx(file) {
  resetOutput();
  downloadButton.disabled = true;
  printButton.disabled = true;

  if (!file.name.toLowerCase().endsWith(".hwpx")) {
    throw new Error("HWPX 형식(.hwpx)만 지원합니다. 구형 바이너리 .hwp 파일은 변환할 수 없습니다.");
  }
  if (file.size > MAX_FILE_SIZE) {
    throw new Error("파일 크기가 30 MB 제한을 초과했습니다.");
  }

  setStatus("HWPX 패키지를 분석하는 중...");
  const bytes = await file.arrayBuffer();
  if (bytes.byteLength < 4 ||
      new Uint8Array(bytes)[0] !== 0x50 ||
      new Uint8Array(bytes)[1] !== 0x4B) {
    throw new Error("유효한 HWPX ZIP 패키지가 아니거나 구형 HWP 파일입니다.");
  }

  let zip;
  try {
    zip = await JSZip.loadAsync(bytes, {
      checkCRC32: true,
      createFolders: false
    });
  } catch (error) {
    throw new Error("압축 패키지를 읽을 수 없습니다. 암호화 또는 손상 여부를 확인하세요.");
  }

  const sectionFiles = getSectionFiles(zip);
  if (!sectionFiles.length) {
    throw new Error("문서 본문(section XML)을 찾을 수 없습니다. 암호화된 HWPX 또는 다른 형식일 수 있습니다.");
  }
  if (sectionFiles.length > MAX_SECTIONS) {
    throw new Error("섹션 수가 제한(" + MAX_SECTIONS + "개)을 초과했습니다.");
  }

  const parser = new DOMParser();
  const paragraphs = [];
  for (const section of sectionFiles) {
    const xmlText = await section.entry.async("text");
    const xml = parser.parseFromString(xmlText, "application/xml");
    if (xml.querySelector("parsererror")) {
      throw new Error("본문 XML을 해석하지 못했습니다.");
    }
    paragraphs.push(...collectParagraphs(xml));
  }

  let textLength = paragraphs.reduce((sum, paragraph) => sum + paragraph.length, 0);
  if (!textLength) {
    throw new Error("변환 가능한 본문 텍스트가 없습니다.");
  }

  let truncated = false;
  if (textLength > MAX_TEXT_CHARS) {
    let remaining = MAX_TEXT_CHARS;
    const limited = [];
    for (const paragraph of paragraphs) {
      if (remaining <= 0) break;
      const slice = paragraph.slice(0, remaining);
      limited.push(slice);
      remaining -= slice.length;
    }
    paragraphs.splice(0, paragraphs.length, ...limited);
    truncated = true;
  }

  convertedText = paragraphs.join("\n\n");
  convertedMarkdown = paragraphsToMarkdown(paragraphs);
  convertedHtml = paragraphsToHtml(paragraphs);
  documentName = file.name.replace(/\.hwpx$/i, "");

  preview.innerHTML =
    "<div class=\"hwp-document-title\">" + escapeHtml(documentName) + "</div>" +
    convertedHtml +
    (truncated ? "<p><strong>성능 보호를 위해 출력 미리보기와 다운로드 본문이 100만자로 제한되었습니다.</strong></p>" : "");

  textLength = convertedText.length;
  setFileInfo(file.size, sectionFiles.length, textLength);
  downloadButton.disabled = false;
  printButton.disabled = false;
  setStatus(truncated ? "변환 완료 · 본문 제한 적용" : "변환 완료 · " + sectionFiles.length + "개 섹션");
}

function downloadConverted() {
  if (!convertedText) return;
  const format = formatSelect.value;
  let content;
  let mime;
  let extension;

  if (format === "html") {
    content = "<!doctype html>\n<html lang=\"ko\"><meta charset=\"utf-8\"><title>" +
      escapeHtml(documentName) + "</title><body>\n" + convertedHtml + "\n</body></html>";
    mime = "text/html;charset=utf-8";
    extension = "html";
  } else if (format === "markdown") {
    content = "# " + documentName + "\n\n" + convertedMarkdown;
    mime = "text/markdown;charset=utf-8";
    extension = "md";
  } else {
    content = convertedText;
    mime = "text/plain;charset=utf-8";
    extension = "txt";
  }

  resetOutput();
  outputUrl = URL.createObjectURL(new Blob([content], { type: mime }));
  const link = document.createElement("a");
  link.href = outputUrl;
  link.download = documentName + "-converted." + extension;
  document.body.appendChild(link);
  link.click();
  link.remove();
}

async function setFiles(files) {
  const file = Array.from(files).find(item =>
    item.name.toLowerCase().endsWith(".hwpx") ||
    item.name.toLowerCase().endsWith(".hwp")
  );
  if (!file) {
    setStatus("HWPX 또는 HWP 파일을 선택하세요.");
    return;
  }

  documentName = file.name;
  setStatus("문서를 읽는 중...");
  try {
    await loadHwpx(file);
  } catch (error) {
    preview.innerHTML =
      "<div class=\"hwp-empty\"><strong>변환할 수 없습니다</strong><span>" +
      escapeHtml(error.message) + "</span></div>";
    setFileInfo(file.size, 0, 0);
    downloadButton.disabled = true;
    printButton.disabled = true;
    setStatus("변환 실패");
  }
}

fileInput.addEventListener("change", event => setFiles(event.target.files));

["dragenter", "dragover"].forEach(name => dropZone.addEventListener(name, event => {
  event.preventDefault();
  dropZone.classList.add("is-dragging");
}));

["dragleave", "drop"].forEach(name => dropZone.addEventListener(name, event => {
  event.preventDefault();
  dropZone.classList.remove("is-dragging");
}));

dropZone.addEventListener("drop", event => setFiles(event.dataTransfer.files));
downloadButton.addEventListener("click", downloadConverted);
printButton.addEventListener("click", () => {
  if (!convertedText) return;
  window.print();
});
