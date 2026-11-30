import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { getValidatorVoteAccounts } from '@/data';
import { GET_WALLET_VOTE_OVERRIDE_ACCOUNTS } from '@/helpers';

export const useValidatorVoteAccounts = (userPubKey: string | undefined, enabled = true) => {
    const { endpointUrl: endpoint } = useEndpoint();

    return useQuery({
        staleTime: 1000 * 120, // 2 minutes
        enabled: enabled && !!userPubKey,
        queryKey: [GET_WALLET_VOTE_OVERRIDE_ACCOUNTS, endpoint, userPubKey],
        queryFn: () => getValidatorVoteAccounts(endpoint, userPubKey),
    });
};
