import { useConnector } from "@solana/connector/react";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getValidatorProposalVoteAccount } from "@/data/getValidatorProposalVoteAccount";
import { GET_VALIDATOR_PROPOSAL_VOTE_ACCOUNTS } from "@/helpers";

import { useChainVoteAccount } from "./useChainVoteAccount";

/**
 * The connected wallet's vote on `proposalId`, looked up by the SPL vote
 * account the wallet acts for (as its identity or accepted vote delegate), so
 * the vote is found whichever identity or delegate signed it.
 */
export const useValidatorProposalVoteAccount = (proposalId: string | undefined, enabled = true) => {
  const { endpointUrl: endpoint } = useEndpoint();

  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;
  const { data: chainVoteAccount, isLoading: isResolvingIdentity } = useChainVoteAccount(publicKey);
  const splVoteAccount = chainVoteAccount?.voteAccount;

  const enabledQuery = connected && !!publicKey && !!proposalId && enabled && !isResolvingIdentity;

  return useQuery({
    queryKey: [GET_VALIDATOR_PROPOSAL_VOTE_ACCOUNTS, endpoint, proposalId, splVoteAccount],
    enabled: enabledQuery,
    staleTime: 1000 * 120, // 2 minutes
    queryFn: () => getValidatorProposalVoteAccount(endpoint, proposalId, splVoteAccount),
  });
};
