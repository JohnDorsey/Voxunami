"""A probe (2026-12-22) for historical dates (spec section 5): do VSOP87A and ELP2000-82B keep the promise of a tenth of a degree from 3000 BC to 3000 AD, and how few of their
terms do?

    python -I ephemeris_probe.py THEORIES CACHE

THEORIES holds `vsop87/VSOP87A.*`, `vsop87/vsop87.chk` and `elp82b/ELP1..ELP36`, from ftp.imcce.fr/pub/ephem/. CACHE is where the positions asked of JPL Horizons are kept, so that
they are asked once. Only numbers are parsed from what is read.
"""
import math
import pathlib
import re
import sys
import urllib.parse
import urllib.request

import numpy

J2000 = 2451545.0
AU = 149597870.7
ARCSEC = math.pi / 648000.0
PLANETS = ["mer", "ven", "ear", "mar", "jup", "sat", "ura", "nep"]
NAMES = {"mer": "MERCURY", "ven": "VENUS", "ear": "EARTH", "mar": "MARS", "jup": "JUPITER", "sat": "SATURN", "ura": "URANUS", "nep": "NEPTUNE"}
HORIZONS = {"mer": "199", "ven": "299", "ear": "399", "mar": "4", "jup": "5", "sat": "6", "ura": "7", "nep": "8"}
# The terms that ship: what is at least this much somewhere in the range.
SMALLEST_PLANET_TERM, SMALLEST_MOON_TERM = 1e-5, 1.0
# 1 January of 3000 BC and of 3000 AD.
FIRST, LAST = 625673.5, 2816788.5


# ---- VSOP87A: heliocentric x, y, z in the ecliptic of J2000, au. ----

def load_vsop(path):
    """For each axis, rows of (power of t, amplitude, phase, frequency)."""
    axes = [[], [], []]
    axis = power = None
    for line in open(path, encoding="ascii", errors="replace"):
        header = re.match(r"\s*VSOP87 VERSION \S+\s+\S+\s+VARIABLE (\d) \(XYZ\)\s+\*T\*\*(\d)", line)
        if header:
            axis, power = int(header.group(1)) - 1, int(header.group(2))
            continue
        parts = line.split()
        if len(parts) >= 3:
            axes[axis].append((power, float(parts[-3]), float(parts[-2]), float(parts[-1])))
    return [numpy.array(rows) for rows in axes]


def vsop(series, julian_days):
    t = (numpy.asarray(julian_days) - J2000) / 365250.0
    out = numpy.zeros((len(t), 3))
    for axis, rows in enumerate(series):
        for power in range(6):
            chosen = rows[rows[:, 0] == power]
            if len(chosen):
                angles = chosen[:, 2][None, :] + numpy.outer(t, chosen[:, 3])
                out[:, axis] += t**power * (numpy.cos(angles) @ chosen[:, 1])
    return out


def check_vsop(theories, series):
    """The largest difference from the publisher's check values, au."""
    lines = open(theories / "vsop87" / "vsop87.chk", encoding="ascii", errors="replace").read().splitlines()
    worst, seen = 0.0, 0
    for index, line in enumerate(lines):
        found = re.search(r"VSOP87A\s+(\S+)\s+JD([0-9.]+)", line)
        if not found:
            continue
        for body, name in NAMES.items():
            if found.group(1) == name:
                values = [float(part) for part in re.findall(r"(-?\d*\.\d+)\s+au(?!/)", lines[index + 1])]
                computed = vsop(series[body], [float(found.group(2))])[0]
                worst = max(worst, max(abs(a - b) for a, b in zip(values, computed)))
                seen += 1
    return worst, seen


# ---- ELP2000-82B: the Moon from the Earth, km, in the ecliptic of J2000 (the publisher's elp82b_2, line for line). ----

def dms(degrees, minutes, seconds):
    return (degrees + minutes / 60.0 + seconds / 3600.0) * math.pi / 180.0


