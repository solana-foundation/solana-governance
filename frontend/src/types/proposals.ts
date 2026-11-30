import type { Address } from '@solana/kit';

import type { ProposalRef } from '@/lib/github';

export type ProposalStatus = 'supporting' | 'discussion' | 'voting' | 'finalized' | 'failed';

export type ProposalRecord = {
    publicKey: Address;
    id: string; // used for table
    // Identity
    /**
     * Proposal number parsed synchronously from `description`.
     *
     * `undefined` when the description links to a pull request rather than the file itself —
     * resolving that needs a network round-trip, so render `<ProposalRefLabel>` (or call
     * `useProposalRef`) with this as the fallback rather than reading it directly.
     */
    proposalRef: ProposalRef | undefined;
    title: string;
    // summary: string; // removed, since github summary is shown only when visible, and isn't fetched for all proposals
    description: string; // GitHub URL (renamed from 'link')
    author: string; // Pubkey
    /** SPL vote account the proposal was created for; its vote delegation governs who may edit it. */
    voteAccountPubkey: string;

    // Epochs & Timestamps
    creationEpoch: bigint;
    startEpoch: bigint;
    endEpoch: bigint;
    creationTimestamp: bigint; // Unix timestamp

    // Vote Data (in lamports)
    clusterSupportLamports: bigint;
    forVotesLamports: bigint;
    againstVotesLamports: bigint;
    abstainVotesLamports: bigint;
    voteCount: number;

    // Requirements & Metrics
    proposerStakeWeightBp: bigint; // Basis points

    // Status
    status: ProposalStatus;
    voting: boolean; // Is currently voting
    finalized: boolean; // Is finalized

    consensusResult: Address | undefined;
    snapshotSlot: bigint;

    // Technical
    proposalBump: number;
    index: number;

    // Legacy (keep for now)
    vote: {
        state: ProposalStatus;
        lastUpdated: string;
    };
};

// RAW DATA, that will come from our governance program. we will later transform into frontend data structure

// Input type depends on your data source

export interface RawProposal {
    simd: string;
    title: string;
    summary: string;
    description: string;
    author: string;
    creation_epoch: number;
    start_epoch: number;
    end_epoch: number;
    creation_timestamp: number;
    voting_start?: string | null;
    voting_ends_in?: string | null;
    cluster_support_lamports: number;
    for_votes_lamports: number;
    against_votes_lamports: number;
    abstain_votes_lamports: number;
    vote_count: number;
    quorum_percent: number;
    sol_required: number;
    proposer_stake_weight_bp: number;
    lifecycle_stage: string;
    status: string;
    proposal_bump: number;
    index: number;
    vote_state: 'in-progress' | 'finished';
    vote_last_updated: string;
}
