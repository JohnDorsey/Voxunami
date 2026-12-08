//! A symmetric positive semidefinite system in blocks of up to six rows, solved exactly: `L D L^T` over the blocks, in the order they are given. The blocks of two joints are not
//! zero only if the joints hold a body in common, so a mechanism with no loop, numbered from its far ends in, has nothing to fill in and costs as its joints; a loop fills a little.
//!
//! Rows that say again what rows before them say (two joints between the same two bodies) have no pivot of their own. Their part of the answer is zero, which is an answer to the
//! system whenever it has one.

use std::collections::{BTreeMap, BTreeSet};

use rapier3d::prelude::Real;

/// What a row takes of one body's velocity: three linear parts and three angular.
pub(super) type Part = [Real; 6];
type Block = [[Real; 6]; 6];

/// A pivot this small a share of what was first on the diagonal is rounding: the row says what others have said.
const REDUNDANT: Real = 1e-9;

pub(super) struct BlockSystem {
    sizes: Vec<usize>,
    /// The blocks of the lower triangle that are not zero, by (row block, column block).
    blocks: BTreeMap<(usize, usize), Block>,
}

pub(super) struct Factors {
    sizes: Vec<usize>,
    /// For each block, `L` (unit diagonal) and `D` of its own pivot block.
    pivots: Vec<(Block, [Real; 6])>,
    /// For each block, the later blocks it is joined to, and `K_ik D_k^-1` for each.
    below: Vec<Vec<(usize, Block)>>,
}

impl BlockSystem {
    pub(super) fn new(sizes: Vec<usize>) -> Self {
        Self {
            sizes,
            blocks: BTreeMap::new(),
        }
    }

    /// Adds to one entry of the lower triangle (`blocks.0 >= blocks.1`).
    pub(super) fn add(&mut self, blocks: (usize, usize), entry: (usize, usize), value: Real) {
        debug_assert!(blocks.0 >= blocks.1);
        self.blocks.entry(blocks).or_insert([[0.0; 6]; 6])[entry.0][entry.1] += value;
    }

    pub(super) fn factor(mut self) -> Factors {
        let count = self.sizes.len();
        let first_diagonals: Vec<[Real; 6]> = (0..count)
            .map(|block| {
                let diagonal = self.blocks.get(&(block, block));
                std::array::from_fn(|row| diagonal.map_or(0.0, |entries| entries[row][row]))
            })
            .collect();
        let mut later: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); count];
        for &(row, column) in self.blocks.keys() {
            if row > column {
                later[column].insert(row);
            }
        }
        let mut pivots = Vec::with_capacity(count);
        let mut below = Vec::with_capacity(count);
        for pivot in 0..count {
            let size = self.sizes[pivot];
            let diagonal = self.blocks.remove(&(pivot, pivot)).unwrap_or([[0.0; 6]; 6]);
            let factor = factor_one(&diagonal, &first_diagonals[pivot], size);
            let joined: Vec<(usize, Block)> = later[pivot]
                .iter()
                .map(|&row_block| (row_block, self.blocks[&(row_block, pivot)]))
                .collect();
            // `W = K_ik D^-1`: the pivot block is symmetric, so each row of `K_ik` is solved against it.
            let weights: Vec<(usize, Block)> = joined
                .iter()
                .map(|&(row_block, entries)| {
                    let mut weight = entries;
                    for row in weight.iter_mut().take(self.sizes[row_block]) {
                        solve_one(&factor, size, row);
                    }
                    (row_block, weight)
                })
                .collect();
            // What the pivot takes out of the blocks still to be factored: `K_ij -= W_i K_jk^T`.
            for (index, &(row_block, weight)) in weights.iter().enumerate() {
                for &(column_block, entries) in joined.iter().take(index + 1) {
                    if row_block != column_block {
                        later[column_block].insert(row_block);
                    }
                    let target = self
                        .blocks
                        .entry((row_block, column_block))
                        .or_insert([[0.0; 6]; 6]);
                    for row in 0..self.sizes[row_block] {
                        for column in 0..self.sizes[column_block] {
                            for inner in 0..size {
                                target[row][column] -= weight[row][inner] * entries[column][inner];
                            }
                        }
                    }
                }
            }
            pivots.push(factor);
            below.push(weights);
        }
        Factors {
            sizes: self.sizes,
            pivots,
            below,
        }
    }
}

impl Factors {
    /// Solves in place: `values` is the right hand side of each block, and becomes the answer.
    pub(super) fn solve(&self, values: &mut [[Real; 6]]) {
        for (pivot, below) in self.below.iter().enumerate() {
            let known = values[pivot];
            for &(row_block, weight) in below {
                for row in 0..self.sizes[row_block] {
                    for column in 0..self.sizes[pivot] {
                        values[row_block][row] -= weight[row][column] * known[column];
                    }
                }
            }
        }
        for (pivot, value) in values.iter_mut().enumerate() {
            solve_one(&self.pivots[pivot], self.sizes[pivot], value);
        }
        for pivot in (0..self.sizes.len()).rev() {
            for &(row_block, weight) in &self.below[pivot] {
                for column in 0..self.sizes[pivot] {
                    for row in 0..self.sizes[row_block] {
                        values[pivot][column] -= weight[row][column] * values[row_block][row];
                    }
                }
            }
        }
    }
}

