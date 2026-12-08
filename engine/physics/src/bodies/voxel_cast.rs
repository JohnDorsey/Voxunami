//! When two voxel shapes touch, as parry's cast says it, found from the voxels that can reach the other shape and no others.
//!
//! Parry's cast of a voxel shape against another casts **every voxel of the first**, the ones buried in it too, against the second, whether or not anything is near: 2.8
//! milliseconds for a ship of 14,000 voxels over a planet's ground, at each step of the solver in which the two have no contact yet, which was most of what a large ship
//! cost in the second it came down (`docs/ship-terrain-cost.md`). Here the first shape is halved, along its longest side, for as long as the box that a part sweeps has a
//! voxel of the second in it, and only a voxel with an open face is cast. Each cast is the one parry makes for that voxel, from the same numbers, so the time is the same to
//! the bit (a voxel that cannot reach has no time, and a buried voxel is never first; the test below holds both to parry's answer). **Shapes that touch or overlap at the
//! start are given to parry whole:** it says of them what it came to first, overlapping or only touching, and that is not for another order of voxels to say again.

use rapier3d::parry::bounding_volume::Aabb;
use rapier3d::parry::query::{
    self, DefaultQueryDispatcher, QueryDispatcher, ShapeCastHit, ShapeCastOptions,
};
use rapier3d::parry::shape::{Cuboid, VoxelType, Voxels};
use rapier3d::prelude::*;

/// How much wider than what a voxel sweeps the box is in which the other shape is looked for, in voxels: far over any rounding, and far under a voxel.
const SLACK: Real = 0.01;
/// A part of this many places or fewer is not halved further: its voxels are looked at one by one.
const SMALL_PART: i64 = 64;

/// What a cast of `first` against `second` is made with: where the second is as the first sees it, how it comes at it, and how a box of the first looks to the second.
struct Cast<'a> {
    first: &'a Voxels,
    second: &'a Voxels,
    position: Pose,
    velocity: Vector,
    options: ShapeCastOptions,
    /// The first as the second sees it, and the way it goes there in the time of the cast.
    seen: Pose,
    way: Vector,
    found: Option<ShapeCastHit>,
    soonest: Real,
}

impl Cast<'_> {
    /// Whether the second shape has a voxel in what the box of the first (`middle`, `half`, in the first's own coordinates) sweeps.
    fn may_reach(&self, middle: Vector, half: Vector) -> bool {
        let rotation = self.seen.rotation;
        let across = (rotation * Vector::new(half.x, 0.0, 0.0)).abs()
            + (rotation * Vector::new(0.0, half.y, 0.0)).abs()
            + (rotation * Vector::new(0.0, 0.0, half.z)).abs()
            + Vector::splat(SLACK);
        let start = self.seen * middle;
        let end = start + self.way;
        let swept = Aabb::new(start.min(end) - across, start.max(end) + across);
        self.second
            .voxels_intersecting_local_aabb(&swept)
            .any(|voxel| !voxel.state.is_empty())
    }

    /// Whether nothing can be sooner than what has been found.
    fn at_once(&self) -> bool {
        self.found.is_some_and(|hit| hit.time_of_impact == 0.0)
    }

    /// Casts the voxels of the first in a range of places (the end not in it) that may reach the second.
    fn part(&mut self, from: IVector, to: IVector) {
        if self.at_once() {
            return;
        }
        let size = self.first.voxel_size();
        let corner = |place: IVector| place.as_dvec3() * size;
        let (low, high) = (corner(from), corner(to));
        if !self.may_reach((low + high) * 0.5, (high - low) * 0.5) {
            return;
        }
        let places = to - from;
        if places.x * places.y * places.z > SMALL_PART {
            let (mut first_end, mut second_start) = (to, from);
            let longest = if places.x >= places.y && places.x >= places.z {
                0
            } else if places.y >= places.z {
                1
            } else {
                2
            };
            let half = from[longest] + places[longest] / 2;
            first_end[longest] = half;
            second_start[longest] = half;
            self.part(from, first_end);
            self.part(second_start, to);
            return;
        }
        let first = self.first;
        let cuboid = Cuboid::new(size / 2.0);
        for voxel in first.voxels_in_range(from, to) {
            let kind = voxel.state.voxel_type();
            if kind == VoxelType::Empty || kind == VoxelType::Interior {
                continue;
            }
            let center = first.voxel_center(voxel.grid_coords);
            if !self.may_reach(center, size / 2.0) {
                continue;
            }
            let position = Pose::from_translation(center).inverse() * self.position;
            if let Some(mut hit) = DefaultQueryDispatcher
                .cast_shapes(&position, self.velocity, &cuboid, self.second, self.options)
                .ok()
                .flatten()
                && hit.time_of_impact < self.soonest
            {
                hit.witness1 += center;
                self.soonest = hit.time_of_impact;
                self.found = Some(hit);
                if self.at_once() {
                    return;
                }
            }
        }
    }
}

/// As `query::cast_shapes`, for a first shape of voxels and a second of voxels.
pub(super) fn cast_voxels(
    first_position: &Pose,
    first_velocity: Vector,
    first: &Voxels,
    second_position: &Pose,
    second_velocity: Vector,
    second: &Voxels,
    options: ShapeCastOptions,
) -> Option<ShapeCastHit> {
    let position = first_position.inv_mul(second_position);
    let velocity = first_position.rotation.inverse() * (second_velocity - first_velocity);
    let seen = position.inverse();
    let mut cast = Cast {
        first,
        second,
        position,
        velocity,
        options,
        seen,
        way: seen.rotation * (-velocity) * options.max_time_of_impact,
        found: None,
        soonest: options.max_time_of_impact,
    };
    let [from, to] = first.domain();
    cast.part(from, to);
    if cast.at_once() {
        return query::cast_shapes(
            first_position,
            first_velocity,
            first,
            second_position,
            second_velocity,
            second,
            options,
        )
        .ok()
        .flatten();
    }
    cast.found
}

