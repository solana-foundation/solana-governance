import type { Address } from '@solana/kit';
import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { getProposalVotes, getProposalVoteOverrides } from '@/data';
import { bigintToSafeNumber, bigintPercentage } from '@/helpers/bigint';
import { Validator } from '@/types';
import { TopVoterRecord } from '@/types/topVoters';

import { useGetValidators } from './useGetValidators';

const accentColors = [
    'linear-gradient(135deg, #a855f7 0%, #7c3aed 100%)',
    'linear-gradient(135deg, #06b6d4 0%, #0ea5e9 100%)',
    'linear-gradient(135deg, #f97316 0%, #ea580c 100%)',
    'linear-gradient(135deg, #fb7185 0%, #f43f5e 100%)',
    'linear-gradient(135deg, #22d3ee 0%, #0891b2 100%)',
    'linear-gradient(135deg, #84cc16 0%, #65a30d 100%)',
    'linear-gradient(135deg, #fbbf24 0%, #f59e0b 100%)',
    'linear-gradient(135deg, #8b5cf6 0%, #6d28d9 100%)',
    'linear-gradient(135deg, #ec4899 0%, #db2777 100%)',
    'linear-gradient(135deg, #10b981 0%, #059669 100%)',
    'linear-gradient(135deg, #3b82f6 0%, #2563eb 100%)',
    'linear-gradient(135deg, #ef4444 0%, #dc2626 100%)',
    'linear-gradient(135deg, #14b8a6 0%, #0d9488 100%)',
    'linear-gradient(135deg, #6366f1 0%, #4f46e5 100%)',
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

export const useProposalVotes = (proposalPublicKey: Address | undefined) => {
    const { endpointUrl: endpoint } = useEndpoint();
    const { data: validators } = useGetValidators();

    return useQuery({
        queryKey: [
            'proposal-votes',
            proposalPublicKey,
            endpoint,
            // Refetch when validators load so we can resolve names (votes use validator identity)
            validators === undefined ? 'no-validators' : validators.length,
        ],
        staleTime: 1000 * 120, // 2 minutes
        enabled: !!proposalPublicKey,
        queryFn: async (): Promise<TopVoterRecord[]> => {
            if (!proposalPublicKey) {
                throw new Error('Missing proposal public key');
            }

            // 1. Fetch votes and voteOverride data from governance program
            const [votes, voteOverrides] = await Promise.all([
                getProposalVotes(proposalPublicKey, endpoint),
                getProposalVoteOverrides(proposalPublicKey, endpoint),
            ]);

            // 2. Optionally fetch validator details (name, etc.)
            // Governance votes use validator identity (withdrawal key); StakeWiz has both identity and vote_identity.
            // Map by both so lookup works whether we have identity or vote account address.
            const validatorMap: Record<string, Validator> = {};
            if (validators) {
                for (const v of validators) {
                    validatorMap[v.vote_identity] = v;
                    if (v.identity) {
                        validatorMap[v.identity] = v;
                    }
                }
            }

            // Total stake is calculated from all validators' activated_stake
            const totalStakedLamports = validators ? validators.reduce((sum, v) => sum + v.activated_stake, 0n) : 0n;

            // 5. Map to TopVoterRecord[]
            const validatorVoters = votes.map(v => {
                const identity = v.identity ?? 'unknown';
                const validator = validatorMap[identity];
                const validatorName = validator?.name || 'Unknown Validator';
                const stakedLamports = v.activeStake || 0n;
                const votePercentage =
                    totalStakedLamports > 0n && stakedLamports > 0n
                        ? bigintPercentage(stakedLamports, totalStakedLamports)
                        : 0;
                // If voteTimestamp is unix/BN, convert to string
                let voteTimestamp: string;
                if (v.voteTimestamp) {
                    voteTimestamp = new Date(
                        bigintToSafeNumber(v.voteTimestamp, 'vote timestamp') * 1000,
                    ).toISOString();
                } else {
                    voteTimestamp = new Date().toISOString();
                }

                return {
                    id: identity,
                    validatorName,
                    validatorIdentity: identity,
                    validatorImage: validator?.image ?? null,
                    validatorVoteAddress: v.voter,
                    stakedLamports,
                    votePercentage,
                    voteTimestamp,
                    voteData: {
                        forVotesBp: v.forVotesBp,
                        againstVotesBp: v.againstVotesBp,
                        abstainVotesBp: v.abstainVotesBp,
                    },
                    accentColor: getColorFromString(validatorName),
                    walletType: 'validator' as const,
                };
            });

            const stakerVoters = voteOverrides.map(v => {
                const identity = v.identity ?? 'unknown';

                const validator = validatorMap[identity];
                const validatorName = validator?.name || 'Unknown Validator';
                const stakedLamports = v.activeStake || 0n;
                const votePercentage =
                    totalStakedLamports > 0n && stakedLamports > 0n
                        ? bigintPercentage(stakedLamports, totalStakedLamports)
                        : 0;
                // If voteTimestamp is unix/BN, convert to string
                let voteTimestamp: string;
                if (v.voteTimestamp) {
                    voteTimestamp = new Date(
                        bigintToSafeNumber(v.voteTimestamp, 'vote timestamp') * 1000,
                    ).toISOString();
                } else {
                    voteTimestamp = new Date().toISOString();
                }

                return {
                    id: identity,
                    validatorName,
                    validatorIdentity: identity,
                    validatorImage: validator?.image ?? null,
                    stakedLamports,
                    votePercentage,
                    voteTimestamp,
                    stakeAccount: v.stakeAccount,
                    validatorVoteAddress: v.voteAccountValidator,
                    voteData: {
                        forVotesBp: v.forVotesBp,
                        againstVotesBp: v.againstVotesBp,
                        abstainVotesBp: v.abstainVotesBp,
                    },
                    accentColor: getColorFromString(validatorName),
                    walletType: 'staker' as const,
                };
            });

            const topVoters = [...validatorVoters, ...stakerVoters];

            return topVoters;
        },
    });
};
