//! Builds, sizes, signs and submits the CLI's transactions.
//!
//! Transactions use the v1 wire format (SIMD-0385) unless a signer may not be
//! able to sign it, in which case they fall back to a legacy message. Hardware
//! wallets parse the message they sign, and Ledger's Solana app rejects v1
//! messages before version [`LEDGER_V1_MIN_APP_VERSION`].
//!
//! v1 carries its compute budget in the message config instead of
//! `ComputeBudget` instructions, and an unset limit there budgets zero rather
//! than the runtime default. Every transaction is therefore simulated once with
//! the maximum limits to measure what it uses, then sent with limits sized from
//! that measurement. Legacy transactions get the same compute-unit limit as a
//! `ComputeBudget` instruction.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use solana_compute_budget_interface::ComputeBudgetInstruction;
use solana_hash::Hash;
use solana_instruction::Instruction;
use solana_message::{Message as LegacyMessage, VersionedMessage, v1};
use solana_pubkey::Pubkey;
use solana_rpc_client::nonblocking::rpc_client::RpcClient;
use solana_rpc_client_api::config::RpcSimulateTransactionConfig;
use solana_signature::Signature;
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

/// Largest compute-unit limit a transaction may request.
pub const MAX_COMPUTE_UNIT_LIMIT: u32 = 1_400_000;
/// Largest loaded-accounts data size a transaction may request (64 MiB).
pub const MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT: u32 = 64 * 1024 * 1024;
/// First Ledger Solana app version that can parse, and so sign, a v1 message,
/// as `(major, minor, patch)`.
pub const LEDGER_V1_MIN_APP_VERSION: (u64, u64, u64) = (1, 18, 0);
/// The block cost model charges loaded account data in pages of this size, so
/// headroom up to the next page boundary costs nothing.
const LOADED_ACCOUNTS_DATA_PAGE: u32 = 32 * 1024;
/// Margin over the simulated compute units, covering state that changes between
/// simulation and execution. Keep in sync with `frontend/src/lib/transactionMessage.ts`.
const COMPUTE_UNIT_HEADROOM_PERCENT: u64 = 10;
const SIGNATURE_LEN: usize = 64;
/// Largest legacy transaction, signatures included.
const LEGACY_MAX_TRANSACTION_SIZE: usize = 1232;

/// Interactive signers known to sign v1 messages; see [`allow_v1_signing`].
static V1_INTERACTIVE_SIGNERS: LazyLock<Mutex<HashSet<Pubkey>>> = LazyLock::new(Default::default);

/// Records that the interactive signer `pubkey` can sign v1 messages, so
/// transactions it signs use the v1 format. Interactive signers not recorded
/// here sign legacy transactions; non-interactive signers always sign v1.
pub fn allow_v1_signing(pubkey: Pubkey) {
    V1_INTERACTIVE_SIGNERS.lock().unwrap().insert(pubkey);
}

/// Whether a Ledger running Solana app `version` (`major`, `minor`, `patch`)
/// can sign v1 messages.
pub fn ledger_app_signs_v1(version: (u64, u64, u64)) -> bool {
    version >= LEDGER_V1_MIN_APP_VERSION
}

/// What one simulated run of a transaction consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceUsage {
    pub units_consumed: u64,
    /// Absent when the RPC predates transaction v1.
    pub loaded_accounts_data_size: Option<u32>,
}

/// RPC calls needed to send a transaction. Implemented for the CLI's
/// `RpcClient`; abstracted so routing logic can be tested without a validator.
#[async_trait]
pub trait TransactionRpc {
    /// Fetches a recent blockhash to sign against.
    async fn latest_blockhash(&self) -> Result<Hash>;

    /// Simulates `transaction` without verifying its signatures and reports
    /// what it consumed. Fails, including the program logs, if the simulation
    /// fails.
    async fn simulate(&self, transaction: &VersionedTransaction) -> Result<ResourceUsage>;

    /// Submits `transaction` and waits until it is confirmed.
    async fn send_and_confirm(&self, transaction: &VersionedTransaction) -> Result<Signature>;
}

#[async_trait]
impl TransactionRpc for RpcClient {
    async fn latest_blockhash(&self) -> Result<Hash> {
        self.get_latest_blockhash()
            .await
            .context("failed to fetch latest blockhash")
    }

