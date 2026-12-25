(function () {
  "use strict";

  const dayMilliseconds = 24 * 60 * 60 * 1000;
  const today = new Date();
  const todayString = [
    today.getFullYear(),
    String(today.getMonth() + 1).padStart(2, "0"),
    String(today.getDate()).padStart(2, "0")
  ].join("-");
  const todayOrdinal = dateOrdinal(todayString);
  const numberFormat = new Intl.NumberFormat("ko-KR");

  function dateOrdinal(value) {
    const [year, month, day] = value.split("-").map(Number);
    const date = new Date(0);
    date.setUTCHours(0, 0, 0, 0);
    date.setUTCFullYear(year, month - 1, day);
    return Math.floor(date.getTime() / dayMilliseconds);
  }

  function showResult(element, message, detail, isError) {
    element.replaceChildren(document.createTextNode(message));
    if (detail) {
      const hint = document.createElement("small");
      hint.textContent = detail;
      element.appendChild(hint);
    }
    element.classList.toggle("is-error", Boolean(isError));
  }

  function updateDday() {
    const value = document.getElementById("dday-date").value;
    const result = document.getElementById("dday-result");
    if (!value) {
      showResult(result, "날짜를 선택하세요", "", true);
      return;
    }

    const difference = dateOrdinal(value) - todayOrdinal;
    const message = difference === 0
      ? "D-day"
      : difference > 0
        ? "D-" + numberFormat.format(difference)
        : "D+" + numberFormat.format(Math.abs(difference));
    showResult(result, message, value.replace(/-/g, "."));
  }

  function updateTenure() {
    const value = document.getElementById("start-date").value;
    const result = document.getElementById("tenure-result");
    if (!value) {
      showResult(result, "입사일을 선택하세요", "", true);
      return;
    }
    const startOrdinal = dateOrdinal(value);
    if (startOrdinal > todayOrdinal) {
      showResult(result, "입사일은 오늘 이전이어야 합니다.", "", true);
      return;
    }

    const days = todayOrdinal - startOrdinal + 1;
    showResult(
      result,
      numberFormat.format(days) + "일",
      "입사일 포함 · " + value.replace(/-/g, ".") + "부터"
    );
  }

  function updateAge() {
    const value = document.getElementById("birth-date").value;
    const result = document.getElementById("age-result");
    if (!value) {
      showResult(result, "생년월일을 선택하세요", "", true);
      return;
    }
    if (dateOrdinal(value) > todayOrdinal) {
      showResult(result, "생년월일은 오늘 이전이어야 합니다.", "", true);
      return;
    }

    const [birthYear, birthMonth, birthDay] = value.split("-").map(Number);
    let age = today.getFullYear() - birthYear;
    if (
      today.getMonth() + 1 < birthMonth ||
      (today.getMonth() + 1 === birthMonth && today.getDate() < birthDay)
    ) {
      age--;
    }
    showResult(result, "만 " + numberFormat.format(age) + "세", "생일 기준");
  }

  document.getElementById("dday-date").addEventListener("input", updateDday);
  document.getElementById("start-date").addEventListener("input", updateTenure);
  document.getElementById("birth-date").addEventListener("input", updateAge);
})();
