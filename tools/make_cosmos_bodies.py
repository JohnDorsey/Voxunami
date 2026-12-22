#!/usr/bin/env python3
"""Writes the body files of the level `voxunami_cave:cosmos` (the real solar system) into games/voxunami_cave/data/bodies/ from the table below.

    python tools/make_cosmos_bodies.py            writes the files
    python tools/make_cosmos_bodies.py --check    says whether the files on disk are what the table makes (the test suite runs this)

The table is the source, with the computed series of the planets and the Moon (tools/data/series/, made by tools/make_series.py from the published theories); the files are made from them and not edited. Every number has its source in docs/specs/cosmos-spec.md ("The data"). How the numbers become a body file:

* **Mass** is GM over the game's G (6.674e-11, `Cave::gravity().pull_strength`), so the pull the game works out is the real GM to the last digit, and a ship's orbit is the real one.
* **Terrain**: a ball of the mean radius moved to the middle of the real range of heights, with hills whose height makes the noise reach that range. The noise of `planet_v2` over a sphere
  reaches 1.47 to 1.53 times its `hill_height` either way, a range of 3.0 times (measured over 600,000 directions for each size of body, `docs/history/spikes/cosmos/relief_probe.rs`), so the hill
  height is a third of the range. The largest hills are 2^k voxels with k the greatest that is not over the radius, and the smallest 2^11 (two kilometres), so that the ground is smooth where
  a ship lands. Each body has a seed of its own so that the Earth is the same in every world; what the ground is made of is the world's (the materials are drawn from its secret).
* **Spin**: the axis is the pole of the IAU's report as a direction in the level (the ecliptic's north is +y, the vernal equinox +x, and the ecliptic's +y is the level's -z, so that the
  hand is the same), and the period is 360 degrees over the rotation rate, negative for a body that turns backward. The angle at time 0 is 0: the maps of the bodies are not real, so the
  prime meridian has nothing to be where it is.
* **The Earth's turn** is real, for the sake of dates: its axis goes backward round the ecliptic's pole in 25,772 years (the precession of the equinoxes), its period is counted from the
  equinox (the sidereal day of 86,164.0905 s), and at time 0 the body's +x, its meridian of longitude 0, is where Greenwich was: at the sidereal time of 2000-01-01 12:00 TT.
* **Orbit**: the elements of the JPL table (J2000, the mean ecliptic and equinox of J2000) as the game says them: a `normal`, a `radius` (semi-major axis), a `ratio` (1 - e), a `periapsis`
  measured from where the game's circle starts (the +x axis taken into the plane), and a `phase` (the mean anomaly at time 0, which is J2000: tick 0 of a world is 2000-01-01 12:00 TT).
* **Series** (a planet and the Moon): where the body is, from the published theories (`rail.series`). The orbit above is then only how large the path is and how long it takes (the sphere
  of influence, the search for meetings, the line on the map); the body is placed by the series.
"""
import json
import math
import os
import sys

G_GAME = 6.674e-11  # Cave::gravity().pull_strength, in voxels cubed per kilogram per second squared (a voxel is a metre)
OBLIQUITY_J2000 = 23.439291111  # degrees: the tilt of the equator to the ecliptic at J2000
DAYS_IN_A_JULIAN_YEAR = 365.25
# The Earth's turn (IAU): the degrees a day of Greenwich mean sidereal time, what it was at 2000-01-01 12:00 TT (280.46061837 at that hour of UT, less the 63.83 seconds by which TT was
# ahead of UT), and the general precession in longitude in seconds of arc a Julian year.
SIDEREAL_DEGREES_A_DAY = 360.98564736629
SIDEREAL_DEGREES_AT_TIME_ZERO = 280.46061837 - 63.83 / 86_400.0 * SIDEREAL_DEGREES_A_DAY
PRECESSION_ARC_SECONDS_A_YEAR = 50.28796195

