from datetime import datetime, timedelta

from django.conf import settings
from django.http import Http404
from django.db.models import Q
from django.shortcuts import render, get_object_or_404
from django.urls import reverse
from django.utils import timezone

from projects.models import (
    Dividend,
    ETF,
    FinanceCalendarSync,
    IPOEvent,
    MacroObservation,
    Project,
)
from projects.dart import DartAPIError, get_recent_disclosures
from projects.macro_config import MACRO_METRICS
from main import catalog

from rest_framework.parsers import JSONParser
from rest_framework.views import APIView
from rest_framework.response import Response
from rest_framework import status

import logging
import random
import requests, json, subprocess

logger = logging.getLogger(__name__)


# Create your views here.
def project_index(request):
    return render(request, 'project_index.html')


def finance_dashboard_view(request):
    today = timezone.localdate()
    calendar_end = today + timedelta(days=90)
    calendar_events = []
    ipo_events = IPOEvent.objects.filter(
        subscription_end__gte=today,
        subscription_start__lte=calendar_end,
    )
    for event in ipo_events:
        calendar_events.append({
            "date": event.subscription_start,
            "title": event.company_name,
            "kind": "공모주 청약",
            "period_start": event.subscription_start,
            "period_end": event.subscription_end,
            "payment_date": event.payment_date,
            "announcement_date": event.announcement_date,
            "allotment_date": event.allotment_date,
            "source_url": (
                "https://dart.fss.or.kr/dsaf001/main.do"
                f"?rcpNo={event.receipt_no}"
            ),
            "source_name": "OpenDART",
        })

    dividends = Dividend.objects.filter(
        Q(paid_date__range=(today, calendar_end))
        | Q(record_date__range=(today, calendar_end))
    ).select_related("etf", "currency")
    for dividend in dividends:
        if dividend.record_date and today <= dividend.record_date <= calendar_end:
            calendar_events.append({
                "date": dividend.record_date,
                "title": dividend.etf.name,
                "kind": "배당 기준일",
                "amount": dividend.amount,
                "currency": dividend.currency.code,
                "source_url": reverse("etf_detail", args=(dividend.etf.ticker,)),
                "source_name": "등록 배당 데이터",
            })
        if today <= dividend.paid_date <= calendar_end:
            calendar_events.append({
                "date": dividend.paid_date,
                "title": dividend.etf.name,
                "kind": "배당 지급일",
                "amount": dividend.amount,
                "currency": dividend.currency.code,
                "source_url": reverse("etf_detail", args=(dividend.etf.ticker,)),
                "source_name": "등록 배당 데이터",
            })
    calendar_events.sort(key=lambda event: (event["date"], event["title"]))
    calendar_sync = FinanceCalendarSync.objects.filter(pk=1).first()

    context = {
        "disclosure_state": "not_configured",
        "disclosures": [],
        "disclosure_error": "",
        "disclosure_retrieved_at": "",
        "calendar_events": calendar_events,
        "calendar_synced_at": (
            timezone.localtime(calendar_sync.last_synced_at).strftime("%Y-%m-%d %H:%M")
            if calendar_sync else ""
        ),
        "calendar_state": (
            "ready" if calendar_sync
            else "not_configured" if not settings.DART_API_KEY
            else "not_collected"
        ),
        "macro_metrics": [
            {
                **metric,
                "observation": MacroObservation.objects.filter(
                    metric=metric["code"]
                ).first(),
            }
            for metric in MACRO_METRICS
        ],
    }
    if settings.DART_API_KEY:
        try:
            feed = get_recent_disclosures()
        except DartAPIError as error:
            logger.warning(
                "OpenDART disclosure request failed (status=%s): %s",
                error.status_code,
                error,
            )
            if error.status_code:
                error_message = (
                    f"OpenDART 오류 코드 {error.status_code}입니다. "
                    "인증키, 접근 IP, API 사용 한도를 확인하세요."
                )
            else:
                error_message = "공시 데이터를 가져오지 못했습니다. 잠시 후 다시 시도해 주세요."
            context.update({
                "disclosure_state": "error",
                "disclosure_error": error_message,
            })
        else:
            context.update({
                "disclosure_state": "ready" if feed["disclosures"] else "empty",
                "disclosures": feed["disclosures"],
                "disclosure_retrieved_at": feed["retrieved_at"],
            })

    context["today"] = today
    return render(request, 'finance-dashboard.html', context)


