(function () {
  "use strict";

  const video = document.getElementById("webcam-video");
  const status = document.getElementById("webcam-status");
  const deviceSelect = document.getElementById("webcam-device");
  const startButton = document.getElementById("webcam-start");
  const stopButton = document.getElementById("webcam-stop");
  const captureButton = document.getElementById("webcam-capture");
  const mirror = document.getElementById("webcam-mirror");
  const canvas = document.getElementById("webcam-canvas");
  let stream = null;
  let micStream = null;
  let audioContext = null;

  function errorMessage(err) {
    switch (err && err.name) {
      case "NotAllowedError":
        return "카메라 권한이 거부되었습니다. 주소창의 사이트 설정에서 카메라를 허용한 뒤 새로 고침하세요.";
      case "NotFoundError":
        return "연결된 카메라(마이크)를 찾을 수 없습니다.";
      case "NotReadableError":
        return "다른 프로그램이 장치를 사용 중입니다. 화상회의·촬영 프로그램을 종료하고 다시 시도하세요.";
      case "OverconstrainedError":
        return "선택한 장치가 요청한 설정을 지원하지 않습니다. 다른 해상도를 골라 보세요.";
      default:
        return "장치를 시작하지 못했습니다" + (err && err.name ? " (" + err.name + ")" : "") + ".";
    }
  }

  function supported() {
    if (navigator.mediaDevices && navigator.mediaDevices.getUserMedia) return true;
    status.textContent = "이 브라우저는 카메라 접근을 지원하지 않습니다. 최신 Chrome, Edge, Safari, Firefox에서 열어 주세요.";
    return false;
  }

  async function listCameras() {
    const devices = await navigator.mediaDevices.enumerateDevices();
    const cameras = devices.filter(d => d.kind === "videoinput");
    const current = deviceSelect.value;
    deviceSelect.replaceChildren();
    cameras.forEach((camera, i) => {
      const option = document.createElement("option");
      option.value = camera.deviceId;
      option.textContent = camera.label || "카메라 " + (i + 1);
      deviceSelect.appendChild(option);
    });
    if (!cameras.length) {
      const option = document.createElement("option");
      option.value = "";
      option.textContent = "카메라 없음";
      deviceSelect.appendChild(option);
    }
    if (current && cameras.some(c => c.deviceId === current)) deviceSelect.value = current;
  }

  function stopCamera() {
    if (stream) stream.getTracks().forEach(t => t.stop());
    stream = null;
    video.srcObject = null;
    stopButton.disabled = true;
    captureButton.disabled = true;
  }

  async function startCamera() {
    if (!supported()) return;
    stopCamera();
    const [width, height] = document.getElementById("webcam-quality").value.split("x").map(Number);
    const videoConstraints = { width: { ideal: width }, height: { ideal: height } };
    if (deviceSelect.value) videoConstraints.deviceId = { exact: deviceSelect.value };
    status.textContent = "카메라를 여는 중입니다…";
    try {
      stream = await navigator.mediaDevices.getUserMedia({ video: videoConstraints, audio: false });
    } catch (err) {
      status.textContent = errorMessage(err);
      return;
    }
    video.srcObject = stream;
    const track = stream.getVideoTracks()[0];
    const settings = track.getSettings();
    document.getElementById("webcam-name").textContent = track.label || "카메라";
    document.getElementById("webcam-fps").textContent = settings.frameRate ? Math.round(settings.frameRate) + " fps" : "-";
    stopButton.disabled = false;
    captureButton.disabled = false;
    status.textContent = "카메라가 정상 작동합니다.";
    await listCameras();
    if (settings.deviceId) deviceSelect.value = settings.deviceId;
    if (window.dataLayer) window.dataLayer.push({ event: "tool_use", tool: "webcam-test", action: "camera" });
  }

  video.addEventListener("loadedmetadata", () => {
    document.getElementById("webcam-resolution").textContent = video.videoWidth + " × " + video.videoHeight;
  });

  function capture() {
    if (!stream || !video.videoWidth) return;
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    const ctx = canvas.getContext("2d");
    if (mirror.checked) {
      ctx.translate(canvas.width, 0);
      ctx.scale(-1, 1);
    }
    ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    document.getElementById("webcam-download").href = canvas.toDataURL("image/png");
    document.getElementById("webcam-shot").hidden = false;
  }

  async function startMic() {
    if (!supported()) return;
    if (micStream) return;
    try {
      micStream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
    } catch (err) {
      status.textContent = errorMessage(err);
      return;
    }
    const track = micStream.getAudioTracks()[0];
    document.getElementById("mic-name").textContent = track.label || "마이크";
    audioContext = new (window.AudioContext || window.webkitAudioContext)();
    const analyser = audioContext.createAnalyser();
    analyser.fftSize = 512;
    audioContext.createMediaStreamSource(micStream).connect(analyser);
    const data = new Uint8Array(analyser.fftSize);
    const meter = document.getElementById("mic-level");
    (function tick() {
      if (!micStream) return;
      analyser.getByteTimeDomainData(data);
      let peak = 0;
      for (const v of data) peak = Math.max(peak, Math.abs(v - 128));
      meter.value = Math.min(100, Math.round(peak / 128 * 140));
      requestAnimationFrame(tick);
    })();
    status.textContent = "말을 하면 마이크 입력 막대가 움직입니다.";
    if (window.dataLayer) window.dataLayer.push({ event: "tool_use", tool: "webcam-test", action: "microphone" });
  }

  mirror.addEventListener("change", () => video.classList.toggle("is-mirrored", mirror.checked));
  startButton.addEventListener("click", startCamera);
  stopButton.addEventListener("click", () => { stopCamera(); status.textContent = "카메라를 껐습니다."; });
  captureButton.addEventListener("click", capture);
  document.getElementById("mic-start").addEventListener("click", startMic);
  deviceSelect.addEventListener("change", () => { if (stream) startCamera(); });
  document.getElementById("webcam-quality").addEventListener("change", () => { if (stream) startCamera(); });
  window.addEventListener("pagehide", () => {
    stopCamera();
    if (micStream) micStream.getTracks().forEach(t => t.stop());
    if (audioContext) audioContext.close();
  });
})();
