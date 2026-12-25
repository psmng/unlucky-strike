"""Regenerate src/solar_terms.txt, the 24절기 table read by src/solar_terms.rs.

One line per year: 24 terms from 소한 (solar longitude 285) to 동지 (270), each
as minutes from January 1 00:00 in the Korean standard time of that day, in 4
base-36 digits. The standard time follows lunar_table.py (UTC+8 before 1912,
UTC+8:30 in 1954-03-21..1961-08-09, else UTC+9; summer time is ignored).
Uses the JPL ephemeris: `pip install skyfield skyfield-data`.
Every minute matches 한국천문연구원 for 2025, 2027 and 2028.

    python3 solar_terms_24.py 1901 2050 > ../../src/solar_terms.txt
"""
import datetime
import sys
import warnings

import numpy as np
from skyfield.api import Loader
from skyfield.framelib import ecliptic_frame
from skyfield.searchlib import find_discrete
from skyfield_data import get_skyfield_data_path

from lunar_table import utc_offset_hours

warnings.simplefilter("ignore")
DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"


def base36(n):
    out = ""
    while n:
        n, k = divmod(n, 36)
        out = DIGITS[k] + out
    return out.rjust(4, "0")


def terms(first, last):
    """(UTC datetime, solar longitude // 15) of every term."""
    load = Loader(get_skyfield_data_path(), expire=False)
    ts, eph = load.timescale(builtin=True), load("de421.bsp")
    earth, sun = eph["earth"], eph["sun"]

    def sector(t):
        lon = earth.at(t).observe(sun).apparent().frame_latlon(ecliptic_frame)[1].degrees
        return np.floor(lon / 15).astype(int)

    sector.step_days = 5
    times, values = find_discrete(ts.utc(first, 1, 1), ts.utc(last + 1, 1, 1), sector, epsilon=0.5 / 86400)
    return [(t.utc_datetime().replace(tzinfo=None), int(v)) for t, v in zip(times, values)]


def main(first, last):
    years = {}
    for utc, sector in terms(first, last):
        local = utc + datetime.timedelta(hours=utc_offset_hours(utc))
        rounded = local + datetime.timedelta(seconds=30)
        if rounded.date() != local.date():  # 23:59:30 and later stays on its day
            rounded = local
        minutes = (rounded - datetime.datetime(local.year, 1, 1)) // datetime.timedelta(minutes=1)
        years.setdefault(local.year, []).append((sector, minutes))
    for year in range(first, last + 1):
        row = years[year]
        assert [s for s, _ in row] == [(19 + i) % 24 for i in range(24)], year
        print("".join(base36(m) for _, m in row))


if __name__ == "__main__":
    main(int(sys.argv[1]), int(sys.argv[2]))
