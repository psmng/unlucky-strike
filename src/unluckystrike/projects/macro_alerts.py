from projects.macro_config import MACRO_METRICS_BY_CODE
from projects.macro_data import send_discord_alert
from projects.models import MacroAlertDelivery, MacroAlertRule, MacroObservation


def notify_crossed_thresholds(metric_code):
    observations = list(
        MacroObservation.objects.filter(metric=metric_code).order_by("-observed_on")[:2]
    )
    if len(observations) < 2:
        return 0

    current, previous = observations
    delivered = 0
    rules = MacroAlertRule.objects.filter(metric=metric_code, is_active=True)
    for rule in rules:
        if not _crossed(rule, previous.value, current.value):
            continue
        if MacroAlertDelivery.objects.filter(rule=rule, observation=current).exists():
            continue

        send_discord_alert(rule, current)
        MacroAlertDelivery.objects.create(rule=rule, observation=current)
        delivered += 1
    return delivered


def _crossed(rule, previous_value, current_value):
    if rule.operator == rule.ABOVE:
        return previous_value <= rule.threshold < current_value
    return previous_value >= rule.threshold > current_value
