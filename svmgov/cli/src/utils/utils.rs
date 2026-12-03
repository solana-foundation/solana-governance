use std::{fmt, str::FromStr, sync::Arc, time::Duration};

use anchor_client::{Client, Cluster, DynSigner, Program};
use anchor_lang::{Id, prelude::Pubkey};
use anyhow::{Context, Result, anyhow};
use chrono::prelude::*;
use indicatif::{ProgressBar, ProgressStyle};
use solana_account::Account;
use solana_commitment_config::CommitmentConfig;
use solana_derivation_path::DerivationPath;
use solana_keypair::read_keypair_file;
use solana_native_token::LAMPORTS_PER_SOL;
use solana_remote_wallet::{
    locator::Locator,
    remote_keypair::{RemoteKeypair, generate_remote_keypair},
    remote_wallet::{RemoteWalletError, RemoteWalletType, maybe_wallet_manager},
};
use solana_rpc_client::nonblocking::rpc_client::RpcClient;
use solana_rpc_client_api::{
    config::RpcProgramAccountsConfig,
    filter::{Memcmp, RpcFilterType},
};
use solana_sdk_ids::bpf_loader_upgradeable;
use solana_signature::Signature;
use solana_signer::{Signer, SignerError};
use textwrap::wrap;
use uriparse::URIReference;

use crate::{
    constants::*,
    svmgov_program::{
        accounts::{GlobalConfig, Proposal, Vote, VoteDelegation},
        program::SvmgovProgram,
    },
    utils::{
        squads::{SquadsCliOpts, effective_signer},
        transaction,
    },
};

/// Creates and configures a progress spinner with a custom message
pub fn create_spinner(message: &str) -> ProgressBar {
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.green} {msg}")
            .unwrap()
            .tick_strings(&["⠏", "⠇", "⠦", "⠴", "⠼", "⠸", "⠹", "⠙", "⠋", "⠓"]),
    );
    spinner.set_message(message.to_string());
    spinner.enable_steady_tick(Duration::from_millis(SPINNER_TICK_DURATION_MS));
    spinner
}

/// Partial setup shared by every signing command: loads the signer keypair,
/// resolves the cluster from the RPC url, and builds the Anchor client and
/// svmgov program. Enough for permissionless instructions (retally-support,
/// finalize-proposal, ...) where any funded keypair may sign; `setup_all`
/// builds on it for commands that also need the merkle-proof program and the
/// vote account the signer acts for.
pub fn setup_signer_and_program(
    keypair_path: Option<String>,
    rpc_url: Option<String>,
) -> Result<(
    Arc<DynSigner>,
    Program<Arc<DynSigner>>,
    Client<Arc<DynSigner>>,
)> {
    let identity_keypair = load_identity_keypair(keypair_path)?;
    let identity_keypair_arc = Arc::new(identity_keypair);

    let cluster = set_cluster(rpc_url);

    let client = Client::new(cluster, identity_keypair_arc.clone());
    let program = client.program(SvmgovProgram::id())?;

    log::debug!(
        "setup_signer_and_program completed successfully: payer_pubkey={}",
        identity_keypair_arc.pubkey()
    );

    Ok((identity_keypair_arc, program, client))
}

/// Full setup for validator-side commands: the local keypair, the SPL vote
/// account acted for (see `resolve_vote_account`), and the svmgov and
/// merkle-proof programs. The vote account is resolved for the key that signs
/// the governance instruction: the local keypair, or the vault PDA when
/// `squads` routes the command through a Squads multisig.
pub async fn setup_all(
    keypair_path: Option<String>,
    rpc_url: Option<String>,
    vote_account: Option<String>,
    squads: Option<&SquadsCliOpts>,
) -> Result<(
    Arc<DynSigner>,
    Pubkey,
    Program<Arc<DynSigner>>,
    Program<Arc<DynSigner>>,
)> {
    // Step 1: Signer, cluster and svmgov program
    let (identity_keypair_arc, program, client) = setup_signer_and_program(keypair_path, rpc_url)?;

    // Step 2: The merkle-proof (ncn-snapshot) program
    let merkle_proof_program = client.program(ncn_snapshot::id())?;

    // Step 3: The vote account the signer acts for
    let signer = effective_signer(squads, identity_keypair_arc.pubkey());
    let vote_account = resolve_vote_account(&program, &signer, vote_account).await?;

    // Step 4: Log the setup completion
    log::debug!(
        "setup_all completed successfully: payer_pubkey={}, vote_account={}",
        identity_keypair_arc.pubkey(),
        vote_account
    );

    Ok((
        identity_keypair_arc,
        vote_account,
        program,
        merkle_proof_program,
    ))
}

