//! Tables by node.
//!
//! Asked for several times per node each time the page is styled, laid out or
//! walked by a script: the hashing of the standard library, made for long
//! texts that an attacker chooses, costs more there than the rest of the
//! question. A node is one number, which this crate gives.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};

use crate::NodeId;

/// What some nodes have.
pub(crate) type NodeTable<V> = HashMap<NodeId, V, Seeded>;

/// Some of the nodes.
pub(crate) type NodeSet = HashSet<NodeId, Seeded>;

/// Hashing of a number, with a seed drawn at random for each table: a page
/// that chooses which nodes it puts in one cannot tell which ones collide.
#[derive(Clone, Debug)]
pub(crate) struct Seeded(u64);

impl Default for Seeded {
    fn default() -> Self {
        Self(RandomState::new().hash_one(0_u8))
    }
}

impl BuildHasher for Seeded {
    type Hasher = Folded;

    fn build_hasher(&self) -> Folded {
        Folded(self.0)
    }
}

/// State of one hashing.
#[derive(Debug)]
pub(crate) struct Folded(u64);

impl Folded {
    fn mix(&mut self, number: u64) {
        /// The fraction of the golden ratio.
        const FACTOR: u64 = 0x9e37_79b9_7f4a_7c15;
        let number = self.0 ^ number;
        let high = (u128::from(number) * u128::from(FACTOR)) >> 64;
        self.0 = number.wrapping_mul(FACTOR) ^ u64::try_from(high).unwrap_or(0);
    }
}

impl Hasher for Folded {
    fn write_u32(&mut self, number: u32) {
        self.mix(u64::from(number));
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.mix(u64::from(*byte));
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::hash::BuildHasher;

    use super::Seeded;

    /// Nodes in a row, and nodes at a regular distance from each other, do
    /// not fall in the same places of a table.
    #[test]
    fn neighbours_and_multiples_are_spread() {
        let seeded = Seeded::default();
        for step in [1_u32, 2, 64, 1024, 65_536] {
            let numbers = (0..4096_u32).map(|n| n.wrapping_mul(step));
            let hashes: Vec<u64> = numbers.map(|n| seeded.hash_one(n)).collect();
            let low: HashSet<u64> = hashes.iter().map(|hash| hash % 4096).collect();
            let high: HashSet<u64> = hashes.iter().map(|hash| hash >> 57).collect();
            // Drawn at random, 4096 numbers take about 2589 places of 4096.
            assert!(low.len() > 2000, "step {step}: {} places", low.len());
            assert!(high.len() > 64, "step {step}: {} tags", high.len());
        }
    }
}