    async fn simulate(&self, transaction: &VersionedTransaction) -> Result<ResourceUsage> {
        let result = self
            .simulate_transaction_with_config(
                transaction,
                RpcSimulateTransactionConfig {
                    sig_verify: false,
                    replace_recent_blockhash: false,
                    commitment: Some(self.commitment()),
                    ..RpcSimulateTransactionConfig::default()
                },
            )
            .await
            .context("failed to simulate transaction")?
            .value;
        if let Some(err) = result.err {
            let logs = result.logs.unwrap_or_default().join("\n");
            bail!("Transaction simulation failed: {err}\n{logs}");
        }
        let units_consumed = result
            .units_consumed
            .ok_or_else(|| anyhow!("simulation response has no unitsConsumed"))?;
        Ok(ResourceUsage {
            units_consumed,
            loaded_accounts_data_size: result.loaded_accounts_data_size,
        })
    }

    async fn send_and_confirm(&self, transaction: &VersionedTransaction) -> Result<Signature> {
        self.send_and_confirm_transaction(transaction)
            .await
            .context("failed to send transaction")
    }
}

/// The wire format of a transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    V1,
    Legacy,
}

impl Format {
    /// The format every one of `signers` can sign.
    fn for_signers(signers: &[&dyn Signer]) -> Self {
        let v1_interactive = V1_INTERACTIVE_SIGNERS.lock().unwrap();
        if signers
            .iter()
            .all(|signer| !signer.is_interactive() || v1_interactive.contains(&signer.pubkey()))
        {
            Self::V1
        } else {
            Self::Legacy
        }
    }
}

/// Compute-unit and loaded-accounts-data limits for a transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResourceLimits {
    compute_units: u32,
    loaded_accounts_data_size: u32,
}

impl ResourceLimits {
    const MAX: Self = Self {
        compute_units: MAX_COMPUTE_UNIT_LIMIT,
        loaded_accounts_data_size: MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT,
    };
}

/// Sends `instructions` as one transaction paid for by `signers[0]` and waits
/// for confirmation.
///
/// The transaction is simulated first to size its resource limits.
/// `compute_unit_limit` replaces the simulated compute-unit limit, for
/// instructions whose cost can grow between simulation and execution.
/// `instructions` must not contain `ComputeBudget` instructions; the limits are
/// set here.
///
/// The transaction is v1 unless an interactive signer has not been recorded
/// with [`allow_v1_signing`], in which case it is legacy.
pub async fn send_instructions<R: TransactionRpc + ?Sized>(
    rpc: &R,
    instructions: &[Instruction],
    signers: &[&dyn Signer],
    compute_unit_limit: Option<u32>,
) -> Result<Signature> {
    let payer = signers
        .first()
        .ok_or_else(|| anyhow!("a transaction needs a fee payer"))?
        .pubkey();
    let format = Format::for_signers(signers);
    let blockhash = rpc.latest_blockhash().await?;

    let draft = compile_message(
        format,
        &payer,
        instructions,
        &blockhash,
        ResourceLimits::MAX,
    )?;
    let usage = rpc.simulate(&unsigned(draft)).await?;
    if format == Format::V1 && usage.loaded_accounts_data_size.is_none() {
        // Without the measured size there is nothing to set the v1 limit
        // from, and an unset limit fails every transaction.
        bail!("the RPC did not report loadedAccountsDataSize; it must support transaction v1");
    }

    let message = compile_message(
        format,
        &payer,
        instructions,
        &blockhash,
        resource_limits(usage, compute_unit_limit),
    )?;
    let transaction = sign(message, signers)?;
    rpc.send_and_confirm(&transaction).await
}

/// Compiles `instructions` into a `format` message paid for by `payer`, with
/// `limits`. A legacy message gets the compute-unit limit as a leading
/// `ComputeBudget` instruction and keeps the default loaded-data limit.
fn compile_message(
    format: Format,
    payer: &Pubkey,
    instructions: &[Instruction],
    blockhash: &Hash,
    limits: ResourceLimits,
) -> Result<VersionedMessage> {
    if instructions
        .iter()
        .any(|ix| ix.program_id == solana_sdk_ids::compute_budget::ID)
    {
        bail!("ComputeBudget instructions are set by the sender; leave them out");
    }
    let (message, max_size) = match format {
        Format::V1 => {
            let config = v1::TransactionConfig::empty()
                .with_compute_unit_limit(limits.compute_units)
                .with_loaded_accounts_data_size_limit(limits.loaded_accounts_data_size);
            let message =
                v1::Message::try_compile_with_config(payer, instructions, *blockhash, config)
                    .map_err(|err| anyhow!("failed to compile transaction: {err}"))?;
            message
                .validate()
                .map_err(|err| anyhow!("invalid transaction: {err}"))?;
            (VersionedMessage::V1(message), v1::MAX_TRANSACTION_SIZE)
        }
        Format::Legacy => {
            let instructions: Vec<_> = std::iter::once(
                ComputeBudgetInstruction::set_compute_unit_limit(limits.compute_units),
            )
            .chain(instructions.iter().cloned())
            .collect();
            let message = LegacyMessage::new_with_blockhash(&instructions, Some(payer), blockhash);
            (
                VersionedMessage::Legacy(message),
                LEGACY_MAX_TRANSACTION_SIZE,
            )
        }
    };
    let size = transaction_size(&message);
    if size > max_size {
        bail!("transaction is {size} bytes, over the {max_size} byte limit");
    }
    Ok(message)
}