/// `L D L^T` of one pivot block; a redundant row has a zero in `D` and nothing below it in `L`.
fn factor_one(matrix: &Block, first_diagonal: &[Real; 6], size: usize) -> (Block, [Real; 6]) {
    let mut lower: Block = [[0.0; 6]; 6];
    let mut diagonal = [0.0; 6];
    for column in 0..size {
        let mut pivot = matrix[column][column];
        for before in 0..column {
            pivot -= lower[column][before] * lower[column][before] * diagonal[before];
        }
        // (Not a number is not enough either.)
        let enough = pivot > REDUNDANT * first_diagonal[column];
        if !enough {
            continue;
        }
        diagonal[column] = pivot;
        for row in column + 1..size {
            let mut value = matrix[row][column];
            for before in 0..column {
                value -= lower[row][before] * lower[column][before] * diagonal[before];
            }
            lower[row][column] = value / pivot;
        }
    }
    (lower, diagonal)
}

fn solve_one((lower, diagonal): &(Block, [Real; 6]), size: usize, values: &mut [Real; 6]) {
    for row in 0..size {
        for before in 0..row {
            values[row] -= lower[row][before] * values[before];
        }
    }
    for row in 0..size {
        values[row] = if diagonal[row] > 0.0 {
            values[row] / diagonal[row]
        } else {
            0.0
        };
    }
    for row in (0..size).rev() {
        for after in row + 1..size {
            values[row] -= lower[after][row] * values[after];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A system built as `J J^T` of joint-like rows, so that it is positive semidefinite: each block's rows take of the "bodies" it names, six numbers each, made from `seed`.
    struct Made {
        sizes: Vec<usize>,
        rows: Vec<Vec<Vec<Real>>>,
    }

    fn made(bodies: &[[usize; 2]], sizes: &[usize], seed: u64) -> Made {
        let width = 6 * (1 + bodies.iter().flatten().copied().max().unwrap_or(0));
        let mut state = seed;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as Real / (1u64 << 31) as Real - 0.5
        };
        let rows = bodies
            .iter()
            .zip(sizes)
            .map(|(pair, &size)| {
                (0..size)
                    .map(|_| {
                        let mut row = vec![0.0; width];
                        for &body in pair {
                            for value in &mut row[6 * body..6 * body + 6] {
                                *value = next();
                            }
                        }
                        row
                    })
                    .collect()
            })
            .collect();
        Made {
            sizes: sizes.to_vec(),
            rows,
        }
    }

    fn dot(first: &[Real], second: &[Real]) -> Real {
        first.iter().zip(second).map(|(a, b)| a * b).sum()
    }

    /// Solves for the right hand side that a known answer gives, and returns the most any row of the system is then out by.
    fn out_by(made: &Made, touches: &[[usize; 2]]) -> Real {
        let count = made.sizes.len();
        let mut system = BlockSystem::new(made.sizes.clone());
        for row_block in 0..count {
            for column_block in 0..=row_block {
                let shared = touches[row_block]
                    .iter()
                    .any(|body| touches[column_block].contains(body));
                if !shared {
                    continue;
                }
                for row in 0..made.sizes[row_block] {
                    for column in 0..made.sizes[column_block] {
                        system.add(
                            (row_block, column_block),
                            (row, column),
                            dot(&made.rows[row_block][row], &made.rows[column_block][column]),
                        );
                    }
                }
            }
        }
        let known = |block: usize, row: usize| (block * 7 + row * 3) as Real % 5.0 - 2.0;
        let times = |answer: &dyn Fn(usize, usize) -> Real, block: usize, row: usize| {
            (0..count)
                .flat_map(|other| (0..made.sizes[other]).map(move |column| (other, column)))
                .map(|(other, column)| {
                    dot(&made.rows[block][row], &made.rows[other][column]) * answer(other, column)
                })
                .sum::<Real>()
        };
        let mut values: Vec<[Real; 6]> = (0..count)
            .map(|block| {
                std::array::from_fn(|row| {
                    if row < made.sizes[block] {
                        times(&known, block, row)
                    } else {
                        0.0
                    }
                })
            })
            .collect();
        let wanted = values.clone();
        system.factor().solve(&mut values);
        let answer = |block: usize, row: usize| values[block][row];
        (0..count)
            .flat_map(|block| (0..made.sizes[block]).map(move |row| (block, row)))
            .map(|(block, row)| (times(&answer, block, row) - wanted[block][row]).abs())
            .fold(0.0, Real::max)
    }

    #[test]
    fn a_chain_of_joints_is_solved() {
        let bodies = [[0, 1], [1, 2], [2, 3], [3, 4], [4, 5]];
        let made = made(&bodies, &[3, 5, 6, 3, 5], 1);
        assert!(out_by(&made, &bodies) < 1e-9, "{}", out_by(&made, &bodies));
    }

    #[test]
    fn joints_that_close_a_loop_and_fill_in_are_solved() {
        let bodies = [[0, 1], [1, 2], [2, 3], [3, 0], [1, 4]];
        let made = made(&bodies, &[3, 3, 3, 3, 5], 2);
        assert!(out_by(&made, &bodies) < 1e-9, "{}", out_by(&made, &bodies));
    }

    #[test]
    fn rows_that_say_again_what_others_say_are_left_out_and_the_system_is_still_solved() {
        // The third joint's rows are the first's, and its second row is its first twice over.
        let bodies = [[0, 1], [1, 2], [0, 1]];
        let mut made = made(&bodies, &[3, 3, 3], 3);
        made.rows[2] = made.rows[0].clone();
        made.rows[0][1] = made.rows[0][0].iter().map(|value| 2.0 * value).collect();
        assert!(out_by(&made, &bodies) < 1e-9, "{}", out_by(&made, &bodies));
    }
}
