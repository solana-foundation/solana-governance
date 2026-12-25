//! Regression tests for Apex SOLA5-203. `get_bank_from_ledger` used to replay
//! with signature verification off, so a block carrying a transaction with a
//! forged signature executed and its effects were written into the governance
//! stake snapshot.

use std::{
    path::Path,
    sync::{atomic::AtomicBool, Arc},
};

use agave_snapshots::{paths::full_snapshot_archives_iter, snapshot_config::SnapshotConfig};
use ncn_ledger::ledger_utils::{get_bank_from_ledger, LedgerUtilsError};
use solana_entry::entry::{create_ticks, next_entry_mut};
use solana_keypair::Keypair;
use solana_ledger::{
    bank_forks_utils,
    blockstore::Blockstore,
    blockstore_processor::ProcessOptions,
    create_new_tmp_ledger_auto_delete,
    shred::{ProcessShredsStats, Shredder},
};
use solana_pubkey::Pubkey;
use solana_runtime::{
    bank::Bank,
    genesis_utils::{
        bootstrap_validator_stake_lamports, create_genesis_config_with_tower_leader,
        GenesisConfigInfo,
    },
    snapshot_bank_utils,
};
use solana_signer::Signer;
use tempfile::TempDir;

const TRANSFER_LAMPORTS: u64 = 1_000;
const TARGET_SLOT: u64 = 1;

/// A ledger with a full snapshot archive at slot 0 and one transfer in slot 1.
struct ReplayFixture {
    ledger_dir: TempDir,
    snapshots_dir: TempDir,
    accounts_dir: TempDir,
    output_dir: TempDir,
    recipient: Pubkey,
}

impl ReplayFixture {
    /// Builds the ledger. When `forge_signature` is set, the slot 1 transfer
    /// carries an all-zero signature in place of the mint's real one.
    fn new(forge_signature: bool) -> Self {
        // These shreds contain Tower PoH ticks. Agave 4.5 defaults to Alpenglow at genesis.
        let GenesisConfigInfo {
            mut genesis_config,
            mint_keypair,
            ..
        } = create_genesis_config_with_tower_leader(
            1_000_000_000,
            &Pubkey::new_unique(),
            bootstrap_validator_stake_lamports(),
        );
        // Tick-level PoH checks only run when the genesis config sets a tick rate.
        genesis_config.poh_config.hashes_per_tick = Some(12);
        let (ledger_dir, mut last_entry_hash) = create_new_tmp_ledger_auto_delete!(&genesis_config);
        let blockstore = Blockstore::open(ledger_dir.path()).unwrap();

        let snapshots_dir = TempDir::new().unwrap();
        write_genesis_snapshot(&genesis_config, &blockstore, snapshots_dir.path());

        let recipient = Keypair::new().pubkey();
        let mut transfer = solana_system_transaction::transfer(
            &mint_keypair,
            &recipient,
            TRANSFER_LAMPORTS,
            genesis_config.hash(),
        );
        if forge_signature {
            transfer.signatures[0] = Default::default();
        }

        let hashes_per_tick = genesis_config.poh_config.hashes_per_tick.unwrap();
        let mut entries = vec![next_entry_mut(&mut last_entry_hash, 1, vec![transfer])];
        entries.push(next_entry_mut(
            &mut last_entry_hash,
            hashes_per_tick - 1,
            vec![],
        ));
        entries.extend(create_ticks(
            genesis_config.ticks_per_slot - 1,
            hashes_per_tick,
            last_entry_hash,
        ));

        let parent_block_id = blockstore
            .get_last_shred_merkle_root(0)
            .unwrap()
            .expect("slot 0 is complete");
        let shreds = Shredder::new(TARGET_SLOT, 0, 0, 0)
            .unwrap()
            .make_merkle_shreds_from_entries(
                &Keypair::new(),
                &entries,
                true, // is_last_in_slot
                parent_block_id,
                0, // next_shred_index
                0, // next_code_index
                &mut ProcessShredsStats::default(),
            );
        blockstore.insert_shreds(shreds, true).unwrap();

        Self {
            ledger_dir,
            snapshots_dir,
            accounts_dir: TempDir::new().unwrap(),
            output_dir: TempDir::new().unwrap(),
            recipient,
        }
    }

    /// Replays the ledger to slot 1 through the operator CLI's snapshot path.
    fn replay(&self) -> Result<Arc<Bank>, LedgerUtilsError> {
        get_bank_from_ledger(
            "test-operator".to_string(),
            self.ledger_dir.path(),
            vec![self.accounts_dir.path().to_path_buf()],
            self.snapshots_dir.path().to_path_buf(),
            self.snapshots_dir.path().to_path_buf(),
            &TARGET_SLOT,
            true, // save_snapshot
            self.output_dir.path().to_path_buf(),
            "localnet",
        )
    }

    fn saved_archive_count(&self) -> usize {
        full_snapshot_archives_iter(self.output_dir.path()).count()
    }
}

/// Processes slot 0 from genesis and writes it as a full snapshot archive.
fn write_genesis_snapshot(
    genesis_config: &solana_genesis_config::GenesisConfig,
    blockstore: &Blockstore,
    snapshots_dir: &Path,
) {
    let accounts_dir = TempDir::new().unwrap();
    let bank_snapshots_dir = TempDir::new().unwrap();
    let (bank_forks, _) = bank_forks_utils::load_bank_forks_from_genesis(
        genesis_config,
        blockstore,
        vec![accounts_dir.path().to_path_buf()],
        &ProcessOptions {
            run_verification: true,
            ..ProcessOptions::default()
        },
        None,
        None,
        None,
        Arc::new(AtomicBool::new(false)),
    )
    .unwrap();
    let bank = bank_forks.read().unwrap().root_bank();
    bank.squash();
    bank.force_flush_accounts_cache();
    snapshot_bank_utils::bank_to_full_snapshot_archive(
        &SnapshotConfig {
            full_snapshot_archives_dir: snapshots_dir.to_path_buf(),
            incremental_snapshot_archives_dir: snapshots_dir.to_path_buf(),
            bank_snapshots_dir: bank_snapshots_dir.path().to_path_buf(),
            // Registered io_uring buffers need a memlock limit most dev and CI
            // hosts don't grant.
            use_registered_io_uring_buffers: false,
            ..SnapshotConfig::new_load_only()
        },
        &bank,
    )
    .unwrap();
}

#[test]
fn replay_snapshots_a_validly_signed_block() {
    let fixture = ReplayFixture::new(false);

    let bank = fixture.replay().expect("valid block replays");

    assert_eq!(bank.slot(), TARGET_SLOT);
    assert_eq!(bank.get_balance(&fixture.recipient), TRANSFER_LAMPORTS);
    assert_eq!(fixture.saved_archive_count(), 1);
}

#[test]
fn replay_rejects_a_block_with_a_forged_signature() {
    let fixture = ReplayFixture::new(true);

    let err = fixture.replay().unwrap_err();

    assert!(
        matches!(
            err,
            LedgerUtilsError::BankSlotMismatch {
                expected: TARGET_SLOT,
                found: 0
            }
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(fixture.saved_archive_count(), 0);
}
