//! Builds, sizes, signs and submits transactions in the v1 wire format (SIMD-0385).
//!
//! v1 carries its compute budget and priority fee in the message config instead
//! of `ComputeBudget` instructions, and an unset limit there budgets zero
//! rather than the runtime default. Every transaction is therefore simulated
//! once with the maximum limits to measure what it uses, then sent with limits
//! sized from that measurement.

use anyhow::{anyhow, bail, Context, Result};
use solana_message::{v1, VersionedMessage};
use solana_rpc_client::rpc_client::RpcClient;
use solana_rpc_client_api::config::RpcSimulateTransactionConfig;
use solana_sdk::{hash::Hash, instruction::Instruction, pubkey::Pubkey, signature::Signature};
use solana_signer::Signer;
use solana_transaction::versioned::VersionedTransaction;

/// Largest compute-unit limit a transaction may request.
pub const MAX_COMPUTE_UNIT_LIMIT: u32 = 1_400_000;
/// Largest loaded-accounts data size a transaction may request (64 MiB).
pub const MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT: u32 = 64 * 1024 * 1024;
/// The block cost model charges loaded account data in pages of this size, so
/// headroom up to the next page boundary costs nothing.
const LOADED_ACCOUNTS_DATA_PAGE: u32 = 32 * 1024;
/// Margin over the simulated compute units, covering state that changes between
/// simulation and execution. Keep in sync with `svmgov/cli/src/utils/transaction.rs`.
const COMPUTE_UNIT_HEADROOM_PERCENT: u64 = 10;
const MICRO_LAMPORTS_PER_LAMPORT: u128 = 1_000_000;
const SIGNATURE_LEN: usize = 64;

/// What one simulated run of a transaction consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResourceUsage {
    units_consumed: u64,
    loaded_accounts_data_size: u32,
}

/// Sends `instructions` as one v1 transaction paid for by `payer`, signed by
/// `signers`, and waits for confirmation.
///
/// The transaction is simulated first to size its compute-unit and
/// loaded-accounts-data limits. `micro_lamports`, a price per compute unit,
/// becomes the transaction's priority fee over its compute-unit limit.
/// `instructions` must not contain `ComputeBudget` instructions: they do
/// nothing in a v1 transaction.
pub fn send_instructions(
    rpc: &RpcClient,
    payer: &Pubkey,
    instructions: &[Instruction],
    signers: &[&dyn Signer],
    micro_lamports: Option<u64>,
) -> Result<Signature> {
    let blockhash = rpc
        .get_latest_blockhash()
        .context("failed to fetch latest blockhash")?;

    let draft = compile_message(
        payer,
        instructions,
        &blockhash,
        v1::TransactionConfig::empty()
            .with_compute_unit_limit(MAX_COMPUTE_UNIT_LIMIT)
            .with_loaded_accounts_data_size_limit(MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT),
    )?;
    let usage = simulate(rpc, &unsigned(draft))?;

    let message = compile_message(
        payer,
        instructions,
        &blockhash,
        transaction_config(usage, micro_lamports),
    )?;
    let transaction = sign(message, signers)?;
    rpc.send_and_confirm_transaction(&transaction)
        .context("failed to send transaction")
}

/// Simulates `transaction` without verifying its signatures and reports what it
/// consumed. Fails, including the program logs, if the simulation fails.
fn simulate(rpc: &RpcClient, transaction: &VersionedTransaction) -> Result<ResourceUsage> {
    let result = rpc
        .simulate_transaction_with_config(
            transaction,
            RpcSimulateTransactionConfig {
                sig_verify: false,
                replace_recent_blockhash: false,
                commitment: Some(rpc.commitment()),
                ..RpcSimulateTransactionConfig::default()
            },
        )
        .context("failed to simulate transaction")?
        .value;
    if let Some(err) = result.err {
        let logs = result.logs.unwrap_or_default().join("\n");
        bail!("Transaction simulation failed: {err}\n{logs}");
    }
    let units_consumed = result
        .units_consumed
        .ok_or_else(|| anyhow!("simulation response has no unitsConsumed"))?;
    // Without the measured size there is nothing to set the v1 limit from, and
    // an unset limit fails every transaction.
    let loaded_accounts_data_size = result.loaded_accounts_data_size.ok_or_else(|| {
        anyhow!("the RPC did not report loadedAccountsDataSize; it must support transaction v1")
    })?;
    Ok(ResourceUsage {
        units_consumed,
        loaded_accounts_data_size,
    })
}

/// Compiles `instructions` into a v1 message paid for by `payer`.
fn compile_message(
    payer: &Pubkey,
    instructions: &[Instruction],
    blockhash: &Hash,
    config: v1::TransactionConfig,
) -> Result<v1::Message> {
    if instructions
        .iter()
        .any(|ix| ix.program_id == solana_sdk_ids::compute_budget::ID)
    {
        bail!("ComputeBudget instructions have no effect in a v1 transaction; set its config");
    }
    let message = v1::Message::try_compile_with_config(payer, instructions, *blockhash, config)
        .map_err(|err| anyhow!("failed to compile transaction: {err}"))?;
    message
        .validate()
        .map_err(|err| anyhow!("invalid transaction: {err}"))?;
    let size = message.size() + SIGNATURE_LEN * usize::from(message.header.num_required_signatures);
    if size > v1::MAX_TRANSACTION_SIZE {
        bail!(
            "transaction is {size} bytes, over the {} byte limit",
            v1::MAX_TRANSACTION_SIZE
        );
    }
    Ok(message)
}

