import { address, createSolanaRpc, type Address } from "@solana/kit";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";

import { useEndpoint } from "@/contexts/EndpointContext";
import { useNcnApi } from "@/contexts/NcnApiContext";
import { getVoterWalletSummary } from "@/data/getVoterWalletSummary";
import { resolveSignerSnapshotVoteAccount, resolveSignerVoteAccount } from "@/lib/governance/voteDelegations";

import { rawVoteAccountsQueryOptions } from "./useRawVoteAccounts";

/**
 * Returns a function resolving the SPL vote account a wallet acts for, as the
 * validator identity or as its accepted vote delegate. The cluster's vote
 * accounts come from the shared query cache, so they are downloaded only when
 * no fresh copy is cached.
 */
export function useResolveSignerVoteAccount() {
  const { endpointUrl } = useEndpoint();
  const queryClient = useQueryClient();

  return useCallback(
    async (signer: string): Promise<Address> => {
      const voteAccounts = await queryClient.fetchQuery(rawVoteAccountsQueryOptions(endpointUrl));
      return resolveSignerVoteAccount(createSolanaRpc(endpointUrl), voteAccounts, address(signer));
    },
    [endpointUrl, queryClient],
  );
}

/**
 * Returns a function resolving the SPL vote account a wallet votes for on a
 * proposal snapshotted at `snapshotSlot`: the vote account whose snapshot leaf
 * names the wallet as its voting wallet, or the vote account the wallet is the
 * accepted vote delegate of. Vote accounts with no snapshot stake are skipped,
 * since the program rejects their votes.
 */
export function useResolveSignerSnapshotVoteAccount() {
  const { endpointUrl, network } = useEndpoint();
  const { ncnApiUrl } = useNcnApi();
  const queryClient = useQueryClient();

  return useCallback(
    async (signer: string, snapshotSlot: bigint): Promise<Address> => {
      const [voteAccounts, summary] = await Promise.all([
        queryClient.fetchQuery(rawVoteAccountsQueryOptions(endpointUrl)),
        // Cached because a snapshot's leaves don't change, while this function
        // reruns often to pick up delegation changes and the verifier limits
        // request rates.
        queryClient.fetchQuery({
          queryKey: ["vote_wallet_summary", network, signer, ncnApiUrl, snapshotSlot.toString()],
          queryFn: ({ signal }) => getVoterWalletSummary(network, signer, snapshotSlot, ncnApiUrl, signal),
          staleTime: 1000 * 120, // 2 minutes
        }),
      ]);
      const snapshotVoteAccounts = summary.vote_accounts
        .filter(({ active_stake }) => active_stake > 0)
        .map(({ vote_account }) => address(vote_account));
      return resolveSignerSnapshotVoteAccount(
        createSolanaRpc(endpointUrl),
        voteAccounts,
        snapshotVoteAccounts,
        address(signer),
      );
    },
    [endpointUrl, network, ncnApiUrl, queryClient],
  );
}
