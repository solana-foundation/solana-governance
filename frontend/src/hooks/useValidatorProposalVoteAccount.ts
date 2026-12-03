import { useConnector } from "@solana/connector/react";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getValidatorProposalVoteAccount } from "@/data/getValidatorProposalVoteAccount";
import { GET_VALIDATOR_PROPOSAL_VOTE_ACCOUNTS } from "@/helpers";

import { useProposalSignerVoteAccount } from "./useProposalSignerVoteAccount";

/**
 * The connected wallet's vote on `proposalId`, looked up by the SPL vote
 * account cast and modify target for it (its snapshot identity's vote account,
 * or the one it is the accepted vote delegate of), so the vote is found
 * whichever identity or delegate signed it.
 */
export const useValidatorProposalVoteAccount = (proposalId: string | undefined, enabled = true) => {
  const { endpointUrl: endpoint } = useEndpoint();

  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;
  const { data: splVoteAccount, isLoading: isResolvingVoteAccount } = useProposalSignerVoteAccount(proposalId, enabled);

  const enabledQuery = connected && !!publicKey && !!proposalId && enabled && !isResolvingVoteAccount;

  return useQuery({
    queryKey: [GET_VALIDATOR_PROPOSAL_VOTE_ACCOUNTS, endpoint, proposalId, splVoteAccount],
    enabled: enabledQuery,
    staleTime: 1000 * 120, // 2 minutes
    queryFn: () => getValidatorProposalVoteAccount(endpoint, proposalId, splVoteAccount ?? undefined),
  });
};
