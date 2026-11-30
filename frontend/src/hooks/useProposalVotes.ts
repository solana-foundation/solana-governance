import type { Address } from "@solana/kit";
import { useQuery } from "@tanstack/react-query";
import { useCallback } from "react";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getProposalVotes, getProposalVoteOverrides } from "@/data";
import { bigintToSafeNumber, bigintPercentage } from "@/helpers/bigint";
import { Validator } from "@/types";
import { TopVoterRecord } from "@/types/topVoters";

import { useGetValidators } from "./useGetValidators";

const accentColors = [
  "linear-gradient(135deg, #a855f7 0%, #7c3aed 100%)",
  "linear-gradient(135deg, #06b6d4 0%, #0ea5e9 100%)",
  "linear-gradient(135deg, #f97316 0%, #ea580c 100%)",
  "linear-gradient(135deg, #fb7185 0%, #f43f5e 100%)",
  "linear-gradient(135deg, #22d3ee 0%, #0891b2 100%)",
  "linear-gradient(135deg, #84cc16 0%, #65a30d 100%)",
  "linear-gradient(135deg, #fbbf24 0%, #f59e0b 100%)",
  "linear-gradient(135deg, #8b5cf6 0%, #6d28d9 100%)",
  "linear-gradient(135deg, #ec4899 0%, #db2777 100%)",
  "linear-gradient(135deg, #10b981 0%, #059669 100%)",
  "linear-gradient(135deg, #3b82f6 0%, #2563eb 100%)",
  "linear-gradient(135deg, #ef4444 0%, #dc2626 100%)",
  "linear-gradient(135deg, #14b8a6 0%, #0d9488 100%)",
  "linear-gradient(135deg, #6366f1 0%, #4f46e5 100%)",
];

const getColorFromString = (str: string): string => {
  let hash = 0;
  for (let i = 0; i < str.length; i++) {
    const char = str.charCodeAt(i);
    hash = (hash << 5) - hash + char;
    hash = hash & hash;
  }
  const index = Math.abs(hash) % accentColors.length;
  return accentColors[index];
};

type ProposalVotes = Awaited<ReturnType<typeof getProposalVotes>>;
type ProposalVoteOverrides = Awaited<ReturnType<typeof getProposalVoteOverrides>>;

interface RawProposalVotes {
  votes: ProposalVotes;
  voteOverrides: ProposalVoteOverrides;
}

const UNKNOWN_IDENTITY = "unknown";

const toIsoTimestamp = (voteTimestamp: bigint | undefined): string =>
  voteTimestamp
    ? new Date(bigintToSafeNumber(voteTimestamp, "vote timestamp") * 1000).toISOString()
    : new Date().toISOString();

/**
 * Joins on-chain votes and overrides with validator metadata to produce one
 * row per voter. A validator row's stake excludes stake its delegators
 * overrode, since that stake is shown on the staker rows. A staker row takes
 * its validator identity from the vote record it overrides, falling back to
 * the current validator set, and is `"unknown"` when neither resolves it.
 */
export const buildTopVoterRecords = (
  { votes, voteOverrides }: RawProposalVotes,
  validators: Validator[] | undefined,
): TopVoterRecord[] => {
  // A Vote records the validator's node identity, while a VoteOverride records
  // its vote account, so index metadata by both.
  const validatorMap = new Map<string, Validator>();
  for (const v of validators ?? []) {
    validatorMap.set(v.vote_identity, v);
    if (v.identity) {
      validatorMap.set(v.identity, v);
    }
  }

  const identityByVoteRecord = new Map<string, string>();
  for (const v of votes) {
    if (v.identity) {
      identityByVoteRecord.set(v.voter, v.identity);
    }
  }

  const totalStakedLamports = (validators ?? []).reduce((sum, v) => sum + v.activated_stake, 0n);
  const votePercentageOf = (stakedLamports: bigint) =>
    totalStakedLamports > 0n && stakedLamports > 0n ? bigintPercentage(stakedLamports, totalStakedLamports) : 0;

  const validatorVoters = votes.map((v): TopVoterRecord => {
    const identity = v.identity ?? UNKNOWN_IDENTITY;
    const validator = validatorMap.get(identity);
    const validatorName = validator?.name || "Unknown Validator";
    const fullStake = v.activeStake || 0n;
    const overridden = v.overrideLamports;
    const stakedLamports = fullStake > overridden ? fullStake - overridden : 0n;

    return {
      id: identity,
      validatorName,
      validatorIdentity: identity,
      validatorImage: validator?.image ?? null,
      validatorVoteAddress: v.voter,
      stakedLamports,
      votePercentage: votePercentageOf(stakedLamports),
      voteTimestamp: toIsoTimestamp(v.voteTimestamp),
      voteData: {
        forVotesBp: v.forVotesBp,
        againstVotesBp: v.againstVotesBp,
        abstainVotesBp: v.abstainVotesBp,
      },
      accentColor: getColorFromString(validatorName),
      walletType: "validator",
    };
  });

  const stakerVoters = voteOverrides.map((v): TopVoterRecord => {
    // `identity` on an override is the validator's vote account address.
    const voteAccount = v.identity;
    const validator = validatorMap.get(voteAccount);
    const validatorName = validator?.name || "Unknown Validator";
    const validatorIdentity =
      identityByVoteRecord.get(v.voteAccountValidator) ?? validator?.identity ?? UNKNOWN_IDENTITY;
    const stakedLamports = v.activeStake || 0n;

    return {
      id: voteAccount,
      validatorName,
      validatorIdentity,
      validatorImage: validator?.image ?? null,
      stakedLamports,
      votePercentage: votePercentageOf(stakedLamports),
      voteTimestamp: toIsoTimestamp(v.voteTimestamp),
      stakeAccount: v.stakeAccount,
      validatorVoteAddress: v.voteAccountValidator,
      voteData: {
        forVotesBp: v.forVotesBp,
        againstVotesBp: v.againstVotesBp,
        abstainVotesBp: v.abstainVotesBp,
      },
      accentColor: getColorFromString(validatorName),
      walletType: "staker",
    };
  });

  return [...validatorVoters, ...stakerVoters];
};

/**
 * Fetches a proposal's votes and vote overrides and returns them as
 * `TopVoterRecord` rows enriched with validator metadata. Rows update whenever
 * the validator set changes, without refetching the votes.
 */
export const useProposalVotes = (proposalPublicKey: Address | undefined) => {
  const { endpointUrl: endpoint } = useEndpoint();
  const { data: validators } = useGetValidators();

  const select = useCallback((raw: RawProposalVotes) => buildTopVoterRecords(raw, validators), [validators]);

  return useQuery({
    queryKey: ["proposal-votes", proposalPublicKey, endpoint],
    staleTime: 1000 * 120, // 2 minutes
    enabled: !!proposalPublicKey,
    queryFn: async (): Promise<RawProposalVotes> => {
      if (!proposalPublicKey) {
        throw new Error("Missing proposal public key");
      }
      const [votes, voteOverrides] = await Promise.all([
        getProposalVotes(proposalPublicKey, endpoint),
        getProposalVoteOverrides(proposalPublicKey, endpoint),
      ]);
      return { votes, voteOverrides };
    },
    select,
  });
};