/// The config to send a transaction with, given what its simulation used.
/// Compute units get headroom; loaded data is rounded up past the next page
/// boundary, since accounts created between simulation and execution add to it.
/// `micro_lamports` per compute unit becomes the total priority fee, rounded up.
fn transaction_config(usage: ResourceUsage, micro_lamports: Option<u64>) -> v1::TransactionConfig {
    let with_headroom =
        (usage.units_consumed * (100 + COMPUTE_UNIT_HEADROOM_PERCENT)).div_ceil(100);
    let compute_unit_limit = u32::try_from(with_headroom)
        .unwrap_or(u32::MAX)
        .min(MAX_COMPUTE_UNIT_LIMIT);
    let loaded_accounts_data_size = (usage.loaded_accounts_data_size / LOADED_ACCOUNTS_DATA_PAGE)
        .saturating_add(1)
        .saturating_mul(LOADED_ACCOUNTS_DATA_PAGE)
        .min(MAX_LOADED_ACCOUNTS_DATA_SIZE_LIMIT);
    let config = v1::TransactionConfig::empty()
        .with_compute_unit_limit(compute_unit_limit)
        .with_loaded_accounts_data_size_limit(loaded_accounts_data_size);
    match micro_lamports {
        Some(price) => {
            let fee = (u128::from(price) * u128::from(compute_unit_limit))
                .div_ceil(MICRO_LAMPORTS_PER_LAMPORT);
            config.with_priority_fee(u64::try_from(fee).unwrap_or(u64::MAX))
        }
        None => config,
    }
}

/// Signs `message` with `signers`, which must cover its required signers and
/// may repeat one.
fn sign(message: v1::Message, signers: &[&dyn Signer]) -> Result<VersionedTransaction> {
    let message = VersionedMessage::V1(message);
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
fn unsigned(message: v1::Message) -> VersionedTransaction {
    VersionedTransaction {
        signatures: vec![Signature::default(); usize::from(message.header.num_required_signatures)],
        message: VersionedMessage::V1(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_keypair::Keypair;
    use solana_sdk::instruction::AccountMeta;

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

    fn usage() -> ResourceUsage {
        ResourceUsage {
            units_consumed: 10_000,
            loaded_accounts_data_size: 40_000,
        }
    }

    #[test]
    fn signed_transaction_is_v1_with_measured_limits() {
        let payer = Keypair::new();
        let blockhash = Hash::new_unique();
        let message = compile_message(
            &payer.pubkey(),
            &[write_instruction(&payer.pubkey())],
            &blockhash,
            transaction_config(usage(), None),
        )
        .unwrap();
        let transaction = sign(message, &[&payer]).unwrap();

        // The version byte leads a v1 message.
        assert_eq!(transaction.message.serialize()[0], v1::V1_PREFIX);
        assert!(transaction.signatures[0]
            .verify(payer.pubkey().as_ref(), &transaction.message.serialize()));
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
    }

    #[test]
    fn micro_lamports_become_a_total_priority_fee_over_the_limit() {
        // 11_000 CU at 1_000 micro-lamports each is 11 lamports.
        let config = transaction_config(usage(), Some(1_000));
        assert_eq!(config.priority_fee, Some(11));
        // A fractional lamport rounds up, so a price is never dropped to zero.
        let config = transaction_config(usage(), Some(1));
        assert_eq!(config.priority_fee, Some(1));
    }

    #[test]
    fn duplicate_signers_sign_once_and_extra_signers_are_rejected() {
        let payer = Keypair::new();
        let message = || {
            compile_message(
                &payer.pubkey(),
                &[write_instruction(&payer.pubkey())],
                &Hash::new_unique(),
                transaction_config(usage(), None),
            )
            .unwrap()
        };
        // Payer and authority are often the same keypair.
        let transaction = sign(message(), &[&payer, &payer]).unwrap();
        assert_eq!(transaction.signatures.len(), 1);

        let stranger = Keypair::new();
        let err = sign(message(), &[&payer, &stranger]).unwrap_err();
        assert!(err.to_string().contains("is not a signer"), "{err}");
    }

    #[test]
    fn compute_budget_instructions_are_rejected() {
        let payer = Pubkey::new_unique();
        let compute_budget = Instruction::new_with_bytes(
            solana_sdk_ids::compute_budget::ID,
            &[2, 0, 0, 0, 0],
            vec![],
        );
        let err = compile_message(
            &payer,
            &[compute_budget, write_instruction(&payer)],
            &Hash::new_unique(),
            v1::TransactionConfig::empty(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("ComputeBudget"), "{err}");
    }
}