# The Earth's seed is the one of 100 to 400 whose ground at the pole where players arrive (the planet's +y axis) is within 50 m of the planet's radius and flat to 50 m for ten kilometres round it,
# so that a rocket stands on level ground at the height the rest of the Earth is centred on; the other bodies' seeds are 100 + their number.
# air: how high above the mean radius (for the giants, the 1 bar level) a ship is in the air and goes on no rail, in km; none where there is no air to speak of. The figures are round ones of
# where a spacecraft is said to enter: 100 km (the Karman line) for the Earth, 125 for Mars, 250 for Venus, 1,000 for the giants.
# color: what it looks like from too far off for its ground to be drawn (sRGB, mine: round figures of what the body looks like to an eye); the Sun shines by itself.
# name: radius (km, the IAU's mean radius), gm (km^3/s^2, DE440 as NAIF's gm_de440.tpc gives it, the planet alone), relief (km), pole (right ascension and declination of the north pole at J2000, degrees;
# the IAU 2015 report's values evaluated at J2000, so for Mars and Neptune not the constant terms), rate (degrees a day, negative for a body that turns backward), seed
# orbit: (around, semi-major axis km, e, inclination, longitude of the ascending node, longitude of perihelion, mean longitude: degrees; JPL's table of mean elements for 1800 to 2050, Table 1)
AU_KM = 149_597_870.7

BODIES = {
    # relief: the lowest and highest ground in km about the mean radius. None for the Sun: a smooth ball (it has no ground, and NSSDC puts its photosphere 500 km thick).
    "sun": dict(color=[255, 244, 214], radius=695_700.0, gm=132_712_440_041.27942, relief=(0.0, 0.0), pole=(286.13, 63.87), rate=14.1844, seed=100),
    "mercury": dict(color=[150, 140, 130], radius=2_439.4, gm=22_031.8685514, relief=(-5.38, 4.48), pole=(281.0103, 61.4155), rate=6.1385108, seed=101,
                    orbit=("sun", 0.38709927 * AU_KM, 0.20563593, 7.00497902, 48.33076593, 77.45779628, 252.25032350)),
    "venus": dict(color=[232, 214, 170], radius=6_051.8, gm=324_858.592, relief=(-2.9, 11.0), pole=(272.76, 67.16), rate=-1.4813688, seed=102, air=250.0,
                  orbit=("sun", 0.72333566 * AU_KM, 0.00677672, 3.39467605, 76.67984255, 131.60246718, 181.97909950)),
    "earth": dict(color=[85, 145, 135], radius=6_371.0, gm=398_600.43550702266, relief=(-10.935, 8.849), pole=(0.0, 90.0), rate=360.9856235, seed=144, air=100.0,
                  orbit=("sun", 1.00000261 * AU_KM, 0.01671123, -0.00001531, 0.0, 102.93768193, 100.46457166)),
    "moon": dict(color=[175, 175, 170], radius=1_737.4, gm=4_902.80011845755, relief=(-9.129, 10.792), pole=(269.9949, 66.5392), rate=13.17635815, seed=104,
                 orbit=("earth", 384_400.0, 0.0549, 5.145, 125.0445, None, None)),
    "mars": dict(color=[205, 110, 70], radius=3_389.5, gm=42_828.37362069909, relief=(-8.2, 21.3), pole=(317.6808544, 52.8864393), rate=350.891982443297, seed=105, air=125.0,
                 orbit=("sun", 1.52371034 * AU_KM, 0.09339410, 1.84969142, 49.55953891, -23.94362959, -4.55343205)),
    # The four giants have no ground: their relief is the IAU's table 4 of the 2015 report (the 1 bar level, its basis not stated there), the only published figures.
    "jupiter": dict(color=[212, 180, 145], radius=69_911.0, gm=126_686_531.9003704, relief=(-102.0, 31.0), pole=(268.057204, 64.49581), rate=870.536, seed=106, air=1_000.0,
                    orbit=("sun", 5.20288700 * AU_KM, 0.04838624, 1.30439695, 100.47390909, 14.72847983, 34.39644051)),
    "saturn": dict(color=[222, 198, 145], radius=58_232.0, gm=37_931_206.23436167, relief=(-205.0, 8.0), pole=(40.589, 83.537), rate=810.7939024, seed=107, air=1_000.0,
                   orbit=("sun", 9.53667594 * AU_KM, 0.05386179, 2.48599187, 113.66242448, 92.59887831, 49.95424423)),
    "uranus": dict(color=[165, 215, 225], radius=25_362.0, gm=5_793_951.256527211, relief=(0.0, 28.0), pole=(257.311, -15.175), rate=-501.1600928, seed=108, air=1_000.0,
                   orbit=("sun", 19.18916464 * AU_KM, 0.04725744, 0.77263783, 74.01692503, 170.95427630, 313.23810451)),
    "neptune": dict(color=[95, 135, 220], radius=24_622.0, gm=6_835_103.145462294, relief=(0.0, 14.0), pole=(299.333739, 42.950359), rate=541.1397757, seed=109, air=1_000.0,
                    orbit=("sun", 30.06992276 * AU_KM, 0.00859048, 1.77004347, 131.78422574, 44.96476227, -55.12002969)),
}

