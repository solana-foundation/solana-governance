import { useConnector } from '@solana/connector/react';
import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { getValidatorProposalVoteAccount } from '@/data';
import { GET_VALIDATOR_HAS_VOTED } from '@/helpers';
import { WalletRole } from '@/types';

import { useChainVoteAccount } from './useChainVoteAccount';
import { useWalletRole } from './useWalletRole';

/**
 * Whether the validator the connected wallet acts for (as its identity or its
 * accepted vote delegate) has voted on the proposal.
 */
export const useHasValidatorVoted = (proposalPublicKey: string | undefined, enabledProp = true) => {
    const { endpointUrl: endpoint } = useEndpoint();
    const { account, isConnected: connected } = useConnector();
    const publicKey = account ?? undefined;

    const { walletRole } = useWalletRole(publicKey);
    const { data: chainVoteAccount, isLoading: isResolvingIdentity } = useChainVoteAccount(publicKey);
    const validatorIdentity = chainVoteAccount?.nodePubkey ?? publicKey;

    const isValidator = walletRole === WalletRole.VALIDATOR;
    const isBoth = walletRole === WalletRole.BOTH;

    const enabled =
        connected &&
        !!publicKey &&
        enabledProp &&
        !!proposalPublicKey &&
        (isValidator || isBoth) &&
        !isResolvingIdentity;

    const query = useQuery({
        queryKey: [GET_VALIDATOR_HAS_VOTED, endpoint, proposalPublicKey, validatorIdentity],
        enabled,
        staleTime: 1000 * 120, // 2 minutes
        queryFn: async () => {
            const voteAccount = await getValidatorProposalVoteAccount(endpoint, proposalPublicKey, validatorIdentity);
            return !!voteAccount;
        },
    });

    return query;
};
