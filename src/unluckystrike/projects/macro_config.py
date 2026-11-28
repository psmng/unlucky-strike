MACRO_METRICS = (
    {
        "code": "usd_krw",
        "name": "원/달러 환율",
        "unit": "원/USD",
        "provider": "ECOS",
        "source_url": "https://ecos.bok.or.kr/",
        "stat_code": "731Y001",
        "cycle": "D",
        "item_code": "0000001",
    },
    {
        "code": "bok_base_rate",
        "name": "한국은행 기준금리",
        "unit": "연 %",
        "provider": "ECOS",
        "source_url": "https://ecos.bok.or.kr/",
        "stat_code": "722Y001",
        "cycle": "D",
        "item_code": "0101000",
    },
    {
        "code": "wti_oil",
        "name": "WTI 원유",
        "unit": "USD/배럴",
        "provider": "FRED · EIA",
        "source_url": "https://fred.stlouisfed.org/series/DCOILWTICO",
        "series_id": "DCOILWTICO",
    },
    {
        "code": "brent_oil",
        "name": "Brent 원유",
        "unit": "USD/배럴",
        "provider": "FRED · EIA",
        "source_url": "https://fred.stlouisfed.org/series/DCOILBRENTEU",
        "series_id": "DCOILBRENTEU",
    },
    {
        "code": "henry_hub_gas",
        "name": "Henry Hub 천연가스",
        "unit": "USD/MMBtu",
        "provider": "FRED · EIA",
        "source_url": "https://fred.stlouisfed.org/series/DHHNGSP",
        "series_id": "DHHNGSP",
    },
)

MACRO_METRIC_CHOICES = tuple(
    (metric["code"], metric["name"]) for metric in MACRO_METRICS
)
MACRO_METRICS_BY_CODE = {metric["code"]: metric for metric in MACRO_METRICS}