def project_detail(request, project):
    if project == 'cognitive-services':
        return render(request, 'cognitive-services.html')
    elif project == 'image-processing':
        return render(request, 'image-processing.html')
    elif project == 'object-detection':
        return render(request, 'object-detection.html')
    elif project == 'raspberry-pi-lab':
        return render(request, 'raspberry-pi-lab.html')
    elif project == 'deep-learning-for-advanced-driver-assistance-system-applications':
        return render(request, 'deep-learning-for-advanced-driver-assistance-system-applications.html')
    elif project == 'open-webcam-test':
        return render(request, 'open-webcam-test.html')
    elif project == 'lottery':
        return lottery_view(request)
    elif project == 'exchange-rate':
        return exchange_rate_view(request)
    elif project == 'etf':
        return etf_view(request)
    elif project == 'system-monitoring':
        return system_monitoring_view(request)
        return SystemMonitoringAPIView.as_view()(request)
    else:
        return render(request, '#')
    

def lottery_view(request):
    now = datetime.now()
    lottery_number = []

    while(len(lottery_number) < 6):
        ran_num = random.randrange(1, 46)

        if (ran_num in lottery_number):
            continue

        lottery_number.append(ran_num)

    lottery_number.sort()

    context = {
        "now_date": now.strftime('%Y-%m-%d %H:%M:%S'),
        "lottery_number": lottery_number,
    }

    return render(request, 'lottery.html', context)


def puzzle_arcade_view(request):
    return render(request, 'puzzle-arcade.html')


def gathering_tools_view(request):
    return render(request, 'gathering-tools.html')


def game_2048_view(request):
    return render(request, 'game-2048.html')


def game_minesweeper_view(request):
    return render(request, 'game-minesweeper.html')


def game_memory_view(request):
    return render(request, 'game-memory.html')


def game_solitaire_view(request):
    return render(request, 'game-solitaire.html')


def image_compressor_view(request):
    return render(request, 'image-compressor.html')


def pdf_tools_view(request):
    return render(request, 'pdf-tools.html')


def hwp_converter_view(request):
    return render(request, 'hwp-converter.html')


def character_counter_view(request):
    return render(request, 'character-counter.html')


def regex_tester_view(request):
    return render(request, 'regex-tester.html')


def date_calculator_view(request):
    return render(request, 'date-calculator.html')


def unit_converter_view(request):
    return render(request, 'unit-converter.html')


def percentage_calculator_view(request):
    return render(request, 'percentage-calculator.html')


def loan_calculator_view(request):
    return render(request, 'loan-calculator.html')


def bmi_calculator_view(request):
    return render(request, 'bmi-calculator.html')


def exchange_rate_view(request):

    return render(request, 'exchange-rate.html')

def etf_view(request):
    etf_list = ETF.objects.all()
    return render(request, 'etf_base.html', {'etf_list': etf_list})

def etf_detail_view(request, ticker):
    etf = get_object_or_404(ETF, ticker=ticker)
    dividends = Dividend.objects.filter(etf=etf).order_by('paid_date')
    labels = [div.paid_date.strftime('%Y-%m-%d') for div in dividends]
    amounts = [float(div.amount) for div in dividends]
    currency = dividends[0].currency.code if dividends else 'USD'  # 기본 통화 설정

    return render(request, 'etf_detail.html', {
        'etf': etf,
        'labels': labels,
        'amounts': amounts,
        'currency': currency,
    })

def get_cpu_usage():
    try:
        with open('/JLOG/vmstat.log', 'r') as f:
            lines = f.readlines()
        if len(lines) < 3:  # 헤더와 최소 1줄 데이터 필요
            return 0.0, 1, 0.0
        last_line = lines[-1].strip().split()
        if len(last_line) >= 17:  # vmstat 출력 필드 수 확인
            us = float(last_line[-5])  # user CPU %
            sy = float(last_line[-4])  # system CPU %
            id = float(last_line[-3])  # idle CPU %
            cpu_percent = us + sy  # 사용률 계산
            return cpu_percent
    except Exception as e:
        pass
    return 0.0, 1, 0.0

