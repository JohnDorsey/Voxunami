//! Where a planet's own materials lie in its ground (`docs/specs/procedural-materials-spec.md`, sections 2 and 10): small round **deposits**, at most one in a brick and
//! wholly inside it, each of one of the planet's slots. Where they are comes from the planet's terrain seed, so it is public (anyone can work it out); what a slot
//! holds comes from the world's secret and is not known here.
//!
//! Whole-number arithmetic throughout. Part of the output of `voxunami_cave:planet_v2`, so a file format like the rest of it.

use terrain::{lattice_hash, mix};
use voxel_space::{BRICK_EDGE_LENGTH, BrickCoordinate, LocalVoxelIndex};

/// How many slots a planet has.
pub const MATERIAL_SLOTS: usize = 4;

/// One brick in this many has a deposit.
const BRICKS_PER_DEPOSIT: u64 = 8;
/// The least and the greatest radius of a deposit, in voxels.
const SMALLEST_RADIUS: u64 = 3;
const LARGEST_RADIUS: u64 = 8;
/// What tells the numbers of deposits from every other number made from a planet's seed.
const SALT: u64 = 0x6D61_7465_7269_616C;

/// A deposit of one brick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Deposit {
    /// Which of the planet's materials it is of.
    pub slot: usize,
    /// The voxel at its middle, in the brick.
    center: [u8; 3],
    /// A voxel is of it if the distance of its coordinates from the middle's is at most this.
    radius: u8,
}

impl Deposit {
    /// The deposit of `brick` of a planet of this seed, if it has one.
    pub fn of(seed: u64, brick: BrickCoordinate) -> Option<Self> {
        let first = lattice_hash(seed ^ SALT, brick.x(), brick.y(), brick.z());
        if !first.is_multiple_of(BRICKS_PER_DEPOSIT) {
            return None;
        }
        let second = mix(first);
        let radius = SMALLEST_RADIUS + (second & 0xFF) % (LARGEST_RADIUS - SMALLEST_RADIUS + 1);
        // (The middle is at least the radius from each side, so that no part of it is outside the brick.)
        let room = BRICK_EDGE_LENGTH as u64 - 2 * radius;
        let center = [8, 24, 40].map(|shift| (radius + ((second >> shift) & 0xFFFF) % room) as u8);
        Some(Self {
            slot: (second >> 56) as usize % MATERIAL_SLOTS,
            center,
            radius: radius as u8,
        })
    }

    /// The voxels of the brick that the deposit holds.
    pub fn voxels(self) -> impl Iterator<Item = LocalVoxelIndex> {
        let radius = i32::from(self.radius);
        let [x, y, z] = self.center.map(i32::from);
        (-radius..=radius).flat_map(move |dz| {
            (-radius..=radius).flat_map(move |dy| {
                (-radius..=radius)
                    .filter(move |dx| dx * dx + dy * dy + dz * dz <= radius * radius)
                    .map(move |dx| {
                        LocalVoxelIndex::new((x + dx) as u8, (y + dy) as u8, (z + dz) as u8)
                    })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_deposit_is_inside_its_brick_and_of_a_slot_and_a_size_there_are() {
        let (mut found, mut radii) = (0usize, std::collections::BTreeSet::new());
        for seed in [0, 2024, u64::MAX] {
            for x in -12i128..12 {
                for y in -12i128..12 {
                    for z in -12i128..12 {
                        let Some(deposit) = Deposit::of(seed, BrickCoordinate::new(x, y, z)) else {
                            continue;
                        };
                        found += 1;
                        radii.insert(deposit.radius);
                        assert!(deposit.slot < MATERIAL_SLOTS);
                        let radius = deposit.radius;
                        for along in deposit.center {
                            assert!(
                                along >= radius && usize::from(along + radius) < BRICK_EDGE_LENGTH,
                                "{deposit:?}"
                            );
                        }
                        // (The voxels are made without leaving the brick: an index outside it would panic.)
                        assert!(deposit.voxels().count() > 100);
                    }
                }
            }
        }
        // One brick in eight, near enough, of 41,472.
        assert!((4_500..6_000).contains(&found), "{found}");
        assert_eq!(radii.into_iter().collect::<Vec<_>>(), [3, 4, 5, 6, 7, 8]);
    }
}
