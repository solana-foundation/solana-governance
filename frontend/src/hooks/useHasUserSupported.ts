import { useConnector } from '@solana/connector/react';
import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { getUserHasSupported } from '@/data';
import { GET_USER_HAS_SUPPORTED } from '@/helpers';
import { WalletRole } from '@/types';

import { buildSupportFilters, useSupportAccounts } from './useSupportAccounts';
import { useWalletRole } from './useWalletRole';

export const useHasUserSupported = (proposalPublicKey: string | undefined, enabledProp = true) => {
    const { endpointUrl: endpoint } = useEndpoint();
    const { account, isConnected: connected } = useConnector();
    const publicKey = account ?? undefined;

    const { walletRole } = useWalletRole(publicKey);

    const isValidator = walletRole === WalletRole.VALIDATOR;
    const isBoth = walletRole === WalletRole.BOTH;

    const fetchSupportEnabled = isBoth || isValidator;

    const supportFilters = buildSupportFilters(proposalPublicKey, publicKey);

    const fetchSupportAccountsEnabled = fetchSupportEnabled && supportFilters.length > 0; // at least one filter is required

    const { data: supportAccounts = [], isLoading: isLoadingSupportAccounts } = useSupportAccounts(
        supportFilters,
        fetchSupportAccountsEnabled,
    );

    const enabled = connected && !!publicKey && enabledProp && !!proposalPublicKey && !isLoadingSupportAccounts;

    const query = useQuery({
        queryKey: [GET_USER_HAS_SUPPORTED, endpoint, proposalPublicKey, supportAccounts.length],
        enabled,
        staleTime: 1000 * 120, // 2 minutes
        queryFn: () => getUserHasSupported(supportAccounts),
    });

    const isLoading = isLoadingSupportAccounts || query.isLoading;

    return { ...query, isLoading };
};
