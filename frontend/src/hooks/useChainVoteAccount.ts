import { address, createSolanaRpc } from "@solana/kit";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { findSignerVoteAccount, NoVoteAccountError } from "@/lib/governance/voteDelegations";
import type { ChainVoteAccountData } from "@/lib/rpcVoteAccounts";

import { rawVoteAccountsQueryOptions } from "./useRawVoteAccounts";

/**
 * The vote account `userPubKey` currently acts for, as its validator identity
 * or its accepted vote delegate, or `null` when it acts for no single one.
 */
export const useChainVoteAccount = (userPubKey: string | undefined) => {
  const { endpointUrl: endpoint } = useEndpoint();
  const queryClient = useQueryClient();

  return useQuery({
    // The result depends on vote delegations, which any client can change on-
    // chain at any time without changing the query key. A short stale time lets
    // a mount, tab focus or reconnect read them again, so that a new delegate
    // is not left treated as a staker, and a removed one is not still offered
    // validator actions, for long. It is not 0 because the lookup can call
    // getProgramAccounts, which RPC endpoints rate limit.
    staleTime: 1000 * 30, // 30 seconds
    enabled: !!userPubKey,
    queryKey: ["chain_vote_account", endpoint, userPubKey],
    queryFn: async (): Promise<ChainVoteAccountData | null> => {
      if (!userPubKey) return null;
      const voteAccounts = await queryClient.fetchQuery(rawVoteAccountsQueryOptions(endpoint));
      const account = await findSignerVoteAccount(createSolanaRpc(endpoint), voteAccounts, address(userPubKey)).catch(
        (error: unknown) => {
          if (error instanceof NoVoteAccountError) return null;
          throw error;
        },
      );
      return (
        account && {
          voteAccount: account.votePubkey,
          activeStake: account.activatedStake,
          nodePubkey: account.nodePubkey,
        }
      );
    },
  });
};
