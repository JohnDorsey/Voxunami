#!/usr/bin/env python3
"""Writes the computed series of the planets and the Moon, tools/data/series/cosmos_*.json, from the published theories.

    python -I tools/make_series.py THEORIES            writes the files
    python -I tools/make_series.py THEORIES --check    says whether the files on disk are what the theories make

THEORIES holds `vsop87/VSOP87A.{mer,ven,ear,mar,jup,sat,ura,nep}` and `elp82b/ELP1..ELP36`, as ftp.imcce.fr/pub/ephem/planets/vsop87 and .../moon/elp82b publish them (the
Institut de mécanique céleste et de calcul des éphémérides, Paris; Bretagnon and Francou 1988, Chapront-Touzé and Chapront 1983). The theories are not in the repository: only
what this takes from them is, which `tools/make_cosmos_bodies.py` puts into the body files. Only numbers are read from them.

What is taken (the measurements: `docs/history/spikes/time_warp/ephemeris_probe.py`, against JPL Horizons every 997 days from 3000 BC to 3000 AD):

* **The planets** (VSOP87A: heliocentric x, y, z on the ecliptic of J2000): the terms of at least 1e-5 au somewhere in the five thousand years either side of J2000.
* **The Moon** (ELP2000-82B: longitude, latitude and distance from the Earth on the mean ecliptic of date): the terms of at least a second of arc somewhere in the fifty centuries
  either side of J2000, with the constants of the publisher's reader (`elp82b_2`) put into the numbers.
* **Corrections fitted to Horizons**, without which the Moon is 0.89 degrees out at 3000 BC: the mean longitude, perigee and node of the Moon (t^2 and t^3), and the longitudes of
  Jupiter and Saturn at the period of their resonance.

A term is `[power, amplitude, a0, a1, a2, a3, a4]` for amplitude * t^power * cos(a0 + a1 t + a2 t^2 + a3 t^3 + a4 t^4), trailing nothings left out. The amplitudes are voxels
(a voxel is a metre) or radians; t is thousands of Julian years from J2000 for the planets and Julian centuries for the Moon.
"""
import json
import math
import os
import re
import sys

J2000 = 2451545.0
AU_M = 149_597_870_700.0
ARCSEC = math.pi / 648_000.0
RAD = 648_000.0 / math.pi
# 1 January of 3000 BC and of 3000 AD, in Julian days: where the series are what is said of them.
FIRST, LAST = 625_673.5, 2_816_788.5
SMALLEST_PLANET_TERM_AU, SMALLEST_MOON_TERM_ARCSEC = 1.0e-5, 1.0
PLANETS = {"mercury": "mer", "venus": "ven", "earth": "ear", "mars": "mar", "jupiter": "jup", "saturn": "sat", "uranus": "ura", "neptune": "nep"}

# Arcseconds added to the Moon's mean longitude, perigee and node: (of t^2, of t^3), t in Julian centuries. Fitted.
MOON_CORRECTIONS = [(-0.921490711877, 0.00401173328495), (0.0109186969001, 0.00135760890893), (0.00107687969076, -0.00159992044403)]
# Arcseconds added to the longitudes of Jupiter and Saturn: for each of t^2, t^3 and t^4 (t in Julian centuries) the parts in 1, cos, sin, cos of twice and sin of twice the
# angle 5 Saturn - 2 Jupiter (of the mean longitudes). Fitted.
RESONANCE_CORRECTIONS = {
    "jupiter": [-0.0234127634095, 0.0149241729671, -0.0250049942859, 0.0122106014195, 0.00314276993007, -0.00191769467744, 0.0018774882935, -0.00209554236035,
                0.000565679515955, 0.000580857355114, -3.12366313997e-05, 5.54850949204e-05, -4.11714861519e-05, -1.68762843984e-08, 1.88325406344e-05],
    "saturn": [0.0584530279166, 0.0102665384574, 0.0248849184815, -0.0268601263763, -0.0247899124707, 0.00291355201562, -0.000925882219074, 0.0026364592288,
               -0.00119870833588, -0.00240713445995, 3.55959214054e-05, -6.08837783969e-05, 5.71089124622e-05, 1.19217648124e-06, -5.49067566195e-05],
}

# The frame of both theories is the ecliptic and equinox (of J2000): x, y, z are the level's x, -z, y (the ecliptic's north is the level's +y).
AXES = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]


def term(power, amplitude, argument):
    argument = list(argument)
    while len(argument) > 1 and argument[-1] == 0.0:
        argument.pop()
    return [power, amplitude] + argument


def seconds_of(julian_day):
    return (julian_day - J2000) * 86_400.0