pub fn setup_all_with_staker(
    staker_keypair_path: String,
    rpc_url: Option<String>,
) -> Result<(
    Arc<DynSigner>,
    Program<Arc<DynSigner>>,
    Program<Arc<DynSigner>>,
)> {
    // Step 1: Load the staker keypair
    let staker_keypair = load_signer(&staker_keypair_path)?;
    let staker_keypair_arc = Arc::new(staker_keypair);

    // Step 2: Set the cluster
    let cluster = set_cluster(rpc_url);

    // Step 3: Create the Anchor client and program
    let client = Client::new(cluster.clone(), staker_keypair_arc.clone());
    let program = client.program(SvmgovProgram::id())?;

    let merkle_proof_program = client.program(ncn_snapshot::id())?;

    // Step 4: Log the setup completion
    log::debug!(
        "setup_all_with_staker completed successfully: staker_pubkey={}",
        staker_keypair_arc.pubkey()
    );

    // Return all variables
    Ok((staker_keypair_arc, program, merkle_proof_program))
}

fn load_signer(path: &str) -> Result<DynSigner> {
    if path.starts_with("usb://") {
        let uri = URIReference::try_from(path).context("Invalid Ledger URI")?;
        let locator = Locator::new_from_uri(&uri).context("Invalid Ledger locator")?;
        let derivation_path = DerivationPath::from_uri_key_query(&uri)
            .context("Invalid Ledger derivation path")?
            .unwrap_or_default();
        let wallet_manager = maybe_wallet_manager()?.ok_or(RemoteWalletError::NoDeviceFound)?;
        let signer =
            generate_remote_keypair(locator, derivation_path, &wallet_manager, false, "keypair")?;
        if let RemoteWalletType::Ledger(ledger) = &signer.wallet_type {
            let version = &ledger.version;
            if transaction::ledger_app_signs_v1((version.major, version.minor, version.patch)) {
                transaction::allow_v1_signing(signer.pubkey);
            } else {
                log::warn!(
                    "Ledger Solana app {version} cannot sign v1 transactions; sending legacy \
                     transactions. Update the app to {}.{}.{} or later to use v1.",
                    transaction::LEDGER_V1_MIN_APP_VERSION.0,
                    transaction::LEDGER_V1_MIN_APP_VERSION.1,
                    transaction::LEDGER_V1_MIN_APP_VERSION.2,
                );
            }
        }
        Ok(DynSigner(Arc::new(RemoteSigner(signer))))
    } else {
        let keypair = read_keypair_file(path)
            .map_err(|e| anyhow!("Failed to read keypair file {}: {}", path, e))?;
        Ok(DynSigner(Arc::new(keypair)))
    }
}

/// A hardware-wallet key, signing through `solana-remote-wallet`, whose own
/// `Signer` impl is for a newer major version of the trait than the CLI uses.
struct RemoteSigner(RemoteKeypair);

impl Signer for RemoteSigner {
    fn try_pubkey(&self) -> Result<Pubkey, SignerError> {
        Ok(self.0.pubkey)
    }

    fn try_sign_message(&self, message: &[u8]) -> Result<Signature, SignerError> {
        self.0
            .wallet_type
            .sign_message(&self.0.derivation_path, message)
            .map_err(|err| match err {
                RemoteWalletError::UserCancel => SignerError::UserCancel(
                    "remote wallet operation rejected by the user".to_string(),
                ),
                RemoteWalletError::NoDeviceFound => SignerError::NoDeviceFound,
                RemoteWalletError::InvalidInput(input) => SignerError::InvalidInput(input),
                err => SignerError::Protocol(err.to_string()),
            })
    }

    fn is_interactive(&self) -> bool {
        true
    }
}

fn load_identity_keypair(keypair_path: Option<String>) -> Result<DynSigner> {
    let path = keypair_path.ok_or_else(|| {
        anyhow!(
            "No identity keypair path provided. Please specify the path using the --keypair flag."
        )
    })?;
    let signer = load_signer(&path)?;
    println!("Loaded identity keypair address -> {:?}", signer.pubkey());
    Ok(signer)
}

