use crate::{BRICK_EDGE_LENGTH, BrickCoordinate};

const EDGE: f64 = BRICK_EDGE_LENGTH as f64;

/// The vector from one position to another, as whole bricks and an `f64` rest: exact in bricks however far apart the positions are and however far both are from
/// the origin, which an `f64` vector of voxels cannot be. A thing that moves with something else (a frame that follows a planet) is moved by one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Displacement {
    pub bricks: [i128; 3],
    /// In voxels; any size (the difference of two offsets is less than a brick, and the sum of several may be more).
    pub offset: [f64; 3],
}

impl Displacement {
    /// Going nowhere.
    pub const NONE: Self = Self {
        bricks: [0; 3],
        offset: [0.0; 3],
    };

    /// The displacement the other way.
    pub fn negated(self) -> Self {
        Self {
            bricks: self.bricks.map(|bricks| -bricks),
            offset: self.offset.map(|component| -component),
        }
    }

    /// As plain numbers, in voxels.
    pub fn in_voxels(self) -> [f64; 3] {
        [0, 1, 2].map(|axis| self.bricks[axis] as f64 * EDGE + self.offset[axis])
    }

    /// This displacement and then `other`, the bricks added as whole numbers.
    pub fn plus(self, other: Self) -> Self {
        Self {
            bricks: [0, 1, 2].map(|axis| self.bricks[axis] + other.bricks[axis]),
            offset: [0, 1, 2].map(|axis| self.offset[axis] + other.offset[axis]),
        }
    }
}

/// A continuous position in a grid: a whole brick plus an `f64` offset inside it.
///
/// A single `f64` loses precision far from the origin (a millimetre at 10^13 voxels, a whole metre at 10^16). Keeping the large part as an exact integer brick and only the
/// small part as a float keeps the precision of the offset (a part in 10^16 of a brick, 4e-15 voxel at the most) at any distance. Offsets are in voxel units from the
/// brick's lowest corner and are normalized into `[0, 32)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldPosition {
    brick: BrickCoordinate,
    offset: [f64; 3],
}

// A position is always finite (the constructor insists), so it equals itself.
impl Eq for WorldPosition {}

impl WorldPosition {
    /// Carries whole bricks out of `offset`, so any finite offset is accepted. Panics if the
    /// offset is not finite or the position would leave the supported coordinate range.
    pub fn new(brick: BrickCoordinate, offset: [f64; 3]) -> Self {
        assert!(
            offset.iter().all(|component| component.is_finite()),
            "position offset must be finite"
        );
        Self::try_new(brick, offset).expect("position is outside the supported coordinate range")
    }

    /// Like [`WorldPosition::new`], but `None` for an offset that is not finite or a position that would leave the supported coordinate
    /// range, which `new` panics at.
    pub fn try_new(brick: BrickCoordinate, offset: [f64; 3]) -> Option<Self> {
        let mut carries = [0i128; 3];
        let mut normalized = offset;
        for axis in 0..3 {
            if !offset[axis].is_finite() {
                return None;
            }
            let mut carry = (offset[axis] / EDGE).floor();
            let mut remainder = offset[axis] - carry * EDGE;
            // Rounding can leave the remainder exactly at the edge length.
            if remainder >= EDGE {
                remainder -= EDGE;
                carry += 1.0;
            }
            normalized[axis] = remainder;
            carries[axis] = carry as i128;
        }
        let brick = brick.checked_offset(carries[0], carries[1], carries[2])?;
        Some(Self {
            brick,
            offset: normalized,
        })
    }

    pub fn brick(self) -> BrickCoordinate {
        self.brick
    }

    /// Voxel units from the brick's lowest corner, each in `[0, 32)`.
    pub fn offset(self) -> [f64; 3] {
        self.offset
    }

    /// This position as plain numbers, in voxels from the origin of its grid: exact to a bit of the sum (the brick is exact, and the offset an `f64`).
    pub fn in_voxels(self) -> [f64; 3] {
        [0, 1, 2].map(|axis| {
            let brick = [self.brick.x(), self.brick.y(), self.brick.z()][axis];
            brick as f64 * EDGE + self.offset[axis]
        })
    }