def turn_of(name):
    """The fitted correction of a longitude as terms in t, thousands of Julian years."""
    values = RESONANCE_CORRECTIONS.get(name)
    if values is None:
        return []
    # 5 Saturn - 2 Jupiter: an angle and its rate a century, which is a tenth of the rate a millennium.
    angle = 5 * 0.87401675650 - 2 * 0.59954649739
    rate = (5 * 21.32990954380 - 2 * 52.96909650946) * 10.0
    terms = []
    for row, power in enumerate((2, 3, 4)):
        basis = [(0.0, 0.0)]
        for harmonic in (1, 2):
            # (A sine is a cosine a quarter turn behind.)
            basis += [(harmonic * angle, harmonic * rate), (harmonic * angle - math.pi / 2.0, harmonic * rate)]
        for (phase, turning), value in zip(basis, values[5 * row:5 * row + 5]):
            terms.append(term(power, value * ARCSEC * 10.0**power, [phase, turning]))
    return terms


def planet(theories, name):
    axes = [[], [], []]
    axis = power = None
    with open(os.path.join(theories, "vsop87", f"VSOP87A.{PLANETS[name]}"), encoding="ascii", errors="replace") as handle:
        for line in handle:
            header = re.match(r"\s*VSOP87 VERSION \S+\s+\S+\s+VARIABLE (\d) \(XYZ\)\s+\*T\*\*(\d)", line)
            if header:
                axis, power = int(header.group(1)) - 1, int(header.group(2))
                continue
            parts = line.split()
            if len(parts) < 3:
                continue
            amplitude, phase, frequency = float(parts[-3]), float(parts[-2]), float(parts[-1])
            if abs(amplitude) * 5.0**power >= SMALLEST_PLANET_TERM_AU:
                axes[axis].append(term(power, amplitude * AU_M, [phase, frequency]))
    rectangular = dict(zip("xyz", axes))
    turn = turn_of(name)
    if turn:
        rectangular["turn"] = turn
    return {
        "seconds_per_unit": 365_250.0 * 86_400.0,
        "valid": [seconds_of(FIRST), seconds_of(LAST)],
        "axes": AXES,
        "rectangular": rectangular,
    }


# ---- ELP2000-82B, as the publisher's reader has it. ----

def dms(degrees, minutes, seconds):
    return (degrees + minutes / 60.0 + seconds / 3600.0) * math.pi / 180.0


