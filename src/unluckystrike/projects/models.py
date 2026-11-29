from django.db import models
from django.utils import timezone

from projects.macro_config import MACRO_METRIC_CHOICES

class Project(models.Model):
    pass

class ETF(models.Model):
    name = models.CharField(max_length=100, unique=True)  # ETF 이름
    ticker = models.CharField(max_length=20, unique=True) # 종목 코드
    description = models.TextField(blank=True)            # 설명

    def __str__(self):
        return f"{self.name} ({self.ticker})"

class Dividend(models.Model):
    etf = models.ForeignKey(ETF, on_delete=models.CASCADE, related_name='dividends')
    amount = models.DecimalField(max_digits=16, decimal_places=6)  # 배당금
    paid_date = models.DateField()  # 배당 지급일
    record_date = models.DateField(null=True, blank=True)  # 배당 기준일
    currency = models.ForeignKey('Currency', on_delete=models.CASCADE)  # 통화

    def __str__(self):
        return f"{self.etf.name} - {self.paid_date}: {self.amount} {self.currency}"


class IPOEvent(models.Model):
    receipt_no = models.CharField(max_length=14, unique=True)
    corp_code = models.CharField(max_length=8)
    company_name = models.CharField(max_length=255)
    subscription_start = models.DateField()
    subscription_end = models.DateField()
    payment_date = models.DateField(null=True, blank=True)
    announcement_date = models.DateField(null=True, blank=True)
    allotment_date = models.DateField(null=True, blank=True)
    updated_at = models.DateTimeField(auto_now=True)

    class Meta:
        ordering = ("subscription_start", "company_name")

    def __str__(self):
        return f"{self.company_name} subscription {self.subscription_start}"


class FinanceCalendarSync(models.Model):
    last_synced_at = models.DateTimeField()


class Currency(models.Model):
    code = models.CharField(max_length=10, unique=True)  # 통화 코드 (예: USD, EUR)
    name = models.CharField(max_length=100)              # 통화 이름 (예: US Dollar)

    def __str__(self):
        return f"{self.name} ({self.code})"


class MacroObservation(models.Model):
    metric = models.CharField(max_length=32, choices=MACRO_METRIC_CHOICES)
    observed_on = models.DateField()
    value = models.DecimalField(max_digits=20, decimal_places=6)
    fetched_at = models.DateTimeField(default=timezone.now)

    class Meta:
        ordering = ("-observed_on",)
        constraints = [
            models.UniqueConstraint(
                fields=("metric", "observed_on"),
                name="unique_macro_metric_observation",
            ),
        ]

    def __str__(self):
        return f"{self.metric} {self.observed_on}: {self.value}"


class MacroAlertRule(models.Model):
    ABOVE = "above"
    BELOW = "below"
    OPERATORS = (
        (ABOVE, "초과 돌파"),
        (BELOW, "미만 하락"),
    )

    metric = models.CharField(max_length=32, choices=MACRO_METRIC_CHOICES)
    operator = models.CharField(max_length=8, choices=OPERATORS)
    threshold = models.DecimalField(max_digits=20, decimal_places=6)
    is_active = models.BooleanField(default=True)
    created_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ("metric", "operator", "threshold")

    def __str__(self):
        symbol = ">" if self.operator == self.ABOVE else "<"
        return f"{self.metric} {symbol} {self.threshold}"


class MacroAlertDelivery(models.Model):
    rule = models.ForeignKey(
        MacroAlertRule,
        on_delete=models.CASCADE,
        related_name="deliveries",
    )
    observation = models.ForeignKey(
        MacroObservation,
        on_delete=models.CASCADE,
        related_name="alert_deliveries",
    )
    delivered_at = models.DateTimeField(default=timezone.now)

    class Meta:
        constraints = [
            models.UniqueConstraint(
                fields=("rule", "observation"),
                name="unique_macro_alert_delivery",
            ),
        ]

    def __str__(self):
        return f"{self.rule} at {self.observation.observed_on}"
