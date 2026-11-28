from django.conf import settings
from django.core.management.base import BaseCommand, CommandError
from django.utils import timezone

from projects.macro_alerts import notify_crossed_thresholds
from projects.macro_config import MACRO_METRICS
from projects.macro_data import MacroDataError, fetch_metric_observations
from projects.models import MacroObservation


class Command(BaseCommand):
    help = "Fetch daily ECOS/FRED observations and send threshold alerts."

    def handle(self, *args, **options):
        missing_keys = [
            name
            for name, value in (
                ("ECOS_API_KEY", settings.ECOS_API_KEY),
                ("FRED_API_KEY", settings.FRED_API_KEY),
            )
            if not value
        ]
        if missing_keys:
            raise CommandError(
                "Missing required environment variable(s): "
                + ", ".join(missing_keys)
            )

        failures = []
        saved_count = 0
        successful_metrics = []
        for metric in MACRO_METRICS:
            try:
                observations = fetch_metric_observations(metric["code"])
                if not observations:
                    raise MacroDataError("No observations were returned.")
                for point in observations:
                    MacroObservation.objects.update_or_create(
                        metric=metric["code"],
                        observed_on=point["observed_on"],
                        defaults={
                            "value": point["value"],
                            "fetched_at": timezone.now(),
                        },
                    )
                    saved_count += 1
            except MacroDataError as error:
                failures.append(f"{metric['name']}: {error}")
                continue
            successful_metrics.append(metric["code"])

        delivered_count = 0
        for metric_code in successful_metrics:
            try:
                delivered_count += notify_crossed_thresholds(metric_code)
            except MacroDataError as error:
                metric_name = next(
                    metric["name"]
                    for metric in MACRO_METRICS
                    if metric["code"] == metric_code
                )
                failures.append(f"{metric_name} alert: {error}")

        self.stdout.write(
            self.style.SUCCESS(
                f"Saved {saved_count} observations; sent {delivered_count} Discord alert(s)."
            )
        )
        if failures:
            for failure in failures:
                self.stderr.write(self.style.ERROR(failure))
            raise CommandError("Some macro data or alerts could not be processed.")
