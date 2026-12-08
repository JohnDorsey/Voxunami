//! A brick's change to a voxel collider, made a chunk of 8 by 8 by 8 voxels at a time.
//!
//! Parry sets one voxel at a time, looking up each of its six neighbours: 0.1 microseconds and more a voxel, which was half of the worst tick of a ship that crashed into a planet
//! (`docs/ship-terrain-cost.md`). Our copy of parry has `Voxels::set_chunk`, which works the neighbours out from the chunk's own bits: about twenty times as fast. A brick is 4 by 4
//! by 4 chunks, and they line up with it.

use rapier3d::parry::shape::Voxels;
use rapier3d::prelude::*;

use super::EDGE;

const CHUNK: usize = Voxels::CHUNK_EDGE;
/// How many chunks there are along an edge of a brick.
const CHUNKS: usize = EDGE / CHUNK;

/// The voxels of a brick: bit x of the row `z * 32 + y` (what a body keeps of each of its bricks).
type BrickRows = [u32; EDGE * EDGE];
/// The voxels of one chunk: bit x of the row `z * 8 + y`.
type ChunkRows = [u8; CHUNK * CHUNK];

/// What of a brick's rows is in one of its chunks.
fn chunk_of(rows: &BrickRows, [x, y, z]: [usize; 3]) -> ChunkRows {
    std::array::from_fn(|row| {
        let (up, across) = (row / CHUNK, row % CHUNK);
        (rows[(z * CHUNK + up) * EDGE + y * CHUNK + across] >> (x * CHUNK)) as u8
    })
}

/// Where in a brick, in order of z, then y, then x, a voxel of one of its chunks comes.
fn place_in_brick([x, y, z]: [usize; 3], row: usize, bit: usize) -> usize {
    ((z * CHUNK + row / CHUNK) * EDGE + y * CHUNK + row % CHUNK) * EDGE + x * CHUNK + bit
}

/// Makes the voxels that `voxels` has of a brick what `is` says, from what `was` says they are now (none, if the brick had no voxel). `first` is where the brick's first voxel is
/// in the shape: a multiple of the brick's edge each way.
///
/// **The shape is afterwards the same in every field** as `set_voxel` makes it, called for each voxel that differs in order of z, then y, then x: chunks are added to the shape and
/// taken from it in the order that those calls would, which is what the order of its chunks and so the bits of a simulation depend on.
pub(super) fn set_brick_voxels(
    voxels: &mut Voxels,
    first: IVector,
    was: Option<&BrickRows>,
    is: &BrickRows,
) {
    let chunk = CHUNK as i64;
    // What is to be set, with where in that order the chunk is added or taken away, if it is.
    let mut steps: Vec<(usize, IVector, ChunkRows)> = Vec::new();
    for number in 0..CHUNKS * CHUNKS * CHUNKS {
        let at = [
            number % CHUNKS,
            number / CHUNKS % CHUNKS,
            number / CHUNKS / CHUNKS,
        ];
        let before = was.map_or([0; CHUNK * CHUNK], |rows| chunk_of(rows, at));
        let after = chunk_of(is, at);
        if before == after {
            continue;
        }
        let key = IVector::new(
            first.x.div_euclid(chunk) + at[0] as i64,
            first.y.div_euclid(chunk) + at[1] as i64,
            first.z.div_euclid(chunk) + at[2] as i64,
        );
        let first_added = (0..CHUNK * CHUNK).find_map(|row| {
            let added = after[row] & !before[row];
            (added != 0).then(|| place_in_brick(at, row, added.trailing_zeros() as usize))
        });
        let last_removed = (0..CHUNK * CHUNK).rev().find_map(|row| {
            let removed = before[row] & !after[row];
            (removed != 0).then(|| place_in_brick(at, row, 7 - removed.leading_zeros() as usize))
        });
        let (had, has) = (before != [0; CHUNK * CHUNK], after != [0; CHUNK * CHUNK]);
        let none_stays = before.iter().zip(&after).all(|(was, is)| was & is == 0);
        match (had, has, first_added, last_removed) {
            (false, true, Some(added), _) => steps.push((added, key, after)),
            (true, false, _, Some(removed)) => steps.push((removed, key, after)),
            // Every voxel it had goes before the first new one comes: it is taken away and added again.
            (true, true, Some(added), Some(removed)) if none_stays && removed < added => {
                steps.push((removed, key, [0; CHUNK * CHUNK]));
                steps.push((added, key, after));
            }
            // It stays where it is, so it does not matter when.
            _ => steps.push((0, key, after)),
        }
    }
    steps.sort_by_key(|step| step.0);
    for (_, key, rows) in steps {
        voxels.set_chunk(key, &rows);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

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
    }

    /// A brick of one of several kinds: empty, full, ground with caves, a few voxels, the lower or the upper half of every chunk (so that all of a chunk goes before any of it
    /// comes), or one chunk's worth somewhere.
    fn brick(numbers: &mut Numbers) -> Box<BrickRows> {
        let kind = numbers.next() % 7;
        let seed = numbers.next();
        let one = [0, 1, 2].map(|axis| (seed >> (axis * 2)) as usize % CHUNKS);
        let mut rows = Box::new([0; EDGE * EDGE]);
        for z in 0..EDGE {
            for y in 0..EDGE {
                for x in 0..EDGE {
                    let chance = Numbers(seed ^ ((z * EDGE + y) * EDGE + x) as u64).next() % 100;
                    let filled = match kind {
                        0 => false,
                        1 => true,
                        2 => chance < 85,
                        3 => chance < 1,
                        4 => z % CHUNK < CHUNK / 2,
                        5 => z % CHUNK >= CHUNK / 2,
                        _ => [x / CHUNK, y / CHUNK, z / CHUNK] == one && chance < 50,
                    };
                    rows[z * EDGE + y] |= u32::from(filled) << x;
                }
            }
        }
        rows
    }

    fn one_at_a_time(voxels: &mut Voxels, first: IVector, was: Option<&BrickRows>, is: &BrickRows) {
        for z in 0..EDGE {
            for y in 0..EDGE {
                let before = was.map_or(0, |rows| rows[z * EDGE + y]);
                let after = is[z * EDGE + y];
                for x in 0..EDGE {
                    if (before ^ after) >> x & 1 != 0 {
                        voxels.set_voxel(
                            first + IVector::new(x as i64, y as i64, z as i64),
                            after >> x & 1 != 0,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn it_makes_the_shape_that_one_voxel_at_a_time_makes_to_the_last_field() {
        let mut numbers = Numbers(7);
        // Far from the bricks, so that the shape is never without a voxel.
        let mut one = Voxels::new(Vector::ONE, &[IVector::new(1000, 1000, 1000)]);
        let mut chunked = one.clone();
        let mut held: BTreeMap<[i64; 3], Box<BrickRows>> = BTreeMap::new();
        for step in 0..150 {
            // Bricks that are beside one another, on both sides of the origin.
            let place = numbers.next() % 8;
            let at = [place % 2, place / 2 % 2, place / 4].map(|along| along as i64 - 1);
            let first = IVector::new(at[0], at[1], at[2]) * EDGE as i64;
            let is = brick(&mut numbers);
            let was = held.get(&at).map(|rows| &**rows);
            one_at_a_time(&mut one, first, was, &is);
            set_brick_voxels(&mut chunked, first, was, &is);
            held.insert(at, is);
            assert!(
                format!("{one:?}") == format!("{chunked:?}"),
                "the shapes differ after step {step}, at brick {at:?}"
            );
        }
    }
}