/// Serialized size of a transaction carrying `message`, signatures included.
fn transaction_size(message: &VersionedMessage) -> usize {
    let signatures = usize::from(message.header().num_required_signatures);
    let signature_count_prefix = match message {
        // v1 writes a fixed signature array; the others prefix a compact length.
        VersionedMessage::V1(_) => 0,
        _ => 1,
    };
    message.serialize().len() + signature_count_prefix + SIGNATURE_LEN * signatures
}

/// The limits to send a transaction with, given what its simulation used.
/// Compute units get headroom; loaded data is rounded up past the next page
/// boundary, since accounts created between simulation and execution add to it.
fn resource_limits(usage: ResourceUsage, compute_unit_limit: Option<u32>) -> ResourceLimits {
    let compute_units = compute_unit_limit.unwrap_or_else(|| {
        let with_headroom =
            (usage.units_consumed * (100 + COMPUTE_UNIT_HEADROOM_PERCENT)).div_ceil(100);
        u32::try_from(with_headroom).unwrap_or(u32::MAX)
    });
    let loaded_accounts_data_size =
        usage
            .loaded_accounts_data_size
            .map_or(MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT, |size| {
                (size / LOADED_ACCOUNTS_DATA_PAGE)
                    .saturating_add(1)
                    .saturating_mul(LOADED_ACCOUNTS_DATA_PAGE)
            });
    ResourceLimits {
        compute_units: compute_units.min(MAX_COMPUTE_UNIT_LIMIT),
        loaded_accounts_data_size: loaded_accounts_data_size
            .min(MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT),
    }
}

/// Signs `message` with `signers`, which must cover its required signers and
/// may repeat one.
fn sign(message: VersionedMessage, signers: &[&dyn Signer]) -> Result<VersionedTransaction> {
    let required =
        &message.static_account_keys()[..usize::from(message.header().num_required_signatures)];
    if let Some(extra) = signers
        .iter()
        .map(|signer| signer.pubkey())
        .find(|key| !required.contains(key))
    {
        bail!("failed to sign transaction: {extra} is not a signer of this transaction");
    }
    let message_bytes = message.serialize();
    let signatures = required
        .iter()
        .map(|key| {
            let signer = signers
                .iter()
                .find(|signer| signer.pubkey() == *key)
                .ok_or_else(|| anyhow!("failed to sign transaction: missing signer {key}"))?;
            signer
                .try_sign_message(&message_bytes)
                .map_err(|err| anyhow!("failed to sign transaction: {err}"))
        })
        .collect::<Result<_>>()?;
    Ok(VersionedTransaction {
        signatures,
        message,
    })
}

