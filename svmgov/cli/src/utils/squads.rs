//! CLI-specific routing for transactions that may optionally pass through a Squads
//! multisig vault.
//!
//! This module owns svmgov's transaction-orchestration policy:
//!
//! * the routing core ([`route_or_send`]) that branches between direct-mode signing and
//!   Squads-mode `vault_transaction_create` + `proposal_create` wrapping, including:
//!   - handling preflight instructions (e.g. `InitMetaMerkleProof`) as a separate
//!     locally-signed transaction when running in Squads mode,
//!   - retrying on transaction-index collisions when a concurrent proposal claims the
//!     same index,
//! * the structured output ([`RoutedOutcome::format_structured`]) printed by every
//!   subcommand handler.
//!
//! The Squads-compatibility decision ("can a vault PDA satisfy this command's on-chain
//! signer-identity check?") is **not** modeled here — it lives next to the clap
//! [`Commands`](crate::Commands) enum in `main.rs` (`squads_refusal_for`) and is enforced
//! up front before any handler runs. The router therefore trusts its caller; the routing
//! call is unconditional once the gate has passed.

use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use solana_account_decoder_client_types::{UiAccountEncoding, UiDataSliceConfig};
use solana_clock::Slot;
use solana_commitment_config::CommitmentConfig;
use solana_instruction::Instruction;
use solana_pubkey::Pubkey;
use solana_rpc_client::nonblocking::rpc_client::RpcClient;
use solana_rpc_client_api::{
    config::{RpcAccountInfoConfig, RpcProgramAccountsConfig},
    filter::{Memcmp, RpcFilterType},
};
use solana_signature::Signature;
use solana_signer::Signer;
use squads_client::{Multisig, SquadsClient, SquadsError};

use super::transaction::{self, TransactionRpc};
use crate::utils::utils::fetch_program_accounts;

/// Maximum number of attempts the Squads path will make to claim a free transaction
/// index before surfacing [`SquadsError::TransactionIndexRace`].
const MAX_INDEX_ATTEMPTS: u8 = 3;

// ============================================================================
// CLI flag parsing + effective-signer helper
// ============================================================================

/// Resolved `--squads*` options, before the signer (proposer) is known.
/// Converted into a [`SquadsRoutingConfig`] once the signer has been loaded.
#[derive(Clone, Debug)]
pub struct SquadsCliOpts {
    /// Target multisig account.
    pub multisig: Pubkey,
    /// Vault index within the multisig (defaults to 0).
    pub vault_index: u8,
    /// Optional non-canonical Squads program ID.
    pub program_id: Option<Pubkey>,
    /// Optional memo attached to the vault transaction.
    pub memo: Option<String>,
}

