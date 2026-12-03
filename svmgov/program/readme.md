# Solana Governance Program

A decentralized governance system built on the Solana blockchain.

## Overview

This repository contains a Solana program that enables a decentralized governance system. The program allows validators to create proposals, vote on them, and tally the results.

## Features

- **Proposal creation**: Validators can create new proposals with a title, description, and voting period, with merkle proof verification for stake validation.
- **Proposal support**: Validators can show support for a proposal, which helps to activate voting with enhanced stake verification.
- **Voting**: Validators can cast votes on a proposal, with their vote weight determined by their stake.
- **Vote delegation**: A validator's node identity or authorized withdrawer can delegate the validator's governance authority (creating, supporting, voting, modifying) to another key, and a staker's voting wallet can delegate its override vote, so hot identity keys and cold stake authorities never sign governance transactions. A delegation takes effect once the delegate accepts and can be removed by the delegate or the subject's root authority (the withdrawer, or the wallet).
- **Delegator voting**: Delegators can vote independently on proposals using their stake accounts, either before their validator votes (cached) or as an override after the validator has voted.
- **Vote override**: When a validator has already voted, delegators can override their validator's vote using stake account verification and merkle proofs.
- **Vote caching**: When delegators vote before their validator, their votes are cached and will be applied when the validator eventually votes.
- **Merkle proof verification**: Comprehensive integration with external snapshot programs for stake verification.
- **PDA utilities**: Robust program-derived address derivation for all program accounts.
- **Enhanced validation**: Improved error handling and input validation throughout the program.

## Contract Structure

The program is organized into several modules:

- `error.rs`: Defines custom error codes used throughout the program with enhanced validation messages.
- `lib.rs`: Contains the main program logic, including functions for creating proposals, casting votes, and finalizing results.
- `merkle_helpers.rs`: Provides utilities for merkle proof verification and cross-program invocation.
- `utils.rs`: Provides utility functions, such as calculating stake weights in basis points and PDA derivation.
- `vote_authority.rs`: Resolves who may act for a vote account: its node identity, or the accepted delegate recorded in a `VoteDelegation`.
- `state`: Defines the data structures used to store proposal, vote, vote delegation, vote override, and vote override cache information.
- `instructions`: Contains the implementation of each instruction, including create proposal, cast vote, cast vote override, modify vote, support proposal, finalize proposal, vote delegation, and add merkle root.

## CLI Interface

This repository also includes a command-line interface (CLI) program, `svmgov`, which provides a convenient way to interact with the program. The `svmgov` CLI allows validators and delegators to create proposals, cast votes, override votes, and perform other actions on the program with a simple CLI interface. The validator/delegator identity keypair is necessary for most commands, and supports API integration for real-time stake verification.

## Usage

To use this program, you'll need to:

1. **Build and deploy**: Build the program using `anchor build` and deploy it to a Solana cluster.
2. **Initialize the global config**: Use the `initialize_config` instruction to create the `GlobalConfig` singleton and set governance parameters. This must be signed by the program's **upgrade authority**, who becomes the stored `admin`. Run it before relinquishing upgrade authority.
3. **Initialize index**: Use the `initialize_index` instruction to set up the proposal index PDA.
4. **Create a proposal**: Use the `create_proposal` instruction to create a new proposal with merkle proof verification for stake validation.
5. **Support a proposal**: Use the `support_proposal` instruction to show support for a proposal with stake verification.
6. **Cast a vote**: Use the `cast_vote` instruction to cast a validator vote on a proposal.
7. **Cast delegator vote**: Use the `cast_vote_override` instruction for delegators to vote on a proposal. This works in two scenarios:
   - **Independent voting**: If the validator hasn't voted yet, the delegator's vote counts immediately and their stake is recorded in a cache, so it is excluded from the validator's weight if the validator votes later
   - **Override voting**: If the validator has already voted, the delegator's vote overrides the validator's vote for their stake portion
