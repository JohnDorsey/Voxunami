//! The planner as it was before the Thanksgiving demo made it do less work (the comments are in [`super`]): what [`super::plan_swaps`], [`super::refinements`] and
//! [`super::plan_progressive_swaps`] must still give, to the order of every list. This stays as it was written.

use std::collections::{HashMap, HashSet};

use region_octree::BrickCube;

use super::{Refinement, Swap, order};

fn holder(cube: BrickCube, set: &HashSet<BrickCube>, highest_level: u8) -> Option<BrickCube> {
    (cube.level() + 1..=highest_level)
        .map(|level| BrickCube::containing(cube.origin(), level))
        .find(|candidate| set.contains(candidate))
}

pub(super) fn plan_swaps(
    shown: &HashSet<BrickCube>,
    wanted: &HashSet<BrickCube>,
    ready: impl Fn(BrickCube) -> bool,
) -> Vec<Swap> {
    let going: HashSet<BrickCube> = shown.difference(wanted).copied().collect();
    let coming: HashSet<BrickCube> = wanted.difference(shown).copied().collect();
    let highest = |set: &HashSet<BrickCube>| set.iter().map(|cube| cube.level()).max().unwrap_or(0);
    let (highest_going, highest_coming) = (highest(&going), highest(&coming));

    let mut groups: HashMap<BrickCube, Swap> = HashMap::new();
    for &cube in &going {
        let name = holder(cube, &coming, highest_coming).unwrap_or(cube);
        groups
            .entry(name)
            .or_insert_with(|| Swap {
                remove: Vec::new(),
                add: Vec::new(),
            })
            .remove
            .push(cube);
    }
    for &cube in &coming {
        let name = holder(cube, &going, highest_going).unwrap_or(cube);
        groups
            .entry(name)
            .or_insert_with(|| Swap {
                remove: Vec::new(),
                add: Vec::new(),
            })
            .add
            .push(cube);
    }

    let mut chosen: Vec<(BrickCube, Swap)> = groups
        .into_iter()
        .filter(|(_, swap)| swap.add.iter().all(|&cube| ready(cube)))
        .collect();
    chosen.sort_by_key(|(name, _)| order(name));
    chosen
        .into_iter()
        .map(|(_, mut swap)| {
            swap.remove.sort_by_key(order);
            swap.add.sort_by_key(order);
            swap
        })
        .collect()
}

pub(super) fn refinements(
    shown: &HashSet<BrickCube>,
    wanted: &HashSet<BrickCube>,
) -> Vec<Refinement> {
    let going: HashSet<BrickCube> = shown.difference(wanted).copied().collect();
    let highest_going = going.iter().map(|cube| cube.level()).max().unwrap_or(0);
    let mut found: HashMap<BrickCube, Vec<BrickCube>> = HashMap::new();
    for &cube in wanted.difference(shown) {
        if let Some(holder) = holder(cube, &going, highest_going) {
            found.entry(holder).or_default().push(cube);
        }
    }
    let mut found: Vec<Refinement> = found
        .into_iter()
        .map(|(going, mut coming)| {
            coming.sort_by_key(order);
            Refinement { going, coming }
        })
        .collect();
    found.sort_by_key(|refinement| order(&refinement.going));
    found
}

pub(super) fn plan_progressive_swaps(
    shown: &HashSet<BrickCube>,
    wanted: &HashSet<BrickCube>,
    ready: impl Fn(BrickCube) -> bool,
) -> Vec<Swap> {
    let mut swaps = plan_swaps(shown, wanted, &ready);
    let changed: HashSet<BrickCube> = swaps
        .iter()
        .flat_map(|swap| swap.remove.iter().copied())
        .collect();
    for refinement in refinements(shown, wanted) {
        let level = refinement.going.level();
        let steps_between = refinement
            .coming
            .iter()
            .any(|cube| cube.level() + 1 < level);
        if level < 2 || !steps_between || changed.contains(&refinement.going) {
            continue;
        }
        let mut by_half: HashMap<BrickCube, Vec<BrickCube>> = HashMap::new();
        for &cube in &refinement.coming {
            by_half
                .entry(BrickCube::containing(cube.origin(), level - 1))
                .or_default()
                .push(cube);
        }
        let mut add: Vec<BrickCube> = Vec::new();
        let mut possible = true;
        for (half, coming) in by_half {
            if coming.iter().all(|&cube| ready(cube)) {
                add.extend(coming);
            } else if ready(half) {
                add.push(half);
            } else {
                possible = false;
                break;
            }
        }
        if possible {
            add.sort_by_key(order);
            swaps.push(Swap {
                remove: vec![refinement.going],
                add,
            });
        }
    }
    swaps
}
