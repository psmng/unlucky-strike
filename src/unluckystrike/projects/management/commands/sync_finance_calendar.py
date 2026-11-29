from django.core.management.base import BaseCommand, CommandError
from django.db import transaction
from django.utils import timezone

from projects.dart_calendar import DartCalendarError, fetch_ipo_schedules
from projects.models import FinanceCalendarSync, IPOEvent


class Command(BaseCommand):
    help = "Fetch upcoming IPO subscription schedules from OpenDART."

    def handle(self, *args, **options):
        try:
            schedules = fetch_ipo_schedules()
        except DartCalendarError as error:
            raise CommandError(str(error)) from error

        with transaction.atomic():
            IPOEvent.objects.all().delete()
            IPOEvent.objects.bulk_create(
                [IPOEvent(**schedule) for schedule in schedules]
            )
            FinanceCalendarSync.objects.update_or_create(
                pk=1,
                defaults={"last_synced_at": timezone.now()},
            )

        self.stdout.write(
            self.style.SUCCESS(f"Saved {len(schedules)} upcoming IPO schedule(s).")
        )
