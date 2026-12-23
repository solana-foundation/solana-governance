import { useQueries, useQuery, type UseQueryResult } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getAcceptedVoteDelegationsForDelegate } from "@/data";
import type { StakeAccountData } from "@/types";

import { walletStakeAccountsQueryOptions } from "./useWalletStakeAccounts";

export type OverrideStakeAccount = StakeAccountData & {
  /** The account's withdraw authority: the connected wallet, or a staker who delegated their vote to it. */
  votingWallet: string;
};

function combineStakeAccounts(votingWallets: string[], results: UseQueryResult<StakeAccountData[]>[]) {
  return {
    // One wallet's failed or pending lookup must not hide the others' accounts.
    data: results.some(result => result.data)
      ? results.flatMap(({ data = [] }, i): OverrideStakeAccount[] =>
          data.map(account => ({ ...account, votingWallet: votingWallets[i] })),
        )
      : undefined,
    isLoading: results.some(result => result.isLoading),
    isError: results.some(result => result.isError),
  };
}

/**
 * The stake accounts `wallet` can submit a stake override for: those it is the
 * withdraw authority of, followed by those of every staker wallet with an
 * accepted vote delegation naming it.
 *
 * `votingWallets` lists the withdraw authorities searched, starting with
 * `wallet`; a stake override is recorded on-chain under one of them, not under
 * the delegate who signed it. It also includes the subjects of validator
 * delegations, which normally own no stake accounts.
 *
 * `data` holds the accounts loaded so far, and is `undefined` when no wallet's
 * lookup has succeeded. `hasDelegatedStake` is `true` when one of them has
 * stake and belongs to a wallet other than `wallet`. `isError` is `true` when the delegations or any wallet's stake accounts could
 * not be loaded, in which case `data` may be missing accounts.
 */
export function useOverrideStakeAccounts(wallet: string | undefined) {
  const { endpointUrl: endpoint } = useEndpoint();

  const delegations = useQuery({
    // Delegations can change on-chain at any time without changing the query key.
    staleTime: 0,
    enabled: !!wallet,
    queryKey: ["accepted_vote_delegations", endpoint, wallet],
    queryFn: () => getAcceptedVoteDelegationsForDelegate(endpoint, wallet),
  });

  const subjects = delegations.data?.map(({ subject }) => subject) ?? [];
  const votingWallets = wallet ? [...new Set([wallet, ...subjects])] : [];

  const stakeAccounts = useQueries({
    queries: votingWallets.map(votingWallet => walletStakeAccountsQueryOptions(endpoint, votingWallet)),
    combine: results => combineStakeAccounts(votingWallets, results),
  });

  return {
    data: stakeAccounts.data,
    hasDelegatedStake: !!stakeAccounts.data?.some(
      account => account.votingWallet !== wallet && account.activeStake > 0n,
    ),
    votingWallets,
    isLoading: delegations.isLoading || stakeAccounts.isLoading,
    isError: delegations.isError || stakeAccounts.isError,
  };
}
