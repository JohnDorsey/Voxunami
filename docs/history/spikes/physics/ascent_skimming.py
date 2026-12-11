"""A skimming ascent on the first planet (no air): thrust of a constant acceleration `tw` times the surface pull, steered each step to hold the height (the vertical part of the push
balances the pull less the centrifugal share), until the speed is the circular speed. Reports the delta-v spent (acceleration times time), the burn, the mass ratio and propellant share for an exhaust speed."""
import math

G0 = 9.80665
SURFACE, RADIUS = 10.0, 63_710.0
MU = SURFACE * RADIUS**2
VC = math.sqrt(MU / RADIUS)


def skim(tw, isp, extra_speed=0.0, dt=0.005):
    a = tw * SURFACE
    v = extra_speed  # speed already along the ground (the planet's spin, or a rail)
    t = 0.0
    spent = 0.0
    while v < VC:
        need = SURFACE - v * v / RADIUS  # vertical push per unit mass that holds the height
        if need > a:
            return None
        along = math.sqrt(a * a - need * need)
        v += along * dt
        spent += a * dt
        t += dt
        if t > 5000:
            return None
    ratio = math.exp(spent / (isp * G0))
    return spent, t, ratio, 1 - 1 / ratio


if __name__ == "__main__":
    print(f"circular speed {VC:.1f} m/s")
    for tw in [1.01, 1.05, 1.2, 1.5, 2.0, 3.0, 5.0, 20.0]:
        r = skim(tw, 300)
        print(f"T/W {tw:5}: delta-v {r[0]:6.0f} m/s, burn {r[1]:5.0f} s, mass ratio {r[2]:.3f}, propellant {r[3]*100:4.1f}% at 300 s")
    print("with a head start (rail or spin), T/W 1.5, 300 s:")
    for head in [0, 111, 222, 334, 400, 600, 700]:
        r = skim(1.5, 300, head)
        print(f"  start at {head:3} m/s: delta-v {r[0]:5.0f}, propellant {r[3]*100:4.1f}%")
