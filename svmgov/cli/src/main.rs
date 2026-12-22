mod config;
mod constants;
mod instructions;
mod utils;

use anchor_client::anchor_lang::{self, declare_program};
use anyhow::{Result, anyhow};
use clap::{Parser, Subcommand};
use solana_pubkey::Pubkey;
use solana_rpc_client::nonblocking::rpc_client::RpcClient;

use config::{Config, check_genesis_hash, resolve_rpc_url};
use constants::*;
use utils::{
    commands,
    config_command::{ConfigSubcommand, handle_config_command},
    init,
    proposal_link::validate_description_structure,
    squads::{SquadsCliOpts, resolve_multisig},
    utils::*,
};

declare_program!(svmgov_program);

// anchor idl init --provider.cluster http://86.109.14.141:8899 --provider.wallet /path/to/wallet.json -f target/idl/my_program.json 4igPvJuaCVUCwqaQ3q7L8Y5JL5G1vsDCfLGMMoNthmSt

#[derive(Parser)]
#[command(
    name = "svmgov",
    version,
    about = "A simple CLI to help creating and voting on validator governance proposals.",
    long_about = "svmgov is a command-line tool for interacting with the Solana Validator Governance program. \
                    It allows users to create proposals, support proposals, cast votes, tally votes, and view proposals and votes.\n\n\
                    Environment variables can be used for global options: SVMGOV_KEY for --keypair and SVMGOV_RPC for --rpc-url. \
                    Flags override env vars if both are provided.\n\n\
                    To get started, use one of the subcommands below. For example, to list all proposals:\n\
                    $ svmgov --rpc-url https://api.mainnet-beta.solana.com proposal \"4HarXuo8QjE5GSGzuUxHA1cnNM9mFt2th2JQAC5DSNqU\"\n\n\
                    For more information on each subcommand, use --help, e.g., `svmgov create-proposal --help`."
)]
struct Cli {
    /// Keypair JSON file or Ledger URI used to sign transactions.
    #[arg(
        short = 'k',
        long = "keypair",
        help = "Signer keypair JSON file or Ledger URI, e.g. usb://ledger?key=0/0 (or SVMGOV_KEY)",
        global = true,
        env = SVMGOV_KEY_ENV
    )]
    keypair: Option<String>,

    /// Custom rpc url. This argument is also global and can be used with any subcommand.
    #[arg(
        short,
        long,
        help = "Custom rpc url (or set via SVMGOV_RPC env var)",
        global = true,
        env = SVMGOV_RPC_ENV
    )]
    rpc_url: Option<String>,

    /// Network for fetching merkle proofs and for choosing the default RPC endpoint.
    /// Overrides the value from config.
    #[arg(
        short,
        long,
        help = "Network for merkle proofs and the default RPC (overrides config value)",
        global = true
    )]
    network: Option<String>,

    /// Route the transaction through this Squads vault.
    #[arg(
        long = "squads",
        help = "Squads vault address (multisig state addresses are also accepted); creates a vault transaction + proposal",
        global = true
    )]
    squads: Option<Pubkey>,

    /// Vault index within the multisig (defaults to 0).
    #[arg(
        long = "squads-vault-index",
        help = "Vault index within the Squads multisig; must match the supplied vault address",
        default_value_t = 0,
        global = true
    )]
    squads_vault_index: u8,

    /// Optional memo attached to the created vault transaction.
    #[arg(
        long = "squads-memo",
        help = "Optional memo attached to the Squads vault transaction",
        global = true
    )]
    squads_memo: Option<String>,

    /// Optional non-canonical Squads program ID.
    #[arg(
        long = "squads-program-id",
        help = "Override the Squads program ID (for non-canonical deployments)",
        global = true
    )]
    squads_program_id: Option<Pubkey>,

    /// Subcommands for the CLI
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    #[command(
        about = "Create a proposal to vote on",
        long_about = "This command creates a new governance proposal with the help of the Solana Validator Governance program. \
                      It requires a title and a link to a proposal in the solana-foundation/solana-governance-proposals repo for the proposal description, and optionally a unique seed to derive the proposal's address (PDA). \
                      The identity keypair is required to sign the transaction, and an optional RPC URL can be provided to connect to the chain.\n\n\
                      Examples:\n\
                      $ svmgov -k /path/to/key.json create-proposal --title \"New Governance Rule\" --description \"https://github.com/solana-foundation/solana-governance-proposals/blob/<commit-sha>/proposals/sgp-0001-title.md\"\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com create-proposal --seed 42 --title \"New Governance Rule\" --description \"https://github.com/solana-foundation/solana-governance-proposals/blob/<commit-sha>/proposals/sgp-0001-title.md\""
    )]
    CreateProposal {
        /// Optional unique seed for the proposal (used to derive the PDA).
        #[arg(long, help = "Unique seed for the proposal (optional)")]
        seed: Option<u64>,

        /// Title of the proposal.
        #[arg(long, help = "Proposal title")]
        title: String,

        /// Link in solana-foundation/solana-governance-proposals for the proposal description.
        #[arg(
            long,
            help = "Proposal link in https://github.com/solana-foundation/solana-governance-proposals (no .. path segments)"
        )]
        description: String,

        /// Skip the network check that the linked proposal file exists.
        #[arg(
            long,
            help = "Skip the network check that the --description file exists"
        )]
        skip_link_check: bool,

        /// Also support the proposal in the same transaction.
        #[arg(
            long,
            help = "Add the support instruction to the proposal creation transaction"
        )]
        with_support: bool,

        /// SPL vote account to act for.
        #[arg(
            long,
            help = "SPL vote account to act for; defaults to the signer's own vote account, or the one whose vote is delegated to the signer"
        )]
        vote_account: Option<String>,
    },

    #[command(
        about = "Update a proposal document before voting starts",
        long_about = "Updates a proposal's commit-pinned markdown document URL. Only the proposal author may update it, and updates are allowed during support and discussion but never once voting begins.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json update-proposal-description --proposal-id <PROPOSAL_PUBKEY> --description https://github.com/solana-foundation/solana-governance-proposals/blob/<commit-sha>/proposals/sgp-0001-title.md"
    )]
    UpdateProposalDescription {
        #[arg(long, help = "Proposal PDA address")]
        proposal_id: String,

        #[arg(
            long,
            help = "Commit-pinned markdown URL in solana-governance-proposals"
        )]
        description: String,

        #[arg(
            long,
            help = "Skip the network and frontmatter verification of --description"
        )]
        skip_link_check: bool,
    },

    #[command(
        about = "Support a proposal to vote on",
        long_about = "This command allows an eligible validator to support a governance proposal, making it available for voting. \
                      It requires the proposal ID and the validator's identity keypair to sign the transaction. \
                      An optional RPC URL can be provided to connect to the chain.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com support-proposal --proposal-id \"123\""
    )]
    SupportProposal {
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,

        /// SPL vote account to act for.
        #[arg(
            long,
            help = "SPL vote account to act for; defaults to the signer's own vote account, or the one whose vote is delegated to the signer"
        )]
        vote_account: Option<String>,
    },

    #[command(
        about = "Re-tally a proposal's support at the current epoch",
        long_about = "This command re-measures every recorded supporter's stake at the current epoch and, \
                      if the cluster support threshold is now met, activates voting on the proposal. \
                      It is permissionless: any funded keypair may call it. Useful when stake drift alone \
                      pushed a proposal over the threshold and no new supporter arrives to trigger a re-measure.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com retally-support --proposal-id \"123\""
    )]
    RetallySupport {
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,
    },

    #[command(
        about = "Grow pre-delegation Vote and VoteOverride accounts to the current layout (one-time, permissionless)",
        long_about = "Finds every Vote and VoteOverride account recorded before vote delegation existed and grows \
                      it to the current layout, where `delegate_signer` reads as None. Anyone may run it; the \
                      signer pays the added rent (about 0.00023 SOL per record) and transaction fees. Records are \
                      migrated in batches and the command may be re-run safely: migrated records are skipped.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/payer.json migrate-vote-records\n\
                      $ svmgov migrate-vote-records --dry-run"
    )]
    MigrateVoteRecords {
        /// Only report how many records need migrating.
        #[arg(long, help = "List the legacy records without sending transactions")]
        dry_run: bool,
    },

    #[command(
        about = "Cast a vote on a proposal",
        long_about = "This command casts a vote on a live governance proposal. \
                      Voters specify how to allocate their stake weight across 'For', 'Against', and 'Abstain' using basis points, which must sum to 10,000 (representing 100% of their stake). \
                      It requires the proposal ID and the identity keypair to sign the vote. An optional RPC URL can be provided to connect to the chain.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com cast-vote --proposal-id 123 --for-votes 6000 --against-votes 3000 --abstain-votes 1000"
    )]
    /// Voters submit their votes via the program, specifying how they allocate their
    /// stake weight across the three options. For example, a voter with 100 SOL might assign
    /// 6,000 basis points (60%) to "for," 3,000 (30%) to "against," and 1,000 (10%) to "abstain."
    /// Each voter’s allocation must sum to 10,000 basis points (100% of their stake).
    /// svmgov -k /path/to/key.json cast-vote --proposal-id "123" --for-votes 6000 --against-votes 3000 --abstain-votes 1000
    CastVote {
        /// Proposal ID for which the vote is being cast (proposal Pubkey).
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,

        /// Basis points for 'For' vote.
        #[arg(long, help = "Basis points for 'For'")]
        for_votes: u64,

        /// Basis points for 'Against' vote.
        #[arg(long, help = "Basis points for 'Against'")]
        against_votes: u64,

        /// Basis points for 'Abstain' vote.
        #[arg(long, help = "Basis points for 'Abstain'")]
        abstain_votes: u64,

        /// Optional override for the MetaMerkleProof close timestamp.
        #[arg(
            long,
            help = "MetaMerkleProof close timestamp (Unix seconds); defaults to the proposal's vote-expiry time"
        )]
        close_timestamp: Option<i64>,

        /// SPL vote account to act for.
        #[arg(
            long,
            help = "SPL vote account to act for; defaults to the signer's own vote account, or the one whose vote is delegated to the signer"
        )]
        vote_account: Option<String>,
    },

    #[command(
        about = "Modify an existing vote on a proposal",
        long_about = "This command modifies an existing vote on a live governance proposal. \
                      Voters can update how they allocate their stake weight across 'For', 'Against', and 'Abstain' using basis points, which must sum to 10,000 (representing 100% of their stake). \
                      It requires the proposal ID and the identity keypair to sign the modification. An optional RPC URL can be provided to connect to the chain.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com modify-vote --proposal-id 123 --for-votes 7000 --against-votes 2000 --abstain-votes 1000"
    )]
    ModifyVote {
        /// Proposal ID for which the vote is being modified (proposal Pubkey).
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,

        /// Basis points for 'For' vote.
        #[arg(long, help = "Basis points for 'For'")]
        for_votes: u64,

        /// Basis points for 'Against' vote.
        #[arg(long, help = "Basis points for 'Against'")]
        against_votes: u64,

        /// Basis points for 'Abstain' vote.
        #[arg(long, help = "Basis points for 'Abstain'")]
        abstain_votes: u64,

        /// SPL vote account to act for.
        #[arg(
            long,
            help = "SPL vote account to act for; defaults to the signer's own vote account, or the one whose vote is delegated to the signer"
        )]
        vote_account: Option<String>,
    },

    #[command(
        about = "Delegate a validator's or staker's governance vote to another key (step 1 of 2)",
        long_about = "Names another key as the governance voter for an SPL vote account or for a staker's \
                      wallet, so the validator identity or the cold stake authority never has to sign \
                      governance transactions. A vote account delegation must be signed by its node identity \
                      or authorized withdrawer (pass --vote-account when signing as the withdrawer); a wallet \
                      delegation (--wallet) by the wallet itself. The delegation is inert until the delegate \
                      runs `accept-vote-delegation`; from then on the delegate alone acts for the subject \
                      (creating, supporting, voting and modifying for a vote account; overriding for a \
                      wallet's stake), and the subject's own key is locked out until the delegation is \
                      removed.\n\n\
                      Examples:\n\
                      $ svmgov -k /path/to/identity.json delegate-vote --delegate <DELEGATE_PUBKEY>\n\
                      $ svmgov -k /path/to/staker.json delegate-vote --wallet --delegate <DELEGATE_PUBKEY>"
    )]
    DelegateVote {
        /// Key that will vote on behalf of the subject.
        #[arg(
            long,
            help = "Base58 pubkey that will vote for the vote account or wallet"
        )]
        delegate: String,

        /// SPL vote account to delegate.
        #[arg(
            long,
            conflicts_with = "wallet",
            help = "SPL vote account to delegate; defaults to the one whose node identity is the signer (required when signing as the authorized withdrawer)"
        )]
        vote_account: Option<String>,

        /// Delegate the signer's own wallet (a staker's override vote) instead of a vote account.
        #[arg(
            long,
            help = "Delegate the signer's own wallet: the override vote for every stake account it is the voting wallet of"
        )]
        wallet: bool,
    },

    #[command(
        about = "Accept a pending vote delegation (step 2 of 2, delegate only)",
        long_about = "Completes a vote delegation. Must be signed by the delegate named in `delegate-vote`. \
                      On success the delegate alone votes for the subject.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/delegate.json accept-vote-delegation --subject <VOTE_ACCOUNT_OR_WALLET>"
    )]
    AcceptVoteDelegation {
        /// SPL vote account or staker wallet whose delegation is being accepted.
        #[arg(
            long,
            help = "SPL vote account or staker wallet whose delegation to accept"
        )]
        subject: String,
    },

    #[command(
        about = "Remove a vote delegation",
        long_about = "Removes a vote delegation and returns its rent to the subject's root authority: a vote \
                      account's authorized withdrawer, or the wallet itself. The delegate may always remove it. \
                      For a vote account the authorized withdrawer may always remove it and the node identity \
                      only while it is still pending acceptance; for a wallet the wallet may always remove it.\n\n\
                      Examples:\n\
                      $ svmgov -k /path/to/delegate.json remove-vote-delegation\n\
                      $ svmgov -k /path/to/withdrawer.json remove-vote-delegation --vote-account <VOTE_ACCOUNT>\n\
                      $ svmgov -k /path/to/staker.json remove-vote-delegation --wallet\n\
                      $ svmgov -k /path/to/delegate.json remove-vote-delegation --subject <STAKER_WALLET>"
    )]
    RemoveVoteDelegation {
        /// SPL vote account or staker wallet whose delegation is being removed.
        #[arg(
            long,
            conflicts_with_all = ["vote_account", "wallet"],
            help = "SPL vote account or staker wallet whose delegation to remove, e.g. for a delegate resigning from a staker's delegation"
        )]
        subject: Option<String>,

        /// SPL vote account whose delegation is being removed.
        #[arg(
            long,
            conflicts_with = "wallet",
            help = "SPL vote account whose delegation to remove; defaults to the signer's own vote account, or the one delegated to the signer"
        )]
        vote_account: Option<String>,

        /// Remove the delegation of the signer's own wallet.
        #[arg(long, help = "Remove the delegation of the signer's own wallet")]
        wallet: bool,
    },

    #[command(
        about = "Show the vote delegation of a vote account or staker wallet",
        long_about = "Displays who, if anyone, is delegated to vote for an SPL vote account or a staker's \
                      wallet and whether the delegation has been accepted.\n\n\
                      Example:\n\
                      $ svmgov show-vote-delegation --subject <VOTE_ACCOUNT_OR_WALLET>"
    )]
    ShowVoteDelegation {
        /// SPL vote account or staker wallet to inspect.
        #[arg(long, help = "SPL vote account or staker wallet to inspect")]
        subject: String,

        /// Output the delegation as JSON.
        #[arg(long)]
        json: bool,
    },

    #[command(
        about = "Finalize a proposal after voting period has ended",
        long_about = "This command sends a transaction to finalize a governance proposal after its voting period has ended. \
                      It requires the proposal ID and the identity keypair to interact with the chain. \
                      An optional RPC URL can be provided to connect to the chain. \
                      The proposal must be in a finalized state (voting period ended) to be finalized.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com finalize-proposal --proposal-id \"123\""
    )]
    FinalizeProposal {
        /// Proposal ID to finalize.
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,
    },

    #[command(
        about = "Display a proposal and its details",
        long_about = "This command retrieves and displays a governance proposal and its details from the Solana Validator Governance program. \
                      An optional RPC URL can be provided to connect to the chain; otherwise, a default URL is used.\n\n\
                      Examples:\n\
                      $ svmgov --rpc-url https://api.mainnet-beta.solana.com proposal \"4HarXuo8QjE5GSGzuUxHA1cnNM9mFt2th2JQAC5DSNqU\""
    )]
    Proposal {
        /// Proposal ID to display
        proposal_id: String,

        /// Output the proposal details as JSON.
        #[arg(long)]
        json: bool,
    },

    #[command(
        about = "Display exact validator and staker vote totals at finalized commitment",
        long_about = "Fetch the proposal's validator votes and staker overrides at finalized commitment. \
                      Derives account filters from the bundled IDL and decodes Anchor account types. \
                      Checks category totals and account counts against the proposal before printing a Markdown report. \
                      No signing keypair is required. Finalized commitment does not imply voting has ended.\n\n\
                      Amounts retain nine SOL decimal places; percentages use each row's category sum. \
                      Zero-total rows show 0.0000%. Use --json for decimal-string lamport amounts, \
                      original stake, overridden stake, and stake minus category rounding differences."
    )]
    VoteBreakdown {
        /// Proposal public key.
        proposal_id: Pubkey,
        /// Print JSON with exact lamport amounts encoded as decimal strings.
        #[arg(long)]
        json: bool,
    },

    #[command(
        about = "List all proposals",
        long_about = "This command retrieves and displays all governance proposals from the Solana Validator Governance program. \
                      An optional RPC URL can be provided to connect to the chain; otherwise, a default URL is used.\n\n\
                      Examples:\n\
                      $ svmgov list-proposals\n\
                      $ svmgov list-proposals --status active\n\
                      $ svmgov list-proposals --limit 5 --json true\n\
                      $ svmgov --rpc-url https://api.mainnet-beta.solana.com list-proposals"
    )]
    ListProposals {
        /// Filter proposals by status: active (voting), finalized, or support
        #[arg(long, help = "Filter by status: active, finalized, or support")]
        status: Option<String>,

        /// Limit the number of proposals to display
        #[arg(long, help = "Limit the number of proposals to display")]
        limit: Option<usize>,

        /// Output results in JSON format
        #[arg(long, help = "Output results in JSON format (use --json or --json true)", num_args = 0..=1, default_missing_value = "true")]
        json: Option<String>,
    },

    #[command(
        about = "Initialize the proposal index pda",
        long_about = "This command allows anyone to initialize the proposal index pda which will follow proposal creation \
                      An optional RPC URL can be provided to connect to the chain.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/key.json --rpc-url https://api.mainnet-beta.solana.com init-index"
    )]
    InitIndex {},

    #[command(
        about = "Override validator vote with delegator vote",
        long_about = "This command allows a delegator to override their validator's vote on a proposal. \
                      The CLI fetches snapshot data from the operator API and submits the override. \
                      Requires the proposal ID and a stake account delegated by the signer. You may explicitly pass a stake \
                      account using --stake-account <PUBKEY> (base58). If omitted, the CLI selects the first stake account \
                      from the voter summary.\n\n\
                      Examples:\n\
                      # Auto-select first stake account from summary\n\
                      $ svmgov -k /path/to/key.json cast-vote-override --proposal-id \"123\" --for-votes 6000 --against-votes 3000 --abstain-votes 1000\n\
                      # Use an explicit stake account\n\
                      $ svmgov -k /path/to/key.json cast-vote-override --proposal-id \"123\" --for-votes 6000 --against-votes 3000 --abstain-votes 1000 --stake-account <STAKE_PUBKEY>"
    )]
    CastVoteOverride {
        /// Proposal ID for which to override the vote
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,

        /// Basis points for 'For' vote
        #[arg(
            long,
            help = "Basis points for 'For' (must sum to 10,000 with other votes)"
        )]
        for_votes: u64,

        /// Basis points for 'Against' vote
        #[arg(
            long,
            help = "Basis points for 'Against' (must sum to 10,000 with other votes)"
        )]
        against_votes: u64,

        /// Basis points for 'Abstain' vote
        #[arg(
            long,
            help = "Basis points for 'Abstain' (must sum to 10,000 with other votes)"
        )]
        abstain_votes: u64,

        /// Optional specific stake account to use for override
        #[arg(
            long,
            help = "Stake account to use for override (base58 pubkey). If omitted, the first stake account from the voter summary will be used."
        )]
        stake_account: String,

        /// Staker keypair JSON file or Ledger URI for signing the transaction
        #[arg(
            long,
            help = "Staker keypair JSON file or Ledger URI for signing the transaction"
        )]
        staker_keypair: String,

        /// Vote account pubkey for the validator
        #[arg(long, help = "Vote account pubkey (base58) for the validator")]
        vote_account: String,

        /// Optional override for the MetaMerkleProof close timestamp.
        #[arg(
            long,
            help = "MetaMerkleProof close timestamp (Unix seconds); defaults to the proposal's vote-expiry time"
        )]
        close_timestamp: Option<i64>,
    },

    #[command(
        about = "Modify an existing vote override on a proposal",
        long_about = "This command allows a delegator to modify their existing vote override on a proposal. \
                      The CLI fetches snapshot data from the operator API and submits the modification. \
                      Requires the proposal ID and a stake account delegated by the signer. You may explicitly pass a stake \
                      account using --stake-account <PUBKEY> (base58). If omitted, the CLI selects the first stake account \
                      from the voter summary.\n\n\
                      Examples:\n\
                      # Auto-select first stake account from summary\n\
                      $ svmgov -k /path/to/key.json modify-vote-override --proposal-id \"123\" --for-votes 5000 --against-votes 3000 --abstain-votes 2000\n\
                      # Use an explicit stake account\n\
                      $ svmgov -k /path/to/key.json modify-vote-override --proposal-id \"123\" --for-votes 5000 --against-votes 3000 --abstain-votes 2000 --stake-account <STAKE_PUBKEY>"
    )]
    ModifyVoteOverride {
        /// Proposal ID for which to modify the vote override
        #[arg(long, help = "Proposal ID")]
        proposal_id: String,

        /// Basis points for 'For' vote
        #[arg(
            long,
            help = "Basis points for 'For' (must sum to 10,000 with other votes)"
        )]
        for_votes: u64,

        /// Basis points for 'Against' vote
        #[arg(
            long,
            help = "Basis points for 'Against' (must sum to 10,000 with other votes)"
        )]
        against_votes: u64,

        /// Basis points for 'Abstain' vote
        #[arg(
            long,
            help = "Basis points for 'Abstain' (must sum to 10,000 with other votes)"
        )]
        abstain_votes: u64,

        /// Stake account to use for override modification
        #[arg(
            long,
            help = "Stake account to use for override modification (base58 pubkey)"
        )]
        stake_account: String,

        /// Staker keypair JSON file or Ledger URI for signing the transaction
        #[arg(
            long,
            help = "Staker keypair JSON file or Ledger URI for signing the transaction"
        )]
        staker_keypair: String,

        /// Vote account pubkey for the validator
        #[arg(long, help = "Vote account pubkey (base58) for the validator")]
        vote_account: String,
    },

    #[command(
        about = "Initialize the on-chain global config (program upgrade authority only)",
        long_about = "This command initializes the on-chain GlobalConfig account with governance parameters. \
                      It must be signed by the program's upgrade authority, who becomes the stored config admin. \
                      This must be called once before any proposals can be created.\n\n\
                      Note: max-title-length must be between 1 and 200 (bytes), max-description-length between 1 and 500 (bytes), \
                      and cluster-support-pct-min-bps between 0 and 10,000.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/upgrade-authority.json init-global-config --max-title-length 128 --max-description-length 500 --max-support-epochs 0 --min-proposal-stake-lamports 1000000000 --cluster-support-pct-min-bps 100 --discussion-epochs 3 --voting-epochs 3 --snapshot-epoch-extension 1 --snapshot-slot-offset 1000"
    )]
    InitGlobalConfig {
        #[arg(long, help = "Maximum length for proposal titles")]
        max_title_length: u16,

        #[arg(long, help = "Maximum length for proposal descriptions")]
        max_description_length: u16,

        #[arg(
            long,
            help = "Maximum epochs allowed for support phase (0 = same epoch as creation)"
        )]
        max_support_epochs: u64,

        #[arg(long, help = "Minimum stake in lamports required to create a proposal")]
        min_proposal_stake_lamports: u64,

        #[arg(long, help = "Minimum cluster support percentage in basis points")]
        cluster_support_pct_min_bps: u64,

        #[arg(long, help = "Number of epochs for the discussion phase")]
        discussion_epochs: u64,

        #[arg(long, help = "Number of epochs for the voting phase")]
        voting_epochs: u64,

        #[arg(long, help = "Number of extra epochs for snapshot extension")]
        snapshot_epoch_extension: u64,

        #[arg(
            long,
            help = "Slot offset from epoch start for snapshot computation (maximum 414000; can be negative)"
        )]
        snapshot_slot_offset: i64,

        #[arg(
            long,
            help = "Maximum number of validators allowed to support a proposal (1-2000)"
        )]
        max_supporters: u32,

        #[arg(
            long,
            help = "Whether new proposal creation is allowed. Set to false to pause new proposals."
        )]
        new_proposals_allowed: Option<bool>,
    },

    #[command(
        about = "Update the on-chain global config (admin only)",
        long_about = "This command updates one or more fields of the on-chain GlobalConfig account. \
                      Only the configured admin (GlobalConfig.admin) can execute this. Only pass the fields you want to change.\n\n\
                      Bounds: max-title-length 1-200 (bytes), max-description-length 1-500 (bytes), cluster-support-pct-min-bps 0-10,000.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/admin.json update-global-config --voting-epochs 5 --discussion-epochs 4"
    )]
    UpdateGlobalConfig {
        #[arg(long, help = "Maximum length for proposal titles")]
        max_title_length: Option<u16>,

        #[arg(long, help = "Maximum length for proposal descriptions")]
        max_description_length: Option<u16>,

        #[arg(long, help = "Maximum epochs allowed for support phase")]
        max_support_epochs: Option<u64>,

        #[arg(long, help = "Minimum stake in lamports required to create a proposal")]
        min_proposal_stake_lamports: Option<u64>,

        #[arg(long, help = "Minimum cluster support percentage in basis points")]
        cluster_support_pct_min_bps: Option<u64>,

        #[arg(long, help = "Number of epochs for the discussion phase")]
        discussion_epochs: Option<u64>,

        #[arg(long, help = "Number of epochs for the voting phase")]
        voting_epochs: Option<u64>,

        #[arg(long, help = "Number of extra epochs for snapshot extension")]
        snapshot_epoch_extension: Option<u64>,

        #[arg(
            long,
            help = "Slot offset from epoch start for snapshot computation (maximum 414000; can be negative)"
        )]
        snapshot_slot_offset: Option<i64>,

        #[arg(
            long,
            help = "Maximum number of validators allowed to support a proposal (1-2000)"
        )]
        max_supporters: Option<u32>,

        #[arg(
            long,
            help = "Whether new proposal creation is allowed. Set to false to pause new proposals."
        )]
        new_proposals_allowed: Option<bool>,
    },

    #[command(
        about = "Show the on-chain global config values",
        long_about = "This command fetches and displays the current on-chain GlobalConfig account.\n\n\
                      Example:\n\
                      $ svmgov show-global-config"
    )]
    ShowGlobalConfig {
        /// Output the on-chain configuration as JSON.
        #[arg(long)]
        json: bool,
    },

    #[command(
        about = "Nominate a new config admin (step 1 of 2, current admin only)",
        long_about = "This command nominates a new admin for the on-chain GlobalConfig. It is the first \
                      step of a two-step transfer and must be signed by the current admin. The transfer does \
                      not take effect until the nominee runs `accept-admin`, which proves the new admin key \
                      is controllable and makes multisig-to-multisig handoffs safe (each side signs its own \
                      transaction).\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/current-admin.json nominate-admin --new-admin <NEW_ADMIN_PUBKEY>"
    )]
    NominateAdmin {
        /// Pubkey (base58) of the proposed new admin.
        #[arg(long, help = "Base58 pubkey of the proposed new admin")]
        new_admin: String,
    },

    #[command(
        about = "Accept the config admin role (step 2 of 2, nominee only)",
        long_about = "This command completes a two-step admin transfer. It must be signed by the pending \
                      admin (the pubkey previously passed to `nominate-admin`). On success the signer becomes \
                      the active GlobalConfig admin and the pending nomination is cleared.\n\n\
                      Example:\n\
                      $ svmgov -k /path/to/new-admin.json accept-admin"
    )]
    AcceptAdmin,

    #[command(
        about = "Initialize the CLI configuration",
        long_about = "This command sets up the initial configuration for svmgov CLI. \
                      It will ask you whether you are a validator or staker, and prompt for \
                      the appropriate keypair paths and network preferences.\n\n\
                      Example:\n\
                      $ svmgov init"
    )]
    Init,

    #[command(
        about = "Manage CLI configuration",
        long_about = "This command allows you to view and modify configuration settings. \
                      Use 'config show' to view all settings, 'config get <key>' to get a specific \
                      value, or 'config set <key> <value>' to set a value.\n\n\
                      Examples:\n\
                      $ svmgov config show\n\
                      $ svmgov config set network testnet\n\
                      $ svmgov config get rpc-url"
    )]
    Config {
        #[command(subcommand)]
        subcommand: ConfigSubcommand,
    },
}

