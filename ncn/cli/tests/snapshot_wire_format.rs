//! Pins the serialized form of `MetaMerkleSnapshot`.
//!
//! Operators vote on the hash of a snapshot's uncompressed bytes, so every
//! ncn-cli release has to encode the same snapshot to the same bytes. The
//! expected hash was produced by ncn-cli 0.6.0-40200, which serialized through
//! borsh 0.10 and Anchor 0.31.1.

use anchor_lang::prelude::Pubkey;
use cli::{MetaMerkleLeafBundle, MetaMerkleSnapshot};
use ncn_snapshot::{MetaMerkleLeaf, StakeMerkleLeaf};

fn key(seed: u8) -> Pubkey {
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = seed.wrapping_mul(31).wrapping_add(i as u8);
    }
    Pubkey::new_from_array(bytes)
}

#[test]
fn snapshot_hash_matches_previous_release() {
    let snapshot = MetaMerkleSnapshot {
        root: [7u8; 32],
        leaf_bundles: vec![
            MetaMerkleLeafBundle {
                meta_merkle_leaf: MetaMerkleLeaf {
                    voting_wallet: key(1),
                    vote_account: key(2),
                    stake_merkle_root: [3u8; 32],
                    active_stake: 123_456_789_012,
                },
                stake_merkle_leaves: vec![
                    StakeMerkleLeaf {
                        voting_wallet: key(4),
                        stake_account: key(5),
                        active_stake: 1,
                    },
                    StakeMerkleLeaf {
                        voting_wallet: key(6),
                        stake_account: key(7),
                        active_stake: u64::MAX,
                    },
                ],
                proof: Some(vec![[8u8; 32], [9u8; 32]]),
            },
            MetaMerkleLeafBundle {
                meta_merkle_leaf: MetaMerkleLeaf {
                    voting_wallet: Pubkey::default(),
                    vote_account: key(10),
                    stake_merkle_root: [0u8; 32],
                    active_stake: 0,
                },
                stake_merkle_leaves: vec![],
                proof: None,
            },
            MetaMerkleLeafBundle {
                meta_merkle_leaf: MetaMerkleLeaf {
                    voting_wallet: key(11),
                    vote_account: key(12),
                    stake_merkle_root: [13u8; 32],
                    active_stake: 42,
                },
                stake_merkle_leaves: vec![StakeMerkleLeaf {
                    voting_wallet: key(14),
                    stake_account: key(15),
                    active_stake: 42,
                }],
                proof: Some(vec![]),
            },
        ],
        slot: 398_765_432,
    };

    let compressed = snapshot.to_compressed_bytes().unwrap();
    let (_, hash) = MetaMerkleSnapshot::read_from_bytes_with_hash(compressed, true).unwrap();

    assert_eq!(
        hash.to_string(),
        "9EoLxY8YKEEJdFvVqE1rGiNbPjGnDTzTx4ebzVzBUQ17"
    );
}