RAD = 648000.0 / math.pi
W = [
    [dms(218, 18, 59.95571), 1732559343.73604 / RAD, -5.8883 / RAD, 0.6604e-2 / RAD, -0.3169e-4 / RAD],
    [dms(83, 21, 11.67475), 14643420.2632 / RAD, -38.2776 / RAD, -0.45047e-1 / RAD, 0.21301e-3 / RAD],
    [dms(125, 2, 40.39816), -6967919.3622 / RAD, 6.3622 / RAD, 0.7625e-2 / RAD, -0.3586e-4 / RAD],
]
EARTH = [dms(100, 27, 59.22059), 129597742.2758 / RAD, -0.0202 / RAD, 0.9e-5 / RAD, 0.15e-6 / RAD]
PERIHELION = [dms(102, 56, 14.42753), 1161.2283 / RAD, 0.5327 / RAD, -0.138e-3 / RAD, 0.0]
PRECESSION = 5029.0966 / RAD
PLANETARY = [
    [dms(252, 15, 3.25986), 538101628.68898 / RAD], [dms(181, 58, 47.28305), 210664136.43355 / RAD], [EARTH[0], EARTH[1]],
    [dms(355, 25, 59.78866), 68905077.59284 / RAD], [dms(34, 21, 5.34212), 10925660.42861 / RAD], [dms(50, 4, 38.89694), 4399609.65932 / RAD],
    [dms(314, 3, 18.01841), 1542481.19393 / RAD], [dms(304, 20, 55.19575), 786550.32074 / RAD],
]
DELAUNAY = [[W[0][i] - EARTH[i] for i in range(5)], [EARTH[i] - PERIHELION[i] for i in range(5)], [W[0][i] - W[1][i] for i in range(5)], [W[0][i] - W[2][i] for i in range(5)]]
DELAUNAY[0][0] += math.pi


def load_elp(folder):
    """For each coordinate (longitude, latitude, distance), rows of (power of t, amplitude, then the argument's polynomial of five coefficients)."""
    am, alpha = 0.074801329518, 0.002571881335
    dtasm = 2.0 * alpha / (3.0 * am)
    delnu, dele, delg = 0.55604 / RAD / W[0][1], 0.01789 / RAD, -0.08066 / RAD
    delnp, delep = -0.06424 / RAD / W[0][1], -0.12879 / RAD
    rows = [[], [], []]
    zeta = [W[0][0], W[0][1] + PRECESSION]
    for number in range(1, 37):
        coordinate = (number - 1) % 3
        lines = open(folder / f"ELP{number}", encoding="ascii", errors="replace").read().splitlines()[1:]
        power = 1 if number in (7, 8, 9, 13, 14, 15, 19, 20, 21, 25, 26, 27) else 2 if number >= 34 else 0
        for line in lines:
            if not line.strip():
                continue
            if number <= 3:
                multipliers = [int(line[3 * i:3 * i + 3]) for i in range(4)]
                first = float(line[14:27])
                rest = [float(line[27 + 12 * i + 2:27 + 12 * i + 12]) for i in range(6)]
                coefficients = [first] + rest
                amplitude = coefficients[0]
                if number == 3:
                    amplitude -= 2.0 * amplitude * delnu / 3.0
                by_a_series = coefficients[1] + dtasm * coefficients[5]
                amplitude += by_a_series * (delnp - am * delnu) + coefficients[2] * delg + coefficients[3] * dele + coefficients[4] * delep
                argument = [sum(multipliers[i] * DELAUNAY[i][k] for i in range(4)) for k in range(5)]
                if number == 3:
                    argument[0] += math.pi / 2.0
            elif number <= 9 or number >= 22:
                integers = [int(line[3 * i:3 * i + 3]) for i in range(5)]
                phase, amplitude = float(line[16:25]), float(line[26:35])
                argument = [0.0] * 5
                for k in range(2):
                    argument[k] = (math.radians(phase) if k == 0 else 0.0) + integers[0] * zeta[k] + sum(integers[1 + i] * DELAUNAY[i][k] for i in range(4))
            else:
                integers = [int(line[3 * i:3 * i + 3]) for i in range(11)]
                phase, amplitude = float(line[34:43]), float(line[44:53])
                argument = [0.0] * 5
                for k in range(2):
                    value = math.radians(phase) if k == 0 else 0.0
                    if number < 16:
                        value += integers[8] * DELAUNAY[0][k] + integers[9] * DELAUNAY[2][k] + integers[10] * DELAUNAY[3][k]
                        value += sum(integers[i] * PLANETARY[i][k] for i in range(8))
                    else:
                        value += sum(integers[7 + i] * DELAUNAY[i][k] for i in range(4))
                        value += sum(integers[i] * PLANETARY[i][k] for i in range(7))
                    argument[k] = value
            rows[coordinate].append([power, amplitude] + argument)
    return [numpy.array(coordinate) for coordinate in rows]