fn merge_cli_with_config(cli: Cli, config: &Config) -> Result<Cli> {
    // Merge keypair: CLI arg > config (based on user_type) > None
    let keypair = cli.keypair.or_else(|| config.get_identity_keypair_path());

    // Merge network: CLI flag > config network
    let network = cli.network.unwrap_or_else(|| config.network.clone());

    // Merge rpc_url: CLI arg or env > config rpc_url > public endpoint of the merged network
    let rpc_url = match cli.rpc_url {
        Some(rpc_url) => Some(rpc_url),
        // `config` and `init` send nothing, and must run to repair a mismatched config.
        None if matches!(cli.command, Commands::Config { .. } | Commands::Init) => None,
        None => Some(resolve_rpc_url(&network, config.rpc_url.as_deref())?),
    };

    Ok(Cli {
        keypair,
        rpc_url,
        network: Some(network),
        squads: cli.squads,
        squads_vault_index: cli.squads_vault_index,
        squads_memo: cli.squads_memo,
        squads_program_id: cli.squads_program_id,
        command: cli.command,
    })
}

/// Returns the `--squads` refusal message for `command`, or `None` if the command is
/// compatible with vault-PDA signing (or doesn't create a transaction at all).
///
/// Every command whose instruction is gated on a specific signer accepts `--squads`: the
/// program only compares the signer to an authority (admin, identity, withdrawer, voting
/// wallet, or accepted vote delegate), and a Squads vault PDA can hold any of those roles.
/// Refused commands are permissionless, so a multisig would add friction without benefit.
fn squads_refusal_for(command: &Commands) -> Option<String> {
    let (name, constraint) = match command {
        Commands::InitIndex {} => (
            "init-index",
            "no particular signer because it is permissionless, so a multisig adds friction without benefit",
        ),
        Commands::FinalizeProposal { .. } => (
            "finalize-proposal",
            "no particular signer because it is permissionless, so a multisig adds friction without benefit",
        ),
        Commands::RetallySupport { .. } => (
            "retally-support",
            "no particular signer because it is permissionless, so a multisig adds friction without benefit",
        ),
        Commands::MigrateVoteRecords { .. } => (
            "migrate-vote-records",
            "no particular signer because it is permissionless, so a multisig adds friction without benefit",
        ),
        Commands::CreateProposal { .. }
        | Commands::UpdateProposalDescription { .. }
        | Commands::SupportProposal { .. }
        | Commands::CastVote { .. }
        | Commands::ModifyVote { .. }
        | Commands::DelegateVote { .. }
        | Commands::AcceptVoteDelegation { .. }
        | Commands::RemoveVoteDelegation { .. }
        | Commands::CastVoteOverride { .. }
        | Commands::ModifyVoteOverride { .. }
        | Commands::InitGlobalConfig { .. }
        | Commands::UpdateGlobalConfig { .. }
        | Commands::Proposal { .. }
        | Commands::ListProposals { .. }
        | Commands::VoteBreakdown { .. }
        | Commands::ShowGlobalConfig { .. }
        | Commands::ShowVoteDelegation { .. }
        | Commands::Init
        | Commands::Config { .. }
        | Commands::NominateAdmin { .. }
        | Commands::AcceptAdmin => return None,
    };

    Some(format!(
        "The `{}` command requires {}, so no vault transaction was created. Re-run without \
         --squads to submit this transaction with your local keypair.",
        name, constraint,
    ))
}

