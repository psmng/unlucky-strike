"""Compare the lunar table from lunar_table.py with KASI data
(korean-lunar-calendar package, `pip install korean-lunar-calendar`) day by day.

    python3 lunar_table.py 1900 2050 > table.txt && python3 check_table.py table.txt
"""
import datetime
import sys

from korean_lunar_calendar import KoreanLunarCalendar

EPOCH = datetime.date(1900, 1, 1)
FIRST = 1900


def decode(table):
    years = []
    for i in range(0, len(table), 8):
        chunk = table[i:i + 8]
        years.append((int(chunk[:4], 36), int(chunk[4], 36), int(chunk[5:], 36)))
    return years


def lunar_of(years, day):
    off = (day - EPOCH).days
    for i in range(len(years) - 1, -1, -1):
        start, leap, bits = years[i]
        if off >= start:
            break
    else:
        return None
    rest = off - start
    n = 13 if leap else 12
    num = 0
    for j in range(n):
        days = 30 if bits >> j & 1 else 29
        is_leap = bool(leap) and j == leap
        if not is_leap:
            num += 1
        if rest < days:
            return FIRST + i, num, rest + 1, is_leap
        rest -= days
    return None


def main(path):
    years = decode(open(path).read().strip())
    cal = KoreanLunarCalendar()
    bad = 0
    day = datetime.date(1900, 1, 31)
    end = datetime.date(2050, 12, 31)
    while day <= end:
        cal.setSolarDate(day.year, day.month, day.day)
        want = (cal.lunarYear, cal.lunarMonth, cal.lunarDay, cal.isIntercalation)
        got = lunar_of(years, day)
        if got != want:
            bad += 1
            if bad <= 30:
                print(day, "got", got, "want", want)
        day += datetime.timedelta(days=1)
    print("mismatches:", bad)
    return bad


if __name__ == "__main__":
    sys.exit(1 if main(sys.argv[1]) else 0)