def elp(rows, julian_days):
    t = (numpy.asarray(julian_days) - J2000) / 36525.0
    powers = numpy.array([t**k for k in range(5)])
    sums = numpy.zeros((3, len(t)))
    for coordinate in range(3):
        table = rows[coordinate]
        for begin in range(0, len(table), 4000):
            chunk = table[begin:begin + 4000]
            angles = chunk[:, 2:] @ powers
            amplitudes = chunk[:, 1][:, None] * powers[chunk[:, 0].astype(int)]
            sums[coordinate] += (amplitudes * numpy.sin(angles)).sum(axis=0)
    longitude = sums[0] / RAD + sum(W[0][k] * powers[k] for k in range(5))
    latitude = sums[1] / RAD
    distance = sums[2] * 384747.9806448954 / 384747.9806743165
    x1 = distance * numpy.cos(latitude)
    x2 = x1 * numpy.sin(longitude)
    x1 = x1 * numpy.cos(longitude)
    x3 = distance * numpy.sin(latitude)
    p = [0.10180391e-4, 0.47020439e-6, -0.5417367e-9, -0.2507948e-11, 0.463486e-14]
    q = [-0.113469002e-3, 0.12372674e-6, 0.1265417e-8, -0.1371808e-11, -0.320334e-14]
    pw = sum(p[k] * powers[k] for k in range(5)) * t
    qw = sum(q[k] * powers[k] for k in range(5)) * t
    ra = 2.0 * numpy.sqrt(1.0 - pw * pw - qw * qw)
    pwqw = 2.0 * pw * qw
    pw2, qw2 = 1.0 - 2 * pw * pw, 1.0 - 2 * qw * qw
    pw, qw = pw * ra, qw * ra
    return numpy.stack([pw2 * x1 + pwqw * x2 + pw * x3, pwqw * x1 + qw2 * x2 - qw * x3, -pw * x1 + qw * x2 + (pw2 + qw2 - 1.0) * x3], axis=1)


# ---- JPL Horizons ----

def horizons(cache, body, centre, step_days):
    """Julian days (TDB) and positions in km from FIRST to LAST every `step_days`."""
    path = cache / f"{body}_from_{centre.replace('@', '_at_')}_{step_days}.npy"
    if not path.exists():
        query = dict(format="text", COMMAND=f"'{body}'", CENTER=f"'{centre}'", OBJ_DATA="'NO'", MAKE_EPHEM="'YES'", EPHEM_TYPE="'VECTORS'", START_TIME=f"'JD{FIRST}'",
                     STOP_TIME=f"'JD{LAST}'", STEP_SIZE=f"'{step_days}d'", REF_PLANE="'ECLIPTIC'", OUT_UNITS="'KM-S'", VEC_TABLE="'1'")
        url = "https://ssd.jpl.nasa.gov/api/horizons.api?" + urllib.parse.urlencode(query)
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "ephemeris-check"}), timeout=300) as answer:
            text = answer.read().decode("utf-8", "replace")
        if "$$SOE" not in text:
            raise RuntimeError(text[-800:])
        block = text.split("$$SOE", 1)[1].split("$$EOE", 1)[0]
        # (A day number of fewer than seven digits, which is before 1975 BC, has spaces before it.)
        days = [float(value) for value in re.findall(r"^\s*([0-9]+\.[0-9]+)\s*=", block, re.M)]
        places = re.findall(r"X =\s*([-+0-9.E]+)\s*Y =\s*([-+0-9.E]+)\s*Z =\s*([-+0-9.E]+)", block)
        if len(days) != len(places) or abs(days[0] - FIRST) > 1.0:
            raise RuntimeError(f"{len(days)} days for {len(places)} places, from {days[0]}")
        numpy.save(path, numpy.array([[day] + [float(part) for part in place] for day, place in zip(days, places)]))
    table = numpy.load(path)
    return table[:, 0], table[:, 1:]


def angles(first, second):
    """Degrees between the directions of two lists of places."""
    cross = numpy.linalg.norm(numpy.cross(first, second), axis=1)
    dot = (first * second).sum(axis=1)
    return numpy.degrees(numpy.arctan2(cross, dot))


def by_millennium(days, errors):
    years = 2000.0 + (days - J2000) / 365.25
    return "  ".join(f"{errors[(years >= start) & (years < start + 1000)].max():7.4f}" for start in range(-3000, 3000, 1000))


