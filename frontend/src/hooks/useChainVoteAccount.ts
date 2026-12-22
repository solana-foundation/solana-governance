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
    // A delegation can be accepted or removed outside this app (e.g. with the
    // svmgov CLI) without changing the query key, so refetch on every mount,
    // tab focus and reconnect.
    staleTime: 0,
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
