//! THROWAWAY PROBE (not to be committed): harsh scenes for joints.

use physics::{
    BodyId, BodyKind, BodySettings, BodyState, BodyWorld, BrickHint, Collision, CollisionSource,
    CouplingId, CouplingOptions, MassMoments, PivotPair, SolverDials,
};
use voxel_space::{BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition};

const ANCHOR: BodyId = BodyId(1);
const HEIGHT: f64 = 60.0;

struct Floor;
impl CollisionSource for Floor {
    fn collision_at(&mut self, voxel: VoxelCoordinate) -> Collision {
        if voxel.y() < 0 { Collision::Full } else { Collision::Empty }
    }
    fn brick_hint(&mut self, brick: BrickCoordinate) -> BrickHint {
        if brick.y() < 0 { BrickHint::Solid } else { BrickHint::Empty }
    }
}

struct Row(i128);
impl CollisionSource for Row {
    fn collision_at(&mut self, v: VoxelCoordinate) -> Collision {
        if (0..self.0).contains(&v.x()) && v.y() == 0 && v.z() == 0 { Collision::Full } else { Collision::Empty }
    }
}

fn add_row(world: &mut BodyWorld, id: BodyId, kind: BodyKind, length: i128, density: f64, state: BodyState) {
    world.add_body(id, state, kind).unwrap();
    let mass = MassMoments::sum((0..length).map(|x| MassMoments::of_voxel([x, 0, 0], density))).properties().unwrap();
    world.set_mass(id, mass).unwrap();
    for brick in 0..=(length - 1) / 32 {
        world.set_brick(id, BrickCoordinate::new(brick, 0, 0), &mut Row(length)).unwrap();
    }
}

