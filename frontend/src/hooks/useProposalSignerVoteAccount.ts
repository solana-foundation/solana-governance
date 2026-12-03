import { useConnector } from "@solana/connector/react";
import { address, createSolanaRpc, type Address } from "@solana/kit";
import { fetchProposal } from "@solana/svmgov";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { GET_PROPOSAL_SIGNER_VOTE_ACCOUNT } from "@/helpers";

import { useResolveSignerSnapshotVoteAccount } from "./useResolveSignerVoteAccount";

/**
 * The SPL vote account the connected wallet votes for on `proposalId`, resolved
 * the same way cast and modify resolve it: from the proposal's snapshot, or
 * through an accepted vote delegation. `null` when the proposal has no snapshot
 * yet or the wallet votes for no single vote account on it.
 */
export const useProposalSignerVoteAccount = (proposalId: string | undefined, enabled = true) => {
  const { endpointUrl: endpoint } = useEndpoint();
  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;
  const resolveSignerSnapshotVoteAccount = useResolveSignerSnapshotVoteAccount();

  return useQuery({
    queryKey: [GET_PROPOSAL_SIGNER_VOTE_ACCOUNT, endpoint, proposalId, publicKey],
    enabled: connected && !!publicKey && !!proposalId && enabled,
    staleTime: 1000 * 120, // 2 minutes
    queryFn: async (): Promise<Address | null> => {
      if (!publicKey || !proposalId) return null;
      const proposal = await fetchProposal(createSolanaRpc(endpoint), address(proposalId));
      if (proposal.data.snapshotSlot <= 0n) return null;
      // Cast and modify report why the wallet cannot vote; status checks only
      // need to know there is no vote account to look at.
      return resolveSignerSnapshotVoteAccount(publicKey, proposal.data.snapshotSlot).catch(() => null);
    },
  });
};
