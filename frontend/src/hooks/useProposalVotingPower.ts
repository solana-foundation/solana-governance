import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { useNcnApi } from "@/contexts/NcnApiContext";
import { GET_PROPOSAL_VOTING_POWER } from "@/helpers";
import { getVoteAccountProof } from "@/lib/ncnProofs";

import { useProposalVoter } from "./useProposalSignerVoteAccount";

/**
 * The stake a validator vote by the connected wallet counts on `proposalId`: the
 * snapshot stake of the vote account it votes for, whether as that validator or
 * as its vote delegate. `votingPower` is undefined when there is no such vote
 * account or it cannot be loaded.
 */
export function useProposalVotingPower(proposalId: string | undefined) {
  const { network } = useEndpoint();
  const { ncnApiUrl } = useNcnApi();
  const { data: voter, isLoading: isLoadingVoter } = useProposalVoter(proposalId);
  const voteAccount = voter?.voteAccount;
  const snapshotSlot = voter?.snapshotSlot;

  const query = useQuery({
    queryKey: [GET_PROPOSAL_VOTING_POWER, network, ncnApiUrl, voteAccount, snapshotSlot?.toString()],
    enabled: !!voteAccount && snapshotSlot !== undefined,
    staleTime: 1000 * 120, // 2 minutes
    queryFn: async () => {
      const proof = await getVoteAccountProof(voteAccount!, network, snapshotSlot!, ncnApiUrl);
      return BigInt(proof.meta_merkle_leaf.active_stake);
    },
  });

  return { votingPower: query.data, isLoading: isLoadingVoter || query.isLoading };
}
