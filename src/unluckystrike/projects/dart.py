from datetime import datetime, timedelta

import requests
from django.conf import settings
from django.core.cache import cache
from django.utils import timezone


DART_API_URL = "https://opendart.fss.or.kr/api/list.json"
DART_CACHE_KEY = "finance:opendart:recent-disclosures"
DART_CACHE_SECONDS = 600


class DartConfigurationError(Exception):
    pass


class DartAPIError(Exception):
    def __init__(self, message, status_code=None):
        super().__init__(message)
        self.status_code = status_code


def get_recent_disclosures():
    api_key = getattr(settings, "DART_API_KEY", "").strip()
    if not api_key:
        raise DartConfigurationError("DART_API_KEY is not configured.")

    today = timezone.localdate()
    cache_key = f"{DART_CACHE_KEY}:{today:%Y%m%d}"
    cached_result = cache.get(cache_key)
    if cached_result is not None:
        return cached_result

    params = {
        "crtfc_key": api_key,
        "bgn_de": (today - timedelta(days=6)).strftime("%Y%m%d"),
        "end_de": today.strftime("%Y%m%d"),
        "sort": "date",
        "sort_mth": "desc",
        "page_no": 1,
        "page_count": 10,
    }

    try:
        response = requests.get(DART_API_URL, params=params, timeout=(3.05, 8))
        response.raise_for_status()
        payload = response.json()
    except ValueError:
        raise DartAPIError("OpenDART returned invalid JSON.") from None
    except requests.RequestException:
        raise DartAPIError("OpenDART could not be reached.") from None

    if not isinstance(payload, dict):
        raise DartAPIError("OpenDART returned an unexpected response.")

    status = payload.get("status")
    if status == "013":
        disclosures = []
    elif status != "000":
        status_code = (
            status
            if isinstance(status, str) and len(status) == 3 and status.isdigit()
            else None
        )
        raise DartAPIError("OpenDART rejected the disclosure request.", status_code)
    else:
        raw_disclosures = payload.get("list")
        if not isinstance(raw_disclosures, list):
            raise DartAPIError("OpenDART returned an unexpected disclosure list.")
        disclosures = [_format_disclosure(item) for item in raw_disclosures]

    result = {
        "disclosures": disclosures,
        "retrieved_at": timezone.localtime().strftime("%Y-%m-%d %H:%M:%S"),
    }
    cache.set(cache_key, result, DART_CACHE_SECONDS)
    return result


def _format_disclosure(item):
    if not isinstance(item, dict):
        raise DartAPIError("OpenDART returned an invalid disclosure.")

    receipt_no = item.get("rcept_no")
    receipt_date = item.get("rcept_dt")
    company_name = item.get("corp_name")
    report_name = item.get("report_nm")

    if not (
        isinstance(receipt_no, str)
        and len(receipt_no) == 14
        and receipt_no.isdigit()
        and isinstance(receipt_date, str)
        and len(receipt_date) == 8
        and receipt_date.isdigit()
        and isinstance(company_name, str)
        and company_name.strip()
        and isinstance(report_name, str)
        and report_name.strip()
    ):
        raise DartAPIError("OpenDART returned incomplete disclosure fields.")

    try:
        formatted_date = datetime.strptime(receipt_date, "%Y%m%d").strftime("%Y-%m-%d")
    except ValueError:
        raise DartAPIError("OpenDART returned an invalid receipt date.") from None

    return {
        "company_name": company_name.strip(),
        "report_name": report_name.strip(),
        "receipt_date": formatted_date,
        "url": f"https://dart.fss.or.kr/dsaf001/main.do?rcpNo={receipt_no}",
    }