/// Resolves the SPL vote account `signer` acts for: an explicit `--vote-account`
/// value, else the vote account whose node identity is the signer, else the
/// single vote account with an accepted vote delegation naming the signer.
pub async fn resolve_vote_account(
    program: &Program<Arc<DynSigner>>,
    signer: &Pubkey,
    vote_account: Option<String>,
) -> Result<Pubkey> {
    if let Some(vote_account) = vote_account {
        return Pubkey::from_str(&vote_account)
            .map_err(|_| anyhow!("Invalid vote account: {vote_account}"));
    }
    if let Ok(vote_account) = find_spl_vote_account(signer, &program.rpc()).await {
        return Ok(vote_account);
    }
    let delegated = find_accepted_vote_account_delegations(program, signer).await?;
    match delegated.as_slice() {
        [delegation] => Ok(delegation.subject),
        [] => Err(anyhow!(
            "No vote account found for {signer}: it is not the node identity of any current \
             vote account and no accepted vote delegation names it. Pass --vote-account to \
             act for a specific vote account (e.g. as its authorized withdrawer)."
        )),
        many => Err(anyhow!(
            "{signer} is the accepted vote delegate of {} vote accounts; pass --vote-account \
             to choose one:\n{}",
            many.len(),
            many.iter()
                .map(|d| format!("  {}", d.subject))
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

/// Fetches the `VoteDelegation` of `subject` (an SPL vote account or a staker's
/// wallet), or `None` when it has none.
pub async fn fetch_vote_delegation(
    program: &Program<Arc<DynSigner>>,
    subject: &Pubkey,
) -> Result<Option<VoteDelegation>> {
    let pda = derive_vote_delegation_pda(subject, &program.id());
    match program.account::<VoteDelegation>(pda).await {
        Ok(delegation) => Ok(Some(delegation)),
        Err(anchor_client::ClientError::AccountNotFound) => Ok(None),
        Err(e) => Err(anyhow!("Failed to fetch vote delegation {pda}: {e}")),
    }
}

/// The keys of a live SPL vote account that may act on its vote delegation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoteAccountAuthorities {
    pub node_pubkey: Pubkey,
    pub authorized_withdrawer: Pubkey,
}

/// Returns the accounts owned by `program_id` that match `config`, with their
/// data decoded. Fails if the RPC returns an account whose data cannot be
/// decoded.
pub async fn fetch_program_accounts(
    rpc: &RpcClient,
    program_id: &Pubkey,
    config: RpcProgramAccountsConfig,
) -> Result<Vec<(Pubkey, Account)>> {
    rpc.get_program_ui_accounts_with_config(program_id, config)
        .await?
        .into_iter()
        .map(|(pubkey, account)| {
            account
                .to_account()
                .map(|account| (pubkey, account))
                .ok_or_else(|| anyhow!("RPC returned undecodable data for account {pubkey}"))
        })
        .collect()
}

/// What a vote delegation's subject is, as the program decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteDelegationSubject {
    /// An SPL vote account with initialized vote state.
    LiveVoteAccount(VoteAccountAuthorities),
    /// An SPL vote account whose state a full withdrawal cleared. It cannot be
    /// delegated, and its delegation is removed under wallet rules.
    ClearedVoteAccount,
    /// Anything else: a staker wallet, or a vote account that no longer
    /// exists, both of which the program treats under wallet rules.
    Wallet,
}

/// Classifies an account by its owner and data the way the program classifies
/// a vote delegation subject.
pub fn classify_vote_delegation_subject(owner: &Pubkey, data: &[u8]) -> VoteDelegationSubject {
    use solana_sdk_ids::vote as vote_program;
    use solana_vote_interface::state::{VoteStateV4, VoteStateVersions};

    if owner != &vote_program::ID || data.len() != VoteStateV4::size_of() {
        return VoteDelegationSubject::Wallet;
    }
    if !VoteStateVersions::is_correct_size_and_initialized(data) {
        return VoteDelegationSubject::ClearedVoteAccount;
    }
    // Every vote state version stores `node_pubkey` then `authorized_withdrawer`
    // right after the 4-byte version tag, so both can be read without
    // version-specific decoding. The program re-derives them on-chain, so a
    // wrong read here is rejected rather than acted on.
    let key = |range: std::ops::Range<usize>| {
        Pubkey::try_from(&data[range]).expect("a full-size vote account holds its authorities")
    };
    VoteDelegationSubject::LiveVoteAccount(VoteAccountAuthorities {
        node_pubkey: key(4..36),
        authorized_withdrawer: key(36..68),
    })
}

/// Fetches `subject` and classifies it as a vote delegation subject.
pub async fn vote_delegation_subject(
    program: &Program<Arc<DynSigner>>,
    subject: &Pubkey,
) -> Result<VoteDelegationSubject> {
    let rpc = program.rpc();
    let account = rpc
        .get_account_with_commitment(subject, rpc.commitment())
        .await
        .map_err(|e| anyhow!("Failed to fetch {subject}: {e}"))?
        .value;
    Ok(account.map_or(VoteDelegationSubject::Wallet, |a| {
        classify_vote_delegation_subject(&a.owner, &a.data)
    }))
}

/// Lists the accepted vote delegations that name `delegate`, whatever their
/// subject (SPL vote accounts and staker wallets alike).
pub async fn find_accepted_vote_delegations(
    program: &Program<Arc<DynSigner>>,
    delegate: &Pubkey,
) -> Result<Vec<VoteDelegation>> {
    // `delegate` is the first field after the 8-byte discriminator.
    let filters = vec![RpcFilterType::Memcmp(Memcmp::new_base58_encoded(
        8,
        &delegate.to_bytes(),
    ))];
    let delegations = program
        .accounts::<VoteDelegation>(filters)
        .await
        .map_err(|e| anyhow!("Failed to look up vote delegations for {delegate}: {e}"))?;
    Ok(delegations
        .into_iter()
        .map(|(_, delegation)| delegation)
        .filter(|delegation| delegation.delegation_accepted)
        .collect())
}

/// Lists the accepted vote delegations naming `delegate` whose subject is an SPL
/// vote account, i.e. the validators the delegate may act for.
pub async fn find_accepted_vote_account_delegations(
    program: &Program<Arc<DynSigner>>,
    delegate: &Pubkey,
) -> Result<Vec<VoteDelegation>> {
    let delegations = find_accepted_vote_delegations(program, delegate).await?;
    if delegations.is_empty() {
        return Ok(delegations);
    }
    let subjects: Vec<Pubkey> = delegations.iter().map(|d| d.subject).collect();
    let accounts = program
        .rpc()
        .get_multiple_accounts(&subjects)
        .await
        .map_err(|e| anyhow!("Failed to classify vote delegation subjects: {e}"))?;
    Ok(delegations
        .into_iter()
        .zip(accounts)
        .filter(|(_, account)| {
            account
                .as_ref()
                .is_some_and(|a| a.owner == solana_sdk_ids::vote::ID)
        })
        .map(|(delegation, _)| delegation)
        .collect())
}

async fn find_spl_vote_account(
    validator_identity: &Pubkey,
    rpc_client: &RpcClient,
) -> Result<Pubkey> {
    let vote_accounts = rpc_client.get_vote_accounts().await?;

    let vote_account = vote_accounts
        .current
        .iter()
        .find(|vote_acc| vote_acc.node_pubkey == validator_identity.to_string())
        .ok_or(anyhow!(
            "No Vote account found associated with this validator identity"
        ))?;

    Ok(Pubkey::from_str(&vote_account.vote_pubkey)?)
}

fn set_cluster(rpc_url: Option<String>) -> Cluster {
    if let Some(rpc_url) = rpc_url {
        let wss_url = rpc_url.replace("https://", "wss://");
        Cluster::Custom(rpc_url, wss_url)
    } else {
        Cluster::Custom(DEFAULT_RPC_URL.to_string(), DEFAULT_WSS_URL.to_string())
    }
}

pub fn anchor_client_setup(
    rpc_url: Option<String>,
    payer: Arc<DynSigner>,
) -> Result<Program<Arc<DynSigner>>> {
    // Set up the cluster
    let cluster = set_cluster(rpc_url);

    // Create the Anchor client
    let client = Client::new(cluster, payer.clone());
    let program = client.program(SvmgovProgram::id())?;
    Ok(program)
}

/// Setup for admin-only commands: loads the signer keypair and program, but
/// does NOT require the signer to have an associated vote account.
pub fn setup_admin(
    keypair_path: Option<String>,
    rpc_url: Option<String>,
) -> Result<(Arc<DynSigner>, Program<Arc<DynSigner>>)> {
    let (payer, program, _client) = setup_signer_and_program(keypair_path, rpc_url)?;
    Ok((payer, program))
}

impl fmt::Display for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let author_str = self.author.to_string();
        let short_author = format!(
            "{}...{}",
            &author_str[..4],
            &author_str[author_str.len() - 4..]
        );
        let wrapped_desc = wrap(&self.description, 80);

        writeln!(f, "{:<25} {}", "Proposal:", self.title)?;
        writeln!(f, "{:<25} {}", "Author:", short_author)?;
        writeln!(f, "{:<25} epoch {}", "Created:", self.creation_epoch)?;
        writeln!(f, "{:<25} epoch {}", "Starts:", self.start_epoch)?;
        writeln!(
            f,
            "{:<25} epoch {}",
            "Voting Available Through:",
            self.end_epoch.saturating_sub(1)
        )?;
        writeln!(
            f,
            "{:<25} {} bp ({:.2}%)",
            "Proposer Stake Weight:",
            self.proposer_stake_weight_bp,
            self.proposer_stake_weight_bp as f64 / 100.0
        )?;
        writeln!(
            f,
            "{:<25} {} lamports (~{:.2} SOL)",
            "Cluster Support:",
            self.cluster_support_lamports,
            self.cluster_support_lamports / LAMPORTS_PER_SOL
        )?;
        writeln!(
            f,
            "{:<25} {} lamports (~{:.2} SOL)",
            "For Votes:",
            self.for_votes_lamports,
            self.for_votes_lamports / LAMPORTS_PER_SOL
        )?;
        writeln!(
            f,
            "{:<25} {} lamports (~{:.2} SOL)",
            "Against Votes:",
            self.against_votes_lamports,
            self.against_votes_lamports / LAMPORTS_PER_SOL
        )?;
        writeln!(
            f,
            "{:<25} {} lamports (~{:.2} SOL)",
            "Abstain Votes:",
            self.abstain_votes_lamports,
            self.abstain_votes_lamports / LAMPORTS_PER_SOL
        )?;
        writeln!(
            f,
            "{:<25} {}",
            "Voting:",
            if self.voting { "Yes" } else { "No" }
        )?;
        writeln!(
            f,
            "{:<25} {}",
            "Finalized:",
            if self.finalized { "Yes" } else { "No" }
        )?;

        writeln!(f, "{:<25}", "Description:")?;
        for line in wrapped_desc {
            writeln!(f, "  {}", line)?;
        }
        Ok(())
    }
}

