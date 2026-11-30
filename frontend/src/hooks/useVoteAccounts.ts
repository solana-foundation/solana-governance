import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { getVoteAccounts } from '@/data';
import { GET_DEPRECATED_VOTE_ACCOUNTS } from '@/helpers';

/**
 * @deprecated cant fetch ALL vote accounts at once.
 */
export const useVoteAccounts = (enabled = true) => {
    const { endpointUrl: endpoint } = useEndpoint();

    return useQuery({
        queryKey: [GET_DEPRECATED_VOTE_ACCOUNTS, endpoint],
        enabled,
        staleTime: 1000 * 120, // 2 minutes
        queryFn: () => getVoteAccounts(endpoint),
    });
};
