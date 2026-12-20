"""A probe (2026-12-20): how far the Cosmos level's two-body rails are from JPL Horizons at some dates. Public queries only; only numbers are parsed from the answer. Run it with the path of tools/make_cosmos_bodies.py."""
import importlib.util
import math
import re
import sys
import urllib.parse
import urllib.request

spec = importlib.util.spec_from_file_location("table", sys.argv[1])
table = importlib.util.module_from_spec(spec)
spec.loader.exec_module(table)

GM = {name: body["gm"] for name, body in table.BODIES.items()}
J2000 = 2451545.0


def rail_position(name, julian_day):
    around, a, e, inclination, node, varpi, mean_longitude = table.BODIES[name]["orbit"]
    if name == "moon":
        argument, anomaly_at_zero = table.MOON_ARGUMENT_OF_THE_NEAREST_POINT, table.MOON_MEAN_ANOMALY
    else:
        argument, anomaly_at_zero = varpi - node, mean_longitude - varpi
    seconds = (julian_day - J2000) * 86400.0
    anomaly = math.radians(anomaly_at_zero) + math.sqrt(GM[around] / a**3) * seconds
    anomaly = math.fmod(anomaly, 2 * math.pi)
    eccentric = anomaly
    for _ in range(60):
        eccentric -= (eccentric - e * math.sin(eccentric) - anomaly) / (1 - e * math.cos(eccentric))
    x, y = a * (math.cos(eccentric) - e), a * math.sqrt(1 - e * e) * math.sin(eccentric)
    i, o, w = map(math.radians, (inclination, node, argument))
    first = (math.cos(w) * math.cos(o) - math.sin(w) * math.sin(o) * math.cos(i), math.cos(w) * math.sin(o) + math.sin(w) * math.cos(o) * math.cos(i), math.sin(w) * math.sin(i))
    second = (-math.sin(w) * math.cos(o) - math.cos(w) * math.sin(o) * math.cos(i), -math.sin(w) * math.sin(o) + math.cos(w) * math.cos(o) * math.cos(i), math.cos(w) * math.sin(i))
    return [x * p + y * q for p, q in zip(first, second)]


def horizons(command, center, julian_day):
    query = dict(format="text", COMMAND=f"'{command}'", CENTER=f"'{center}'", OBJ_DATA="'NO'", MAKE_EPHEM="'YES'", EPHEM_TYPE="'VECTORS'", TLIST=f"'{julian_day}'",
                 REF_PLANE="'ECLIPTIC'", OUT_UNITS="'KM-S'", VEC_TABLE="'1'")
    url = "https://ssd.jpl.nasa.gov/api/horizons.api?" + urllib.parse.urlencode(query)
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "ephemeris-check"}), timeout=60) as answer:
        text = answer.read().decode("utf-8", "replace")
    block = text.split("$$SOE", 1)
    if len(block) < 2:
        raise RuntimeError(text[-600:])
    found = re.search(r"X =\s*([-+0-9.E]+)\s*Y =\s*([-+0-9.E]+)\s*Z =\s*([-+0-9.E]+)", block[1])
    return [float(part) for part in found.groups()]


def angle(first, second):
    dot = sum(a * b for a, b in zip(first, second))
    cosine = dot / math.dist(first, [0, 0, 0]) / math.dist(second, [0, 0, 0])
    return math.degrees(math.acos(max(-1.0, min(1.0, cosine))))


def minus(first, second):
    return [a - b for a, b in zip(first, second)]


DATES = [("1066-10-14", 2110701.0), ("1600-01-01", 2305447.5), ("1900-01-01", 2415020.5), ("1969-07-20", 2440423.345), ("2000-01-01", 2451545.0), ("2026-12-20", 2461394.5), ("2100-01-01", 2488069.5)]

print("direction error seen from the Earth, degrees (the Sun or Moon is 0.5 degrees wide)")
print("date        Sun     Moon    Mars    Jupiter")
for label, day in DATES:
    try:
        earth = horizons("399", "500@10", day)
        rail_earth = rail_position("earth", day)
        sun = angle(minus([0, 0, 0], earth), minus([0, 0, 0], rail_earth))
        moon = angle(horizons("301", "500@399", day), rail_position("moon", day))
        mars = angle(minus(horizons("4", "500@10", day), earth), minus(rail_position("mars", day), rail_earth))
        jupiter = angle(minus(horizons("5", "500@10", day), earth), minus(rail_position("jupiter", day), rail_earth))
        print(f"{label}  {sun:6.2f}  {moon:6.2f}  {mars:6.2f}  {jupiter:6.2f}")
    except Exception as error:  # a date Horizons does not cover, or no network
        print(f"{label}  failed: {str(error)[:300]}")