    /// The position at these voxels from the origin of the grid: the brick they are in, and the rest. `None` for numbers that are not finite or that leave the
    /// supported coordinate range.
    pub fn try_from_voxels(position: [f64; 3]) -> Option<Self> {
        let brick = position.map(|component| (component / EDGE).floor());
        let offset = [0, 1, 2].map(|axis| position[axis] - brick[axis] * EDGE);
        // (A cast to an integer saturates, so a number past the end of the world is a brick past it, which the coordinate refuses; a number that is not one has an
        // offset that is not, which `try_new` refuses.)
        let brick =
            BrickCoordinate::try_new(brick[0] as i128, brick[1] as i128, brick[2] as i128).ok()?;
        Self::try_new(brick, offset)
    }

    /// The position at these voxels, as [`WorldPosition::try_from_voxels`]; panics where that is `None`, as [`WorldPosition::new`] does.
    pub fn from_voxels(position: [f64; 3]) -> Self {
        assert!(
            position.iter().all(|component| component.is_finite()),
            "position must be finite"
        );
        Self::try_from_voxels(position).expect("position is outside the supported coordinate range")
    }

    /// What it takes to go from this position to `other`.
    pub fn displacement_to(self, other: Self) -> Displacement {
        Displacement {
            bricks: [
                other.brick.x() - self.brick.x(),
                other.brick.y() - self.brick.y(),
                other.brick.z() - self.brick.z(),
            ],
            offset: [0, 1, 2].map(|axis| other.offset[axis] - self.offset[axis]),
        }
    }

    /// This position moved by a displacement; `None` where that leaves the supported coordinate range (or the displacement is not a number).
    pub fn displaced(self, displacement: Displacement) -> Option<Self> {
        let brick = self.brick.checked_offset(
            displacement.bricks[0],
            displacement.bricks[1],
            displacement.bricks[2],
        )?;
        Self::try_new(
            brick,
            [0, 1, 2].map(|axis| self.offset[axis] + displacement.offset[axis]),
        )
    }

    /// This position moved by whole `bricks` and a `rest` of voxels (any size, but the exactness is of a rest below a brick): the bricks are added to the brick, exact
    /// however far the position is from the origin, and only the rest to the offset, which is rounded once. `None` for a rest that is not a number or a position
    /// that leaves the supported coordinate range.
    pub fn translated_by_bricks(self, bricks: [i128; 3], rest: [f64; 3]) -> Option<Self> {
        let mut whole = [0i128; 3];
        let mut offset = [0.0f64; 3];
        for axis in 0..3 {
            if !rest[axis].is_finite() {
                return None;
            }
            // The sum of the two offsets is carried into the bricks before it is used as an offset, so that the offset stays below a brick.
            let sum = self.offset[axis] + rest[axis];
            let carry = (sum / EDGE).floor();
            whole[axis] = bricks[axis].checked_add(carry as i128)?;
            offset[axis] = sum - carry * EDGE;
        }
        let brick = self.brick.checked_offset(whole[0], whole[1], whole[2])?;
        Self::try_new(brick, offset)
    }

    /// This position moved by `delta` voxels given as `f64`: the whole bricks of the delta and the rest of it, as [`WorldPosition::translated_by_bricks`]. `None` for a
    /// delta that is not a number or that leaves the supported coordinate range. (Working out `in_voxels` + `delta` in `f64` and making a position of it is not the
    /// same: at 10^18 voxels an `f64` is a hundred voxels apart from the next, and a small delta is lost in the sum.)
    pub fn translated_by_voxels(self, delta: [f64; 3]) -> Option<Self> {
        let mut bricks = [0i128; 3];
        let mut rest = [0.0f64; 3];
        for axis in 0..3 {
            if !delta[axis].is_finite() {
                return None;
            }
            let whole = (delta[axis] / EDGE).floor();
            // Exact: the part of the delta below the brick is the same bits as in the delta.
            rest[axis] = delta[axis] - whole * EDGE;
            // (A cast to an integer saturates, so a delta past the end of the world is bricks past it, which the coordinate refuses.)
            bricks[axis] = whole as i128;
        }
        self.translated_by_bricks(bricks, rest)
    }

    /// This position moved by `delta` voxels.
    pub fn translated(self, delta: [f64; 3]) -> Self {
        Self::new(
            self.brick,
            [
                self.offset[0] + delta[0],
                self.offset[1] + delta[1],
                self.offset[2] + delta[2],
            ],
        )
    }