fn at(position: [f64; 3], velocity: [f64; 3]) -> BodyState {
    BodyState {
        position: WorldPosition::from_voxels(position),
        orientation: Orientation::IDENTITY,
        linear_velocity: velocity,
        angular_velocity: [0.0; 3],
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Joint { Axle, Hinge, Ball, Rigid }

fn chain(joint: Joint, densities: &[f64], length: i128, spin: f64) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings { gravity: [0.0, -10.0, 0.0], ..BodySettings::default() });
    let cars = densities.len() as i128;
    for x in -2..cars * (length + 1) / 32 + 3 {
        for z in -2..3 {
            world.set_terrain_brick(BrickCoordinate::new(x, -1, z), &mut Floor);
        }
    }
    add_row(&mut world, ANCHOR, BodyKind::Fixed, 1, 1000.0, at([-0.5, HEIGHT, 0.0], [0.0; 3]));
    let (mut before, mut end) = (ANCHOR, 1.25);
    for (car, density) in densities.iter().enumerate() {
        let id = BodyId(100 + car as u64);
        let state = at([1.0 + (length as f64 + 0.5) * car as f64, HEIGHT, 0.0], [0.0; 3]);
        add_row(&mut world, id, BodyKind::Dynamic, length, *density, state);
        if spin != 0.0 {
            world.apply_torque(id, [*density * length as f64 / 6.0 * spin * 20.0, 0.0, 0.0]).unwrap();
        }
        let pivot = |along: f64, across: f64| PivotPair { first: [end + along, 0.5, 0.5 + across], second: [along - 0.25, 0.5, 0.5 + across] };
        let pivots = match joint {
            Joint::Axle => vec![pivot(0.25, 0.0), pivot(-0.25, 0.0)],
            Joint::Hinge => vec![pivot(0.0, 0.25), pivot(0.0, -0.25)],
            Joint::Ball | Joint::Rigid => vec![pivot(0.0, 0.0)],
        };
        let coupling = CouplingId(car as u64);
        world.couple(coupling, before, id, &pivots, CouplingOptions::default()).unwrap();
        if joint == Joint::Rigid {
            world.make_rigid(coupling).unwrap();
        }
        world.set_solver_dials(id, SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
        world.set_can_sleep(id, false).unwrap();
        (before, end) = (id, length as f64 + 0.25);
    }
    world
}

fn disturb(world: &mut BodyWorld, how: &str, far: f64, seed: f64) {
    let dense: Option<f64> = std::env::var("DEBRIS").ok().and_then(|t| t.parse().ok());
    let mut add = |n: u64, side: i128, density: f64, place: [f64; 3], velocity: [f64; 3]| {
        add_row(world, BodyId(500 + n), BodyKind::Dynamic, side, dense.unwrap_or(density), at(place, velocity));
    };
    match how {
        "alone" => {}
        "heap beside" => (0..12).for_each(|n| add(n, 2, 1000.0, [10.0 + 3.0 * (n % 4) as f64, 50.0 + seed + 1.7 * n as f64, 20.0 + 3.0 * (n / 4) as f64], [0.0; 3])),
        "heap onto" => (0..12).for_each(|n| add(n, 2, 1000.0, [far - 2.0 - 2.5 * n as f64, HEIGHT + 3.0 + seed + 3.0 * n as f64, 0.2], [0.0; 3])),
        "rain onto" => (0..30).for_each(|n| add(n, 1, 1000.0, [((n * 7) % 29) as f64 * far / 30.0 + 0.3, HEIGHT + 3.0 + seed + ((n * 11) % 25) as f64, 0.4 - 0.05 * (n % 3) as f64], [0.0; 3])),
        "shot" => add(0, 3, 3000.0, [far * 0.6, HEIGHT - 1.0, 30.0 + seed], [0.0, 1.5, -60.0]),
        "slam" => (0..12).for_each(|n| add(n, 2, 1000.0, [6.0 + 2.5 * n as f64, 20.0 + seed + 3.0 * n as f64, 12.0], [0.0, -80.0, 0.0])),
        _ => unreachable!(),
    }
}

#[test]
fn stress() {
    let heavy = std::env::var_os("HEAVY").is_some();
    let seeds: u32 = std::env::var("SEEDS").ok().and_then(|t| t.parse().ok()).unwrap_or(1);
    let extreme: [(&str, Vec<f64>, i128); 6] = [
        ("light rod 1 x 16", vec![20.0], 16),
        ("light rod 1 x 64", vec![20.0], 64),
        ("dense rod 1 x 64", vec![38600.0], 64),
        ("6 x 8 alternate 20/38600", vec![38600.0, 20.0, 38600.0, 20.0, 38600.0, 20.0], 8),
        ("light then 1930x heavy", vec![20.0, 38600.0], 8),
        ("heavy then light", vec![38600.0, 20.0], 8),
    ];
    let shapes: [(&str, Vec<f64>, i128); 6] = if heavy { extreme } else { [
        ("12 x 4", vec![1000.0; 12], 4),
        ("24 x 2", vec![1000.0; 24], 2),
        ("1 x 200", vec![1000.0; 1], 200),
        ("4 x 32", vec![1000.0; 4], 32),
        ("6 x 8 heavy/light", vec![1000.0, 5.0, 1000.0, 5.0, 1000.0, 5.0], 8),
        ("light then 200x heavy", vec![5.0, 1000.0], 8),
    ] };
    let (mut broke, mut runs, mut wild) = (Vec::new(), 0, 0);
    let mut worst_held: f64 = 0.0;
    for seed in 0..seeds {
        for joint in [Joint::Axle, Joint::Hinge, Joint::Ball, Joint::Rigid] {
            for (name, densities, length) in &shapes {
                for how in ["alone", "heap beside", "heap onto", "rain onto", "shot", "slam"] {
                    if how == "alone" && seed > 0 {
                        continue;
                    }
                    let spin = if joint == Joint::Axle { 6.0 } else { 0.0 };
                    let mut world = chain(joint, densities, *length, spin);
                    disturb(&mut world, how, densities.len() as f64 * *length as f64, f64::from(seed) * 0.37);
                    runs += 1;
                    let (mut widest, mut fastest) = (0.0f64, 0.0f64);
                    for _ in 0..160 {
                        world.step();
                        for car in 0..densities.len() as u64 {
                            widest = widest.max(world.pivot_gap(CouplingId(car)).unwrap());
                            // (A body that is no longer a number has no state.)
                            let w = world.state(BodyId(100 + car)).map_or([1e30; 3], |s| s.angular_velocity);
                            fastest = fastest.max((w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt());
                        }
                        if widest > 1.5 || fastest > 300.0 {
                            break;
                        }
                    }
                    if widest > 1.5 || fastest > 300.0 {
                        wild += 1;
                        broke.push(format!("WILD {joint:?} {name} {how}: {widest:.1e}/{fastest:.0}"));
                        println!("STRESS-LINE WILD {joint:?} {name} {how} seed {seed}: {widest:.1e}/{fastest:.0}");
                    } else if widest > 0.3 {
                        broke.push(format!("{joint:?} {name} {how}: {widest:.1e}/{fastest:.0}"));
                        println!("STRESS-LINE stretched {joint:?} {name} {how} seed {seed}: {widest:.1e}/{fastest:.0}");
                    } else {
                        worst_held = worst_held.max(widest);
                    }
                }
            }
        }
    }
    println!("STRESS-LINE nets {}", 0);
    println!("STRESS of {runs}: {wild} blew up, {} more stretched past 0.3; the widest of the rest {worst_held:.2e}", broke.len() - wild);
    broke.sort_by_key(|line| !line.starts_with("WILD"));
    for line in broke.iter().take(6) {
        println!("STRESS   {line}");
    }
}

fn row_mass(density: f64, length: i128) -> (f64, [f64; 3], [f64; 3]) {
    let mass = density * length as f64;
    let along = mass * 2.0 / 12.0;
    let across = mass * ((length * length) as f64 + 1.0) / 12.0;
    (mass, [along, across, across], [length as f64 / 2.0, 0.5, 0.5])
}

fn turned(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let t = [2.0 * (y * v[2] - z * v[1]), 2.0 * (z * v[0] - x * v[2]), 2.0 * (x * v[1] - y * v[0])];
    [
        v[0] + w * t[0] + y * t[2] - z * t[1],
        v[1] + w * t[1] + z * t[0] - x * t[2],
        v[2] + w * t[2] + x * t[1] - y * t[0],
    ]
}

struct Totals {
    momentum: [f64; 3],
    angular: [f64; 3],
    energy: f64,
}

fn totals(world: &BodyWorld, cars: u64, length: i128, density: f64) -> Totals {
    let (mass, inertia, local_com) = row_mass(density, length);
    let mut t = Totals { momentum: [0.0; 3], angular: [0.0; 3], energy: 0.0 };
    for car in 0..cars {
        let state = world.state(BodyId(100 + car)).unwrap();
        let q = state.orientation.components();
        let origin = state.position.relative_to(WorldPosition::from_voxels([0.0; 3]));
        let com_offset = turned(q, local_com);
        let r = [0, 1, 2].map(|a| origin[a] + com_offset[a]);
        let v = state.linear_velocity;
        let w = state.angular_velocity;
        let inverse = [-q[0], -q[1], -q[2], q[3]];
        let w_local = turned(inverse, w);
        let iw = turned(q, [0, 1, 2].map(|a| inertia[a] * w_local[a]));
        let p = v.map(|part| part * mass);
        let orbital = [r[1] * p[2] - r[2] * p[1], r[2] * p[0] - r[0] * p[2], r[0] * p[1] - r[1] * p[0]];
        for a in 0..3 {
            t.momentum[a] += p[a];
            t.angular[a] += orbital[a] + iw[a];
        }
        t.energy += 0.5 * mass * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
            + 0.5 * (w[0] * iw[0] + w[1] * iw[1] + w[2] * iw[2]);
    }
    t
}

fn norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// A free chain in space: pushed and turned for one second, then left for 40: momentum, angular momentum and energy must not change.
#[test]
fn free() {
    for (joint, name) in [(Joint::Ball, "ball"), (Joint::Hinge, "hinge"), (Joint::Axle, "axle"), (Joint::Rigid, "rigid")] {
        for (cars, length) in [(4u64, 4i128), (16, 3)] {
            let density = 1000.0;
            let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings { gravity: [0.0; 3], ..BodySettings::default() });
            for car in 0..cars {
                add_row(&mut world, BodyId(100 + car), BodyKind::Dynamic, length, density, at([(length as f64 + 0.5) * car as f64, 10.0, 0.0], [0.0; 3]));
            }
            for car in 0..cars - 1 {
                let pivot = |along: f64, across: f64| PivotPair { first: [length as f64 + 0.25 + along, 0.5, 0.5 + across], second: [along - 0.25, 0.5, 0.5 + across] };
                let pivots = match joint {
                    Joint::Axle => vec![pivot(0.25, 0.0), pivot(-0.25, 0.0)],
                    Joint::Hinge => vec![pivot(0.0, 0.25), pivot(0.0, -0.25)],
                    Joint::Ball | Joint::Rigid => vec![pivot(0.0, 0.0)],
                };
                world.couple(CouplingId(car), BodyId(100 + car), BodyId(101 + car), &pivots, CouplingOptions::default()).unwrap();
                if joint == Joint::Rigid {
                    world.make_rigid(CouplingId(car)).unwrap();
                }
            }
            for car in 0..cars {
                world.set_solver_dials(BodyId(100 + car), SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
                world.set_can_sleep(BodyId(100 + car), false).unwrap();
            }
            let mass = density * length as f64;
            for _ in 0..20 {
                world.apply_force(BodyId(99 + cars), [0.0, 2.0 * mass, 1.0 * mass], None).unwrap();
                world.apply_torque(BodyId(100), [3.0 * mass, 0.0, 2.0 * mass]).unwrap();
                world.step();
            }
            let before = totals(&world, cars, length, density);
            let mut worst_gap = 0.0f64;
            for _ in 0..800 {
                world.step();
                for car in 0..cars - 1 {
                    worst_gap = worst_gap.max(world.pivot_gap(CouplingId(car)).unwrap());
                }
            }
            let after = totals(&world, cars, length, density);
            let dp = norm([0, 1, 2].map(|a| after.momentum[a] - before.momentum[a])) / norm(before.momentum);
            let dl = norm([0, 1, 2].map(|a| after.angular[a] - before.angular[a])) / norm(before.angular);
            let de = (after.energy - before.energy) / before.energy;
            println!("FREE {name:6} {cars:2} x {length}: momentum changed by {dp:.1e}, angular momentum {dl:.1e}, energy {:+.2}%, worst gap {worst_gap:.1e}", 100.0 * de);
        }
    }
}

/// What a tick of a free chain costs.
#[test]
fn cost() {
    for cars in [2u64, 4, 8, 16, 32, 64] {
        let mut line = format!("COST {cars:3} cars:");
        for joint in [Joint::Axle, Joint::Ball] {
            let length = 3;
            let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings { gravity: [0.0; 3], ..BodySettings::default() });
            for car in 0..cars {
                add_row(&mut world, BodyId(100 + car), BodyKind::Dynamic, length, 1000.0, at([3.5 * car as f64, 10.0, 0.0], [0.0, 0.1 * (car % 3) as f64, 0.0]));
            }
            for car in 0..cars - 1 {
                let pivot = |along: f64| PivotPair { first: [3.25 + along, 0.5, 0.5], second: [along - 0.25, 0.5, 0.5] };
                let pivots = if joint == Joint::Axle { vec![pivot(0.25), pivot(-0.25)] } else { vec![pivot(0.0)] };
                world.couple(CouplingId(car), BodyId(100 + car), BodyId(101 + car), &pivots, CouplingOptions::default()).unwrap();
            }
            for car in 0..cars {
                world.set_solver_dials(BodyId(100 + car), SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
                world.set_can_sleep(BodyId(100 + car), false).unwrap();
            }
            world.step();
            let ticks = if cars > 16 { 20 } else { 100 };
            let start = std::time::Instant::now();
            for _ in 0..ticks {
                world.step();
            }
            line += &format!(" {joint:?} {:7.2} ms", start.elapsed().as_secs_f64() * 1000.0 / ticks as f64);
        }
        println!("{line}");
    }
}