# The Moon's elements are about the Earth and the ecliptic (Meeus, mean elements at J2000): the argument of latitude F = 93.2721 and the mean anomaly M' = 134.9634 give the argument of the
# nearest point, 93.2721 - 134.9634 = -41.6913 degrees.
MOON_ARGUMENT_OF_THE_NEAREST_POINT = 93.2721 - 134.9634
MOON_MEAN_ANOMALY = 134.9634
# (The Moon's month is not given: it is worked out from the Earth's mass, as the planets' years are from the Sun's, so that a ship on the Moon's orbit keeps pace with the Moon and the game does not
# warn at every load that a period is not the one the mass gives. That month is 27.45 days, 0.47 percent longer than the real 27.32, which the Sun's pull shortens and a rail does not model.)


def rotate_to_level(ecliptic):
    """The ecliptic's (X, Y, Z) in the level's axes: +x the vernal equinox, +y the ecliptic's north, +z the ecliptic's -Y (so that the hand is the same)."""
    x, y, z = ecliptic
    return (x, z, -y)


def pole_in_the_level(alpha0, delta0):
    a, d = math.radians(alpha0), math.radians(delta0)
    equatorial = (math.cos(d) * math.cos(a), math.cos(d) * math.sin(a), math.sin(d))
    e = math.radians(OBLIQUITY_J2000)
    ecliptic = (
        equatorial[0],
        equatorial[1] * math.cos(e) + equatorial[2] * math.sin(e),
        -equatorial[1] * math.sin(e) + equatorial[2] * math.cos(e),
    )
    return rotate_to_level(ecliptic)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def normalise(v):
    n = math.sqrt(dot(v, v))
    return tuple(c / n for c in v)


def orbit_plane(inclination, node, argument):
    """The normal of the plane and the direction of the nearest point, both as unit vectors in the level's axes, from the elements about the ecliptic."""
    i, o, w = (math.radians(inclination), math.radians(node), math.radians(argument))
    normal = (math.sin(i) * math.sin(o), -math.sin(i) * math.cos(o), math.cos(i))
    nearest = (
        math.cos(w) * math.cos(o) - math.sin(w) * math.sin(o) * math.cos(i),
        math.cos(w) * math.sin(o) + math.sin(w) * math.cos(o) * math.cos(i),
        math.sin(w) * math.sin(i),
    )
    return rotate_to_level(normal), rotate_to_level(nearest)


def game_periapsis(normal, nearest):
    """The angle, counter-clockwise looking down `normal`, from where the game's circle starts (the +x axis taken into the plane) to the nearest point."""
    x = (1.0, 0.0, 0.0)
    start = normalise(tuple(c - dot(x, normal) * n for c, n in zip(x, normal)))
    second = cross(normal, start)
    return math.degrees(math.atan2(dot(nearest, second), dot(nearest, start)))


def wrap(degrees):
    return (degrees + 180.0) % 360.0 - 180.0


