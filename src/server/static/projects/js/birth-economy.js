/* 경제 출생증명서: copy the result link and save the certificate as a PNG.
   The report itself is rendered by the server from the date in the URL. */
(function () {
  "use strict";

  var dataEl = document.getElementById("be-data");
  if (!dataEl) return;
  var data = JSON.parse(dataEl.textContent);
  var status = document.getElementById("be-status");
  var cert = document.getElementById("be-cert");

  function track(action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "birth-economy", action: action });
  }
  function say(text) {
    if (status) status.textContent = text;
  }

  track("calculate");
  if (cert && cert.scrollIntoView && !location.hash) {
    cert.scrollIntoView({ block: "start" });
  }

  var shareUrl = location.origin + location.pathname + "?d=" + encodeURIComponent(data.iso);

  var copy = document.getElementById("be-copy");
  if (copy) {
    copy.addEventListener("click", function () {
      var text = data.date + "생 경제 출생증명서: 1달러 " + data.usd + "원 시절에 태어난 '" + data.badge + "' " + shareUrl;
      if (navigator.share) {
        navigator.share({ title: "경제 출생증명서", text: text.replace(" " + shareUrl, ""), url: shareUrl })
          .then(function () { track("share"); })
          .catch(function () {});
        return;
      }
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(function () {
          say("링크를 복사했습니다. 친구에게 붙여 넣어 보세요.");
          track("share");
        }, function () { say("복사하지 못했습니다. 주소창의 링크를 복사해 주세요."); });
      } else {
        say("주소창의 링크를 복사해 주세요.");
      }
    });
  }

  function wrap(ctx, text, x, y, maxWidth, lineHeight) {
    var line = "";
    for (var i = 0; i < text.length; i++) {
      var next = line + text.charAt(i);
      if (ctx.measureText(next).width > maxWidth && line) {
        ctx.fillText(line, x, y);
        line = text.charAt(i);
        y += lineHeight;
      } else {
        line = next;
      }
    }
    ctx.fillText(line, x, y);
    return y;
  }

  function draw() {
    var W = 1080, H = 1350;
    var canvas = document.createElement("canvas");
    canvas.width = W;
    canvas.height = H;
    var ctx = canvas.getContext("2d");
    var serif = "\"Nanum Myeongjo\", \"AppleMyungjo\", \"Batang\", serif";
    var gold = "#8a6d3b", red = "#a4161a", ink = "#1d1d1d";

    ctx.fillStyle = "#fffdf6";
    ctx.fillRect(0, 0, W, H);
    ctx.strokeStyle = gold;
    ctx.lineWidth = 10;
    ctx.strokeRect(40, 40, W - 80, H - 80);
    ctx.lineWidth = 2;
    ctx.strokeRect(66, 66, W - 132, H - 132);

    ctx.textAlign = "center";
    ctx.fillStyle = gold;
    ctx.font = "30px " + serif;
    ctx.fillText("經 濟 出 生 證 明 書", W / 2, 170);
    ctx.fillStyle = ink;
    ctx.font = "bold 76px " + serif;
    ctx.fillText("경제 출생증명서", W / 2, 268);
    ctx.fillStyle = "#666";
    ctx.font = "26px " + serif;
    ctx.fillText("제 " + data.serial + " 호", W / 2, 318);

    var rows = [
      ["출생일", data.date],
      ["띠", data.ddi],
      ["그달 1달러", data.usd + "원"],
      ["그때 1만원은 지금", data.money],
      ["살아온 날", new Intl.NumberFormat("ko-KR").format(data.days) + "일 (만 " + data.age + "세)"],
      ["겪은 경제 위기", data.crises + "번"]
    ];
    var y = 390;
    rows.forEach(function (r) {
      ctx.textAlign = "left";
      ctx.fillStyle = "#6b5a33";
      ctx.font = "34px " + serif;
      ctx.fillText(r[0], 140, y);
      ctx.textAlign = "right";
      ctx.fillStyle = ink;
      ctx.font = "bold 38px " + serif;
      ctx.fillText(r[1], W - 140, y);
      ctx.strokeStyle = "#c9b98f";
      ctx.setLineDash([4, 6]);
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.moveTo(140, y + 26);
      ctx.lineTo(W - 140, y + 26);
      ctx.stroke();
      ctx.setLineDash([]);
      y += 78;
    });

    ctx.textAlign = "center";
    ctx.fillStyle = ink;
    ctx.font = "34px " + serif;
    ctx.fillText("칭호", W / 2, y + 30);
    ctx.fillStyle = red;
    ctx.font = "bold 56px " + serif;
    ctx.fillText(data.badge, W / 2, y + 95);

    ctx.fillStyle = ink;
    ctx.font = "32px " + serif;
    var end = wrap(ctx, "위 사람은 1달러가 " + data.usd + "원이던 대한민국에서 태어나 오늘까지 " + data.crises + "번의 경제 위기를 견뎌 냈음을 증명합니다.", W / 2, y + 170, 600, 50);

    ctx.fillStyle = "#666";
    ctx.font = "26px " + serif;
    ctx.fillText(data.issued.replace(/-/g, ". ") + " · Unlucky Strike 경제기록원", W / 2, end + 70);
    ctx.fillText("unluckystrike.com/projects/birth-economy", W / 2, H - 95);

    // Red seal.
    ctx.save();
    ctx.translate(W - 190, H - 185);
    ctx.rotate(-0.25);
    ctx.strokeStyle = red;
    ctx.globalAlpha = 0.85;
    ctx.lineWidth = 7;
    ctx.beginPath();
    ctx.arc(0, 0, 82, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = red;
    ctx.font = "bold 26px sans-serif";
    ctx.fillText("언럭키", 0, -22);
    ctx.fillText("스트라이크", 0, 10);
    ctx.fillText("발급", 0, 42);
    ctx.restore();
    return canvas;
  }

  var save = document.getElementById("be-save");
  if (save) {
    save.addEventListener("click", function () {
      var canvas = draw();
      var name = "economy-birth-certificate-" + data.iso + ".png";
      canvas.toBlob(function (blob) {
        if (!blob) {
          say("이미지를 만들지 못했습니다.");
          return;
        }
        var file = typeof File === "function" ? new File([blob], name, { type: "image/png" }) : null;
        if (file && navigator.canShare && navigator.canShare({ files: [file] })) {
          navigator.share({ files: [file], title: "경제 출생증명서" }).then(function () { track("download"); }).catch(function () {});
          return;
        }
        var a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = name;
        document.body.appendChild(a);
        a.click();
        setTimeout(function () { URL.revokeObjectURL(a.href); a.remove(); }, 1000);
        say("증명서 이미지를 저장했습니다.");
        track("download");
      }, "image/png");
    });
  }
})();
