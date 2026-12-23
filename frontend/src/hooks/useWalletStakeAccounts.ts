import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getWalletStakeAccounts } from "@/data";
import { GET_STAKE_ACCOUNTS } from "@/helpers";

export const walletStakeAccountsQueryOptions = (endpoint: string, userPubKey: string | undefined) => ({
  staleTime: 1000 * 120, // 2 minutes
  queryKey: [GET_STAKE_ACCOUNTS, endpoint, userPubKey],
  queryFn: () => getWalletStakeAccounts(endpoint, userPubKey),
});

export const useWalletStakeAccounts = (userPubKey: string | undefined, enabled = true) => {
  const { endpointUrl: endpoint } = useEndpoint();

  return useQuery({
    ...walletStakeAccountsQueryOptions(endpoint, userPubKey),
    enabled: enabled && !!userPubKey,
  });
};