impl fmt::Display for Vote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let validator_str = self.validator.to_string();
        let short_validator = format!(
            "{}...{}",
            &validator_str[..4],
            &validator_str[validator_str.len() - 4..]
        );
        let proposal_str = self.proposal.to_string();
        let short_proposal = format!(
            "{}...{}",
            &proposal_str[..4],
            &proposal_str[proposal_str.len() - 4..]
        );
        let timestamp = Utc
            .timestamp_opt(self.vote_timestamp, 0)
            .single()
            .unwrap_or_default();
        let formatted_timestamp = timestamp.format("%Y-%m-%d %H:%M:%S UTC").to_string();

        writeln!(f, "{:<15} {}", "Validator:", short_validator)?;
        writeln!(f, "{:<15} {}", "Proposal:", short_proposal)?;
        writeln!(
            f,
            "{:<15} {} bp ({:.2}%)",
            "For Votes:",
            self.for_votes_bp,
            self.for_votes_bp as f64 / 100.0
        )?;
        writeln!(
            f,
            "{:<15} {} bp ({:.2}%)",
            "Against Votes:",
            self.against_votes_bp,
            self.against_votes_bp as f64 / 100.0
        )?;
        writeln!(
            f,
            "{:<15} {} bp ({:.2}%)",
            "Abstain Votes:",
            self.abstain_votes_bp,
            self.abstain_votes_bp as f64 / 100.0
        )?;
        writeln!(f, "{:<15} {}", "Timestamp:", formatted_timestamp)?;
        Ok(())
    }
}