/// Returns whether `command` can submit a transaction to the cluster.
fn sends_transaction(command: &Commands) -> bool {
    // Exhaustive, so a new command has to be classified here.
    match command {
        Commands::CreateProposal { .. }
        | Commands::UpdateProposalDescription { .. }
        | Commands::SupportProposal { .. }
        | Commands::CastVote { .. }
        | Commands::ModifyVote { .. }
        | Commands::DelegateVote { .. }
        | Commands::AcceptVoteDelegation { .. }
        | Commands::RemoveVoteDelegation { .. }
        | Commands::CastVoteOverride { .. }
        | Commands::ModifyVoteOverride { .. }
        | Commands::InitGlobalConfig { .. }
        | Commands::UpdateGlobalConfig { .. }
        | Commands::NominateAdmin { .. }
        | Commands::AcceptAdmin
        | Commands::InitIndex { .. }
        | Commands::FinalizeProposal { .. }
        | Commands::RetallySupport { .. }
        | Commands::MigrateVoteRecords { .. } => true,
        Commands::Proposal { .. }
        | Commands::ListProposals { .. }
        | Commands::VoteBreakdown { .. }
        | Commands::ShowGlobalConfig { .. }
        | Commands::ShowVoteDelegation { .. }
        | Commands::Init
        | Commands::Config { .. } => false,
    }
}