    /// The vector from `origin` to this position, in voxels. Exact for nearby positions however far both are from the grid origin (the bricks are subtracted whole),
    /// which camera-relative rendering relies on; the renderer rounds it to the `f32` the graphics card has.
    pub fn relative_to(self, origin: Self) -> [f64; 3] {
        // (The same number to the bit as `(this - other) as f64`: both round the exact integer to the nearest. Converting from 64 bits is an instruction, from 128 a
        // function, and this is asked for every brick of every frame.)
        let component = |this: i128, other: i128, this_offset: f64, other_offset: f64| {
            let bricks = this - other;
            let bricks = match i64::try_from(bricks) {
                Ok(small) => small as f64,
                Err(_) => bricks as f64,
            };
            bricks * EDGE + (this_offset - other_offset)
        };
        [
            component(
                self.brick.x(),
                origin.brick.x(),
                self.offset[0],
                origin.offset[0],
            ),
            component(
                self.brick.y(),
                origin.brick.y(),
                self.offset[1],
                origin.offset[1],
            ),
            component(
                self.brick.z(),
                origin.brick.z(),
                self.offset[2],
                origin.offset[2],
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn brick(x: i128, y: i128, z: i128) -> BrickCoordinate {
        BrickCoordinate::new(x, y, z)
    }

    #[test]
    fn the_vector_between_positions_is_the_exact_brick_difference_rounded_as_a_128_bit_number_is_near_and_past_64_bits()
     {
        // Differences that are not exact in 53 bits, on both sides of what fits in 64 bits, and past it.
        let huge = i128::from(i64::MAX);
        for difference in [
            0,
            1,
            -1,
            (1 << 53) + 1,
            -(1 << 62) - 3,
            huge,
            -huge - 1,
            huge + 1,
            -huge - 2,
            (1 << 90) + (1 << 36) + 1,
        ] {
            let far = WorldPosition::new(brick(difference, 7, -7), [1.5, 0.0, 0.0]);
            let near = WorldPosition::new(brick(0, 7, -7), [0.25, 0.0, 0.0]);
            let expected = difference as f64 * EDGE + 1.25;
            assert_eq!(
                far.relative_to(near)[0].to_bits(),
                expected.to_bits(),
                "{difference}"
            );
        }
    }

    #[test]
    fn a_displacement_is_the_whole_bricks_between_two_positions_and_the_rest_and_takes_the_one_to_the_other()
     {
        let a = WorldPosition::new(brick(3, 4, 5), [1.0, 2.0, 3.0]);
        let b = WorldPosition::new(brick(-9, 0, 5), [30.0, 2.5, 0.0]);
        let d = a.displacement_to(b);
        assert_eq!(d.bricks, [-12, -4, 0]);
        assert_eq!(d.offset, [29.0, 0.5, -3.0]);
        assert_eq!(
            d.in_voxels(),
            [-12.0 * 32.0 + 29.0, -4.0 * 32.0 + 0.5, -3.0]
        );
        assert_eq!(a.displaced(d), Some(b));
        // And back the other way.
        assert_eq!(b.displaced(d.negated()), Some(a));
        assert_eq!(d.negated().bricks, [12, 4, 0]);
        assert_eq!(d.negated().offset, [-29.0, -0.5, 3.0]);
        // No displacement leaves a position where it is.
        assert_eq!(a.displaced(Displacement::NONE), Some(a));
        assert_eq!(a.displacement_to(a), Displacement::NONE);
    }

    #[test]
    fn a_displacement_is_exact_in_bricks_however_far_apart_the_positions_are() {
        // A hundred billion bricks and a thousand voxels: the bricks are exact and the rest is the rest.
        let near = WorldPosition::new(brick(0, 0, 0), [0.5, 0.5, 0.5]);
        let far = WorldPosition::new(
            brick(100_000_000_000, -100_000_000_000, 7),
            [31.5, 0.25, 0.5],
        );
        let d = near.displacement_to(far);
        assert_eq!(d.bricks, [100_000_000_000, -100_000_000_000, 7]);
        assert_eq!(d.offset, [31.0, -0.25, 0.0]);
        assert_eq!(near.displaced(d), Some(far));
    }

    #[test]
    fn a_small_delta_in_f64_keeps_every_bit_of_it_10_to_the_18_voxels_from_the_origin() {
        // 10^18 voxels from the origin, where an f64 of voxels is a hundred voxels apart from the next.
        let far = WorldPosition::new(brick(31_250_000_000_000_000, 0, 0), [1.0, 2.0, 3.0]);
        let moved = far
            .translated_by_voxels([150_000_000_000.25, -384_000_000.5, 7.0])
            .unwrap();
        // x: 150,000,000,000 voxels is 4,687,500,000 bricks, and the quarter is added to 1.0. y: 2.0 - 384,000,000.5 = -383,999,998.5 = -12,000,000 bricks and 1.5.
        // z: 3 + 7.
        assert_eq!(moved.brick(), brick(31_250_004_687_500_000, -12_000_000, 0));
        assert_eq!(moved.offset(), [1.25, 1.5, 10.0]);
        // The same thing in f64 voxels from the origin loses the delta altogether.
        let lost = WorldPosition::from_voxels(far.in_voxels().map(|voxels| voxels + 0.25));
        assert_eq!(lost.brick(), far.brick());
        assert_ne!(lost.offset(), [1.25, 2.25, 3.25]);
    }

    #[test]
    fn a_rest_that_passes_the_edge_of_a_brick_is_carried_into_the_next() {
        // 30 + (3 + 2^-21) is 33 + 2^-21, exact in an `f64`: one brick on, and 1 + 2^-21 into it. (When the offset was an `f32` the sum had to be carried before it was rounded: an
        // `f32` near 33 is 2^-18 apart from the next and would lose the 2^-21. Now the sum is the only rounding.)
        let near = WorldPosition::new(brick(3, -4, 5), [30.0, 30.0, 30.0]);
        let rest = 3.0 + 1.0 / 2_097_152.0;
        let moved = near
            .translated_by_bricks([1, -1, 0], [rest, 0.0, -29.5])
            .unwrap();
        assert_eq!(moved.brick(), brick(5, -5, 5));
        assert_eq!(moved.offset(), [1.0 + 1.0 / 2_097_152.0, 30.0, 0.5]);
        // A rest that is not below a brick is carried too.
        let far = near
            .translated_by_bricks([0, 0, 0], [100.0, -64.0, 0.0])
            .unwrap();
        assert_eq!(far.brick(), brick(7, -6, 5));
        assert_eq!(far.offset(), [2.0, 30.0, 30.0]);
    }

    #[test]
    fn a_delta_in_f64_gives_the_position_of_the_sum_where_the_sum_is_exact() {
        let near = WorldPosition::new(brick(3, -4, 5), [1.5, 2.25, 30.0]);
        let delta = [-100.5, 64.0, 5.75];
        let sum = near.in_voxels();
        assert_eq!(
            near.translated_by_voxels(delta),
            WorldPosition::try_from_voxels([0, 1, 2].map(|axis| sum[axis] + delta[axis]))
        );
        assert_eq!(near.translated_by_voxels([0.0; 3]), Some(near));
    }

    #[test]
    fn a_delta_that_is_not_a_number_or_is_past_the_end_of_the_world_gives_no_position() {
        let there = WorldPosition::new(brick(0, 0, 0), [0.0; 3]);
        assert_eq!(there.translated_by_voxels([f64::NAN, 0.0, 0.0]), None);
        assert_eq!(there.translated_by_voxels([0.0, f64::INFINITY, 0.0]), None);
        assert_eq!(there.translated_by_voxels([0.0, 0.0, 1.0e300]), None);
        assert_eq!(there.translated_by_voxels([-1.0e300, 0.0, 0.0]), None);
    }

    #[test]
    fn a_displacement_past_the_end_of_the_world_gives_no_position() {
        use crate::BRICK_COORDINATE_MAXIMUM;
        let last = WorldPosition::new(brick(BRICK_COORDINATE_MAXIMUM, 0, 0), [0.0; 3]);
        let one_brick = Displacement {
            bricks: [1, 0, 0],
            offset: [0.0; 3],
        };
        assert_eq!(last.displaced(one_brick), None);
        let a_voxel_short = Displacement {
            bricks: [0, 0, 0],
            offset: [31.0, 0.0, 0.0],
        };
        assert!(last.displaced(a_voxel_short).is_some());
        let too_many_bricks = Displacement {
            bricks: [i128::MAX, 0, 0],
            offset: [0.0; 3],
        };
        assert_eq!(last.displaced(too_many_bricks), None);
        let not_a_number = Displacement {
            bricks: [0; 3],
            offset: [f64::NAN, 0.0, 0.0],
        };
        assert_eq!(last.displaced(not_a_number), None);
    }

    #[test]
    fn a_position_in_voxels_is_the_brick_and_the_offset_and_comes_back_from_them() {
        let position = WorldPosition::new(brick(12_500, -3, 7), [4.5, 0.0, 31.75]);
        assert_eq!(position.in_voxels(), [400_004.5, -96.0, 255.75]);
        assert_eq!(WorldPosition::from_voxels(position.in_voxels()), position);
        // Below zero the brick is the one below: -40 voxels is brick -2, 24 in.
        let below = WorldPosition::from_voxels([100.0, 0.0, -40.0]);
        assert_eq!(below.brick(), brick(3, 0, -2));
        assert_eq!(below.offset(), [4.0, 0.0, 24.0]);
        // The edge of a brick belongs to the brick above it.
        assert_eq!(
            WorldPosition::from_voxels([32.0, -32.0, 0.0]).brick(),
            brick(1, -1, 0)
        );
        // Far from the origin the brick is exact: a billion voxels and a quarter.
        let far = WorldPosition::from_voxels([1.0e9 + 0.25, 0.0, 0.0]);
        assert_eq!(far.brick(), brick(31_250_000, 0, 0));
        assert_eq!(far.offset()[0], 0.25);
    }

    #[test]
    fn voxels_that_are_past_the_end_of_the_world_or_not_numbers_are_no_position_to_try() {
        assert_eq!(
            WorldPosition::try_from_voxels([100.0, 0.0, -40.0]),
            Some(WorldPosition::from_voxels([100.0, 0.0, -40.0]))
        );
        assert_eq!(WorldPosition::try_from_voxels([f64::NAN, 0.0, 0.0]), None);
        assert_eq!(
            WorldPosition::try_from_voxels([0.0, f64::INFINITY, 0.0]),
            None
        );
        assert_eq!(WorldPosition::try_from_voxels([0.0, 0.0, 1.0e300]), None);
        assert_eq!(WorldPosition::try_from_voxels([-1.0e300, 0.0, 0.0]), None);
    }

    #[test]
    #[should_panic(expected = "position must be finite")]
    fn voxels_that_are_not_numbers_are_not_a_position() {
        let _ = WorldPosition::from_voxels([f64::NAN, 0.0, 0.0]);
    }

    #[test]
    fn a_position_that_cannot_be_made_is_none_from_try_new_and_the_same_as_new_when_it_can() {
        use crate::BRICK_COORDINATE_MAXIMUM;
        let last = brick(BRICK_COORDINATE_MAXIMUM, 0, 0);
        // Past the end of the world, by a carry; or not a number at all.
        assert_eq!(WorldPosition::try_new(last, [32.0, 0.0, 0.0]), None);
        assert_eq!(
            WorldPosition::try_new(last, [31.0, 0.0, 0.0])
                .unwrap()
                .brick(),
            last
        );
        assert_eq!(
            WorldPosition::try_new(brick(0, 0, 0), [f64::NAN, 0.0, 0.0]),
            None
        );
        assert_eq!(
            WorldPosition::try_new(brick(0, 0, 0), [0.0, f64::INFINITY, 0.0]),
            None
        );
        // Where it can be made it is what `new` makes, carries and all.
        assert_eq!(
            WorldPosition::try_new(brick(1, 2, 3), [40.0, -1.0, 64.5]),
            Some(WorldPosition::new(brick(1, 2, 3), [40.0, -1.0, 64.5]))
        );
    }

    #[test]
    fn offsets_are_carried_into_neighbouring_bricks() {
        let cases = [
            ([5.0, 6.0, 7.0], (0, 0, 0), [5.0, 6.0, 7.0]),
            ([32.0, 0.0, 0.0], (1, 0, 0), [0.0, 0.0, 0.0]),
            ([-1.0, 33.5, 64.0], (-1, 1, 2), [31.0, 1.5, 0.0]),
            ([-32.0, -33.0, 95.5], (-1, -2, 2), [0.0, 31.0, 31.5]),
        ];
        for (offset, (x, y, z), expected_offset) in cases {
            let position = WorldPosition::new(brick(0, 0, 0), offset);
            assert_eq!(position.brick(), brick(x, y, z), "{offset:?}");
            assert_eq!(position.offset(), expected_offset, "{offset:?}");
        }
    }

    #[test]
    fn a_tiny_negative_offset_never_leaves_the_remainder_at_the_edge_length() {
        let position = WorldPosition::new(brick(5, 5, 5), [-1e-9, 0.0, 0.0]);
        assert!(position.offset()[0] < EDGE);
        assert!(position.offset()[0] >= 0.0);
    }

    #[test]
    fn translating_across_a_boundary_moves_to_the_next_brick() {
        let start = WorldPosition::new(brick(0, 0, 0), [31.5, 0.0, 0.0]);
        let moved = start.translated([1.0, -0.5, 0.0]);
        assert_eq!(moved.brick(), brick(1, -1, 0));
        assert_eq!(moved.offset(), [0.5, 31.5, 0.0]);
    }

    #[test]
    #[should_panic(expected = "must be finite")]
    fn non_finite_offsets_are_rejected() {
        WorldPosition::new(brick(0, 0, 0), [f64::NAN, 0.0, 0.0]);
    }

    #[test]
    fn relative_vectors_are_exact_even_a_hundred_billion_voxels_from_the_origin() {
        let near_origin = WorldPosition::new(brick(0, 0, 0), [3.25, 7.5, 1.125]);
        let near_origin_other = WorldPosition::new(brick(2, -1, 0), [10.0, 2.0, 30.5]);
        let far = |position: WorldPosition| {
            WorldPosition::new(
                brick(
                    position.brick().x() + 100_000_000_000,
                    position.brick().y() - 100_000_000_000,
                    position.brick().z() + 5,
                ),
                position.offset(),
            )
        };
        assert_eq!(
            far(near_origin_other).relative_to(far(near_origin)),
            near_origin_other.relative_to(near_origin)
        );
        assert_eq!(
            near_origin_other.relative_to(near_origin),
            [64.0 + 6.75, -32.0 - 5.5, 29.375]
        );
    }

    #[test]
    fn a_position_is_zero_distance_from_itself_and_antisymmetric() {
        let a = WorldPosition::new(brick(3, 4, 5), [1.0, 2.0, 3.0]);
        let b = WorldPosition::new(brick(-9, 0, 5), [30.0, 2.5, 0.0]);
        assert_eq!(a.relative_to(a), [0.0; 3]);
        let forward = a.relative_to(b);
        let backward = b.relative_to(a);
        assert_eq!([-forward[0], -forward[1], -forward[2]], backward);
    }

    proptest! {
        #[test]
        fn a_position_displaced_by_the_displacement_to_another_is_that_other_to_within_a_hair(
            base in [-1000i128..1000, -1000..1000, -1000..1000],
            offset in [0.0f64..32.0, 0.0..32.0, 0.0..32.0],
            other_base in [-1000i128..1000, -1000..1000, -1000..1000],
            other_offset in [0.0f64..32.0, 0.0..32.0, 0.0..32.0],
        ) {
            let a = WorldPosition::new(brick(base[0], base[1], base[2]), offset);
            let b = WorldPosition::new(brick(other_base[0], other_base[1], other_base[2]), other_offset);
            let there = a.displaced(a.displacement_to(b)).expect("the world is large");
            let miss = there.relative_to(b);
            prop_assert!(miss.iter().all(|component| component.abs() < 1e-4), "{miss:?}");
        }
    }

    proptest! {
        #[test]
        fn normalized_offsets_stay_in_range_and_preserve_the_position(
            offset in [-5000.0f64..5000.0, -5000.0..5000.0, -5000.0..5000.0],
            base in [-1000i128..1000, -1000..1000, -1000..1000],
        ) {
            let origin = WorldPosition::new(brick(base[0], base[1], base[2]), [0.0; 3]);
            let position = WorldPosition::new(origin.brick(), offset);
            for axis in 0..3 {
                prop_assert!((0.0..EDGE).contains(&position.offset()[axis]));
            }
            let recovered = position.relative_to(origin);
            for axis in 0..3 {
                prop_assert!((recovered[axis] - offset[axis]).abs() <= 1e-3, "{recovered:?} vs {offset:?}");
            }
        }
    }
}
