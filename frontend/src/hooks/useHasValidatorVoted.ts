import { useConnector } from "@solana/connector/react";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getValidatorProposalVoteAccount } from "@/data";
import { GET_VALIDATOR_HAS_VOTED } from "@/helpers";

import { useProposalSignerVoteAccount } from "./useProposalSignerVoteAccount";

/**
 * Whether the vote account the connected wallet votes for on the proposal (as
 * its snapshot identity or its accepted vote delegate) has voted on it. This is
 * the vote account cast and modify target.
 */
export const useHasValidatorVoted = (proposalPublicKey: string | undefined, enabledProp = true) => {
  const { endpointUrl: endpoint } = useEndpoint();
  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;

  const { data: splVoteAccount, isSuccess: isVoteAccountResolved } = useProposalSignerVoteAccount(
    proposalPublicKey,
    enabledProp,
  );

  const enabled = connected && !!publicKey && enabledProp && !!proposalPublicKey && isVoteAccountResolved;

  const query = useQuery({
    queryKey: [GET_VALIDATOR_HAS_VOTED, endpoint, proposalPublicKey, splVoteAccount],
    enabled,
    staleTime: 1000 * 120, // 2 minutes
    queryFn: async () => {
      const voteAccount = await getValidatorProposalVoteAccount(
        endpoint,
        proposalPublicKey,
        splVoteAccount ?? undefined,
      );
      return !!voteAccount;
    },
  });

  return query;
};