def get_memory_info():
    try:
        with open('/proc/meminfo', 'r') as f:
            lines = f.readlines()
        mem_total = 0
        mem_available = 0
        for line in lines:
            if line.startswith('MemTotal:'):
                mem_total = int(line.split()[1]) * 1024  # KB to bytes
            elif line.startswith('MemAvailable:'):
                mem_available = int(line.split()[1]) * 1024
        mem_used = mem_total - mem_available
        memory_percent = (mem_used / mem_total) * 100 if mem_total > 0 else 0
        memory_used_gb = mem_used / (1024**3)
        memory_total_gb = mem_total / (1024**3)
        return memory_percent, memory_used_gb, memory_total_gb
    except Exception as e:
        return 0.0, 0.0, 1.0

def get_disk_info():
    try:
        result = subprocess.run(['df', '/'], capture_output=True, text=True)
        lines = result.stdout.split('\n')
        if len(lines) > 1:
            parts = lines[1].split()
            disk_total = int(parts[1]) * 1024  # KB to bytes
            disk_used = int(parts[2]) * 1024
            disk_percent = (disk_used / disk_total) * 100 if disk_total > 0 else 0
            disk_used_gb = disk_used / (1024**3)
            disk_total_gb = disk_total / (1024**3)
            return disk_percent, disk_used_gb, disk_total_gb
    except Exception as e:
        pass
    return 0.0, 0.0, 1.0

def get_network_info():
    try:
        with open('/proc/net/dev', 'r') as f:
            lines = f.readlines()
        for line in lines[2:]:  # 헤더 건너뛰기
            parts = line.split()
            if parts[0].strip(':') == 'eth0' or parts[0].strip(':') == 'wlan0':  # 인터페이스 선택
                net_recv = int(parts[1]) / (1024**2)  # bytes to MB
                net_sent = int(parts[9]) / (1024**2)
                return net_sent, net_recv
    except Exception as e:
        pass
    return 0.0, 0.0

def get_uptime():
    try:
        result = subprocess.run(['uptime', '-p'], capture_output=True, text=True)
        return result.stdout.strip()
    except Exception as e:
        return "Unknown"
    
def system_monitoring_view(request):
    cpu_percent = get_cpu_usage()

    memory_percent, memory_used, memory_total = get_memory_info()
    disk_percent, disk_used, disk_total = get_disk_info()
    net_sent, net_recv = get_network_info()
    uptime = get_uptime()

    context = {
        'cpu_percent': round(cpu_percent, 1),
        'memory_percent': round(memory_percent, 1),
        'memory_used': round(memory_used, 2),
        'memory_total': round(memory_total, 2),
        'disk_percent': round(disk_percent, 1),
        'disk_used': round(disk_used, 2),
        'disk_total': round(disk_total, 2),
        'net_sent': round(net_sent, 2),
        'net_recv': round(net_recv, 2),
        'uptime': uptime,
    }

    return render(request, 'system-monitoring.html', context)

class SystemMonitoringAPIView(APIView):
    def get(self, request):
        # CPU 정보
        cpu_percent = get_cpu_usage()

        # 메모리 정보
        memory_percent, memory_used, _ = get_memory_info()

        # 디스크 정보
        disk_percent, disk_used, _ = get_disk_info()

        # 네트워크 정보
        net_sent, net_recv = get_network_info()

        data = {
            'cpu_percent': round(cpu_percent, 2),
            'memory_percent': round(memory_percent, 2),
            'memory_used': round(memory_used, 2),
            'disk_percent': round(disk_percent, 2),
            'disk_used': round(disk_used, 2),
            'net_sent': round(net_sent, 2),
            'net_recv': round(net_recv, 2),
        }

        return Response(data, status=status.HTTP_200_OK)


def tools_index(request):
    return render(request, 'tools_index.html')


def tools_category(request, category):
    tool_category = catalog.CATEGORY_BY_SLUG.get(category)
    if tool_category is None:
        raise Http404("Unknown tool category")
    return render(request, 'tools_category.html', {'category': tool_category})
