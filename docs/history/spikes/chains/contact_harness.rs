//! THROWAWAY PROBE (not to be committed): jointed things at rest on the ground, overlapping jointed cars, and a multibody check.

mod block_bodies;

use block_bodies::{DENSITY, add_block};
use physics::{
    BodyId, BodyKind, BodySettings, BodyState, BodyWorld, BrickHint, Collision, CollisionSource,
    CouplingId, CouplingOptions, MassMoments, PivotPair, SolverDials,
};
use voxel_space::{BrickCoordinate, Orientation, VoxelCoordinate, WorldPosition};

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

fn floor(settings: BodySettings) -> BodyWorld {
    let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, settings);
    for x in -2..3 {
        for z in -2..3 {
            world.set_terrain_brick(BrickCoordinate::new(x, -1, z), &mut Floor);
        }
    }
    world
}

fn gravity() -> BodySettings {
    BodySettings { gravity: [0.0, -10.0, 0.0], ..BodySettings::default() }
}

fn add_row(world: &mut BodyWorld, id: BodyId, length: i128, density: f64, position: [f64; 3]) {
    let state = BodyState { position: WorldPosition::from_voxels(position), orientation: Orientation::IDENTITY, linear_velocity: [0.0; 3], angular_velocity: [0.0; 3] };
    world.add_body(id, state, BodyKind::Dynamic).unwrap();
    let mass = MassMoments::sum((0..length).map(|x| MassMoments::of_voxel([x, 0, 0], density))).properties().unwrap();
    world.set_mass(id, mass).unwrap();
    world.set_brick(id, BrickCoordinate::ORIGIN, &mut Row(length)).unwrap();
}