def body_file(name):
    b = BODIES[name]
    radius_m = b["radius"] * 1000.0
    low, high = (h * 1000.0 for h in b["relief"])
    # The ground of the generator is its radius plus noise that reaches 1.47 to 1.53 hill heights either way: the middle of the real heights is the radius, and the range is 3 hill heights.
    centre = (low + high) / 2.0
    hill_height = (high - low) / 3.0
    parameters_radius = radius_m + centre
    wavelength = int(math.floor(math.log2(parameters_radius)))
    # (No relief: a smooth ball, with no hills at all.)
    octaves = wavelength - 10 if hill_height > 0 else 0
    extent = int(math.ceil((parameters_radius + 1.6 * hill_height) / 32.0)) + 2
    mass = b["gm"] * 1.0e9 / G_GAME
    axis = pole_in_the_level(*b["pole"])
    period = 360.0 / b["rate"] * 86_400.0
    spin = {"axis": [round(c, 12) for c in axis], "period": round(period, 6)}
    if name == "earth":
        spin["period"] = round(360.0 / SIDEREAL_DEGREES_A_DAY * 86_400.0, 6)
        spin["angle"] = round(SIDEREAL_DEGREES_AT_TIME_ZERO, 6)
        round_the_ecliptic = 360.0 * 3600.0 / PRECESSION_ARC_SECONDS_A_YEAR * DAYS_IN_A_JULIAN_YEAR * 86_400.0
        spin["precession"] = {"axis": [0.0, 1.0, 0.0], "period": -round(round_the_ecliptic, 1)}
    rail = {"spin": spin}
    if "orbit" in b:
        around, a, e, inclination, node, varpi, mean_longitude = b["orbit"]
        if name == "moon":
            argument, mean_anomaly = MOON_ARGUMENT_OF_THE_NEAREST_POINT, MOON_MEAN_ANOMALY
        else:
            argument = varpi - node
            mean_anomaly = mean_longitude - varpi
        normal, nearest = orbit_plane(inclination, node, argument)
        orbit = {
            "around": f"voxunami_cave:cosmos_{around}",
            "normal": [round(c, 12) for c in normal],
            "radius": round(a * 1000.0, 3),
            "ratio": round(1.0 - e, 12),
            "periapsis": round(wrap(game_periapsis(normal, nearest)), 9),
            "phase": round(wrap(mean_anomaly), 9),
        }
        rail["orbit"] = orbit
    series = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "series", f"cosmos_{name}.json")
    if os.path.exists(series):
        rail["series"] = SERIES_PLACE
    body = {
        "level": "voxunami_cave:cosmos",
        "terrain": {
            "family": "voxunami_cave:planet_v2",
            "parameters": {
                "seed": b["seed"],
                "radius": round(parameters_radius, 3),
                "hill_height": round(hill_height, 3),
                "largest_hill_wavelength_log2": wavelength,
                "hill_octave_count": octaves,
                "cave_wavelength_log2": 5,
                "cave_half_thickness": 0,
            },
        },
        "extent_bricks": extent,
        "mass": float(f"{mass:.12e}"),
        "rail": rail,
        "far_look": {"color": b["color"], **({"shines": True} if name == "sun" else {})},
    }
    if "air" in b:
        body["atmosphere_radius"] = round(radius_m + b["air"] * 1000.0, 3)
    if "orbit" not in b:
        body["position"] = [0, 0, 0]
    text = json.dumps(body, indent=2) + "\n"
    if "series" in rail:
        with open(series, encoding="ascii") as handle:
            text = text.replace(json.dumps(SERIES_PLACE), laid_out(json.load(handle), "    "))
    return text


SERIES_PLACE = "the series"


def laid_out(value, indent):
    """A series as a body file holds it: a key to a line and a term to a line (`json.dumps` would put every number on its own)."""
    inner = indent + "  "
    if isinstance(value, dict):
        entries = ",\n".join(f"{inner}{json.dumps(key)}: {laid_out(entry, inner)}" for key, entry in value.items())
        return "{\n" + entries + "\n" + indent + "}"
    if isinstance(value, list) and value and isinstance(value[0], list) and len(value) > 3:
        return "[\n" + ",\n".join(inner + json.dumps(entry, separators=(", ", ": ")) for entry in value) + "\n" + indent + "]"
    return json.dumps(value, separators=(", ", ": "))


def main():
    folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "games", "voxunami_cave", "data", "bodies")
    made = {f"cosmos_{name}.json": body_file(name) for name in BODIES}
    if "--check" in sys.argv:
        wrong = [file for file, text in made.items() if not os.path.exists(os.path.join(folder, file)) or open(os.path.join(folder, file), newline="").read().replace("\r\n", "\n") != text]
        if wrong:
            print("not what the table makes:", ", ".join(wrong))
            sys.exit(1)
        print("the files are what the table makes")
        return
    for file, text in made.items():
        with open(os.path.join(folder, file), "w", newline="\n") as handle:
            handle.write(text)
        print("wrote", file)


if __name__ == "__main__":
    main()