/// Resolve a vault address by matching forward PDA derivations against on-chain
/// multisig accounts. Existing multisig state addresses remain a direct fast path.
pub async fn resolve_multisig(
    rpc: &RpcClient,
    address: Pubkey,
    vault_index: u8,
    program_id: Option<Pubkey>,
) -> Result<Pubkey> {
    let program_id = program_id.unwrap_or(squads_client::PROGRAM_ID);
    let commitment = CommitmentConfig::confirmed();
    let account = rpc
        .get_account_with_commitment(&address, commitment)
        .await
        .with_context(|| format!("Failed to fetch Squads address {address}"))?
        .value;
    if let Some(account) = account {
        if account.owner == program_id && Multisig::try_deserialize(&account.data).is_ok() {
            return Ok(address);
        }
    }

    let accounts = fetch_program_accounts(
        rpc,
        &program_id,
        RpcProgramAccountsConfig {
            filters: Some(vec![RpcFilterType::Memcmp(Memcmp::new_raw_bytes(
                0,
                Multisig::discriminator().to_vec(),
            ))]),
            account_config: RpcAccountInfoConfig {
                encoding: Some(UiAccountEncoding::Base64),
                data_slice: Some(UiDataSliceConfig {
                    offset: 0,
                    length: 0,
                }),
                commitment: Some(commitment),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .await
    .context("Failed to look up Squads vault; the RPC must support getProgramAccounts")?;
    let (multisig, _) = accounts
        .into_iter()
        .find(|(multisig, account)| {
            account.owner == program_id
                && squads_client::vault_pda(multisig, vault_index, Some(&program_id)).0 == address
        })
        .ok_or_else(|| anyhow!(
            "No Squads multisig found for vault {address} at vault index {vault_index} under program {program_id}"
        ))?;

    log::info!(
        "Resolved Squads vault {address} to multisig {multisig} (vault index {vault_index})"
    );
    Ok(multisig)
}

impl SquadsCliOpts {
    /// Builds the [`SquadsRoutingConfig`] now that the proposer pubkey is known.
    pub fn to_config(&self, proposer: Pubkey) -> SquadsRoutingConfig {
        SquadsRoutingConfig {
            multisig: self.multisig,
            vault_index: self.vault_index,
            proposer,
            program_id: self.program_id,
            memo: self.memo.clone(),
        }
    }

    /// The vault PDA that signs the wrapped instructions at execution time. When routing
    /// through Squads, this is the pubkey that must occupy any signer/authority slot inside
    /// the wrapped instruction (the vault provides its signature via CPI).
    pub fn vault_pubkey(&self) -> Pubkey {
        squads_client::vault_pda(&self.multisig, self.vault_index, self.program_id.as_ref()).0
    }
}

/// Resolves the pubkey that should occupy the signer/authority slot of an instruction.
///
/// In direct mode (`squads` is `None`) this is the local keypair's pubkey. When routing
/// through a Squads vault, the wrapped instruction is signed by the vault PDA at execution
/// time, so the authority slot must hold the vault PDA instead.
pub fn effective_signer(squads: Option<&SquadsCliOpts>, local: Pubkey) -> Pubkey {
    squads.map(|opts| opts.vault_pubkey()).unwrap_or(local)
}

// ============================================================================
// Routing config + outcome
// ============================================================================

/// Configuration describing which Squads multisig (and proposer) to route through.
///
/// Construct this only when the user has opted into Squads mode (e.g. via a `--squads`
/// flag). When `None` is passed to [`route_or_send`], the router stays in direct mode.
#[derive(Clone, Debug)]
pub struct SquadsRoutingConfig {
    /// The multisig account the vault transaction is created against.
    pub multisig: Pubkey,
    /// Index of the vault (within the multisig) that will execute the wrapped
    /// instructions at approval time. Defaults to `0` in most deployments.
    pub vault_index: u8,
    /// The member proposing (and paying rent/fees for) the vault transaction. Must be a
    /// multisig member holding the `Initiate` permission. Also used as the local
    /// signer/fee-payer for any preflight transaction.
    pub proposer: Pubkey,
    /// Optional non-canonical Squads program ID override.
    pub program_id: Option<Pubkey>,
    /// Optional indexer memo attached to the vault transaction.
    pub memo: Option<String>,
}

/// The result of [`route_or_send`].
#[derive(Clone, Debug)]
pub enum RoutedOutcome {
    /// A direct, locally-signed transaction was submitted and confirmed.
    Direct {
        /// Signature of the confirmed transaction.
        signature: Signature,
        /// Slot the transaction landed in, if known. The router does not currently
        /// resolve this and leaves it `None`; the field exists for forward-compatibility.
        slot: Option<Slot>,
    },
    /// A Squads vault transaction + proposal pair was created against the multisig.
    Squads {
        /// The multisig the vault transaction was created against.
        multisig: Pubkey,
        /// The vault PDA that will execute the wrapped instructions at approval time.
        vault: Pubkey,
        /// Transaction index assigned to the new vault transaction.
        transaction_index: u64,
        /// PDA of the newly-created `VaultTransaction` account.
        vault_transaction_pda: Pubkey,
        /// PDA of the newly-created `Proposal` account.
        proposal_pda: Pubkey,
        /// Signature of the transaction that created the vault TX + proposal.
        creation_signature: Signature,
        /// Approval threshold of the multisig (the `m` in "m of n").
        threshold: u16,
        /// Total number of multisig members (the `n` in "m of n").
        total_members: usize,
        /// Canonical Squads web UI URL for the created transaction.
        web_url: String,
    },
}

impl RoutedOutcome {
    /// Renders the outcome as a human-readable, structured block for CLI output.
    pub fn format_structured(&self) -> String {
        match self {
            RoutedOutcome::Direct { signature, slot } => match slot {
                Some(slot) => format!(
                    "[Direct] Transaction confirmed.\n  {:<23}{}\n  {:<23}{}",
                    "signature:", signature, "slot:", slot
                ),
                None => format!(
                    "[Direct] Transaction confirmed.\n  {:<23}{}",
                    "signature:", signature
                ),
            },
            RoutedOutcome::Squads {
                multisig,
                vault,
                transaction_index,
                vault_transaction_pda,
                proposal_pda,
                creation_signature,
                threshold,
                total_members,
                web_url,
            } => {
                let mut out = String::from("[Squads] Vault transaction created.\n");
                out.push_str(&format!("  {:<23}{}\n", "multisig:", multisig));
                out.push_str(&format!("  {:<23}{}\n", "vault:", vault));
                out.push_str(&format!(
                    "  {:<23}{}\n",
                    "transaction_index:", transaction_index
                ));
                out.push_str(&format!(
                    "  {:<23}{}\n",
                    "vault_transaction_pda:", vault_transaction_pda
                ));
                out.push_str(&format!("  {:<23}{}\n", "proposal_pda:", proposal_pda));
                out.push_str(&format!(
                    "  {:<23}{}\n",
                    "creation_signature:", creation_signature
                ));
                out.push_str(&format!(
                    "  {:<23}{} of {}\n",
                    "threshold:", threshold, total_members
                ));
                out.push_str(&format!("  {:<23}{}", "url:", web_url));
                out
            }
        }
    }
}

// ============================================================================
// RouterRpc trait + blanket impl
// ============================================================================

/// Minimal RPC surface the router needs. Abstracted into a trait so the routing logic can
/// be unit-tested against an in-memory mock without a live validator.
///
/// A blanket implementation is provided for
/// `solana_rpc_client::nonblocking::rpc_client::RpcClient`, so production
/// callers can pass a real RPC client directly.
#[async_trait]
pub trait RouterRpc: TransactionRpc {
    /// Fetches the raw account data for `pubkey`.
    async fn fetch_account_data(&self, pubkey: &Pubkey) -> Result<Vec<u8>, SquadsError>;
}

#[async_trait]
impl RouterRpc for RpcClient {
    async fn fetch_account_data(&self, pubkey: &Pubkey) -> Result<Vec<u8>, SquadsError> {
        self.get_account_data(pubkey)
            .await
            .map_err(|err| SquadsError::RpcFetch {
                pubkey: *pubkey,
                reason: err.to_string(),
            })
    }
}

// ============================================================================
// Public CLI entry point
// ============================================================================

/// Routes `vault_ixs` either directly (local sign + send) or through a Squads multisig
/// vault, depending on `squads`.
///
/// This function does **not** check whether a vault PDA can satisfy the wrapped
/// instructions' on-chain signer-identity requirements. That check is performed up front
/// by `squads_refusal_for` in `main.rs` before any handler is invoked; by the time we
/// reach the router the caller is committed to routing.
///
/// See [`route_or_send`] for `compute_unit_limit`.
pub async fn route(
    rpc: &RpcClient,
    vault_ixs: Vec<Instruction>,
    preflight_ixs: Vec<Instruction>,
    signers: &[&dyn Signer],
    squads: Option<&SquadsRoutingConfig>,
    compute_unit_limit: Option<u32>,
) -> Result<RoutedOutcome> {
    route_or_send(
        rpc,
        vault_ixs,
        preflight_ixs,
        signers,
        squads,
        compute_unit_limit,
    )
    .await
    .map_err(|err| anyhow::anyhow!(err.to_string()))
}

// ============================================================================
// Routing core
// ============================================================================

/// Routes `vault_ixs` either directly (sign + send locally) or through a Squads multisig
/// vault, depending on whether `squads` is `Some`.
///
/// * `vault_ixs` — the instruction(s) the user wants performed. In Squads mode these are
///   wrapped inside `vault_transaction_create`.
/// * `preflight_ixs` — setup instructions that do not need vault authority. In Squads mode
///   they are sent first as a separate, locally-signed transaction; in direct mode they
///   are prepended to `vault_ixs` and sent atomically. If the Squads proposal step fails
///   after preflight confirms, the error includes the confirmed preflight signature.
/// * `signers` — signers for the locally-submitted transaction(s). `signers[0]` is
///   treated as the fee payer (and, in Squads mode, must correspond to
///   `SquadsRoutingConfig::proposer`).
/// * `squads` — `Some(..)` to route through a multisig vault, `None` for direct mode.
/// * `compute_unit_limit` — in direct mode, the compute-unit limit to request instead of
///   the simulated one. Ignored in Squads mode, where `vault_ixs` run later, in whatever
///   transaction executes the proposal.
///
/// Every locally-signed transaction is sent in the v1 format, with resource limits sized
/// by simulation.
pub async fn route_or_send<R: RouterRpc + ?Sized>(
    rpc: &R,
    vault_ixs: Vec<Instruction>,
    preflight_ixs: Vec<Instruction>,
    signers: &[&dyn Signer],
    squads: Option<&SquadsRoutingConfig>,
    compute_unit_limit: Option<u32>,
) -> Result<RoutedOutcome, SquadsError> {
    match squads {
        None => {
            // Direct mode: preflight + vault in a single atomic transaction.
            let mut instructions = preflight_ixs;
            instructions.extend(vault_ixs);
            let signature =
                send_instructions(rpc, &instructions, signers, compute_unit_limit).await?;
            Ok(RoutedOutcome::Direct {
                signature,
                slot: None,
            })
        }
        Some(config) => route_via_squads(rpc, vault_ixs, preflight_ixs, signers, config).await,
    }
}

/// Validates the proposal before preflight and reports confirmed preflight effects
/// if a later proposal step fails.
async fn route_via_squads<R: RouterRpc + ?Sized>(
    rpc: &R,
    vault_ixs: Vec<Instruction>,
    preflight_ixs: Vec<Instruction>,
    signers: &[&dyn Signer],
    config: &SquadsRoutingConfig,
) -> Result<RoutedOutcome, SquadsError> {
    let squads = match config.program_id {
        Some(program_id) => SquadsClient::with_program_id(program_id),
        None => SquadsClient::new(),
    };
    let mut preflight_signature = None;

    let result = async {
        let mut attempt: u8 = 0;
        loop {
            attempt += 1;

            let multisig_data = rpc.fetch_account_data(&config.multisig).await?;
            let multisig = Multisig::try_deserialize(&multisig_data)?;
            squads.verify_proposer(&config.multisig, &multisig, &config.proposer)?;

            let built = squads.build_vault_tx_with_proposal(
                &config.multisig,
                multisig.transaction_index,
                config.vault_index,
                &config.proposer,
                &config.proposer,
                &vault_ixs,
                &[],
                config.memo.clone(),
            )?;

            // Validate and build before committing any preflight work. Preflight
            // is sent only once, even if the proposal's index needs a retry.
            if attempt == 1 && !preflight_ixs.is_empty() {
                preflight_signature =
                    Some(send_instructions(rpc, &preflight_ixs, signers, None).await?);
            }

            match send_instructions(rpc, &built.instructions, signers, None).await {
                Ok(creation_signature) => {
                    let (vault, _) = squads.pda_vault(&config.multisig, config.vault_index);
                    return Ok(RoutedOutcome::Squads {
                        multisig: config.multisig,
                        vault,
                        transaction_index: built.transaction_index,
                        vault_transaction_pda: built.transaction,
                        proposal_pda: built.proposal,
                        creation_signature,
                        threshold: multisig.threshold,
                        total_members: multisig.members.len(),
                        web_url: squads_transaction_url(&config.multisig, built.transaction_index),
                    });
                }
                Err(SquadsError::SendTransaction { reason }) if is_account_collision(&reason) => {
                    if attempt >= MAX_INDEX_ATTEMPTS {
                        return Err(SquadsError::TransactionIndexRace {
                            multisig: config.multisig,
                            attempts: MAX_INDEX_ATTEMPTS,
                        });
                    }
                    // Re-fetch and validate the multisig before retrying with a new index.
                }
                Err(other) => return Err(other),
            }
        }
    }
    .await;

    result.map_err(|err| match preflight_signature {
        Some(signature) => SquadsError::SendTransaction {
            reason: format!(
                "preflight transaction {signature} was confirmed and remains on-chain; \
                 Squads proposal step failed: {err}"
            ),
        },
        None => err,
    })
}

/// Sends `instructions` as one v1 transaction paid for by `signers[0]`, sizing its
/// compute-unit limit by simulation unless `compute_unit_limit` is given.
async fn send_instructions<R: RouterRpc + ?Sized>(
    rpc: &R,
    instructions: &[Instruction],
    signers: &[&dyn Signer],
    compute_unit_limit: Option<u32>,
) -> Result<Signature, SquadsError> {
    transaction::send_instructions(rpc, instructions, signers, compute_unit_limit)
        .await
        .map_err(|err| SquadsError::SendTransaction {
            reason: format!("{err:#}"),
        })
}

/// Returns `true` if a send error's reason indicates a PDA-account collision (i.e. the
/// vault transaction or proposal index was claimed by a concurrent proposal).
fn is_account_collision(reason: &str) -> bool {
    reason.contains("already in use")
}

/// Builds the canonical Squads web UI URL for a created vault transaction.
fn squads_transaction_url(multisig: &Pubkey, transaction_index: u64) -> String {
    format!("https://app.squads.so/squads/{multisig}/transactions/{transaction_index}")
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::transaction::ResourceUsage;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use borsh::BorshDeserialize;
    use serde_json::{Value, json};
    use solana_hash::Hash;
    use solana_keypair::Keypair;
    use solana_rpc_client::rpc_sender::{RpcSender, RpcTransportStats};
    use solana_rpc_client_api::{client_error, request::RpcRequest};
    use solana_signer::SignerError;
    use solana_transaction::versioned::VersionedTransaction;
    use squads_client::discriminator::instruction_discriminator;
    use squads_client::{
        Member, Multisig, PROGRAM_ID, Permission, Permissions, TransactionMessage,
        VaultTransactionCreateArgs,
    };
    use std::{
        cell::Cell,
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    #[test]
    fn effective_signer_substitutes_vault_pda_only_in_squads_mode() {
        let local = Pubkey::new_unique();
        let opts = SquadsCliOpts {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            program_id: None,
            memo: None,
        };

        // Direct mode keeps the local signer.
        assert_eq!(effective_signer(None, local), local);

        // Squads mode swaps in the vault PDA (and never the local key).
        let vault = effective_signer(Some(&opts), local);
        assert_eq!(vault, opts.vault_pubkey());
        assert_ne!(vault, local);
    }

    #[derive(Clone)]
    struct ResolverRpc {
        responses: Arc<Mutex<VecDeque<(RpcRequest, client_error::Result<Value>)>>>,
        calls: Arc<Mutex<Vec<(RpcRequest, Value)>>>,
    }

    impl ResolverRpc {
        fn new(responses: Vec<(RpcRequest, client_error::Result<Value>)>) -> Self {
            Self {
                responses: Arc::new(Mutex::new(responses.into())),
                calls: Arc::default(),
            }
        }

        fn client(&self) -> RpcClient {
            RpcClient::new_sender(self.clone(), Default::default())
        }

        fn calls(&self) -> Vec<(RpcRequest, Value)> {
            assert!(self.responses.lock().unwrap().is_empty());
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RpcSender for ResolverRpc {
        async fn send(&self, request: RpcRequest, params: Value) -> client_error::Result<Value> {
            let (expected, response) = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected RPC request");
            assert_eq!(request, expected);
            self.calls.lock().unwrap().push((request, params));
            response
        }

        fn get_transport_stats(&self) -> RpcTransportStats {
            RpcTransportStats::default()
        }

        fn url(&self) -> String {
            "http://squads-resolver.test".to_string()
        }
    }

    fn rpc_account(owner: Pubkey, data: &[u8]) -> Value {
        json!({
            "lamports": 1,
            "data": [STANDARD.encode(data), "base64"],
            "owner": owner.to_string(),
            "executable": false,
            "rentEpoch": 0,
        })
    }

    fn account_response(account: Option<Value>) -> (RpcRequest, client_error::Result<Value>) {
        (
            RpcRequest::GetAccountInfo,
            Ok(json!({ "context": { "slot": 1 }, "value": account })),
        )
    }

    fn program_accounts_response(
        program_id: Pubkey,
        multisigs: &[Pubkey],
    ) -> (RpcRequest, client_error::Result<Value>) {
        (
            RpcRequest::GetProgramAccounts,
            Ok(json!(
                multisigs
                    .iter()
                    .map(|multisig| json!({
                        "pubkey": multisig.to_string(),
                        "account": rpc_account(program_id, &[]),
                    }))
                    .collect::<Vec<_>>()
            )),
        )
    }

    fn multisig_account(program_id: Pubkey) -> Value {
        rpc_account(
            program_id,
            &serialize_multisig(&multisig_with_proposer(&Pubkey::new_unique(), 0)),
        )
    }

    #[tokio::test]
    async fn resolves_canonical_vault_with_two_rpc_calls() {
        let vault = "FQC6LwQSEPNEX7MrFJXSqty46r4wxA9iJdsqpzVsv8aD"
            .parse()
            .unwrap();
        let multisig = "4sDp4gaJQMyD7Ted5dTkf1kYJ417GPwnnHTwAwaUKeKx"
            .parse()
            .unwrap();
        let rpc = ResolverRpc::new(vec![
            account_response(Some(rpc_account(Pubkey::default(), &[]))),
            program_accounts_response(PROGRAM_ID, &[Pubkey::new_unique(), multisig]),
        ]);

        assert_eq!(
            resolve_multisig(&rpc.client(), vault, 0, None)
                .await
                .unwrap(),
            multisig
        );
        let calls = rpc.calls();
        assert_eq!(calls[0].1[0], vault.to_string());
        assert_eq!(calls[0].1[1]["commitment"], "confirmed");
        assert_eq!(calls[1].1[0], PROGRAM_ID.to_string());
        assert_eq!(
            calls[1].1[1]["dataSlice"],
            json!({ "offset": 0, "length": 0 })
        );
        let filters: Vec<RpcFilterType> =
            serde_json::from_value(calls[1].1[1]["filters"].clone()).unwrap();
        let [RpcFilterType::Memcmp(filter)] = filters.as_slice() else {
            panic!("expected one discriminator filter: {filters:?}");
        };
        assert_eq!(filter.offset(), 0);
        assert_eq!(
            filter.bytes().unwrap().as_slice(),
            Multisig::discriminator()
        );
        assert_eq!(calls.len(), 2);
    }

    #[tokio::test]
    async fn resolves_unfunded_vault_with_custom_program_and_nonzero_index() {
        let multisig = Pubkey::new_unique();
        let program_id = Pubkey::new_unique();
        let vault = squads_client::vault_pda(&multisig, 7, Some(&program_id)).0;
        let rpc = ResolverRpc::new(vec![
            account_response(None),
            program_accounts_response(program_id, &[multisig]),
        ]);

        assert_eq!(
            resolve_multisig(&rpc.client(), vault, 7, Some(program_id))
                .await
                .unwrap(),
            multisig,
        );
        assert_eq!(rpc.calls()[1].1[0], program_id.to_string());
    }

    #[tokio::test]
    async fn squads_owned_vault_is_not_mistaken_for_multisig_state() {
        let multisig = Pubkey::new_unique();
        let vault = squads_client::vault_pda(&multisig, 0, None).0;
        let rpc = ResolverRpc::new(vec![
            account_response(Some(rpc_account(PROGRAM_ID, &[]))),
            program_accounts_response(PROGRAM_ID, &[multisig]),
        ]);

        assert_eq!(
            resolve_multisig(&rpc.client(), vault, 0, None)
                .await
                .unwrap(),
            multisig
        );
        assert_eq!(rpc.calls().len(), 2);
    }

    #[tokio::test]
    async fn multisig_address_avoids_program_scan() {
        let multisig = Pubkey::new_unique();
        let program_id = Pubkey::new_unique();
        let rpc = ResolverRpc::new(vec![account_response(Some(multisig_account(program_id)))]);

        assert_eq!(
            resolve_multisig(&rpc.client(), multisig, 7, Some(program_id))
                .await
                .unwrap(),
            multisig,
        );
        assert_eq!(rpc.calls().len(), 1);
    }

    #[tokio::test]
    async fn unresolved_vault_or_wrong_index_is_rejected() {
        let multisig = Pubkey::new_unique();
        let vault = squads_client::vault_pda(&multisig, 1, None).0;
        for candidates in [vec![], vec![multisig]] {
            let rpc = ResolverRpc::new(vec![
                account_response(None),
                program_accounts_response(PROGRAM_ID, &candidates),
            ]);

            let error = resolve_multisig(&rpc.client(), vault, 0, None)
                .await
                .unwrap_err();
            assert!(error.to_string().contains(&vault.to_string()), "{error:#}");
            assert_eq!(rpc.calls().len(), 2);
        }
    }

    #[tokio::test]
    async fn resolver_rejects_scan_candidate_owned_by_another_program() {
        let multisig = Pubkey::new_unique();
        let vault = squads_client::vault_pda(&multisig, 0, None).0;
        let rpc = ResolverRpc::new(vec![
            account_response(None),
            program_accounts_response(Pubkey::new_unique(), &[multisig]),
        ]);

        let error = resolve_multisig(&rpc.client(), vault, 0, None)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("No Squads multisig found"),
            "{error:#}"
        );
        assert_eq!(rpc.calls().len(), 2);
    }

    #[tokio::test]
    async fn resolver_preserves_rpc_failure() {
        let rpc = ResolverRpc::new(vec![
            account_response(None),
            (
                RpcRequest::GetProgramAccounts,
                Err(client_error::Error::from(client_error::ErrorKind::Custom(
                    "program scan unavailable".to_string(),
                ))),
            ),
        ]);

        let error = resolve_multisig(&rpc.client(), Pubkey::new_unique(), 0, None)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("program scan unavailable"),
            "{error:#}"
        );
        assert_eq!(rpc.calls().len(), 2);
    }

    #[tokio::test]
    async fn scanned_invalid_multisig_is_rejected_before_preflight() {
        let signer = InteractiveSigner {
            keypair: Keypair::new(),
            reject_on: None,
            attempts: Cell::new(0),
        };
        let multisig = Pubkey::new_unique();
        let vault = squads_client::vault_pda(&multisig, 0, None).0;
        let mock = ResolverRpc::new(vec![
            account_response(Some(rpc_account(Pubkey::default(), &[]))),
            program_accounts_response(PROGRAM_ID, &[multisig]),
            account_response(Some(rpc_account(PROGRAM_ID, &Multisig::discriminator()))),
        ]);
        let rpc = mock.client();
        let resolved = resolve_multisig(&rpc, vault, 0, None).await.unwrap();
        let config = SquadsRoutingConfig {
            multisig: resolved,
            vault_index: 0,
            proposer: signer.pubkey(),
            program_id: None,
            memo: None,
        };

        let error = route_or_send(
            &rpc,
            vec![user_instruction(vec![2])],
            vec![user_instruction(vec![1])],
            &[&signer],
            Some(&config),
            None,
        )
        .await
        .unwrap_err();

        assert!(matches!(error, SquadsError::BorshDecode(_)), "{error}");
        assert_eq!(signer.attempts.get(), 0);
        let calls = mock.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2].0, RpcRequest::GetAccountInfo);
        assert_eq!(calls[2].1[0], multisig.to_string());
    }

    // ----- Router orchestration tests (mock RPC) -----

    /// Behavior the mock applies to a single `submit_transaction` call.
    enum SendBehavior {
        /// Succeed and return the submitted transaction's signature.
        Succeed,
        /// Fail with an "already in use" account-collision error and advance the stored
        /// multisig's transaction index by one (simulating a competing proposal).
        FailAlreadyInUse,
    }

    struct MockRpc {
        multisig: Mutex<Multisig>,
        sent: Mutex<Vec<VersionedTransaction>>,
        behaviors: Mutex<VecDeque<SendBehavior>>,
    }

    impl MockRpc {
        fn new(multisig: Multisig) -> Self {
            Self {
                multisig: Mutex::new(multisig),
                sent: Mutex::new(Vec::new()),
                behaviors: Mutex::new(VecDeque::new()),
            }
        }

        fn with_behaviors(multisig: Multisig, behaviors: Vec<SendBehavior>) -> Self {
            let mock = Self::new(multisig);
            *mock.behaviors.lock().unwrap() = behaviors.into();
            mock
        }

        fn sent_transactions(&self) -> Vec<VersionedTransaction> {
            self.sent.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl RouterRpc for MockRpc {
        async fn fetch_account_data(&self, _pubkey: &Pubkey) -> Result<Vec<u8>, SquadsError> {
            Ok(serialize_multisig(&self.multisig.lock().unwrap()))
        }
    }

    #[async_trait]
    impl TransactionRpc for MockRpc {
        async fn latest_blockhash(&self) -> anyhow::Result<Hash> {
            Ok(Hash::default())
        }

        async fn simulate(
            &self,
            _transaction: &VersionedTransaction,
        ) -> anyhow::Result<ResourceUsage> {
            Ok(ResourceUsage {
                units_consumed: 50_000,
                loaded_accounts_data_size: Some(100_000),
            })
        }

        async fn send_and_confirm(
            &self,
            transaction: &VersionedTransaction,
        ) -> anyhow::Result<Signature> {
            self.sent.lock().unwrap().push(transaction.clone());
            let behavior = self.behaviors.lock().unwrap().pop_front();
            match behavior {
                Some(SendBehavior::FailAlreadyInUse) => {
                    self.multisig.lock().unwrap().transaction_index += 1;
                    Err(anyhow::anyhow!(
                        "Allocate: account Address {{ .. }} already in use"
                    ))
                }
                _ => Ok(transaction.signatures[0]),
            }
        }
    }

    /// Serializes a `Multisig` into its on-chain byte layout (mirrors the canonical
    /// shape; the production code only ever reads `Multisig` accounts).
    fn serialize_multisig(m: &Multisig) -> Vec<u8> {
        let mut bytes = vec![];
        bytes.extend_from_slice(&Multisig::discriminator());
        bytes.extend_from_slice(&m.create_key.to_bytes());
        bytes.extend_from_slice(&m.config_authority.to_bytes());
        bytes.extend_from_slice(&m.threshold.to_le_bytes());
        bytes.extend_from_slice(&m.time_lock.to_le_bytes());
        bytes.extend_from_slice(&m.transaction_index.to_le_bytes());
        bytes.extend_from_slice(&m.stale_transaction_index.to_le_bytes());
        match &m.rent_collector {
            Some(rc) => {
                bytes.push(1);
                bytes.extend_from_slice(&rc.to_bytes());
            }
            None => bytes.push(0),
        }
        bytes.push(m.bump);
        bytes.extend_from_slice(&(m.members.len() as u32).to_le_bytes());
        for member in &m.members {
            bytes.extend_from_slice(&member.key.to_bytes());
            bytes.push(member.permissions.mask);
        }
        bytes
    }

    /// Builds a multisig where `proposer` is an `Initiate`-capable member, plus two other
    /// members, with the supplied starting transaction index.
    fn multisig_with_proposer(proposer: &Pubkey, transaction_index: u64) -> Multisig {
        Multisig {
            create_key: Pubkey::new_unique(),
            config_authority: Pubkey::default(),
            threshold: 2,
            time_lock: 0,
            transaction_index,
            stale_transaction_index: 0,
            rent_collector: None,
            bump: 254,
            members: vec![
                Member {
                    key: *proposer,
                    permissions: Permissions::from_vec(&[Permission::Initiate, Permission::Vote]),
                },
                Member {
                    key: Pubkey::new_unique(),
                    permissions: Permissions::from_vec(&[Permission::Vote]),
                },
                Member {
                    key: Pubkey::new_unique(),
                    permissions: Permissions::from_vec(&[Permission::Vote, Permission::Execute]),
                },
            ],
        }
    }

    /// Locates the `vault_transaction_create` instruction in `tx` and decodes the wrapped
    /// [`TransactionMessage`] it carries.
    fn decode_wrapped_message(
        tx: &VersionedTransaction,
        program_id: &Pubkey,
    ) -> TransactionMessage {
        let disc = instruction_discriminator("vault_transaction_create");
        let keys = tx.message.static_account_keys();
        for cix in tx.message.instructions() {
            let program = &keys[usize::from(cix.program_id_index)];
            if program == program_id && cix.data.len() >= 8 && cix.data[..8] == disc[..] {
                let args = VaultTransactionCreateArgs::try_from_slice(&cix.data[8..]).unwrap();
                return TransactionMessage::try_from_slice(&args.transaction_message).unwrap();
            }
        }
        panic!("vault_transaction_create instruction not found in transaction");
    }

    /// Returns the program ID each top-level instruction of `tx` targets, in order,
    /// leaving out the `ComputeBudget` instruction the sender adds to legacy transactions.
    fn instruction_program_ids(tx: &VersionedTransaction) -> Vec<Pubkey> {
        let keys = tx.message.static_account_keys();
        tx.message
            .instructions()
            .iter()
            .map(|ix| keys[usize::from(ix.program_id_index)])
            .filter(|program| *program != solana_sdk_ids::compute_budget::ID)
            .collect()
    }

    fn user_instruction(data: Vec<u8>) -> Instruction {
        use solana_instruction::AccountMeta;
        Instruction {
            program_id: Pubkey::new_unique(),
            accounts: vec![AccountMeta::new(Pubkey::new_unique(), false)],
            data,
        }
    }

    struct InteractiveSigner {
        keypair: Keypair,
        reject_on: Option<usize>,
        attempts: Cell<usize>,
    }

    impl Signer for InteractiveSigner {
        fn try_pubkey(&self) -> Result<Pubkey, SignerError> {
            self.keypair.try_pubkey()
        }

        fn try_sign_message(&self, message: &[u8]) -> Result<Signature, SignerError> {
            self.attempts.set(self.attempts.get() + 1);
            if self.reject_on == Some(self.attempts.get()) {
                Err(SignerError::UserCancel("user rejected signing".to_string()))
            } else {
                self.keypair.try_sign_message(message)
            }
        }

        fn is_interactive(&self) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn interactive_signer_signs_direct_and_squads_transactions() {
        let signer = InteractiveSigner {
            keypair: Keypair::new(),
            reject_on: None,
            attempts: Cell::new(0),
        };
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: signer.pubkey(),
            program_id: None,
            memo: None,
        };

        for squads in [None, Some(&config)] {
            let mock = MockRpc::new(multisig_with_proposer(&signer.pubkey(), 0));
            route_or_send(
                &mock,
                vec![user_instruction(vec![7])],
                vec![],
                &[&signer],
                squads,
                None,
            )
            .await
            .unwrap();

            let sent = mock.sent_transactions();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].message.static_account_keys()[0], signer.pubkey());
            assert!(sent[0].verify_with_results().into_iter().all(|ok| ok));
        }
    }

    #[tokio::test]
    async fn rejected_signing_returns_error_without_submitting() {
        let signer = InteractiveSigner {
            keypair: Keypair::new(),
            reject_on: Some(1),
            attempts: Cell::new(0),
        };
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: signer.pubkey(),
            program_id: None,
            memo: None,
        };

        for squads in [None, Some(&config)] {
            signer.attempts.set(0);
            let mock = MockRpc::new(multisig_with_proposer(&signer.pubkey(), 0));
            let err = route_or_send(
                &mock,
                vec![user_instruction(vec![7])],
                vec![],
                &[&signer],
                squads,
                None,
            )
            .await
            .unwrap_err();

            assert!(matches!(err, SquadsError::SendTransaction { reason }
                    if reason == "failed to sign transaction: user rejected signing"));
            assert!(mock.sent_transactions().is_empty());
        }
    }

    #[tokio::test]
    async fn proposal_rejection_reports_confirmed_preflight_including_after_collision() {
        for reject_on in [2, 3] {
            let signer = InteractiveSigner {
                keypair: Keypair::new(),
                reject_on: Some(reject_on),
                attempts: Cell::new(0),
            };
            let config = SquadsRoutingConfig {
                multisig: Pubkey::new_unique(),
                vault_index: 0,
                proposer: signer.pubkey(),
                program_id: None,
                memo: None,
            };
            let mock = MockRpc::with_behaviors(
                multisig_with_proposer(&signer.pubkey(), 0),
                vec![SendBehavior::Succeed, SendBehavior::FailAlreadyInUse],
            );
            let preflight = user_instruction(vec![1]);
            let err = route_or_send(
                &mock,
                vec![user_instruction(vec![2])],
                vec![preflight.clone()],
                &[&signer],
                Some(&config),
                None,
            )
            .await
            .unwrap_err();

            let sent = mock.sent_transactions();
            assert_eq!(signer.attempts.get(), reject_on);
            assert_eq!(sent.len(), reject_on - 1);
            assert_eq!(
                instruction_program_ids(&sent[0]),
                vec![preflight.program_id]
            );
            assert!(sent[0].verify_with_results().into_iter().all(|ok| ok));
            assert_eq!(
                sent.iter()
                    .filter(|tx| instruction_program_ids(tx).contains(&preflight.program_id))
                    .count(),
                1,
            );
            let error = err.to_string();
            assert!(
                error.contains(&format!(
                    "preflight transaction {} was confirmed and remains on-chain",
                    sent[0].signatures[0],
                )),
                "{error}"
            );
            assert!(error.contains("user rejected signing"), "{error}");
        }
    }

    #[tokio::test]
    async fn squads_mode_sends_preflight_then_vault_tx() {
        let proposer = Keypair::new();
        let mock = MockRpc::new(multisig_with_proposer(&proposer.pubkey(), 0));
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: proposer.pubkey(),
            program_id: None,
            memo: None,
        };
        let init_ix = Instruction {
            program_id: Pubkey::new_unique(),
            accounts: vec![],
            data: vec![0xab],
        };
        let vault_ix = Instruction {
            program_id: Pubkey::new_unique(),
            accounts: vec![],
            data: vec![0xcd],
        };

        route_or_send(
            &mock,
            vec![vault_ix.clone()],
            vec![init_ix.clone()],
            &[&proposer],
            Some(&config),
            None,
        )
        .await
        .unwrap();

        let sent = mock.sent_transactions();
        assert_eq!(sent.len(), 2, "preflight TX followed by the vault TX");

        // First send: the preflight, carrying only init_ix (no vault_transaction_create).
        let preflight_programs = instruction_program_ids(&sent[0]);
        assert_eq!(preflight_programs, vec![init_ix.program_id]);

        // Second send: the wrapped vault_ix
        let wrapped = decode_wrapped_message(&sent[1], &PROGRAM_ID);
        let inner = wrapped.instructions.as_slice();
        let keys = wrapped.account_keys.as_slice();
        assert_eq!(inner.len(), 1);
        assert_eq!(
            keys[inner[0].program_id_index as usize],
            vault_ix.program_id
        );
    }

    #[tokio::test]
    async fn direct_mode_merges_preflight_and_vault_into_single_tx() {
        let payer = Keypair::new();
        let mock = MockRpc::new(multisig_with_proposer(&payer.pubkey(), 0));
        let init_ix = Instruction {
            program_id: Pubkey::new_unique(),
            accounts: vec![],
            data: vec![0x01],
        };
        let vault_ix = Instruction {
            program_id: Pubkey::new_unique(),
            accounts: vec![],
            data: vec![0x02],
        };

        route_or_send(
            &mock,
            vec![vault_ix.clone()],
            vec![init_ix.clone()],
            &[&payer],
            None,
            None,
        )
        .await
        .unwrap();

        let sent = mock.sent_transactions();
        assert_eq!(sent.len(), 1, "preflight + vault merged into one TX");

        let program_ids = instruction_program_ids(&sent[0]);
        assert_eq!(
            program_ids,
            vec![init_ix.program_id, vault_ix.program_id],
            "preflight first, then vault, in order"
        );
    }

    #[tokio::test]
    async fn squads_mode_retries_on_index_collision_then_succeeds() {
        let proposer = Keypair::new();
        // First submit fails ("already in use") and bumps the stored index; the second
        // submit succeeds.
        let mock = MockRpc::with_behaviors(
            multisig_with_proposer(&proposer.pubkey(), 5),
            vec![SendBehavior::FailAlreadyInUse, SendBehavior::Succeed],
        );
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: proposer.pubkey(),
            program_id: None,
            memo: None,
        };

        let outcome = route_or_send(
            &mock,
            vec![user_instruction(vec![7])],
            vec![],
            &[&proposer],
            Some(&config),
            None,
        )
        .await
        .unwrap();

        // Two submit attempts were made.
        assert_eq!(mock.sent_transactions().len(), 2);

        // The successful attempt used the advanced index: stored 5 -> first attempt 6
        // (collision, stored bumped to 6) -> second attempt 7.
        match outcome {
            RoutedOutcome::Squads {
                transaction_index, ..
            } => assert_eq!(transaction_index, 7),
            other => panic!("expected Squads outcome, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn squads_mode_gives_up_after_max_index_collisions() {
        let proposer = Keypair::new();
        let mock = MockRpc::with_behaviors(
            multisig_with_proposer(&proposer.pubkey(), 0),
            vec![
                SendBehavior::FailAlreadyInUse,
                SendBehavior::FailAlreadyInUse,
                SendBehavior::FailAlreadyInUse,
            ],
        );
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: proposer.pubkey(),
            program_id: None,
            memo: None,
        };

        let err = route_or_send(
            &mock,
            vec![user_instruction(vec![7])],
            vec![],
            &[&proposer],
            Some(&config),
            None,
        )
        .await
        .unwrap_err();

        match err {
            SquadsError::TransactionIndexRace { attempts, .. } => {
                assert_eq!(attempts, MAX_INDEX_ATTEMPTS)
            }
            other => panic!("expected TransactionIndexRace, got {other:?}"),
        }
        assert_eq!(mock.sent_transactions().len(), MAX_INDEX_ATTEMPTS as usize);
    }

    #[tokio::test]
    async fn squads_mode_rejects_proposer_without_initiate_permission() {
        let proposer = Keypair::new();
        // Multisig where the proposer is NOT a member.
        let mock = MockRpc::new(multisig_with_proposer(&Pubkey::new_unique(), 0));
        let config = SquadsRoutingConfig {
            multisig: Pubkey::new_unique(),
            vault_index: 0,
            proposer: proposer.pubkey(),
            program_id: None,
            memo: None,
        };

        for preflight_ixs in [vec![], vec![user_instruction(vec![1])]] {
            let err = route_or_send(
                &mock,
                vec![user_instruction(vec![7])],
                preflight_ixs,
                &[&proposer],
                Some(&config),
                None,
            )
            .await
            .unwrap_err();

            assert!(matches!(err, SquadsError::ProposerNotMember { .. }));
            assert!(mock.sent_transactions().is_empty());
        }
    }

    #[test]
    fn format_structured_squads_matches_golden_block() {
        let multisig = Pubkey::new_unique();
        let vault = Pubkey::new_unique();
        let vault_transaction_pda = Pubkey::new_unique();
        let proposal_pda = Pubkey::new_unique();
        let creation_signature = Signature::default();
        let transaction_index = 42u64;
        let web_url = squads_transaction_url(&multisig, transaction_index);

        let outcome = RoutedOutcome::Squads {
            multisig,
            vault,
            transaction_index,
            vault_transaction_pda,
            proposal_pda,
            creation_signature,
            threshold: 2,
            total_members: 3,
            web_url: web_url.clone(),
        };

        // Golden block: 2-space indent, labels padded so values begin at column 25.
        let expected = format!(
            "[Squads] Vault transaction created.\n  \
multisig:              {multisig}\n  \
vault:                 {vault}\n  \
transaction_index:     {transaction_index}\n  \
vault_transaction_pda: {vault_transaction_pda}\n  \
proposal_pda:          {proposal_pda}\n  \
creation_signature:    {creation_signature}\n  \
threshold:             2 of 3\n  \
url:                   {web_url}",
        );

        assert_eq!(outcome.format_structured(), expected);
    }
}
