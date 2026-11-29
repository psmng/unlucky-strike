import re
from datetime import date, timedelta

import requests
from django.conf import settings
from django.utils import timezone


DART_LIST_API_URL = "https://opendart.fss.or.kr/api/list.json"
DART_EQUITY_REPORT_API_URL = "https://opendart.fss.or.kr/api/estkRs.json"
FILING_LOOKBACK_DAYS = 90
PAGE_SIZE = 100
MAX_PAGES = 100
DATE_PATTERN = re.compile(
    r"(?<!\d)(?P<year>\d{4})(?:"
    r"\s*[./-]\s*(?P<month_sep>\d{1,2})\s*[./-]\s*(?P<day_sep>\d{1,2})|"
    r"\s*년\s*(?P<month_ko>\d{1,2})\s*월\s*(?P<day_ko>\d{1,2})\s*일?|"
    r"(?P<month_compact>\d{2})(?P<day_compact>\d{2})"
    r")(?!\d)"
)


class DartCalendarError(Exception):
    def __init__(self, message, status_code=None):
        super().__init__(message)
        self.status_code = status_code


def fetch_ipo_schedules(end_date=None):
    api_key = settings.DART_API_KEY.strip()
    if not api_key:
        raise DartCalendarError("DART_API_KEY is not configured.")

    end_date = end_date or timezone.localdate()
    start_date = end_date - timedelta(days=FILING_LOOKBACK_DAYS - 1)
    filings = _fetch_equity_filings(api_key, start_date, end_date)
    corp_codes = dict.fromkeys(filing["corp_code"] for filing in filings)

    schedules = {}
    for corp_code in corp_codes:
        payload = _get_json(
            DART_EQUITY_REPORT_API_URL,
            {
                "crtfc_key": api_key,
                "corp_code": corp_code,
                "bgn_de": start_date.strftime("%Y%m%d"),
                "end_de": end_date.strftime("%Y%m%d"),
            },
        )
        if payload.get("status") == "013":
            continue
        _check_status(payload)
        for record in _general_records(payload):
            schedule = _parse_schedule(record, end_date)
            if schedule is not None:
                schedules[schedule["receipt_no"]] = schedule
    return list(schedules.values())


def _fetch_equity_filings(api_key, start_date, end_date):
    params = {
        "crtfc_key": api_key,
        "bgn_de": start_date.strftime("%Y%m%d"),
        "end_de": end_date.strftime("%Y%m%d"),
        "pblntf_ty": "C",
        "pblntf_detail_ty": "C001",
        "sort": "date",
        "sort_mth": "desc",
        "page_count": PAGE_SIZE,
    }
    first_page = _get_json(DART_LIST_API_URL, {**params, "page_no": 1})
    if first_page.get("status") == "013":
        return []
    _check_status(first_page)

    total_count = first_page.get("total_count")
    if not isinstance(total_count, int) or total_count < 0:
        raise DartCalendarError("OpenDART returned an invalid filing count.")
    page_count = (total_count + PAGE_SIZE - 1) // PAGE_SIZE
    if page_count > MAX_PAGES:
        raise DartCalendarError("OpenDART returned too many filings to process.")

    filings = _filing_rows(first_page)
    for page_no in range(2, page_count + 1):
        payload = _get_json(DART_LIST_API_URL, {**params, "page_no": page_no})
        _check_status(payload)
        filings.extend(_filing_rows(payload))
    return filings


def _filing_rows(payload):
    rows = payload.get("list")
    if not isinstance(rows, list):
        raise DartCalendarError("OpenDART returned an invalid filing list.")

    filings = []
    for row in rows:
        if not isinstance(row, dict):
            raise DartCalendarError("OpenDART returned an invalid filing.")
        corp_code = row.get("corp_code")
        if not isinstance(corp_code, str) or not re.fullmatch(r"\d{8}", corp_code):
            raise DartCalendarError("OpenDART returned an invalid company code.")
        corp_class = row.get("corp_cls")
        if corp_class not in {"Y", "K", "N", "E"}:
            raise DartCalendarError("OpenDART returned an invalid company class.")
        if corp_class == "E":
            filings.append({"corp_code": corp_code})
    return filings


