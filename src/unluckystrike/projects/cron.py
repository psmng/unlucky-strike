from django.core.management import call_command
from django_cron import CronJobBase, Schedule


DAILY_SCHEDULE = Schedule(
    run_every_mins=24 * 60,
    retry_after_failure_mins=60,
)


class SyncFinanceCalendarCron(CronJobBase):
    schedule = DAILY_SCHEDULE
    code = "projects.sync_finance_calendar"

    def do(self):
        call_command("sync_finance_calendar")


class SyncMacroDataCron(CronJobBase):
    schedule = DAILY_SCHEDULE
    code = "projects.sync_macro_data"

    def do(self):
        call_command("sync_macro_data")
