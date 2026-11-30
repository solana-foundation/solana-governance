import { useQuery } from '@tanstack/react-query';

import { useEndpoint } from '@/contexts/EndpointContext';
import { GET_GOVERNANCE_CONFIG } from '@/helpers';
import {
    governanceConfigFromJson,
    type GovernanceConfigDto,
    type GovernanceConfigJson,
} from '@/lib/getGovernanceConfig';

const GOVERNANCE_CONFIG_STALE_MS = 60 * 60 * 1000; // 1 hour (matches API revalidate)

/**
 * Fetches the on-chain governance config from the API (client-side) for the current RPC endpoint.
 * Cached per rpc endpoint for 1 hour. Safe to use in any client component within EndpointProvider.
 */
export function useGovernanceConfig() {
    const { network } = useEndpoint();

    return useQuery<GovernanceConfigDto>({
        queryKey: [GET_GOVERNANCE_CONFIG, network],
        queryFn: async ({ signal }) => {
            const params = new URLSearchParams({ network: network });
            const res = await fetch(`/api/governance/config?${params.toString()}`, {
                signal,
            });
            if (!res.ok) {
                const body = await res.json().catch(() => ({}));
                const message = (body as { error?: string })?.error ?? `Failed to fetch config (${res.status})`;
                throw new Error(message);
            }
            return governanceConfigFromJson((await res.json()) as GovernanceConfigJson);
        },
        staleTime: GOVERNANCE_CONFIG_STALE_MS,
        gcTime: GOVERNANCE_CONFIG_STALE_MS,
        refetchOnWindowFocus: false,
    });
}
