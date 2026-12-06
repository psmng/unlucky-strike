"""Regenerate TERMS in static/projects/js/saju-personality-test.js.

12 절(소한, 입춘, 경칩, 청명, 입하, 망종, 소서, 입추, 백로, 한로, 입동, 대설) per year,
as minutes from Jan 1 00:00 UTC of that year, 4 base-36 digits each.
Uses PyEphem (VSOP87, apparent geocentric longitude): `pip install ephem`.
Checked against KASI times, e.g. 입춘 2024-02-04 17:27 KST, 2025-02-03 23:10 KST.

    python3 solar_terms.py 1900 2100 > terms.txt
"""
import calendar
import math
import sys

import ephem

LONGITUDES = [285, 315, 345, 15, 45, 75, 105, 135, 165, 195, 225, 255]
APPROX_DAY = [6, 4, 6, 5, 6, 6, 7, 8, 8, 8, 7, 7]
DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"


def sun_longitude(d):
    s = ephem.Sun()
    s.compute(d)
    return math.degrees(ephem.Ecliptic(ephem.Equatorial(s.ra, s.dec, epoch=d), epoch=d).lon)


def find(target, guess):
    d = ephem.Date(guess)
    for _ in range(50):
        diff = (target - sun_longitude(d) + 180) % 360 - 180
        if abs(diff) < 1e-7:
            break
        d = ephem.Date(d + diff / 0.9856)
    return d


def base36(n):
    out = ""
    while True:
        n, k = divmod(n, 36)
        out = DIGITS[k] + out
        if n == 0:
            return out.rjust(4, "0")


def main(first, last):
    epoch = ephem.Date("1970/1/1")
    parts = []
    for y in range(first, last + 1):
        start = calendar.timegm((y, 1, 1, 0, 0, 0)) // 60
        for i, lon in enumerate(LONGITUDES):
            d = find(lon, "%d/%d/%d 12:00" % (y, i + 1, APPROX_DAY[i]))
            minute = round((float(d) - float(epoch)) * 1440)
            parts.append(base36(minute - start))
    print("".join(parts))


if __name__ == "__main__":
    main(int(sys.argv[1]), int(sys.argv[2]))
