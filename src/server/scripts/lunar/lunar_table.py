"""Regenerate the Korean lunar calendar table (LUNAR_DATA) in
static/projects/js/lunar-converter.js.

Months start on the day (Korea time) that holds the new moon; a month without a
principal solar term (중기) is the leap month in a year of 13 months, counted
from 동지 (winter solstice, always in month 11). Uses PyEphem: `pip install ephem`.
Checked day by day against KASI data (korean-lunar-calendar package) for
1900-2050 with check_table.py.

    python3 lunar_table.py 1900 2050
"""
import datetime
import math
import sys

import ephem

EPOCH = datetime.date(1900, 1, 1)


def utc_offset_hours(dt):
    """Time zone KASI uses for new moon dates at a UTC datetime.

    Before 1912 the calendar followed 동경 120도 (UTC+8, 시헌력 tradition);
    1954-03-21 to 1961-08-09 Korea used UTC+8:30; otherwise UTC+9.
    """
    d = dt.date()
    if d < datetime.date(1912, 1, 1):
        return 8
    if datetime.date(1954, 3, 21) <= d < datetime.date(1961, 8, 10):
        return 8.5
    return 9


def local_date(ed):
    dt = ephem.Date(ed).datetime()
    return (dt + datetime.timedelta(hours=utc_offset_hours(dt))).date()


def sun_longitude(d):
    s = ephem.Sun()
    s.compute(d)
    return math.degrees(ephem.Ecliptic(ephem.Equatorial(s.ra, s.dec, epoch=d), epoch=d).lon)


def find_term(target, guess):
    d = ephem.Date(guess)
    for _ in range(60):
        diff = (target - sun_longitude(d) + 180) % 360 - 180
        if abs(diff) < 1e-7:
            break
        d = ephem.Date(d + diff / 0.9856)
    return d


def new_moons(start, end):
    out = []
    d = ephem.next_new_moon(start)
    end = ephem.Date(end)
    while d < end:
        out.append(local_date(d))
        d = ephem.next_new_moon(ephem.Date(d + 1))
    return out


def principal_terms(first, last):
    """(local date, longitude) of every 중기 from 동지 of first-1 to 소설 of last."""
    out = []
    for y in range(first, last + 1):
        out.append((local_date(find_term(270, "%d/12/21" % (y - 1))), 270))
        for k in range(1, 12):
            out.append((local_date(find_term((270 + 30 * k) % 360, "%d/%d/20" % (y, k))), (270 + 30 * k) % 360))
    return sorted(out)


def months(first, last):
    moons = new_moons("%d/6/1" % (first - 2), "%d/3/1" % (last + 2))
    terms = principal_terms(first - 1, last + 2)
    solstices = [d for d, lon in terms if lon == 270]
    out = []  # (start date, month number, leap)
    for i in range(len(solstices) - 1):
        a, b = solstices[i], solstices[i + 1]
        # month 11 = the month holding solstice a; next month 11 holds b
        start_a = max(m for m in moons if m <= a)
        start_b = max(m for m in moons if m <= b)
        span = [m for m in moons if start_a <= m < start_b]
        leap_done = len(span) == 12
        num = 11
        for j, m in enumerate(span):
            end = moons[moons.index(m) + 1]
            has_term = any(m <= d < end for d, _ in terms)
            if j > 0 and not leap_done and not has_term:
                out.append((m, num, True))
                leap_done = True
                continue
            if j > 0:
                num = num % 12 + 1
            out.append((m, num, False))
    return out, moons


def main(first, last):
    ms, moons = months(first, last)
    # group into lunar years starting at month 1
    years = {}
    y = None
    for start, num, leap in ms:
        if num == 1 and not leap:
            y = start.year
        if y is None:
            continue
        nxt = moons[moons.index(start) + 1]
        years.setdefault(y, []).append((start, num, leap, (nxt - start).days))
    rows = []
    for year in range(first, last + 1):
        mm = years[year]
        start = mm[0][0]
        leap_month = next((n for _, n, l, _ in mm if l), 0)
        bits = 0
        for i, (_, _, _, days) in enumerate(mm):
            if days == 30:
                bits |= 1 << i
        rows.append(((start - EPOCH).days, leap_month, bits))
    # Per year: days from 1900-01-01 to 음력 1월 1일 (4 base-36 chars) + leap month
    # (1 char, 0 = none; 윤N월 sits right after month N, at index N) + month-length
    # bits (3 chars, bit i = i-th month of the year incl. the leap month has 30 days).
    out = []
    for off, leap, bits in rows:
        out.append(b36(off, 4) + b36(leap, 1) + b36(bits, 3))
    print("".join(out))


DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"


def b36(n, width):
    s = ""
    while True:
        n, k = divmod(n, 36)
        s = DIGITS[k] + s
        if n == 0:
            break
    assert len(s) <= width, (n, width)
    return s.rjust(width, "0")


if __name__ == "__main__":
    main(int(sys.argv[1]), int(sys.argv[2]))
