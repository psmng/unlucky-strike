from datetime import datetime, timedelta
from decimal import Decimal, InvalidOperation

import requests
from django.conf import settings
from django.utils import timezone

from projects.macro_config import MACRO_METRICS_BY_CODE


ECOS_API_URL = "https://ecos.bok.or.kr/api/StatisticSearch"
FRED_API_URL = "https://api.stlouisfed.org/fred/series/observations"
OBSERVATION_LOOKBACK_DAYS = 30


class MacroDataError(Exception):
    pass


def fetch_metric_observations(metric_code, end_date=None):
    metric = MACRO_METRICS_BY_CODE.get(metric_code)
    if metric is None:
        raise MacroDataError("Unknown macro metric.")

    end_date = end_date or timezone.localdate()
    start_date = end_date - timedelta(days=OBSERVATION_LOOKBACK_DAYS)
    if metric["provider"] == "ECOS":
        return _fetch_ecos(metric, start_date, end_date)
    return _fetch_fred(metric, start_date, end_date)


def _fetch_ecos(metric, start_date, end_date):
    api_key = settings.ECOS_API_KEY
    if not api_key:
        raise MacroDataError("ECOS_API_KEY is not configured.")

    url = (
        f"{ECOS_API_URL}/{api_key}/json/kr/1/100/"
        f"{metric['stat_code']}/{metric['cycle']}/"
        f"{start_date:%Y%m%d}/{end_date:%Y%m%d}/{metric['item_code']}"
    )
    payload = _get_json(url, {}, "ECOS")
    response = payload.get("StatisticSearch")
    if response is None:
        result = payload.get("RESULT", {})
        code = result.get("CODE") if isinstance(result, dict) else None
        if code == "INFO-200":
            return []
        safe_code = code if isinstance(code, str) and code.isalnum() else "unknown"
        raise MacroDataError(f"ECOS returned status {safe_code}.")

    rows = response.get("row") if isinstance(response, dict) else None
    if not isinstance(rows, list):
        raise MacroDataError("ECOS returned an invalid observation list.")

    observations = []
    for row in rows:
        if not isinstance(row, dict):
            raise MacroDataError("ECOS returned an invalid observation.")
        observed_on = _parse_date(row.get("TIME"), "%Y%m%d", "ECOS")
        value = _parse_decimal(row.get("DATA_VALUE"), "ECOS")
        observations.append({"observed_on": observed_on, "value": value})
    return observations


def _fetch_fred(metric, start_date, end_date):
    api_key = settings.FRED_API_KEY
    if not api_key:
        raise MacroDataError("FRED_API_KEY is not configured.")

    payload = _get_json(
        FRED_API_URL,
        {
            "series_id": metric["series_id"],
            "api_key": api_key,
            "file_type": "json",
            "observation_start": start_date.isoformat(),
            "observation_end": end_date.isoformat(),
            "sort_order": "asc",
            "limit": 1000,
        },
        "FRED",
    )
    rows = payload.get("observations")
    if not isinstance(rows, list):
        error_code = payload.get("error_code")
        safe_code = str(error_code) if str(error_code).isdigit() else "unknown"
        raise MacroDataError(f"FRED returned status {safe_code}.")

    observations = []
    for row in rows:
        if not isinstance(row, dict):
            raise MacroDataError("FRED returned an invalid observation.")
        raw_value = row.get("value")
        if raw_value == ".":
            continue
        observed_on = _parse_date(row.get("date"), "%Y-%m-%d", "FRED")
        value = _parse_decimal(raw_value, "FRED")
        observations.append({"observed_on": observed_on, "value": value})
    return observations


def _get_json(url, params, source):
    try:
        response = requests.get(url, params=params, timeout=(3.05, 10))
        response.raise_for_status()
    except requests.HTTPError as error:
        status_code = error.response.status_code if error.response is not None else "unknown"
        raise MacroDataError(f"{source} returned HTTP {status_code}.") from None
    except requests.RequestException:
        raise MacroDataError(f"{source} request failed.") from None

    try:
        payload = response.json()
    except ValueError:
        raise MacroDataError(f"{source} returned invalid JSON.") from None
    if not isinstance(payload, dict):
        raise MacroDataError(f"{source} returned an invalid response.")
    return payload


def _parse_date(value, date_format, source):
    if not isinstance(value, str):
        raise MacroDataError(f"{source} returned an invalid observation date.")
    try:
        return datetime.strptime(value, date_format).date()
    except ValueError:
        raise MacroDataError(f"{source} returned an invalid observation date.") from None


def _parse_decimal(value, source):
    if not isinstance(value, str):
        raise MacroDataError(f"{source} returned an invalid observation value.")
    try:
        parsed = Decimal(value)
    except InvalidOperation:
        raise MacroDataError(f"{source} returned an invalid observation value.") from None
    if not parsed.is_finite():
        raise MacroDataError(f"{source} returned an invalid observation value.")
    return parsed


def send_discord_alert(rule, observation):
    webhook_url = settings.DISCORD_WEBHOOK_URL
    if not webhook_url:
        raise MacroDataError("DISCORD_WEBHOOK_URL is not configured.")

    metric = MACRO_METRICS_BY_CODE[rule.metric]
    operator = "상향 돌파" if rule.operator == rule.ABOVE else "하향 돌파"
    content = (
        f"[거시지표 임계값 알림] {metric['name']} {operator}\n"
        f"관측값: {observation.value} {metric['unit']}\n"
        f"기준값: {rule.threshold} {metric['unit']}\n"
        f"관측일: {observation.observed_on}\n"
        f"출처: {metric['source_url']}"
    )
    try:
        response = requests.post(
            webhook_url,
            json={"content": content, "allowed_mentions": {"parse": []}},
            timeout=(3.05, 10),
        )
        response.raise_for_status()
    except requests.HTTPError as error:
        status_code = error.response.status_code if error.response is not None else "unknown"
        raise MacroDataError(f"Discord returned HTTP {status_code}.") from None
    except requests.RequestException:
        raise MacroDataError("Discord webhook request failed.") from None