pub fn derive_vote_pda(
    proposal_pubkey: &Pubkey,
    vote_account: &Pubkey,
    program_id: &Pubkey,
) -> Pubkey {
    let seeds = &[b"vote", proposal_pubkey.as_ref(), vote_account.as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

pub fn derive_proposal_pda(seed: u64, vote_account: &Pubkey, program_id: &Pubkey) -> Pubkey {
    let seeds = &[b"proposal", &seed.to_le_bytes(), vote_account.as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

pub fn derive_proposal_index_pda(program_id: &Pubkey) -> Pubkey {
    let seeds = &[&b"index"[..]];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

/// Derives the Support PDA using the seeds [b"support", proposal, spl_vote_account]
/// This matches the on-chain derivation in the support_proposal instruction.
pub fn derive_support_pda(
    proposal_pubkey: &Pubkey,
    vote_account: &Pubkey,
    program_id: &Pubkey,
) -> Pubkey {
    let seeds = &[b"support", proposal_pubkey.as_ref(), vote_account.as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

pub fn derive_vote_override_pda(
    proposal_pubkey: &Pubkey,
    stake_account: &Pubkey,
    validator_vote_pda: &Pubkey,
    program_id: &Pubkey,
) -> Pubkey {
    let seeds = &[
        b"vote_override",
        proposal_pubkey.as_ref(),
        stake_account.as_ref(),
        validator_vote_pda.as_ref(),
    ];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

pub fn derive_vote_override_cache_pda(
    proposal_pubkey: &Pubkey,
    validator_vote_pda: &Pubkey,
    program_id: &Pubkey,
) -> Pubkey {
    let seeds = &[
        b"vote_override_cache",
        proposal_pubkey.as_ref(),
        validator_vote_pda.as_ref(),
    ];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}
/// Derives the VoteDelegation PDA using the seeds [b"vote_delegation", subject],
/// where the subject is an SPL vote account or a staker's voting wallet.
pub fn derive_vote_delegation_pda(subject: &Pubkey, program_id: &Pubkey) -> Pubkey {
    let seeds = &[b"vote_delegation".as_ref(), subject.as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

pub fn derive_global_config_pda(program_id: &Pubkey) -> Pubkey {
    let seeds = &[b"global_config".as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, program_id);
    pda
}

/// Derives the ProgramData PDA for an upgradeable program: the account owned by the
/// BPF Upgradeable Loader that stores the program's upgrade authority. This matches the
/// `program_data` account required by `initialize_config`.
pub fn derive_program_data_pda(program_id: &Pubkey) -> Pubkey {
    let seeds = &[program_id.as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, &bpf_loader_upgradeable::ID);
    pda
}

pub async fn fetch_global_config(program: &Program<Arc<DynSigner>>) -> Result<GlobalConfig> {
    let pda = derive_global_config_pda(&program.id());
    program
        .account::<GlobalConfig>(pda)
        .await
        .map_err(|e| anyhow!("Failed to fetch GlobalConfig: {}", e))
}

/// Estimate the Unix timestamp at which voting expires for a proposal — i.e. the start of
/// `end_epoch`, after which voting is no longer valid (`current_epoch < end_epoch`). This is
/// the recommended value for a `MetaMerkleProof` `close_timestamp`, after which the proof may
/// be closed permissionlessly.
///
/// There is no on-chain expiry timestamp (the proposal only stores `end_epoch`), so this
/// estimates it: anchor to a recent confirmed block time and project forward to the start of
/// `end_epoch` at ~400ms/slot. If voting has already ended the result is in the past, which
/// correctly allows immediate permissionless close.
///
/// The 400ms/slot projection assumes the network runs at the default slot time. When slots are
/// slower the chain reaches `end_epoch` later in wall-clock time than estimated, so a bare
/// estimate can land before voting truly ends and let the proof be closed too soon. To stay on
/// the safe side we add a buffer to forward-looking estimates: a percentage of the projected
/// window (the error grows with distance to `end_epoch`) with a fixed floor (so proposals
/// ending near an epoch boundary still get a meaningful grace window). The buffer is only added
/// when projecting into the future — already-expired proposals keep a past timestamp and stay
/// immediately closable.
pub async fn compute_vote_expiry_timestamp(
    program: &Program<Arc<DynSigner>>,
    end_epoch: u64,
) -> Result<i64> {
    const MS_PER_SLOT: i64 = 400; // solana_sdk::clock::DEFAULT_MS_PER_SLOT
    const BUFFER_PCT: i64 = 20; // tolerate an average of ~480ms/slot over the projection
    const MIN_BUFFER_SECONDS: i64 = 3600; // floor for proposals ending near an epoch boundary

    let rpc = program.rpc();

    // Use the confirmed commitment so the reference slot has a block time available — the
    // processed chain head is frequently unconfirmed and `get_block_time` would fail for it.
    let info = rpc
        .get_epoch_info_with_commitment(CommitmentConfig::confirmed())
        .await
        .map_err(|e| anyhow!("Failed to fetch epoch info: {}", e))?;

    // Absolute slot at the start of `end_epoch` — the point at which voting expires.
    let epoch_start_slot = (info.absolute_slot - info.slot_index) as i64;
    let target_slot =
        epoch_start_slot + (end_epoch as i64 - info.epoch as i64) * info.slots_in_epoch as i64;

    // Anchor the estimate to a real block time and project forward. Whichever slot resolves is
    // used as the reference, so the slot delta (and thus the estimate) stays consistent.
    let (ref_slot, ref_time) = block_time_at_or_before(&rpc, info.absolute_slot).await?;
    let slot_delta = target_slot - ref_slot as i64;

    let projected_secs = slot_delta * MS_PER_SLOT / 1000;
    let buffer = if projected_secs > 0 {
        std::cmp::max(projected_secs * BUFFER_PCT / 100, MIN_BUFFER_SECONDS)
    } else {
        0
    };

    Ok(ref_time + projected_secs + buffer)
}

/// Fetch a block time at or before `slot`, walking backwards over skipped slots (which have no
/// block and therefore no block time) until one resolves. Returns the `(slot, unix_timestamp)`
/// pair that succeeded.
async fn block_time_at_or_before(rpc: &RpcClient, slot: u64) -> Result<(u64, i64)> {
    const MAX_ATTEMPTS: u32 = 8;

    let mut slot = slot;
    let mut last_tried = slot;
    let mut last_err = None;
    for _ in 0..MAX_ATTEMPTS {
        last_tried = slot;
        match rpc.get_block_time(slot).await {
            Ok(time) => return Ok((slot, time)),
            Err(e) => {
                last_err = Some(e.to_string());
                slot = slot.saturating_sub(1);
            }
        }
    }

    Err(anyhow!(
        "Failed to fetch a recent block time (tried {} slots ending at {}): {}",
        MAX_ATTEMPTS,
        last_tried,
        last_err.unwrap_or_else(|| "unknown error".to_string())
    ))
}

/// Derives the ProgramConfig PDA using the seeds [b"ProgramConfig"]
/// This matches the on-chain derivation in the support_proposal instruction.
pub fn derive_program_config_pda(ballot_program_id: &Pubkey) -> Pubkey {
    let seeds = &[b"ProgramConfig".as_ref()];
    let (pda, _) = Pubkey::find_program_address(seeds, ballot_program_id);
    pda
}

pub const SLOTS_PER_EPOCH: u64 = 432_000;

/// Derives the ballot snapshot slot using the same checked schedule as the
/// on-chain support and retally handlers.
pub fn proposal_snapshot_slot(
    current_epoch: u64,
    current_slot: u64,
    discussion_epochs: u64,
    snapshot_epoch_extension: u64,
    snapshot_slot_offset: i64,
) -> Result<u64> {
    validate_snapshot_slot_offset(snapshot_slot_offset)?;

    let snapshot_epoch = current_epoch
        .checked_add(discussion_epochs)
        .and_then(|epoch| epoch.checked_add(snapshot_epoch_extension))
        .ok_or_else(|| anyhow!("proposal snapshot epoch overflowed"))?;
    let voting_start_epoch = snapshot_epoch
        .checked_add(1)
        .ok_or_else(|| anyhow!("proposal voting start epoch overflowed"))?;
    let snapshot_epoch_start = snapshot_epoch
        .checked_mul(SLOTS_PER_EPOCH)
        .ok_or_else(|| anyhow!("proposal snapshot slot overflowed"))?;
    let snapshot_epoch_start = i64::try_from(snapshot_epoch_start)
        .map_err(|_| anyhow!("proposal snapshot slot exceeds the supported range"))?;
    let snapshot_slot = snapshot_epoch_start
        .checked_add(snapshot_slot_offset)
        .and_then(|slot| u64::try_from(slot).ok())
        .ok_or_else(|| anyhow!("snapshot slot offset produces an invalid slot"))?;

    if snapshot_slot <= current_slot {
        return Err(anyhow!(
            "snapshot slot {snapshot_slot} must be after the current slot {current_slot}"
        ));
    }

    let voting_start_slot = voting_start_epoch
        .checked_mul(SLOTS_PER_EPOCH)
        .ok_or_else(|| anyhow!("proposal voting start slot overflowed"))?;
    if voting_start_slot.saturating_sub(snapshot_slot) < ncn_snapshot::MIN_VOTE_EXPIRY_SLOTS {
        return Err(anyhow!(
            "snapshot slot must leave at least {} slots before voting starts",
            ncn_snapshot::MIN_VOTE_EXPIRY_SLOTS
        ));
    }

    Ok(snapshot_slot)
}

/// Validates the configured offset against the NCN ballot's minimum voting
/// window. Negative offsets remain valid and are checked when a proposal is
/// activated.
pub fn validate_snapshot_slot_offset(snapshot_slot_offset: i64) -> Result<()> {
    let latest = SLOTS_PER_EPOCH
        .checked_sub(ncn_snapshot::MIN_VOTE_EXPIRY_SLOTS)
        .ok_or_else(|| anyhow!("minimum NCN voting window exceeds one epoch"))?;
    if snapshot_slot_offset > latest as i64 {
        return Err(anyhow!(
            "snapshot_slot_offset must be at most {latest} to leave {} slots before voting starts",
            ncn_snapshot::MIN_VOTE_EXPIRY_SLOTS
        ));
    }
    Ok(())
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn proposal_snapshot_slot_matches_program_schedule() {
        assert_eq!(
            proposal_snapshot_slot(5, 2_160_100, 2, 1, 1_000).unwrap(),
            3_457_000
        );
    }

    #[test]
    fn snapshot_offset_accepts_latest_valid_boundary() {
        let latest = (SLOTS_PER_EPOCH - ncn_snapshot::MIN_VOTE_EXPIRY_SLOTS) as i64;
        assert!(validate_snapshot_slot_offset(latest).is_ok());
        assert!(validate_snapshot_slot_offset(latest + 1).is_err());
    }

    #[test]
    fn proposal_snapshot_slot_rejects_backdating_and_overflow() {
        assert!(proposal_snapshot_slot(2, 864_000, 0, 0, 0).is_err());
        assert!(proposal_snapshot_slot(u64::MAX, 0, 1, 0, 0).is_err());
        assert!(proposal_snapshot_slot(0, 0, 0, 0, -1).is_err());
    }
}

#[cfg(test)]
mod signer_tests {
    use super::*;
    use solana_keypair::{Keypair, write_keypair};

    #[test]
    fn file_signer_preserves_pubkey_and_signatures_for_identity_and_staker() {
        let keypair = Keypair::new();
        let mut file = tempfile::NamedTempFile::new().unwrap();
        write_keypair(&keypair, file.as_file_mut()).unwrap();
        let path = file.path().to_str().unwrap().to_string();
        let (identity, _, _) = setup_signer_and_program(Some(path.clone()), None).unwrap();
        let (staker, _, _) = setup_all_with_staker(path, None).unwrap();
        let message = b"signer regression test";

        for signer in [identity, staker] {
            assert_eq!(signer.pubkey(), keypair.pubkey());
            assert!(!signer.is_interactive());
            let signature = signer.try_sign_message(message).unwrap();
            assert!(signature.verify(keypair.pubkey().as_ref(), message));
        }
    }

    #[test]
    fn invalid_ledger_derivation_is_rejected_before_device_access() {
        for uri in [
            "usb://ledger?key=invalid",
            "usb://ledger?key=0/0/0",
            "usb://ledger?key=0&other=1",
        ] {
            let error = load_signer(uri)
                .err()
                .expect("invalid derivation must fail");
            assert_eq!(error.to_string(), "Invalid Ledger derivation path");
        }
    }

    #[test]
    fn missing_or_invalid_keypair_file_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keypair.json");
        for contents in [None, Some("not json"), Some("[1,2,3]")] {
            if let Some(contents) = contents {
                std::fs::write(&path, contents).unwrap();
            }
            let error = load_signer(path.to_str().unwrap())
                .err()
                .expect("invalid file must fail");
            assert!(error.to_string().contains("Failed to read keypair file"));
        }
    }
}

#[cfg(test)]
mod vote_subject_tests {
    use super::*;
    use solana_sdk_ids::vote as vote_program;
    use solana_vote_interface::state::VoteStateV4;

    #[test]
    fn a_vote_account_cleared_by_full_withdrawal_is_not_read_as_live() {
        // The CLI used to read the zeroed bytes as authorities, so removal
        // rejected the subject key and sent the zero key as rent recipient.
        let cleared = vec![0u8; VoteStateV4::size_of()];
        assert_eq!(
            classify_vote_delegation_subject(&vote_program::ID, &cleared),
            VoteDelegationSubject::ClearedVoteAccount
        );

        let node = Pubkey::new_unique();
        let withdrawer = Pubkey::new_unique();
        let mut live = cleared.clone();
        live[..4].copy_from_slice(&3u32.to_le_bytes());
        live[4..36].copy_from_slice(node.as_ref());
        live[36..68].copy_from_slice(withdrawer.as_ref());
        assert_eq!(
            classify_vote_delegation_subject(&vote_program::ID, &live),
            VoteDelegationSubject::LiveVoteAccount(VoteAccountAuthorities {
                node_pubkey: node,
                authorized_withdrawer: withdrawer,
            })
        );

        assert_eq!(
            classify_vote_delegation_subject(&Pubkey::default(), &[]),
            VoteDelegationSubject::Wallet
        );
    }
}