def _general_records(payload):
    groups = payload.get("group")
    if isinstance(groups, list):
        for group in groups:
            if isinstance(group, dict) and group.get("title") == "일반사항":
                rows = group.get("list")
                if not isinstance(rows, list):
                    raise DartCalendarError("OpenDART returned an invalid schedule list.")
                return rows
        raise DartCalendarError("OpenDART omitted the general schedule information.")

    rows = payload.get("list")
    if not isinstance(rows, list):
        raise DartCalendarError("OpenDART returned an invalid schedule list.")
    return rows


def _parse_schedule(record, today):
    if not isinstance(record, dict):
        raise DartCalendarError("OpenDART returned an invalid IPO schedule.")

    receipt_no = record.get("rcept_no")
    corp_code = record.get("corp_code")
    company_name = record.get("corp_name")
    if not (
        isinstance(receipt_no, str)
        and re.fullmatch(r"\d{14}", receipt_no)
        and isinstance(corp_code, str)
        and re.fullmatch(r"\d{8}", corp_code)
        and isinstance(company_name, str)
        and company_name.strip()
    ):
        raise DartCalendarError("OpenDART returned incomplete IPO schedule fields.")

    subscription_dates = _parse_date_range(record.get("sbd"), "sbd")
    if not subscription_dates:
        return None
    subscription_start, subscription_end = subscription_dates
    if subscription_start > subscription_end:
        raise DartCalendarError("OpenDART returned an invalid subscription period.")
    if subscription_end < today:
        return None

    return {
        "receipt_no": receipt_no,
        "corp_code": corp_code,
        "company_name": company_name.strip(),
        "subscription_start": subscription_start,
        "subscription_end": subscription_end,
        "payment_date": _parse_optional_date(record.get("pymd"), "pymd"),
        "announcement_date": _parse_optional_date(record.get("sband"), "sband"),
        "allotment_date": _parse_optional_date(record.get("asand"), "asand"),
    }


def _parse_optional_date(value, field):
    dates = _parse_date_range(value, field)
    return dates[0] if dates else None


def _parse_date_range(value, field):
    if value is None:
        return None
    if not isinstance(value, str):
        raise DartCalendarError(
            f"OpenDART returned an invalid {field} date: {value!r}."
        )
    if not value.strip() or value.strip() == "-":
        return None

    dates = []
    for match in DATE_PATTERN.finditer(value):
        year = match.group("year")
        month = (
            match.group("month_sep")
            or match.group("month_ko")
            or match.group("month_compact")
        )
        day = (
            match.group("day_sep")
            or match.group("day_ko")
            or match.group("day_compact")
        )
        try:
            dates.append(date(int(year), int(month), int(day)))
        except ValueError:
            raise DartCalendarError(
                f"OpenDART returned an invalid {field} date: {value[:80]!r}."
            ) from None
    if not dates:
        raise DartCalendarError(
            f"OpenDART returned an invalid {field} date: {value[:80]!r}."
        )
    if len(dates) == 1:
        return dates[0], dates[0]
    return dates[0], dates[-1]


def _get_json(url, params):
    try:
        response = requests.get(url, params=params, timeout=(3.05, 10))
        response.raise_for_status()
    except requests.HTTPError as error:
        status_code = error.response.status_code if error.response is not None else "unknown"
        raise DartCalendarError(f"OpenDART returned HTTP {status_code}.") from None
    except requests.RequestException:
        raise DartCalendarError("OpenDART request failed.") from None

    try:
        payload = response.json()
    except ValueError:
        raise DartCalendarError("OpenDART returned invalid JSON.") from None
    if not isinstance(payload, dict):
        raise DartCalendarError("OpenDART returned an invalid response.")
    return payload


def _check_status(payload):
    status = payload.get("status")
    if status != "000":
        status_code = status if isinstance(status, str) and re.fullmatch(r"\d{3}", status) else None
        raise DartCalendarError("OpenDART rejected the calendar request.", status_code)
