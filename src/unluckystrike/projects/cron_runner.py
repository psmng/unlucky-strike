import fcntl
import os
import subprocess
import sys
import time
from pathlib import Path


MANAGEMENT_COMMANDS = {
    "sync_finance_calendar",
    "sync_macro_data",
}
RETRY_DELAY_SECONDS = 60 * 60
PROJECT_DIR = Path(__file__).resolve().parents[1]


def _read_scheduler_environment():
    with open("/proc/1/environ", "rb") as environment_file:
        entries = environment_file.read().split(b"\0")
    return {
        os.fsdecode(key): os.fsdecode(value)
        for entry in entries
        if entry and b"=" in entry
        for key, value in [entry.split(b"=", 1)]
    }


def run_scheduled_job(
    command,
    environment,
    *,
    execute=subprocess.run,
    sleep=time.sleep,
    lock_dir=Path("/tmp"),
):
    if command not in MANAGEMENT_COMMANDS:
        raise ValueError(f"Unsupported management command: {command}")

    lock_path = lock_dir / f"{command}.lock"
    with lock_path.open("w") as lock_file:
        try:
            fcntl.flock(lock_file, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(f"{command} is already running; skipping.", flush=True)
            return 0

        while True:
            print(f"Running {command}.", flush=True)
            result = execute(
                [sys.executable, str(PROJECT_DIR / "manage.py"), command],
                cwd=PROJECT_DIR,
                env=environment,
                check=False,
            )
            if result.returncode == 0:
                print(f"{command} completed successfully.", flush=True)
                return 0

            print(
                f"{command} exited with status {result.returncode}; "
                f"retrying in {RETRY_DELAY_SECONDS} seconds.",
                flush=True,
            )
            sleep(RETRY_DELAY_SECONDS)


def main(argv=None):
    arguments = sys.argv[1:] if argv is None else argv
    if len(arguments) != 1 or arguments[0] not in MANAGEMENT_COMMANDS:
        print(
            "Usage: cron_runner.py "
            "<sync_finance_calendar|sync_macro_data>",
            file=sys.stderr,
        )
        return 2

    try:
        environment = _read_scheduler_environment()
    except OSError as error:
        print(f"Could not read scheduler environment: {error}", file=sys.stderr)
        return 1

    return run_scheduled_job(arguments[0], environment)


if __name__ == "__main__":
    raise SystemExit(main())