# ---- Corrections fitted to Horizons, and how few terms do. ----

# (argument of the Moon's theory, power of t): the mean longitude, the perigee and the node, t squared and cubed. t in Julian centuries.
MOON_ARGUMENTS = [(0, 2), (0, 3), (1, 2), (1, 3), (2, 2), (2, 3)]
BASE_W = [list(row) for row in W]
BASE_DELAUNAY = [list(row) for row in DELAUNAY]


def moon_with(theories, corrections):
    """The Moon's series with `corrections` (arcseconds) added to its arguments."""
    for row, base in zip(W, BASE_W):
        row[:] = base
    for (argument, power), value in zip(MOON_ARGUMENTS, corrections):
        W[argument][power] += value * ARCSEC
    for row, base in zip(DELAUNAY, BASE_DELAUNAY):
        row[:] = base
    for power in range(5):
        longitude, perigee, node = (W[i][power] - BASE_W[i][power] for i in range(3))
        DELAUNAY[0][power] += longitude
        DELAUNAY[2][power] += longitude - perigee
        DELAUNAY[3][power] += longitude - node
    return load_elp(theories / "elp82b")


def longitude_and_latitude(places):
    return numpy.arctan2(places[:, 1], places[:, 0]), numpy.arcsin(places[:, 2] / numpy.linalg.norm(places, axis=1))


def fit_moon(theories, days, true):
    """Gauss-Newton for the corrections of the Moon's arguments."""
    wanted_longitude, wanted_latitude = longitude_and_latitude(true)

    def left(corrections):
        longitude, latitude = longitude_and_latitude(elp(moon_with(theories, corrections), days))
        difference = (wanted_longitude - longitude + math.pi) % (2 * math.pi) - math.pi
        return numpy.concatenate([difference * numpy.cos(wanted_latitude), wanted_latitude - latitude])

    corrections, steps = numpy.zeros(6), [0.2, 0.002, 2.0, 0.02, 1.0, 0.01]
    for _ in range(3):
        now = left(corrections)
        slopes = numpy.stack([(left(corrections + numpy.eye(6)[i] * steps[i]) - now) / steps[i] for i in range(6)], axis=1)
        corrections = corrections + numpy.linalg.lstsq(slopes, -now, rcond=None)[0]
    return corrections


def resonance_basis(days):
    """What Jupiter's and Saturn's longitudes are corrected with: t^2, t^3 and t^4 (Julian centuries), each by 1 and by the sine and cosine of once and twice 5 Saturn - 2 Jupiter
    (mean longitudes; some 900 years a turn), which is where their error is."""
    t = (days - J2000) / 36525.0
    angle = 5 * (0.87401675650 + 21.32990954380 * t) - 2 * (0.59954649739 + 52.96909650946 * t)
    basis = []
    for power in (2, 3, 4):
        basis.append(t**power)
        for harmonic in (1, 2):
            basis += [t**power * numpy.cos(harmonic * angle), t**power * numpy.sin(harmonic * angle)]
    return numpy.stack(basis, axis=1)


def turned(places, days, correction):
    """Heliocentric places turned about the pole of the ecliptic by `resonance_basis` times `correction` (arcseconds)."""
    angle = (resonance_basis(days) @ correction) * ARCSEC
    cosine, sine = numpy.cos(angle), numpy.sin(angle)
    return numpy.stack([cosine * places[:, 0] - sine * places[:, 1], sine * places[:, 0] + cosine * places[:, 1], places[:, 2]], axis=1)


def fit_longitude(places, days, true):
    difference = (longitude_and_latitude(true)[0] - longitude_and_latitude(places)[0] + math.pi) % (2 * math.pi) - math.pi
    basis = resonance_basis(days)
    scale = numpy.abs(basis).max(axis=0)
    return numpy.linalg.lstsq(basis / scale, difference / ARCSEC, rcond=None)[0] / scale


def trimmed_vsop(series, smallest):
    """Without the terms that are under `smallest` au everywhere in the five thousand years either side of J2000."""
    return [rows[numpy.abs(rows[:, 1]) * 5.0 ** rows[:, 0] >= smallest] for rows in series]


def trimmed_elp(rows, smallest):
    """Without the terms that are under `smallest` arcseconds (and, of the distance, the same part of the Moon's distance) everywhere in fifty centuries either side of J2000."""
    limits = [smallest, smallest, smallest * ARCSEC * 384747.98]
    return [table[numpy.abs(table[:, 1]) * 50.0 ** table[:, 0] >= limit] for table, limit in zip(rows, limits)]


