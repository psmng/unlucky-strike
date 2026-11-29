from datetime import date, timedelta
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from django.core.cache import cache
from django.core.management import call_command
from django.core.management.base import CommandError
from django.test import TestCase, override_settings
from django.urls import reverse
from django.utils import timezone
from main.sitemaps import ProjectViewSitemap
from projects.dart import (
    DART_CACHE_KEY,
    DartAPIError,
    DartConfigurationError,
    get_recent_disclosures,
)
from projects.dart_calendar import (
    DartCalendarError,
    _parse_date_range,
    fetch_ipo_schedules,
)
from projects.cron_runner import run_scheduled_job
from projects.macro_alerts import notify_crossed_thresholds
from projects.macro_data import fetch_metric_observations
from projects.models import (
    Currency,
    Dividend,
    ETF,
    FinanceCalendarSync,
    IPOEvent,
    MacroAlertDelivery,
    MacroAlertRule,
    MacroObservation,
)


class PuzzleArcadeTests(TestCase):
    def test_scheduled_job_retries_after_failure_and_stops_after_success(self):
        results = [Mock(returncode=1), Mock(returncode=0)]
        executed_commands = []
        retry_delays = []

        def execute(command, **kwargs):
            executed_commands.append(command)
            return results.pop(0)

        with TemporaryDirectory() as temporary_directory:
            result = run_scheduled_job(
                "sync_finance_calendar",
                {"SECRET_KEY": "test"},
                execute=execute,
                sleep=retry_delays.append,
                lock_dir=Path(temporary_directory),
            )

        self.assertEqual(result, 0)
        self.assertEqual(len(executed_commands), 2)
        self.assertEqual(retry_delays, [60 * 60])
        self.assertEqual(executed_commands[0][-1], "sync_finance_calendar")

    def test_project_sitemap_includes_named_project_pages_automatically(self):
        names = set(ProjectViewSitemap().items())

        self.assertIn("hwp_converter", names)
        self.assertIn("pdf_tools", names)
        self.assertIn("puzzle_arcade", names)
        self.assertIn("finance_dashboard", names)
        self.assertIn("date_calculator", names)
        self.assertIn("unit_converter", names)
        self.assertIn("percentage_calculator", names)
        self.assertIn("loan_calculator", names)
        self.assertIn("bmi_calculator", names)
        self.assertIn("gathering_tools", names)
        self.assertNotIn("project_detail", names)
        self.assertNotIn("system_monitoring_api", names)
        self.assertIn("/projects/hwp-converter/", ProjectViewSitemap().location("hwp_converter"))
        self.assertIn("/projects/finance/", ProjectViewSitemap().location("finance_dashboard"))
        self.assertIn("/projects/date-calculator/", ProjectViewSitemap().location("date_calculator"))
        self.assertIn("/projects/unit-converter/", ProjectViewSitemap().location("unit_converter"))

    def test_project_index_renders_portfolio_layout(self):
        response = self.client.get(reverse("project_index"))

        self.assertEqual(response.status_code, 200)
        self.assertTemplateUsed(response, "project_index.html")
        self.assertContains(response, "Projects")
        self.assertContains(response, "PDF Tools")
        self.assertContains(response, "금융 정보 허브")
        self.assertContains(response, "날짜 계산기")
        self.assertContains(response, "단위 변환기")
        self.assertContains(response, "할인 · 퍼센트 계산기")
        self.assertContains(response, "대출 상환 계산기")
        self.assertContains(response, "BMI 계산기")
        self.assertContains(response, "모임 한판")

    @override_settings(DART_API_KEY="")
    def test_finance_dashboard_lists_features_and_disclaimer(self):
        response = self.client.get(reverse("finance_dashboard"))

        self.assertEqual(response.status_code, 200)
        self.assertTemplateUsed(response, "finance-dashboard.html")
        self.assertContains(response, "DART 최신 공시")
        self.assertContains(response, "공시 핵심 요약")
        self.assertContains(response, "배당 · 공모주 · IPO 일정")
        self.assertContains(response, "관심종목 대시보드")
        self.assertContains(response, "환율 · 금리 · 원자재")
        self.assertContains(response, reverse("etf"))
        self.assertContains(response, "투자 판단과 그에 따른 책임은 본인에게 있습니다.")
        self.assertContains(response, "OpenDART API 키 설정 필요")

    def test_finance_dashboard_renders_live_dart_records(self):
        feed = {
            "disclosures": [{
                "company_name": "예시 회사",
                "report_name": "주요사항보고서",
                "receipt_date": "2026-11-28",
                "url": "https://dart.fss.or.kr/dsaf001/main.do?rcpNo=20261128000001",
            }],
            "retrieved_at": "2026-11-28 20:00:00",
        }
        with override_settings(DART_API_KEY="test-key"):
            with patch("projects.views.get_recent_disclosures", return_value=feed):
                response = self.client.get(reverse("finance_dashboard"))

        self.assertContains(response, "OpenDART 공시 데이터 연결됨")
        self.assertContains(response, "예시 회사")
        self.assertContains(response, "주요사항보고서")
        self.assertContains(response, "2026-11-28")

    def test_dart_client_parses_records_and_caches_success(self):
        today = timezone.localdate()
        cache_key = f"{DART_CACHE_KEY}:{today:%Y%m%d}"
        cache.delete(cache_key)
        self.addCleanup(cache.delete, cache_key)

        response = Mock()
        response.json.return_value = {
            "status": "000",
            "list": [{
                "corp_name": "예시 회사",
                "report_nm": "주요사항보고서",
                "rcept_dt": "20261128",
                "rcept_no": "20261128000001",
            }],
        }
        with override_settings(DART_API_KEY="test-key"):
            with patch("projects.dart.requests.get", return_value=response) as get:
                result = get_recent_disclosures()
                cached_result = get_recent_disclosures()

        self.assertEqual(result["disclosures"][0]["company_name"], "예시 회사")
        self.assertEqual(
            result["disclosures"][0]["url"],
            "https://dart.fss.or.kr/dsaf001/main.do?rcpNo=20261128000001",
        )
        self.assertEqual(cached_result, result)
        self.assertEqual(get.call_count, 1)
        self.assertEqual(get.call_args.kwargs["params"]["page_count"], 10)
        self.assertEqual(get.call_args.kwargs["params"]["crtfc_key"], "test-key")
        self.assertEqual(get.call_args.kwargs["timeout"], (3.05, 8))

    def test_dart_client_requires_key_and_surfaces_api_errors(self):
        with override_settings(DART_API_KEY=""):
            with self.assertRaises(DartConfigurationError):
                get_recent_disclosures()

        response = Mock()
        response.json.return_value = {"status": "020", "message": "rate limit"}
        with override_settings(DART_API_KEY="test-key"):
            with patch("projects.dart.requests.get", return_value=response):
                with self.assertRaises(DartAPIError) as raised:
                    get_recent_disclosures()
        self.assertEqual(raised.exception.status_code, "020")

    def test_dashboard_shows_safe_dart_error_code(self):
        with override_settings(DART_API_KEY="test-key"):
            with patch(
                "projects.views.get_recent_disclosures",
                side_effect=DartAPIError("OpenDART rejected the request.", "010"),
            ):
                response = self.client.get(reverse("finance_dashboard"))

        self.assertContains(response, "OpenDART 오류 코드 010")

    def test_dashboard_renders_upcoming_ipo_and_dividend_events_with_sources(self):
        today = timezone.localdate()
        etf = ETF.objects.create(name="Test ETF", ticker="TEST")
        currency = Currency.objects.create(code="USD", name="US Dollar")
        Dividend.objects.create(
            etf=etf,
            amount="1.25",
            paid_date=today + timedelta(days=5),
            record_date=today + timedelta(days=2),
            currency=currency,
        )
        IPOEvent.objects.create(
            receipt_no="20261128000001",
            corp_code="00123456",
            company_name="예시 공모주",
            subscription_start=today + timedelta(days=10),
            subscription_end=today + timedelta(days=11),
            payment_date=today + timedelta(days=15),
            allotment_date=today + timedelta(days=14),
        )
        FinanceCalendarSync.objects.create(pk=1, last_synced_at=timezone.now())

        with override_settings(DART_API_KEY="test-key"):
            response = self.client.get(reverse("finance_dashboard"))

        self.assertContains(response, "예시 공모주")
        self.assertContains(response, "공모주 청약")
        self.assertContains(response, "배당 기준일")
        self.assertContains(response, "배당 지급일")
        self.assertContains(response, "OpenDART 출처")
        self.assertContains(response, "등록 배당 데이터 출처")
        self.assertContains(response, "OpenDART · 등록 배당 데이터")

    def test_dart_ipo_client_parses_schedule_and_skips_expired_or_unscheduled(self):
        end_date = date(2026, 12, 1)
        filing_response = Mock()
        filing_response.json.return_value = {
            "status": "000",
            "total_count": 2,
            "list": [
                {"corp_code": "00123456", "corp_cls": "E"},
                {"corp_code": "00654321", "corp_cls": "K"},
            ],
        }
        schedule_response = Mock()
        schedule_response.json.return_value = {
            "status": "000",
            "group": [{
                "title": "일반사항",
                "list": [
                    {
                        "rcept_no": "20261128000001",
                        "corp_code": "00123456",
                        "corp_name": "예시 공모주",
                        "sbd": "2026년 12월 10일 ~ 2026년 12월 11일",
                        "pymd": "2026.12.15",
                        "sband": "2026.12.08",
                        "asand": "2026.12.14",
                    },
                    {
                        "rcept_no": "20261128000002",
                        "corp_code": "00123456",
                        "corp_name": "지난 공모주",
                        "sbd": "2026.11.01 ~ 2026.11.02",
                    },
                    {
                        "rcept_no": "20261128000003",
                        "corp_code": "00123456",
                        "corp_name": "미정 공모주",
                        "sbd": "-",
                    },
                ],
            }],
        }
        with override_settings(DART_API_KEY="test-key"):
            with patch(
                "projects.dart_calendar.requests.get",
                side_effect=[filing_response, schedule_response],
            ) as get:
                schedules = fetch_ipo_schedules(end_date)

        self.assertEqual(len(schedules), 1)
        self.assertEqual(schedules[0]["company_name"], "예시 공모주")
        self.assertEqual(schedules[0]["subscription_start"], date(2026, 12, 10))
        self.assertEqual(schedules[0]["subscription_end"], date(2026, 12, 11))
        self.assertEqual(schedules[0]["payment_date"], date(2026, 12, 15))
        self.assertEqual(schedules[0]["announcement_date"], date(2026, 12, 8))
        self.assertEqual(schedules[0]["allotment_date"], date(2026, 12, 14))
        self.assertEqual(get.call_count, 2)
        self.assertEqual(get.call_args.kwargs["timeout"], (3.05, 10))
        self.assertEqual(get.call_args.kwargs["params"]["corp_code"], "00123456")

    def test_dart_calendar_parser_reports_unrecognized_date_field(self):
        with self.assertRaisesRegex(
            DartCalendarError,
            r"invalid sbd date: '청약일 미정'",
        ):
            _parse_date_range("청약일 미정", "sbd")

    def test_dart_ipo_client_requires_key_and_surfaces_provider_errors(self):
        with override_settings(DART_API_KEY=""):
            with self.assertRaises(DartCalendarError):
                fetch_ipo_schedules()

        response = Mock()
        response.json.return_value = {"status": "020", "message": "rate limit"}
        with override_settings(DART_API_KEY="test-key"):
            with patch("projects.dart_calendar.requests.get", return_value=response):
                with self.assertRaises(DartCalendarError) as raised:
                    fetch_ipo_schedules(date(2026, 12, 1))
        self.assertEqual(raised.exception.status_code, "020")

    def test_finance_calendar_sync_replaces_events_only_after_success(self):
        schedule = {
            "receipt_no": "20261128000001",
            "corp_code": "00123456",
            "company_name": "예시 공모주",
            "subscription_start": date(2026, 12, 10),
            "subscription_end": date(2026, 12, 11),
            "payment_date": None,
            "announcement_date": None,
            "allotment_date": None,
        }
        with patch(
            "projects.management.commands.sync_finance_calendar.fetch_ipo_schedules",
            return_value=[schedule],
        ):
            call_command("sync_finance_calendar")

        self.assertEqual(IPOEvent.objects.count(), 1)
        self.assertTrue(FinanceCalendarSync.objects.filter(pk=1).exists())
        with patch(
            "projects.management.commands.sync_finance_calendar.fetch_ipo_schedules",
            side_effect=DartCalendarError("provider unavailable"),
        ):
            with self.assertRaises(CommandError):
                call_command("sync_finance_calendar")
        self.assertEqual(IPOEvent.objects.count(), 1)
    def test_dashboard_displays_stored_macro_observations(self):
        observed_on = timezone.localdate()
        MacroObservation.objects.create(
            metric="usd_krw",
            observed_on=observed_on,
            value="1375.25",
        )
        with override_settings(DART_API_KEY=""):
            response = self.client.get(reverse("finance_dashboard"))

        self.assertContains(response, "원/달러 환율")
        self.assertContains(response, observed_on.strftime("%Y-%m-%d"))
        self.assertContains(response, "한국은행 기준금리")
        self.assertContains(response, "일일 수집")

    def test_ecos_client_parses_daily_observations(self):
        observed_on = timezone.localdate()
        response = Mock()
        response.json.return_value = {
            "StatisticSearch": {
                "row": [{
                    "TIME": observed_on.strftime("%Y%m%d"),
                    "DATA_VALUE": "1375.25",
                }],
            },
        }
        with override_settings(ECOS_API_KEY="test-key"):
            with patch("projects.macro_data.requests.get", return_value=response) as get:
                observations = fetch_metric_observations("usd_krw", observed_on)

        self.assertEqual(observations[0]["observed_on"], observed_on)
        self.assertEqual(str(observations[0]["value"]), "1375.25")
        self.assertIn("/731Y001/D/", get.call_args.args[0])
        self.assertEqual(get.call_args.kwargs["timeout"], (3.05, 10))

    def test_fred_client_parses_values_and_skips_missing_days(self):
        observed_on = timezone.localdate()
        response = Mock()
        response.json.return_value = {
            "observations": [
                {"date": observed_on.isoformat(), "value": "82.24"},
                {"date": observed_on.isoformat(), "value": "."},
            ],
        }
        with override_settings(FRED_API_KEY="test-key"):
            with patch("projects.macro_data.requests.get", return_value=response) as get:
                observations = fetch_metric_observations("wti_oil", observed_on)

        self.assertEqual(len(observations), 1)
        self.assertEqual(str(observations[0]["value"]), "82.24")
        self.assertEqual(get.call_args.kwargs["params"]["series_id"], "DCOILWTICO")

    def test_macro_sync_command_persists_provider_observations(self):
        observed_on = timezone.localdate()
        point = {"observed_on": observed_on, "value": 1}
        with override_settings(ECOS_API_KEY="ecos-test", FRED_API_KEY="fred-test"):
            with patch(
                "projects.management.commands.sync_macro_data.fetch_metric_observations",
                return_value=[point],
            ):
                with patch(
                    "projects.management.commands.sync_macro_data.notify_crossed_thresholds",
                    return_value=0,
                ):
                    call_command("sync_macro_data")

        self.assertEqual(MacroObservation.objects.count(), 5)

    def test_macro_alert_sends_once_when_threshold_is_crossed(self):
        observed_on = timezone.localdate()
        previous = MacroObservation.objects.create(
            metric="usd_krw",
            observed_on=observed_on - date.resolution,
            value="1370",
        )
        current = MacroObservation.objects.create(
            metric="usd_krw",
            observed_on=observed_on,
            value="1380",
        )
        rule = MacroAlertRule.objects.create(
            metric="usd_krw",
            operator=MacroAlertRule.ABOVE,
            threshold="1375",
        )

        with patch("projects.macro_alerts.send_discord_alert") as send:
            self.assertEqual(notify_crossed_thresholds("usd_krw"), 1)
            self.assertEqual(notify_crossed_thresholds("usd_krw"), 0)

        self.assertEqual(send.call_count, 1)
        self.assertTrue(
            MacroAlertDelivery.objects.filter(
                rule=rule,
                observation=current,
            ).exists()
        )

    def test_etf_pages_show_finance_disclaimer(self):
        response = self.client.get(reverse("etf"))

        self.assertEqual(response.status_code, 200)
        self.assertContains(response, "투자 판단과 그에 따른 책임은 본인에게 있습니다.")

        etf = ETF.objects.create(name="Test ETF", ticker="TEST")
        currency = Currency.objects.create(code="USD", name="US Dollar")
        Dividend.objects.create(
            etf=etf,
            amount="1.25",
            paid_date=date(2025, 1, 15),
            currency=currency,
        )
        response = self.client.get(reverse("etf_detail", kwargs={"ticker": etf.ticker}))

        self.assertEqual(response.status_code, 200)
        self.assertContains(response, "투자 판단과 그에 따른 책임은 본인에게 있습니다.")

    def test_separate_puzzle_pages_are_available(self):
        pages = (
            ("puzzle_arcade", "puzzle-arcade.html"),
            ("gathering_tools", "gathering-tools.html"),
            ("game_2048", "game-2048.html"),
            ("game_minesweeper", "game-minesweeper.html"),
            ("game_memory", "game-memory.html"),
            ("game_solitaire", "game-solitaire.html"),
            ("image_compressor", "image-compressor.html"),
            ("pdf_tools", "pdf-tools.html"),
            ("hwp_converter", "hwp-converter.html"),
            ("character_counter", "character-counter.html"),
            ("regex_tester", "regex-tester.html"),
            ("date_calculator", "date-calculator.html"),
            ("unit_converter", "unit-converter.html"),
            ("percentage_calculator", "percentage-calculator.html"),
            ("loan_calculator", "loan-calculator.html"),
            ("bmi_calculator", "bmi-calculator.html"),
        )
        for route_name, template_name in pages:
            with self.subTest(route_name=route_name):
                response = self.client.get(reverse(route_name))
                self.assertEqual(response.status_code, 200)
                self.assertTemplateUsed(response, template_name)

