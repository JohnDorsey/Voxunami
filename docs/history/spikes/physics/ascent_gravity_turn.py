"""A throwaway ascent model for the game's first planet (radius 63,710 m, surface pull 10 m/s^2, no air).

A rocket with thrust-to-weight `tw` at lift-off (against its own full weight on the ground), exhaust speed from `isp`, rises straight up for `vertical` seconds, then is given a small kick
and thrusts along its velocity (a gravity turn) until its periapsis is `margin` metres above the ground. The pull it feels is `rho` times the planet's (rho = 1 is the game today;
less is a ship whose gravitational mass is a share of its inertial mass). Prints the share of the lift-off mass that is propellant, and the delta-v spent against what a circular orbit needs.
Plain Euler steps of 0.02 s; good to a percent or two, which is what the table needs.
"""
import math

G0 = 9.80665
SURFACE = 10.0
RADIUS = 63_710.0
MU = SURFACE * RADIUS * RADIUS


def ascent(tw, isp, rho=1.0, vertical=4.0, kick_degrees=1.0, margin=500.0, dt=0.02, limit=3000.0):
    pull = lambda r: rho * MU / (r * r)
    exhaust = isp * G0
    # Thrust is tw times the weight at lift-off, and stays the same newtons; the mass falls as propellant goes.
    mass0 = 1.0
    thrust = tw * mass0 * SURFACE * rho if rho > 0 else tw * mass0 * SURFACE
    flow = thrust / exhaust
    x, y = 0.0, RADIUS
    vx, vy = 0.0, 0.0
    mass = mass0
    t = 0.0
    kicked = False
    while t < limit:
        r = math.hypot(x, y)
        speed = math.hypot(vx, vy)
        if t >= vertical and not kicked:
            angle = math.radians(kick_degrees)
            # Tip the velocity toward +x.
            vx, vy = vx + vy * math.sin(angle), vy * math.cos(angle)
            kicked = True
            speed = math.hypot(vx, vy)
        if t < vertical or speed < 1e-9:
            dx, dy = 0.0, 1.0
        else:
            dx, dy = vx / speed, vy / speed
        ax = thrust / mass * dx - pull(r) * x / r
        ay = thrust / mass * dy - pull(r) * y / r
        # Whether the orbit already clears the ground by the margin: periapsis of the orbit this state is on.
        specific_energy = speed * speed / 2 - rho * MU / r
        if t > vertical and specific_energy < 0 and rho > 0:
            h = x * vy - y * vx
            semi = -rho * MU / (2 * specific_energy)
            e = math.sqrt(max(0.0, 1 + 2 * specific_energy * h * h / (rho * MU) ** 2))
            if semi * (1 - e) >= RADIUS + margin:
                return (mass0 - mass) / mass0, t, speed
        elif t > vertical and specific_energy >= 0 and rho > 0:
            h = x * vy - y * vx
            if r > RADIUS + margin and abs(h) > 0:
                # Escaping and clear of the ground: counts as done.
                return (mass0 - mass) / mass0, t, speed
        vx += ax * dt
        vy += ay * dt
        x += vx * dt
        y += vy * dt
        mass -= flow * dt
        t += dt
        if y < RADIUS - 1:
            return None
        if mass <= 0.05:
            return None
    return None


def circular(rho):
    return math.sqrt(rho * SURFACE * RADIUS)


if __name__ == "__main__":
    print(f"circular orbit speed {circular(1):.0f} m/s, escape {math.sqrt(2) * circular(1):.0f} m/s")
    print("share of lift-off mass that is propellant to reach an orbit that clears the ground by 500 m")
    print("(thrust-to-weight at lift-off against the full weight of the ship; None = cannot)")
    for isp, name in [(300, "chemical, 300 s"), (450, "chemical, 450 s"), (3000, "electric, 3,000 s")]:
        print(name)
        for tw in [1.1, 1.3, 1.5, 2.0, 3.0, 5.0]:
            r = ascent(tw, isp)
            if r is None:
                print(f"  T/W {tw}: none")
            else:
                share, t, speed = r
                print(f"  T/W {tw}: propellant {share*100:5.1f}% of the mass, burn {t:5.0f} s, speed at the end {speed:4.0f} m/s")
    print()
    print("A ship with only a share rho of its weight pulling on it (inertial mass unchanged), same engines as T/W 1.5 against the FULL weight, chemical 300 s")
    for rho in [1.0, 0.75, 0.5, 0.25]:
        r = ascent(1.5 / rho, 300, rho)
        if r is None:
            print(f"  rho {rho}: none")
        else:
            share, t, speed = r
            print(f"  rho {rho}: orbit speed {circular(rho):4.0f} m/s, propellant {share*100:5.1f}%, burn {t:5.0f} s")
    print()
    print("Mass driver: track length for a launch to the circular speed at a steady push, and the energy")
    v = circular(1)
    for g_load in [3, 5, 10, 20]:
        a = g_load * 9.80665
        print(f"  {g_load:>2} g: {v*v/(2*a):7.0f} m of track, {v/a:5.1f} s; energy {v*v/2/1000:.0f} kJ/kg = {v*v/2/3.6e6:.3f} kWh/kg")
