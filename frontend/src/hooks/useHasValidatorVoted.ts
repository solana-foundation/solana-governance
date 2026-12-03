import { useConnector } from "@solana/connector/react";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { getValidatorProposalVoteAccount } from "@/data";
import { GET_VALIDATOR_HAS_VOTED } from "@/helpers";
import { WalletRole } from "@/types";

import { useProposalSignerVoteAccount } from "./useProposalSignerVoteAccount";
import { useWalletRole } from "./useWalletRole";

/**
 * Whether the vote account the connected wallet votes for on the proposal (as
 * its snapshot identity or its accepted vote delegate) has voted on it. This is
 * the vote account cast and modify target.
 */
export const useHasValidatorVoted = (proposalPublicKey: string | undefined, enabledProp = true) => {
  const { endpointUrl: endpoint } = useEndpoint();
  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;

  const { walletRole } = useWalletRole(publicKey);

  const isValidator = walletRole === WalletRole.VALIDATOR;
  const isBoth = walletRole === WalletRole.BOTH;
  const isValidatorRole = isValidator || isBoth;

  const { data: splVoteAccount, isLoading: isResolvingVoteAccount } = useProposalSignerVoteAccount(
    proposalPublicKey,
    enabledProp && isValidatorRole,
  );

  const enabled =
    connected && !!publicKey && enabledProp && !!proposalPublicKey && isValidatorRole && !isResolvingVoteAccount;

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