/// `message` with placeholder signatures, for simulating without signature
/// verification.
fn unsigned(message: VersionedMessage) -> VersionedTransaction {
    VersionedTransaction {
        signatures: vec![
            Signature::default();
            usize::from(message.header().num_required_signatures)
        ],
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_instruction::AccountMeta;
    use solana_keypair::Keypair;
    use solana_signer::SignerError;

    fn write_instruction(payer: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(
            Pubkey::new_unique(),
            &[1, 2, 3],
            vec![
                AccountMeta::new(*payer, true),
                AccountMeta::new(Pubkey::new_unique(), false),
            ],
        )
    }

    /// A software key that reports itself interactive, as a hardware wallet does.
    struct HardwareWallet(Keypair);

    impl Signer for HardwareWallet {
        fn try_pubkey(&self) -> Result<Pubkey, SignerError> {
            self.0.try_pubkey()
        }

        fn try_sign_message(&self, message: &[u8]) -> Result<Signature, SignerError> {
            self.0.try_sign_message(message)
        }

        fn is_interactive(&self) -> bool {
            true
        }
    }

    fn usage() -> ResourceUsage {
        ResourceUsage {
            units_consumed: 10_000,
            loaded_accounts_data_size: Some(40_000),
        }
    }

    #[test]
    fn signed_transaction_is_v1_wire_format_with_measured_limits() {
        let payer = Keypair::new();
        let blockhash = Hash::new_unique();
        let message = compile_message(
            Format::V1,
            &payer.pubkey(),
            &[write_instruction(&payer.pubkey())],
            &blockhash,
            resource_limits(usage(), None),
        )
        .unwrap();
        let transaction = sign(message, &[&payer]).unwrap();
        let wire = wincode::serialize(&transaction).unwrap();

        // The version byte leads a v1 transaction; signatures trail the message.
        assert_eq!(wire[0], v1::V1_PREFIX);
        assert_eq!(wire.len(), transaction_size(&transaction.message));
        let (message_bytes, signature) = wire.split_at(wire.len() - SIGNATURE_LEN);
        assert_eq!(signature, transaction.signatures[0].as_ref());
        assert!(transaction.verify_with_results().into_iter().all(|ok| ok));
        assert_eq!(message_bytes, transaction.message.serialize());

        let VersionedMessage::V1(message) = &transaction.message else {
            panic!("expected a v1 message");
        };
        assert_eq!(message.config.compute_unit_limit, Some(11_000));
        assert_eq!(
            message.config.loaded_accounts_data_size_limit,
            Some(64 * 1024)
        );
        assert_eq!(message.config.priority_fee, None);
        assert_eq!(*transaction.message.recent_blockhash(), blockhash);
        assert_eq!(transaction.message.static_account_keys()[0], payer.pubkey());
    }

    #[test]
    fn legacy_transaction_sets_compute_unit_limit_by_instruction() {
        let payer = Keypair::new();
        let ix = write_instruction(&payer.pubkey());
        let message = compile_message(
            Format::Legacy,
            &payer.pubkey(),
            &[ix.clone()],
            &Hash::new_unique(),
            resource_limits(usage(), None),
        )
        .unwrap();
        let transaction = sign(message, &[&payer]).unwrap();
        let wire = wincode::serialize(&transaction).unwrap();

        // A legacy transaction leads with its signature count, not a version byte.
        assert_eq!(wire[0], 1);
        assert_eq!(wire.len(), transaction_size(&transaction.message));
        assert!(transaction.verify_with_results().into_iter().all(|ok| ok));

        let VersionedMessage::Legacy(message) = &transaction.message else {
            panic!("expected a legacy message");
        };
        let keys = &message.account_keys;
        let compute_budget = &message.instructions[0];
        assert_eq!(
            keys[usize::from(compute_budget.program_id_index)],
            solana_sdk_ids::compute_budget::ID
        );
        assert_eq!(
            compute_budget.data,
            ComputeBudgetInstruction::set_compute_unit_limit(11_000).data
        );
        assert_eq!(message.instructions[1].data, ix.data);
    }

    #[test]
    fn hardware_wallets_sign_legacy_until_allowed_v1() {
        let keypair = Keypair::new();
        let wallet = HardwareWallet(Keypair::new());
        assert_eq!(Format::for_signers(&[&keypair]), Format::V1);
        // One signer that may not parse v1 holds the whole transaction to legacy.
        assert_eq!(Format::for_signers(&[&keypair, &wallet]), Format::Legacy);

        allow_v1_signing(wallet.pubkey());
        assert_eq!(Format::for_signers(&[&keypair, &wallet]), Format::V1);
    }

    #[test]
    fn ledger_app_v1_support_starts_at_1_18_0() {
        assert!(!ledger_app_signs_v1((1, 17, 9)));
        assert!(ledger_app_signs_v1((1, 18, 0)));
        assert!(ledger_app_signs_v1((2, 0, 0)));
    }

    #[test]
    fn explicit_compute_unit_limit_overrides_simulation_and_is_capped() {
        let usage = ResourceUsage {
            units_consumed: 10_000,
            loaded_accounts_data_size: Some(64 * 1024),
        };
        let limits = resource_limits(usage, Some(250_000));
        assert_eq!(limits.compute_units, 250_000);
        // Exactly on a page boundary still leaves a page of headroom.
        assert_eq!(limits.loaded_accounts_data_size, 96 * 1024);

        let limits = resource_limits(usage, Some(u32::MAX));
        assert_eq!(limits.compute_units, MAX_COMPUTE_UNIT_LIMIT);
    }

    #[test]
    fn compute_budget_instructions_are_rejected() {
        let payer = Pubkey::new_unique();
        for format in [Format::V1, Format::Legacy] {
            let err = compile_message(
                format,
                &payer,
                &[
                    ComputeBudgetInstruction::set_compute_unit_limit(200_000),
                    write_instruction(&payer),
                ],
                &Hash::new_unique(),
                ResourceLimits::MAX,
            )
            .unwrap_err();
            assert!(err.to_string().contains("ComputeBudget"), "{err}");
        }
    }
}