def shorten(theories, series, moon_rows, days, earth_true, trues, moon_days, moon_true):
    print("\ncorrections fitted to Horizons (arcseconds; t^2, t^3 in Julian centuries)")
    moon_corrections = fit_moon(theories, moon_days, moon_true)
    print("moon (longitude, perigee, node): " + ", ".join(f"{value:.12g}" for value in moon_corrections))
    moon_rows = moon_with(theories, moon_corrections)
    corrections = {}
    for body in ["jup", "sat"]:
        corrections[body] = fit_longitude(vsop(series[body], days) * AU, days, trues[body])
        print(f"{body} (longitude): " + ", ".join(f"{value:.12g}" for value in corrections[body]))

    def place(body, table):
        out = vsop(table, days) * AU
        return turned(out, days, corrections[body]) if body in corrections else out

    earth = place("ear", series["ear"])
    print("\nworst direction error from the Earth, degrees, and the terms kept: the whole series with the corrections, then shorter ones")
    for smallest in [0.0, 3e-6, 1e-5, 3e-5]:
        kept = {body: trimmed_vsop(series[body], smallest) for body in PLANETS}
        short_earth = place("ear", kept["ear"])
        line = [f"over {smallest:g} au:", f"sun {angles(-short_earth, -earth_true).max():.4f}/{sum(map(len, kept['ear']))}"]
        for body in PLANETS:
            if body != "ear":
                worst = angles(place(body, kept[body]) - short_earth, trues[body] - earth_true).max()
                line.append(f"{body} {worst:.4f}/{sum(map(len, kept[body]))}")
        print("  ".join(line))
    for smallest in [0.0, 1.0, 3.0, 10.0]:
        kept = trimmed_elp(moon_rows, smallest)
        print(f"over {smallest:g} arcsec: moon {angles(elp(kept, moon_days), moon_true).max():.4f}/{sum(map(len, kept))}")

    print(f"\nwhat ships (over {SMALLEST_PLANET_TERM:g} au and {SMALLEST_MOON_TERM:g} arcsec): worst by millennium from 3000 BC, degrees")
    kept = {body: trimmed_vsop(series[body], SMALLEST_PLANET_TERM) for body in PLANETS}
    short_earth = place("ear", kept["ear"])
    print(f"sun   {by_millennium(days, angles(-short_earth, -earth_true))}")
    for body in PLANETS:
        if body != "ear":
            print(f"{body}   {by_millennium(days, angles(place(body, kept[body]) - short_earth, trues[body] - earth_true))}")
    print(f"moon  {by_millennium(moon_days, angles(elp(trimmed_elp(moon_rows, SMALLEST_MOON_TERM), moon_days), moon_true))}")


def main():
    theories, cache = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    cache.mkdir(parents=True, exist_ok=True)
    series = {body: load_vsop(theories / "vsop87" / f"VSOP87A.{body}") for body in PLANETS}
    worst, seen = check_vsop(theories, series)
    print(f"VSOP87A against the publisher's {seen} check values: worst {worst:.1e} au")
    moon_rows = load_elp(theories / "elp82b")
    print("terms: " + ", ".join(f"{body} {sum(len(rows) for rows in series[body])}" for body in PLANETS) + f", moon {sum(len(rows) for rows in moon_rows)}")

    print("\nthe whole series: worst direction error seen from the Earth, degrees")
    print("body      3000BC  2000BC  1000BC      AD1    1000    2000   (millennium from)")
    days, earth_true = horizons(cache, "399", "500@10", 997)
    earth = vsop(series["ear"], days) * AU
    print(f"sun      {by_millennium(days, angles(-earth, -earth_true))}")
    trues = {}
    for body in PLANETS:
        if body == "ear":
            continue
        _, true = horizons(cache, HORIZONS[body], "500@10", 997)
        trues[body] = true
        place = vsop(series[body], days) * AU
        print(f"{body}      {by_millennium(days, angles(place - earth, true - earth_true))}")
    moon_days, moon_true = horizons(cache, "301", "500@399", 997)
    print(f"moon     {by_millennium(moon_days, angles(elp(moon_rows, moon_days), moon_true))}")
    shorten(theories, series, moon_rows, days, earth_true, trues, moon_days, moon_true)


if __name__ == "__main__":
    main()