def moon(theories):
    w = [
        [dms(218, 18, 59.95571), 1732559343.73604 / RAD, -5.8883 / RAD, 0.6604e-2 / RAD, -0.3169e-4 / RAD],
        [dms(83, 21, 11.67475), 14643420.2632 / RAD, -38.2776 / RAD, -0.45047e-1 / RAD, 0.21301e-3 / RAD],
        [dms(125, 2, 40.39816), -6967919.3622 / RAD, 6.3622 / RAD, 0.7625e-2 / RAD, -0.3586e-4 / RAD],
    ]
    for row, (square, cube) in zip(w, MOON_CORRECTIONS):
        row[2] += square * ARCSEC
        row[3] += cube * ARCSEC
    earth = [dms(100, 27, 59.22059), 129597742.2758 / RAD, -0.0202 / RAD, 0.9e-5 / RAD, 0.15e-6 / RAD]
    perihelion = [dms(102, 56, 14.42753), 1161.2283 / RAD, 0.5327 / RAD, -0.138e-3 / RAD, 0.0]
    precession = 5029.0966 / RAD
    planetary = [
        [dms(252, 15, 3.25986), 538101628.68898 / RAD], [dms(181, 58, 47.28305), 210664136.43355 / RAD], [earth[0], earth[1]],
        [dms(355, 25, 59.78866), 68905077.59284 / RAD], [dms(34, 21, 5.34212), 10925660.42861 / RAD], [dms(50, 4, 38.89694), 4399609.65932 / RAD],
        [dms(314, 3, 18.01841), 1542481.19393 / RAD], [dms(304, 20, 55.19575), 786550.32074 / RAD],
    ]
    delaunay = [[w[0][i] - earth[i] for i in range(5)], [earth[i] - perihelion[i] for i in range(5)], [w[0][i] - w[1][i] for i in range(5)], [w[0][i] - w[2][i] for i in range(5)]]
    delaunay[0][0] += math.pi

    am, alpha = 0.074801329518, 0.002571881335
    dtasm = 2.0 * alpha / (3.0 * am)
    delnu, dele, delg = 0.55604 / RAD / w[0][1], 0.01789 / RAD, -0.08066 / RAD
    delnp, delep = -0.06424 / RAD / w[0][1], -0.12879 / RAD
    zeta = [w[0][0], w[0][1] + precession]
    coordinates = [[], [], []]
    # The amplitudes: arcseconds of longitude and latitude, kilometres of distance. A second of arc of distance is the same part of the Moon's distance.
    smallest = [SMALLEST_MOON_TERM_ARCSEC, SMALLEST_MOON_TERM_ARCSEC, SMALLEST_MOON_TERM_ARCSEC * ARCSEC * 384_747.98]
    scale = [ARCSEC, ARCSEC, 1000.0 * 384_747.9806448954 / 384_747.9806743165]
    for number in range(1, 37):
        coordinate = (number - 1) % 3
        with open(os.path.join(theories, "elp82b", f"ELP{number}"), encoding="ascii", errors="replace") as handle:
            lines = handle.read().splitlines()[1:]
        power = 1 if number in (7, 8, 9, 13, 14, 15, 19, 20, 21, 25, 26, 27) else 2 if number >= 34 else 0
        for line in lines:
            if not line.strip():
                continue
            if number <= 3:
                multipliers = [int(line[3 * i:3 * i + 3]) for i in range(4)]
                amplitude = float(line[14:27])
                b = [float(line[27 + 12 * i + 2:27 + 12 * i + 12]) for i in range(6)]
                if number == 3:
                    amplitude -= 2.0 * amplitude * delnu / 3.0
                amplitude += (b[0] + dtasm * b[4]) * (delnp - am * delnu) + b[1] * delg + b[2] * dele + b[3] * delep
                argument = [sum(multipliers[i] * delaunay[i][k] for i in range(4)) for k in range(5)]
                if number == 3:
                    argument[0] += math.pi / 2.0
            elif number <= 9 or number >= 22:
                integers = [int(line[3 * i:3 * i + 3]) for i in range(5)]
                phase, amplitude = float(line[16:25]), float(line[26:35])
                argument = [0.0] * 5
                for k in range(2):
                    argument[k] = (math.radians(phase) if k == 0 else 0.0) + integers[0] * zeta[k] + sum(integers[1 + i] * delaunay[i][k] for i in range(4))
            else:
                integers = [int(line[3 * i:3 * i + 3]) for i in range(11)]
                phase, amplitude = float(line[34:43]), float(line[44:53])
                argument = [0.0] * 5
                for k in range(2):
                    value = math.radians(phase) if k == 0 else 0.0
                    if number < 16:
                        value += integers[8] * delaunay[0][k] + integers[9] * delaunay[2][k] + integers[10] * delaunay[3][k]
                        value += sum(integers[i] * planetary[i][k] for i in range(8))
                    else:
                        value += sum(integers[7 + i] * delaunay[i][k] for i in range(4))
                        value += sum(integers[i] * planetary[i][k] for i in range(7))
                    argument[k] = value
            if abs(amplitude) * 50.0**power < smallest[coordinate]:
                continue
            # (The theory's sum is of sines: a sine is a cosine a quarter turn behind.)
            argument[0] -= math.pi / 2.0
            coordinates[coordinate].append(term(power, amplitude * scale[coordinate], argument))
    # Laskar's series for the tipping of the mean ecliptic of date: P and Q are t times these.
    tip_p = [0.10180391e-4, 0.47020439e-6, -0.5417367e-9, -0.2507948e-11, 0.463486e-14]
    tip_q = [-0.113469002e-3, 0.12372674e-6, 0.1265417e-8, -0.1371808e-11, -0.320334e-14]
    return {
        "seconds_per_unit": 36_525.0 * 86_400.0,
        "valid": [seconds_of(FIRST), seconds_of(LAST)],
        "axes": AXES,
        "spherical": {
            "mean_longitude": w[0],
            "tip_p": tip_p,
            "tip_q": tip_q,
            "longitude": coordinates[0],
            "latitude": coordinates[1],
            "distance": coordinates[2],
        },
    }


def main():
    arguments = [argument for argument in sys.argv[1:] if argument != "--check"]
    if len(arguments) != 1:
        sys.exit(__doc__)
    theories = arguments[0]
    folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "series")
    made = {f"cosmos_{name}.json": planet(theories, name) for name in PLANETS}
    made["cosmos_moon.json"] = moon(theories)
    made = {file: json.dumps(series, separators=(",", ":")) + "\n" for file, series in made.items()}
    if "--check" in sys.argv:
        wrong = []
        for file, text in made.items():
            path = os.path.join(folder, file)
            if not os.path.exists(path) or open(path, newline="").read().replace("\r\n", "\n") != text:
                wrong.append(file)
        if wrong:
            print("not what the theories make:", ", ".join(wrong))
            sys.exit(1)
        print("the files are what the theories make")
        return
    os.makedirs(folder, exist_ok=True)
    for file, text in made.items():
        with open(os.path.join(folder, file), "w", newline="\n") as handle:
            handle.write(text)
        print("wrote", file, len(text), "bytes")


if __name__ == "__main__":
    main()