fn speed(world: &BodyWorld, id: u64) -> f64 {
    let s = world.state(BodyId(id)).unwrap();
    let v = s.linear_velocity;
    let w = s.angular_velocity;
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() + (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt()
}

fn at_rest(world: &mut BodyWorld, ids: &[u64], couplings: u64) -> (f64, f64, f64) {
    for _ in 0..300 {
        world.step();
    }
    let (mut fastest, mut gap): (f64, f64) = (0.0, 0.0);
    let heights: Vec<f64> = ids.iter().map(|&id| world.state(BodyId(id)).unwrap().position.relative_to(WorldPosition::from_voxels([0.0; 3]))[1]).collect();
    for _ in 0..100 {
        world.step();
        for &id in ids {
            fastest = fastest.max(speed(world, id));
        }
        for c in 0..couplings {
            gap = gap.max(world.pivot_gap(CouplingId(c)).unwrap());
        }
    }
    let drift = ids.iter().zip(heights).map(|(&id, h)| (world.state(BodyId(id)).unwrap().position.relative_to(WorldPosition::from_voxels([0.0; 3]))[1] - h).abs()).fold(0.0, f64::max);
    (fastest, gap, drift)
}

#[test]
fn rest() {
    let dials = SolverDials { extra_substeps: 4, extra_passes: 0 };
    // Chains of four rows lying along the ground, dropped from a little over it.
    for (name, kind) in [("ball", 0), ("hinge", 1), ("axle", 2), ("rigid", 3)] {
        for (heavy, light) in [(1000.0, 1000.0), (1000.0, 5.0)] {
            let mut world = floor(gravity());
            for car in 0..4u64 {
                add_row(&mut world, BodyId(car + 1), 4, if car % 2 == 0 { heavy } else { light }, [4.5 * car as f64, 0.3, 10.0]);
            }
            for car in 0..3u64 {
                let pivot = |along: f64, across: f64| PivotPair { first: [4.25 + along, 0.5, 0.5 + across], second: [along - 0.25, 0.5, 0.5 + across] };
                let pivots = match kind {
                    1 => vec![pivot(0.0, 0.25), pivot(0.0, -0.25)],
                    2 => vec![pivot(0.25, 0.0), pivot(-0.25, 0.0)],
                    _ => vec![pivot(0.0, 0.0)],
                };
                world.couple(CouplingId(car), BodyId(car + 1), BodyId(car + 2), &pivots, CouplingOptions::default()).unwrap();
                if kind == 3 {
                    world.make_rigid(CouplingId(car)).unwrap();
                }
            }
            for car in 1..=4 {
                world.set_solver_dials(BodyId(car), dials).unwrap();
                world.set_can_sleep(BodyId(car), false).unwrap();
            }
            let (fastest, gap, drift) = at_rest(&mut world, &[1, 2, 3, 4], 3);
            println!("REST lying chain {name:5} {heavy}/{light}: fastest {fastest:.1e}, gap {gap:.1e}, height drift {drift:.1e}");
        }
    }
    // A column of four cubes of two voxels, rigid, standing on the ground; and one with the heaviest on top.
    for top in [1.0, 20.0] {
        let mut world = floor(gravity());
        for cube in 0..4u64 {
            add_block(&mut world, cube + 1, 2, [10.0, 0.01 + 2.5 * cube as f64, 10.0], [0.0; 3]);
        }
        for cube in 0..3u64 {
            let pivot = PivotPair { first: [1.0, 2.25, 1.0], second: [1.0, -0.25, 1.0] };
            world.couple(CouplingId(cube), BodyId(cube + 1), BodyId(cube + 2), &[pivot], CouplingOptions::default()).unwrap();
            world.make_rigid(CouplingId(cube)).unwrap();
        }
        if top != 1.0 {
            let mass = MassMoments::sum((0..2).flat_map(|x| (0..2).flat_map(move |y| (0..2).map(move |z| MassMoments::of_voxel([x, y, z], DENSITY * 20.0))))).properties().unwrap();
            world.set_mass(BodyId(4), mass).unwrap();
        }
        for cube in 1..=4 {
            world.set_solver_dials(BodyId(cube), dials).unwrap();
            world.set_can_sleep(BodyId(cube), false).unwrap();
        }
        let (fastest, gap, drift) = at_rest(&mut world, &[1, 2, 3, 4], 3);
        println!("REST rigid column, top {top}x as heavy: fastest {fastest:.1e}, gap {gap:.1e}, height drift {drift:.1e}");
    }
}

/// Two cubes of four voxels that overlap by half a voxel, held at a pivot in the overlap, contacts on, at rest in space: what the contact and the joint make of it.
#[test]
fn kraken() {
    for overlap in [0.5, 0.05] {
        let mut world = BodyWorld::new(BrickCoordinate::ORIGIN, BodySettings { gravity: [0.0; 3], ..BodySettings::default() });
        add_block(&mut world, 1, 4, [100.0, 100.0, 100.0], [0.0; 3]);
        add_block(&mut world, 2, 4, [104.0 - overlap, 100.0, 100.0], [0.0; 3]);
        let pivot = PivotPair { first: [4.0 - overlap / 2.0, 2.0, 2.0], second: [overlap / 2.0, 2.0, 2.0] };
        world.couple(CouplingId(0), BodyId(1), BodyId(2), &[pivot], CouplingOptions::default()).unwrap();
        for id in [1, 2] {
            world.set_can_sleep(BodyId(id), false).unwrap();
        }
        let mut fastest = 0.0f64;
        for _ in 0..200 {
            world.step();
            fastest = fastest.max(speed(&world, 1)).max(speed(&world, 2));
        }
        println!("KRAKEN overlap {overlap}: fastest {fastest:.2e}, gap now {:.1e}, speeds now {:.2e} {:.2e}", world.pivot_gap(CouplingId(0)).unwrap(), speed(&world, 1), speed(&world, 2));
    }
}

/// The ball chain with unequal cars that blew up as a multibody, with the solver left as Rapier has it.
#[test]
fn multibody_plain() {
    for (name, settings, dials) in [
        ("the game's solver", gravity(), true),
        ("Rapier's own settings", BodySettings { solver: SolverDials::default(), settling_passes: 1, cut_at_first_touch: false, ..gravity() }, false),
        ("12 steps a tick", BodySettings { substeps: 12, ..gravity() }, true),
    ] {
        let mut world = floor(settings);
        let mut state = BodyState { position: WorldPosition::from_voxels([-0.5, 60.0, 0.0]), orientation: Orientation::IDENTITY, linear_velocity: [0.0; 3], angular_velocity: [0.0; 3] };
        world.add_body(BodyId(1), state, BodyKind::Fixed).unwrap();
        if std::env::var_os("ANCHOR_COLLIDES").is_some() {
            world.set_brick(BodyId(1), BrickCoordinate::ORIGIN, &mut Row(1)).unwrap();
        }
        let (mut before, mut end) = (BodyId(1), 1.25);
        for car in 0..6u64 {
            let id = BodyId(100 + car);
            state.position = WorldPosition::from_voxels([1.0 + 8.5 * car as f64, 60.0, 0.0]);
            add_row(&mut world, id, 8, if car % 2 == 0 { 1000.0 } else { 5.0 }, [1.0 + 8.5 * car as f64, 60.0, 0.0]);
            let pivot = PivotPair { first: [end, 0.5, 0.5], second: [-0.25, 0.5, 0.5] };
            world.couple(CouplingId(car), before, id, &[pivot], CouplingOptions::default()).unwrap();
            if dials {
                world.set_solver_dials(id, SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
            }
            world.set_can_sleep(id, false).unwrap();
            (before, end) = (id, 8.25);
        }
        let mut fastest = 0.0f64;
        let mut broke_at = None;
        for tick in 0..160 {
            world.step();
            for car in 0..6 {
                let now = world.state(BodyId(100 + car)).map_or(f64::INFINITY, |s| {
                    let w = s.angular_velocity;
                    (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt()
                });
                fastest = fastest.max(now);
            }
            if fastest > 1000.0 {
                broke_at = Some(tick);
                break;
            }
        }
        println!("PLAIN {name}: fastest turn {fastest:.1} rad/s{}", broke_at.map_or(String::new(), |t| format!(", blew up at tick {t}")));
    }
}

/// Columns of rigid cubes on the ground, the top one heavy: do they rest, creep or fall, over a long time.
#[test]
fn columns() {
    let dials = SolverDials { extra_substeps: 4, extra_passes: 0 };
    for (cubes, top) in [(4u64, 20.0), (8, 20.0), (8, 1.0), (16, 1.0), (4, 100.0)] {
        let mut world = floor(gravity());
        for cube in 0..cubes {
            add_block(&mut world, cube + 1, 2, [10.0, 0.01 + 2.5 * cube as f64, 10.0], [0.0; 3]);
        }
        for cube in 0..cubes - 1 {
            let pivot = PivotPair { first: [1.0, 2.25, 1.0], second: [1.0, -0.25, 1.0] };
            world.couple(CouplingId(cube), BodyId(cube + 1), BodyId(cube + 2), &[pivot], CouplingOptions::default()).unwrap();
            world.make_rigid(CouplingId(cube)).unwrap();
        }
        let mass = MassMoments::sum((0..2).flat_map(|x| (0..2).flat_map(move |y| (0..2).map(move |z| MassMoments::of_voxel([x, y, z], DENSITY * top))))).properties().unwrap();
        world.set_mass(BodyId(cubes), mass).unwrap();
        for cube in 1..=cubes {
            world.set_solver_dials(BodyId(cube), dials).unwrap();
            world.set_can_sleep(BodyId(cube), false).unwrap();
        }
        let place = |world: &BodyWorld| world.state(BodyId(cubes)).unwrap().position.relative_to(WorldPosition::from_voxels([0.0; 3]));
        let mut windows = Vec::new();
        let start = place(&world);
        for window in 0..4 {
            let mut fastest = 0.0f64;
            for _ in 0..600 {
                world.step();
                if window > 0 || true {
                    fastest = fastest.max(speed(&world, cubes)).max(speed(&world, 1));
                }
            }
            windows.push(format!("{fastest:.1e}"));
        }
        let end = place(&world);
        let moved = ((end[0] - start[0]).powi(2) + (end[2] - start[2]).powi(2)).sqrt();
        println!("COLUMN {cubes:2} cubes, top {top}x: fastest in each half minute {windows:?}, top moved sideways {moved:.2e}, down {:.2e}", start[1] - end[1]);
    }
}

/// The state after blocks come down on chains, which cuts steps: the same on every machine, or not.
#[test]
fn hashes() {
    for kind in 0..4 {
        let mut world = floor(gravity());
        world.add_body(BodyId(1000), BodyState { position: WorldPosition::from_voxels([-0.5, 30.0, 10.0]), orientation: Orientation::IDENTITY, linear_velocity: [0.0; 3], angular_velocity: [0.0; 3] }, BodyKind::Fixed).unwrap();
        let (mut before, mut end) = (BodyId(1000), 1.25);
        for car in 0..6u64 {
            let id = BodyId(100 + car);
            add_row(&mut world, id, 8, if car % 2 == 0 { 1000.0 } else { 5.0 }, [1.0 + 8.5 * car as f64, 30.0, 10.0]);
            let pivot = |along: f64, across: f64| PivotPair { first: [end + along, 0.5, 0.5 + across], second: [along - 0.25, 0.5, 0.5 + across] };
            let pivots = match kind {
                1 => vec![pivot(0.0, 0.25), pivot(0.0, -0.25)],
                2 => vec![pivot(0.25, 0.0), pivot(-0.25, 0.0)],
                _ => vec![pivot(0.0, 0.0)],
            };
            world.couple(CouplingId(car), before, id, &pivots, CouplingOptions::default()).unwrap();
            if kind == 3 {
                world.make_rigid(CouplingId(car)).unwrap();
            }
            world.set_solver_dials(id, SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
            before = id;
            end = 8.25;
        }
        for n in 0..8u64 {
            add_block(&mut world, 200 + n, 2, [4.0 + 5.5 * n as f64, 36.0 + 3.0 * n as f64, 9.8], [0.0; 3]);
        }
        for _ in 0..120 {
            world.step();
        }
        println!("HASH joint {kind}: {} after {} cuts", world.state_hash(), world.cuts_made());
    }
}

/// Two joints between the same two cars (what a second axle on a rod would be): consistent, and a millimetre off, with blocks that cut steps.
#[test]
fn twice() {
    for (name, off) in [("consistent", 0.0), ("1 mm off", 0.001)] {
        for kind in 0..2 {
            let mut world = floor(gravity());
            world.add_body(BodyId(1), BodyState { position: WorldPosition::from_voxels([-1.5, 20.0, 10.0]), orientation: Orientation::IDENTITY, linear_velocity: [0.0; 3], angular_velocity: [0.0; 3] }, BodyKind::Fixed).unwrap();
            add_row(&mut world, BodyId(100), 8, 1000.0, [0.0, 20.0, 10.0]);
            world.add_body(BodyId(2), BodyState { position: WorldPosition::from_voxels([8.5, 20.0, 10.0]), orientation: Orientation::IDENTITY, linear_velocity: [0.0; 3], angular_velocity: [0.0; 3] }, BodyKind::Fixed).unwrap();
            // An axle (or ball) at each end of the rod, both to a fixed body: the two fixed bodies are one "ground" in the sense that nothing moves them.
            for (coupling, anchor, first, second) in [(0, BodyId(1), 1.25, -0.25), (1, BodyId(2), -0.25, 8.25)] {
                let pivot = |along: f64| PivotPair { first: [first + along, 0.5, 0.5 + off * f64::from(coupling)], second: [second + along, 0.5, 0.5] };
                let pivots = if kind == 0 { vec![pivot(0.25), pivot(-0.25)] } else { vec![pivot(0.0)] };
                world.couple(CouplingId(coupling as u64), anchor, BodyId(100), &pivots, CouplingOptions::default()).unwrap();
            }
            world.set_solver_dials(BodyId(100), SolverDials { extra_substeps: 4, extra_passes: 0 }).unwrap();
            for n in 0..6u64 {
                add_block(&mut world, 200 + n, 2, [1.0 + n as f64, 24.0 + 3.0 * n as f64, 9.6], [0.0; 3]);
            }
            let (mut gap, mut spin) = (0.0f64, 0.0f64);
            for _ in 0..160 {
                world.step();
                gap = gap.max(world.pivot_gap(CouplingId(0)).unwrap()).max(world.pivot_gap(CouplingId(1)).unwrap());
                spin = spin.max(speed(&world, 100));
            }
            println!("TWICE {name} {}: widest {gap:.2e}, fastest {spin:.2e}, cuts {}", if kind == 0 { "two axles" } else { "two balls" }, world.cuts_made());
        }
    }
}