8. **Modify vote**: Use the `modify_vote` instruction to update an existing vote.
9. **Delegate the vote (optional)**: `delegate_vote` names a delegate key for a subject: an SPL vote account (signed by its node identity or authorized withdrawer) or a staker's voting wallet (signed by the wallet). The delegate calls `accept_vote_delegation`. From then on the delegate alone signs `create_proposal`, `support_proposal`, `cast_vote`, `modify_vote` and `update_proposal_description` for a vote account, or `cast_vote_override` and `modify_vote_override` for a wallet's stake (each takes the `VoteDelegation` PDA, seeds `["vote_delegation", subject]`), and the subject's own key is locked out. `remove_vote_delegation` closes it: the delegate may always remove, the withdrawer or wallet may always remove, the node identity only while it is still pending. A vote account's delegation is keyed by the vote account address, so it survives changes to the account's node identity or authorized withdrawer (including closing and reinitializing the account at the same address): key rotation does not interrupt the delegate. Remove the delegation before handing a vote account to another operator; otherwise the new withdrawer must call `remove_vote_delegation` before the previous delegate stops acting for it. `cast_vote` and `modify_vote` authorize the node identity recorded in the proposal's snapshot (the leaf's `voting_wallet`), not the vote account's current identity, while `create_proposal` and `support_proposal` use the current identity. After a node identity rotation the old identity therefore still votes on proposals snapshotted before it; the current identity or withdrawer can lock it out by delegating to a new key, and revoking an accepted delegation returns the vote to the snapshot identity. All records (`Proposal.author`, `Support.validator`, `Vote.validator`, `VoteOverride.delegator`) keep naming the voter.
10. **Add merkle root**: Use the `add_merkle_root` instruction to set the merkle root hash for a proposal.
11. **Finalize proposal**: Use the `finalize_proposal` instruction to determine the outcome after voting ends.
12. **Migrate vote records (once, after upgrading to vote delegation)**: `Vote` and `VoteOverride` gained `delegate_signer: Option<Pubkey>`, the accepted delegate that signed the record's current state (`None` when the voter signed itself). Records written before the field existed are 33 bytes short and fail to deserialize until grown. `migrate_vote_records` is permissionless: pass the records as remaining accounts, the signer pays the added rent, and records already at the current size are skipped. Run it right after deploying; `svmgov migrate-vote-records` finds and batches them.

### Administration

- **Update config**: The stored `admin` can change governance parameters with `update_config` (each updatable field is optional). `max_title_length` (1–200 bytes), `max_description_length` (1–500 bytes), and `cluster_support_pct_min_bps` (0–10,000) are bounds-checked on-chain.
- **Transfer admin**: Admin authority is handed off with a two-step flow — the current admin calls `nominate_admin(new_admin)`, then the nominee calls `accept_admin` to take over. Because each side signs its own transaction, multisig-to-multisig handoffs (e.g. Squads) are supported, and authority is never transferred to a key that cannot sign.

## Events

The program emits comprehensive events for all major governance actions. Frontend applications and external services can listen to these events to track governance activity in real-time. All events are automatically included in the generated IDL.

### ProposalCreated

Emitted when a new proposal is created.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The unique identifier of the proposal
- `author: Pubkey` - The public key of the validator who created the proposal
- `title: String` - The proposal title
- `description: String` - The proposal description
- `start_epoch: u64` - The epoch when voting begins
- `end_epoch: u64` - The epoch when voting ends
- `snapshot_slot: u64` - The slot when the validator stake snapshot was taken
- `creation_timestamp: i64` - Unix timestamp of proposal creation
- `signer: Pubkey` - The key that signed: the validator identity, or its accepted vote delegate

</details>

### ProposalSupported

Emitted when a validator supports a proposal.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The proposal being supported
- `supporter: Pubkey` - The validator providing support
- `cluster_support_lamports: u64` - Total lamports of cluster support after this action
- `voting_activated: bool` - Whether this support activated voting (15% threshold reached)
- `signer: Pubkey` - The key that signed: the validator identity, or its accepted vote delegate

</details>

### VoteCast

Emitted when a validator casts their vote.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The proposal being voted on
- `voter: Pubkey` - The validator casting the vote
- `vote_account: Pubkey` - The validator's vote account
- `for_votes_bp: u64` - Basis points allocated to "For"
- `against_votes_bp: u64` - Basis points allocated to "Against"
- `abstain_votes_bp: u64` - Basis points allocated to "Abstain"
- `for_votes_lamports: u64` - Lamports allocated to "For" (based on stake)
- `against_votes_lamports: u64` - Lamports allocated to "Against" (based on stake)
- `abstain_votes_lamports: u64` - Lamports allocated to "Abstain" (based on stake)
- `vote_timestamp: i64` - Unix timestamp of the vote
- `signer: Pubkey` - The key that signed: the validator identity, or its accepted vote delegate

</details>

### VoteOverrideCast

Emitted when a delegator votes on a proposal, either as an independent vote (cached if validator hasn't voted) or as an override of their validator's existing vote.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The proposal being voted on
- `delegator: Pubkey` - The delegator overriding the vote
- `stake_account: Pubkey` - The stake account being used
- `validator: Pubkey` - The validator whose vote is being overridden
- `for_votes_bp: u64` - Basis points allocated to "For"
- `against_votes_bp: u64` - Basis points allocated to "Against"
- `abstain_votes_bp: u64` - Basis points allocated to "Abstain"
- `for_votes_lamports: u64` - Lamports allocated to "For"
- `against_votes_lamports: u64` - Lamports allocated to "Against"
- `abstain_votes_lamports: u64` - Lamports allocated to "Abstain"
- `stake_amount: u64` - The amount of stake being used for the override
- `vote_timestamp: i64` - Unix timestamp of the vote override
- `signer: Pubkey` - The key that signed: the staker's voting wallet, or its accepted vote delegate

</details>

### VoteModified

Emitted when a validator modifies their existing vote.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The proposal being voted on
- `voter: Pubkey` - The validator modifying their vote
- `vote_account: Pubkey` - The validator's vote account
- `old_for_votes_bp: u64` - Previous basis points for "For"
- `old_against_votes_bp: u64` - Previous basis points for "Against"
- `old_abstain_votes_bp: u64` - Previous basis points for "Abstain"
- `new_for_votes_bp: u64` - New basis points for "For"
- `new_against_votes_bp: u64` - New basis points for "Against"
- `new_abstain_votes_bp: u64` - New basis points for "Abstain"
- `for_votes_lamports: u64` - Lamports allocated to "For"
- `against_votes_lamports: u64` - Lamports allocated to "Against"
- `abstain_votes_lamports: u64` - Lamports allocated to "Abstain"
- `modification_timestamp: i64` - Unix timestamp of the modification
- `signer: Pubkey` - The key that signed: the validator identity, or its accepted vote delegate

</details>

### VoteDelegationCreated

Emitted when a vote delegate is named for a subject (pending acceptance).

<details>
<summary><strong>Click to view event fields</strong></summary>

- `subject: Pubkey` - The SPL vote account (validator) or voting wallet (staker) being delegated
- `identity: Pubkey` - The subject's own voting key at creation time: the vote account's node identity, or the wallet itself
- `delegate: Pubkey` - The key named to vote for the subject
- `signer: Pubkey` - The key that created the delegation: the identity or authorized withdrawer of a vote account, or the wallet

</details>

### VoteDelegationAccepted

Emitted when the delegate accepts; from this point the delegate alone votes for the subject.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `subject: Pubkey` - The delegated SPL vote account or wallet
- `delegate: Pubkey` - The accepting delegate

</details>

### VoteDelegationRemoved

Emitted when a vote delegation is closed.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `subject: Pubkey` - The SPL vote account or wallet
- `delegate: Pubkey` - The delegate that was named
- `signer: Pubkey` - Who removed it: the delegate, the wallet, the authorized withdrawer, or (while pending) the node identity
- `was_accepted: bool` - Whether the delegation had been accepted

</details>

### MerkleRootAdded

Emitted when a merkle root hash is added to a proposal.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The proposal receiving the merkle root
- `author: Pubkey` - The validator adding the merkle root
- `merkle_root_hash: [u8; 32]` - The merkle root hash bytes

</details>

### ProposalFinalized

Emitted when a proposal is finalized after voting ends.

<details>
<summary><strong>Click to view event fields</strong></summary>

- `proposal_id: Pubkey` - The finalized proposal
- `finalizer: Pubkey` - The account that finalized the proposal
- `total_for_votes: u64` - Total lamports voted "For"
- `total_against_votes: u64` - Total lamports voted "Against"
- `total_abstain_votes: u64` - Total lamports voted "Abstain"
- `total_votes_count: u32` - Total number of votes cast
- `finalization_timestamp: i64` - Unix timestamp of finalization

</details>

### AdminNominated

Emitted when the current admin nominates a new admin (step 1 of the two-step transfer).

<details>
<summary><strong>Click to view event fields</strong></summary>

- `current_admin: Pubkey` - The admin that issued the nomination
- `pending_admin: Pubkey` - The nominated admin awaiting acceptance

</details>

### AdminTransferred

Emitted when a nominated admin accepts the role (step 2 of the two-step transfer).

<details>
<summary><strong>Click to view event fields</strong></summary>

- `previous_admin: Pubkey` - The admin before the transfer
- `new_admin: Pubkey` - The new active admin

</details>

## Event Usage

Frontend applications can listen to these events using Anchor's event system:

```javascript
import * as anchor from "@coral-xyz/anchor";

// Initialize program
const program = new anchor.Program(IDL, PROGRAM_ID, provider);

// Listen for proposal creation
const proposalListener = program.addEventListener("ProposalCreated", (event, slot) => {
  console.log("New proposal:", event.title);
  // Update proposals list in UI
});

// Listen for votes
const voteListener = program.addEventListener("VoteCast", (event, slot) => {
  console.log("Vote cast:", event.forVotesBp, "basis points");
  // Update voting results in real-time
});

// Listen for delegator votes (both independent and override)
const overrideListener = program.addEventListener("VoteOverrideCast", (event, slot) => {
  console.log("Delegator vote cast:", event.forVotesBp, "basis points");
  // Update delegator voting status (could be cached or override)
});

// Cleanup listeners when component unmounts
// program.removeEventListener(proposalListener);
```

Events are strongly typed and included in the generated TypeScript types from the IDL.

## Development

To contribute to this project, you'll need:

1. **Rust and Solana tools**: Install Rust and the Solana(agave) CLI using the official instructions.
2. **Cargo**: Use Cargo to build and manage dependencies for the program.
3. **Anchor**: Use Anchor to generate and manage the program's IDL files.