#[cfg(test)]
mod tests {
    use rapier3d::parry::query::ShapeCastStatus;

    use super::*;

    /// Numbers from a seed, the same everywhere.
    struct Numbers(u64);

    impl Numbers {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut state = self.0;
            state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            state = (state ^ (state >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            state ^ (state >> 31)
        }

        /// From `low` to `high`.
        fn between(&mut self, low: Real, high: Real) -> Real {
            low + (high - low) * (self.next() % 1_000_000) as Real / 1_000_000.0
        }

        fn below(&mut self, end: u64) -> i64 {
            (self.next() % end) as i64
        }
    }

    /// A box of voxels with some left out, `filled` of every 100 kept.
    fn voxels(numbers: &mut Numbers, size: [i64; 3], filled: i64) -> Voxels {
        let mut keys = Vec::new();
        for x in 0..size[0] {
            for y in 0..size[1] {
                for z in 0..size[2] {
                    if numbers.below(100) < filled {
                        keys.push(IVector::new(x, y, z));
                    }
                }
            }
        }
        if keys.is_empty() {
            keys.push(IVector::ZERO);
        }
        Voxels::new(Vector::ONE, &keys)
    }

    fn turned(numbers: &mut Numbers) -> Rotation {
        match numbers.below(3) {
            0 => Rotation::IDENTITY,
            1 => Rotation::from_xyzw(0.0, 0.0, 0.0, 1.0),
            _ => Rotation::from_xyzw(
                numbers.between(-1.0, 1.0),
                numbers.between(-1.0, 1.0),
                numbers.between(-1.0, 1.0),
                numbers.between(0.2, 1.0),
            )
            .normalize(),
        }
    }

    /// A first shape over a ground, coming down at it (or not): the poses, speeds and the time of a cast.
    fn scene(seed: u64) -> (Voxels, Voxels, Pose, Pose, Vector, Vector, Real) {
        let mut numbers = Numbers(seed);
        let side = |numbers: &mut Numbers| 1 + numbers.below(7);
        let size = [side(&mut numbers), side(&mut numbers), side(&mut numbers)];
        let filled = 40 + numbers.below(61);
        let first = voxels(&mut numbers, size, filled);
        let ground_filled = 30 + numbers.below(71);
        let ground = voxels(&mut numbers, [14, 4, 14], ground_filled);
        let (first_turn, ground_turn) = (turned(&mut numbers), turned(&mut numbers));
        let ground_position = Pose::from_parts(
            Vector::new(
                numbers.between(-3.0, 3.0),
                numbers.between(-3.0, 3.0),
                numbers.between(-3.0, 3.0),
            ),
            ground_turn,
        );
        // Over the ground by up to 8 voxels, in the ground's own axes, or (a quarter of the time) in it.
        let height = if numbers.below(4) == 0 {
            numbers.between(0.0, 4.0)
        } else {
            numbers.between(4.0, 12.0)
        };
        let over = Vector::new(
            numbers.between(0.0, 10.0),
            height,
            numbers.between(0.0, 10.0),
        );
        // (Whole places now and then: a flat landing, with many voxels that touch at once.)
        let over = if numbers.below(4) == 0 {
            over.round()
        } else {
            over
        };
        let first_position = Pose::from_parts(ground_position * over, first_turn);
        let down = ground_turn * Vector::NEG_Y;
        let speed = numbers.between(0.0, 400.0);
        let first_velocity = down * speed
            + Vector::new(
                numbers.between(-20.0, 20.0),
                numbers.between(-20.0, 20.0),
                numbers.between(-20.0, 20.0),
            );
        let ground_velocity = Vector::new(numbers.between(-5.0, 5.0), 0.0, 0.0);
        let within = numbers.between(0.001, 0.05);
        (
            first,
            ground,
            first_position,
            ground_position,
            first_velocity,
            ground_velocity,
            within,
        )
    }

    #[test]
    fn it_says_what_parry_says_to_the_bit() {
        let (mut touched, mut touching, mut apart) = (0, 0, 0);
        for seed in 0..6000 {
            let (first, ground, at, ground_at, going, ground_going, within) = scene(seed);
            let options = ShapeCastOptions {
                max_time_of_impact: within,
                target_distance: 0.0,
                stop_at_penetration: true,
                compute_impact_geometry_on_penetration: false,
            };
            let parry = query::cast_shapes(
                &at,
                going,
                &first,
                &ground_at,
                ground_going,
                &ground,
                options,
            )
            .expect("voxels can be cast against voxels");
            let here = cast_voxels(
                &at,
                going,
                &first,
                &ground_at,
                ground_going,
                &ground,
                options,
            );
            let said = |hit: Option<ShapeCastHit>| {
                hit.map(|hit| {
                    (
                        hit.time_of_impact.to_bits(),
                        hit.status == ShapeCastStatus::PenetratingOrWithinTargetDist,
                    )
                })
            };
            assert_eq!(said(here), said(parry), "seed {seed}");
            match parry {
                None => apart += 1,
                Some(hit) if hit.status == ShapeCastStatus::PenetratingOrWithinTargetDist => {
                    touching += 1;
                }
                Some(_) => touched += 1,
            }
        }
        // The scenes are of all three kinds.
        assert!(
            touched > 500 && touching > 300 && apart > 500,
            "touched {touched}, touching {touching}, apart {apart}"
        );
        println!("touched {touched}, touching {touching}, apart {apart}");
    }
}
