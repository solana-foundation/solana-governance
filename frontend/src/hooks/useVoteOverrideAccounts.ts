import { useQueries, useQuery, type UseQueryResult } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getVoteOverrideAccounts, GetVoteOverrideFilters } from "@/data";
import { GET_WALLET_VOTE_OVERRIDE_ACCOUNTS } from "@/helpers";
import type { VoteOverrideAccountData } from "@/types";

const voteOverrideAccountsQueryOptions = (endpoint: string, filters: GetVoteOverrideFilters) => ({
  queryKey: [GET_WALLET_VOTE_OVERRIDE_ACCOUNTS, endpoint, filters],
  staleTime: 1000 * 120, // 2 minutes
  queryFn: () => getVoteOverrideAccounts(endpoint, filters),
});

export const useVoteOverrideAccounts = (filters: GetVoteOverrideFilters, enabled = true) => {
  const { endpointUrl: endpoint } = useEndpoint();

  return useQuery({ ...voteOverrideAccountsQueryOptions(endpoint, filters), enabled });
};

// Declared outside the hook so that useQueries returns the same array between
// renders while the results are unchanged.
const combineOverrides = (results: UseQueryResult<VoteOverrideAccountData[]>[]) =>
  results.flatMap(({ data = [] }) => data);

/**
 * The stake overrides on `proposal` recorded under any of `delegators`, the
 * withdraw authorities of the overridden stake accounts. Empty without a
 * proposal. Overrides that are still loading or failed to load are left out.
 */
export const useProposalVoteOverrides = (proposal: string | undefined, delegators: string[]) => {
  const { endpointUrl: endpoint } = useEndpoint();

  return useQueries({
    queries: (proposal ? delegators : []).map(delegator =>
      voteOverrideAccountsQueryOptions(endpoint, [
        { name: "proposal", value: proposal! },
        { name: "delegator", value: delegator },
      ]),
    ),
    combine: combineOverrides,
  });
};