async fn handle_command(cli: Cli) -> Result<()> {
    // Load config and merge with CLI args
    let config = Config::load().unwrap_or_default();
    let cli = merge_cli_with_config(cli, &config)?;
    let network = cli.network.clone().unwrap_or_else(|| "mainnet".to_string());

    log::debug!(
        "Handling command: keypair={:?}, rpc_url={:?}, network={}, command={:?}",
        cli.keypair,
        cli.rpc_url,
        network,
        cli.command
    );

    // Refuse `--squads` up front for commands whose on-chain signer-identity check cannot
    // be satisfied by a vault PDA. Doing this before any setup avoids running RPC lookups
    // (e.g. vote-account resolution) that assume a validator/operator hot key.
    if cli.squads.is_some() {
        if let Some(msg) = squads_refusal_for(&cli.command) {
            return Err(anyhow!(msg));
        }
    }

    // Reject a malformed description link without needing a reachable RPC.
    if let Commands::CreateProposal { description, .. }
    | Commands::UpdateProposalDescription { description, .. } = &cli.command
    {
        validate_description_structure(description)?;
    }

    // A custom RPC URL does not say which cluster it serves, so ask before signing anything.
    if sends_transaction(&cli.command) {
        let rpc = RpcClient::new(
            cli.rpc_url
                .clone()
                .unwrap_or_else(|| DEFAULT_RPC_URL.to_string()),
        );
        let genesis_hash = rpc
            .get_genesis_hash()
            .await
            .map_err(|e| anyhow!("Failed to read the RPC's genesis hash: {e}"))?;
        check_genesis_hash(&network, &genesis_hash.to_string())?;
    }

    // Resolve only commands that submit Squads transactions. Read-only commands
    // and local configuration commands do not need a multisig lookup.
    // Keep this exhaustive so new commands require an explicit routing decision.
    let squads_address = match &cli.command {
        Commands::CreateProposal { .. }
        | Commands::UpdateProposalDescription { .. }
        | Commands::SupportProposal { .. }
        | Commands::CastVote { .. }
        | Commands::ModifyVote { .. }
        | Commands::DelegateVote { .. }
        | Commands::AcceptVoteDelegation { .. }
        | Commands::RemoveVoteDelegation { .. }
        | Commands::CastVoteOverride { .. }
        | Commands::ModifyVoteOverride { .. }
        | Commands::InitGlobalConfig { .. }
        | Commands::UpdateGlobalConfig { .. }
        | Commands::NominateAdmin { .. }
        | Commands::AcceptAdmin => cli.squads,
        Commands::InitIndex { .. }
        | Commands::FinalizeProposal { .. }
        | Commands::RetallySupport { .. }
        | Commands::MigrateVoteRecords { .. }
        | Commands::Proposal { .. }
        | Commands::ListProposals { .. }
        | Commands::VoteBreakdown { .. }
        | Commands::ShowGlobalConfig { .. }
        | Commands::ShowVoteDelegation { .. }
        | Commands::Init
        | Commands::Config { .. } => None,
    };
    let squads_opts = match squads_address {
        Some(address) => {
            let rpc = RpcClient::new(
                cli.rpc_url
                    .clone()
                    .unwrap_or_else(|| DEFAULT_RPC_URL.to_string()),
            );
            let multisig =
                resolve_multisig(&rpc, address, cli.squads_vault_index, cli.squads_program_id)
                    .await?;
            Some(SquadsCliOpts {
                multisig,
                vault_index: cli.squads_vault_index,
                program_id: cli.squads_program_id,
                memo: cli.squads_memo.clone(),
            })
        }
        None => None,
    };

    match &cli.command {
        Commands::CreateProposal {
            seed,
            title,
            description,
            skip_link_check,
            with_support,
            vote_account,
        } => {
            instructions::create_proposal(
                title.to_string(),
                description.to_string(),
                *seed,
                cli.keypair,
                cli.rpc_url,
                network.clone(),
                *skip_link_check,
                *with_support,
                vote_account.clone(),
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::UpdateProposalDescription {
            proposal_id,
            description,
            skip_link_check,
        } => {
            instructions::update_proposal_description(
                proposal_id.to_string(),
                description.to_string(),
                cli.keypair,
                cli.rpc_url,
                *skip_link_check,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::SupportProposal {
            proposal_id,
            vote_account,
        } => {
            instructions::support_proposal(
                proposal_id.to_string(),
                cli.keypair,
                cli.rpc_url,
                network.clone(),
                vote_account.clone(),
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::MigrateVoteRecords { dry_run } => {
            instructions::migrate_vote_records(*dry_run, cli.keypair, cli.rpc_url).await?;
        }
        Commands::RetallySupport { proposal_id } => {
            instructions::retally_support(
                proposal_id.to_string(),
                cli.keypair,
                cli.rpc_url,
                network.clone(),
            )
            .await?;
        }
        Commands::CastVote {
            proposal_id,
            for_votes,
            against_votes,
            abstain_votes,
            close_timestamp,
            vote_account,
        } => {
            instructions::cast_vote(
                proposal_id.to_string(),
                *for_votes,
                *against_votes,
                *abstain_votes,
                cli.keypair,
                cli.rpc_url,
                network.clone(),
                *close_timestamp,
                vote_account.clone(),
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::ModifyVote {
            proposal_id,
            for_votes,
            against_votes,
            abstain_votes,
            vote_account,
        } => {
            instructions::modify_vote(
                proposal_id.to_string(),
                *for_votes,
                *against_votes,
                *abstain_votes,
                cli.keypair,
                cli.rpc_url,
                network.clone(),
                vote_account.clone(),
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::DelegateVote {
            delegate,
            vote_account,
            wallet,
        } => {
            instructions::delegate_vote(
                delegate.clone(),
                vote_account.clone(),
                *wallet,
                cli.keypair,
                cli.rpc_url,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::AcceptVoteDelegation { subject } => {
            instructions::accept_vote_delegation(
                subject.clone(),
                cli.keypair,
                cli.rpc_url,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::RemoveVoteDelegation {
            subject,
            vote_account,
            wallet,
        } => {
            instructions::remove_vote_delegation(
                subject.clone(),
                vote_account.clone(),
                *wallet,
                cli.keypair,
                cli.rpc_url,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::ShowVoteDelegation { subject, json } => {
            instructions::show_vote_delegation(subject.clone(), cli.rpc_url, *json).await?;
        }
        Commands::FinalizeProposal { proposal_id } => {
            instructions::finalize_proposal(proposal_id.to_string(), cli.keypair, cli.rpc_url)
                .await?;
        }
        Commands::Proposal { proposal_id, json } => {
            commands::get_proposal(cli.rpc_url.clone(), proposal_id, *json).await?;
        }
        Commands::VoteBreakdown { proposal_id, json } => {
            utils::vote_breakdown::vote_breakdown(cli.rpc_url.clone(), *proposal_id, *json).await?;
        }
        Commands::ListProposals {
            status,
            limit,
            json,
        } => {
            let json_bool = json
                .as_ref()
                .map(|s| s.parse::<bool>().unwrap_or(true))
                .unwrap_or(false);
            commands::list_proposals(cli.rpc_url.clone(), status.clone(), *limit, json_bool)
                .await?;
        }
        Commands::InitIndex {} => {
            instructions::initialize_index(cli.keypair, cli.rpc_url).await?;
        }
        Commands::CastVoteOverride {
            proposal_id,
            for_votes,
            against_votes,
            abstain_votes,
            stake_account,
            staker_keypair,
            vote_account,
            close_timestamp,
        } => {
            instructions::cast_vote_override(
                proposal_id.to_string(),
                *for_votes,
                *against_votes,
                *abstain_votes,
                staker_keypair.clone(),
                cli.rpc_url,
                stake_account.clone(),
                vote_account.clone(),
                network.clone(),
                squads_opts.clone(),
                *close_timestamp,
            )
            .await?;
        }
        Commands::ModifyVoteOverride {
            proposal_id,
            for_votes,
            against_votes,
            abstain_votes,
            stake_account,
            staker_keypair,
            vote_account,
        } => {
            instructions::modify_vote_override(
                proposal_id.to_string(),
                *for_votes,
                *against_votes,
                *abstain_votes,
                staker_keypair.clone(),
                cli.rpc_url,
                stake_account.clone(),
                vote_account.clone(),
                network.clone(),
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::InitGlobalConfig {
            max_title_length,
            max_description_length,
            max_support_epochs,
            min_proposal_stake_lamports,
            cluster_support_pct_min_bps,
            discussion_epochs,
            voting_epochs,
            snapshot_epoch_extension,
            snapshot_slot_offset,
            max_supporters,
            new_proposals_allowed,
        } => {
            instructions::initialize_global_config(
                cli.keypair,
                cli.rpc_url,
                *max_title_length,
                *max_description_length,
                *max_support_epochs,
                *min_proposal_stake_lamports,
                *cluster_support_pct_min_bps,
                *discussion_epochs,
                *voting_epochs,
                *snapshot_epoch_extension,
                *snapshot_slot_offset,
                *max_supporters,
                *new_proposals_allowed,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::UpdateGlobalConfig {
            max_title_length,
            max_description_length,
            max_support_epochs,
            min_proposal_stake_lamports,
            cluster_support_pct_min_bps,
            discussion_epochs,
            voting_epochs,
            snapshot_epoch_extension,
            snapshot_slot_offset,
            max_supporters,
            new_proposals_allowed,
        } => {
            instructions::update_global_config(
                cli.keypair,
                cli.rpc_url,
                *max_title_length,
                *max_description_length,
                *max_support_epochs,
                *min_proposal_stake_lamports,
                *cluster_support_pct_min_bps,
                *discussion_epochs,
                *voting_epochs,
                *snapshot_epoch_extension,
                *snapshot_slot_offset,
                *max_supporters,
                *new_proposals_allowed,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::ShowGlobalConfig { json } => {
            instructions::show_global_config(cli.rpc_url, *json).await?;
        }
        Commands::NominateAdmin { new_admin } => {
            instructions::nominate_admin(
                cli.keypair,
                new_admin.clone(),
                cli.rpc_url,
                squads_opts.clone(),
            )
            .await?;
        }
        Commands::AcceptAdmin => {
            instructions::accept_admin(cli.keypair, cli.rpc_url, squads_opts.clone()).await?;
        }
        Commands::Init => {
            init::run_init().await?;
        }
        Commands::Config { subcommand } => {
            handle_config_command(subcommand.clone()).await?;
        }
    }

    Ok(())
}

fn main() -> Result<()> {
    // env_logger::init();
    env_logger::builder()
        .filter_level(log::LevelFilter::Info)
        .init();
    dotenv::dotenv().ok();
    let cli = Cli::parse();

    tokio::runtime::Runtime::new()?.block_on(handle_command(cli))?;

    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    /// A Squads vault can hold every authority the program checks (identity,
    /// withdrawer, voting wallet, delegate, admin), so only permissionless
    /// commands refuse `--squads`.
    #[test]
    fn squads_is_refused_only_for_permissionless_commands() {
        const KEY: &str = "11111111111111111111111111111111";
        let routed = [
            vec!["create-proposal", "--title", "t", "--description", "d"],
            vec![
                "update-proposal-description",
                "--proposal-id",
                KEY,
                "--description",
                "d",
            ],
            vec!["support-proposal", "--proposal-id", KEY],
            vec![
                "cast-vote",
                "--proposal-id",
                KEY,
                "--for-votes",
                "10000",
                "--against-votes",
                "0",
                "--abstain-votes",
                "0",
            ],
            vec![
                "modify-vote",
                "--proposal-id",
                KEY,
                "--for-votes",
                "10000",
                "--against-votes",
                "0",
                "--abstain-votes",
                "0",
            ],
            vec!["delegate-vote", "--delegate", KEY],
            vec!["delegate-vote", "--delegate", KEY, "--wallet"],
            vec!["accept-vote-delegation", "--subject", KEY],
            vec!["remove-vote-delegation", "--subject", KEY],
        ];
        for args in routed {
            let cli =
                Cli::try_parse_from(["svmgov", "--squads", KEY].into_iter().chain(args.clone()))
                    .unwrap();
            assert!(squads_refusal_for(&cli.command).is_none(), "{args:?}");
        }

        let refused = [
            vec!["init-index"],
            vec!["finalize-proposal", "--proposal-id", KEY],
            vec!["retally-support", "--proposal-id", KEY],
            vec!["migrate-vote-records"],
        ];
        for args in refused {
            let cli =
                Cli::try_parse_from(["svmgov", "--squads", KEY].into_iter().chain(args.clone()))
                    .unwrap();
            assert!(squads_refusal_for(&cli.command).is_some(), "{args:?}");
        }
    }

    #[test]
    fn network_flag_selects_the_default_rpc() {
        let merge = |args: &[&str], config: &Config| {
            let cli =
                Cli::try_parse_from(["svmgov", "show-global-config"].iter().chain(args).copied())
                    .unwrap();
            merge_cli_with_config(cli, config).map(|cli| cli.rpc_url)
        };

        let unsaved = Config::default();
        assert_eq!(
            merge(&["--network", "devnet"], &unsaved).unwrap(),
            Some(DEFAULT_DEVNET_RPC_URL.to_string())
        );
        assert!(merge(&["--network", "typo"], &unsaved).is_err());

        let saved = Config {
            rpc_url: Some(DEFAULT_MAINNET_RPC_URL.to_string()),
            ..Config::default()
        };
        assert!(merge(&["--network", "testnet"], &saved).is_err());
        assert_eq!(
            merge(
                &["--network", "testnet", "--rpc-url", "http://localhost:8899"],
                &saved
            )
            .unwrap(),
            Some("http://localhost:8899".to_string())
        );
    }

    #[test]
    fn display_commands_accept_json_without_a_keypair() {
        for args in [
            vec!["proposal", "11111111111111111111111111111111"],
            vec!["show-global-config"],
            vec!["config", "show"],
            vec!["config", "get", "rpc-url"],
            vec!["list-proposals"],
            vec!["vote-breakdown", "11111111111111111111111111111111"],
            vec![
                "show-vote-delegation",
                "--subject",
                "11111111111111111111111111111111",
            ],
        ] {
            let cli =
                Cli::try_parse_from(["svmgov"].into_iter().chain(args).chain(["--json"])).unwrap();
            match cli.command {
                Commands::Proposal { json, .. }
                | Commands::ShowGlobalConfig { json }
                | Commands::ShowVoteDelegation { json, .. }
                | Commands::VoteBreakdown { json, .. }
                | Commands::Config {
                    subcommand: ConfigSubcommand::Get { json, .. } | ConfigSubcommand::Show { json },
                } => assert!(json),
                Commands::ListProposals { json, .. } => assert_eq!(json.as_deref(), Some("true")),
                _ => panic!("unexpected command"),
            }
        }
    }
}
