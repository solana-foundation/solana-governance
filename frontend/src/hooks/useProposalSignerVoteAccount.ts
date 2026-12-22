import { useConnector } from "@solana/connector/react";
import { address, createSolanaRpc, type Address } from "@solana/kit";
import { fetchProposal } from "@solana/svmgov";
import { useQuery } from "@tanstack/react-query";

import { useEndpoint } from "@/contexts/EndpointContext";
import { GET_PROPOSAL_SIGNER_VOTE_ACCOUNT } from "@/helpers";
import { MultipleSnapshotVoteAccountsError, NoVoteAccountError } from "@/lib/governance/voteDelegations";

import { useResolveSignerSnapshotVoteAccount } from "./useResolveSignerVoteAccount";

export interface ProposalVoter {
  /** The vote account cast and modify target, or `null` when there is no single one. */
  voteAccount: Address | null;
  /** Whether the wallet votes as a validator on the proposal, rather than as a staker overriding. */
  isValidator: boolean;
  snapshotSlot: bigint;
}

function useProposalVoterQuery<T>(
  proposalId: string | undefined,
  enabled: boolean,
  select: (voter: ProposalVoter) => T,
) {
  const { endpointUrl: endpoint } = useEndpoint();
  const { account, isConnected: connected } = useConnector();
  const publicKey = account ?? undefined;
  const resolveSignerSnapshotVoteAccount = useResolveSignerSnapshotVoteAccount();

  return useQuery({
    queryKey: [GET_PROPOSAL_SIGNER_VOTE_ACCOUNT, endpoint, proposalId, publicKey],
    enabled: connected && !!publicKey && !!proposalId && enabled,
    // The result depends on vote delegations, which any client can change on-
    // chain at any time without changing the query key. A short stale time lets
    // a mount, tab focus or reconnect read them again, so that the wallet is
    // not left on the validator or stake override path it had before such a
    // change for long. It is not 0 because the lookup can call
    // getProgramAccounts, which RPC endpoints rate limit.
    staleTime: 1000 * 30, // 30 seconds
    select,
    queryFn: async (): Promise<ProposalVoter> => {
      if (!publicKey || !proposalId) throw new Error("Wallet or proposal is missing");
      const proposal = await fetchProposal(createSolanaRpc(endpoint), address(proposalId));
      const { snapshotSlot } = proposal.data;
      if (snapshotSlot <= 0n) return { voteAccount: null, isValidator: false, snapshotSlot };
      try {
        const voteAccount = await resolveSignerSnapshotVoteAccount(publicKey, snapshotSlot);
        return { voteAccount, isValidator: true, snapshotSlot };
      } catch (error) {
        // Request failures stay errors so they are retried rather than cached
        // as "not a validator".
        if (!(error instanceof NoVoteAccountError)) throw error;
        return { voteAccount: null, isValidator: error instanceof MultipleSnapshotVoteAccountsError, snapshotSlot };
      }
    },
  });
}

/**
 * How the connected wallet votes on `proposalId`, resolved the same way cast and
 * modify resolve it: from the proposal's snapshot, or through an accepted vote
 * delegation. A failed request is an error.
 */
export const useProposalVoter = (proposalId: string | undefined, enabled = true) =>
  useProposalVoterQuery(proposalId, enabled, voter => voter);

/**
 * The SPL vote account the connected wallet votes for on `proposalId`, or `null`
 * when the proposal has no snapshot yet or the wallet votes for no single vote
 * account on it.
 */
export const useProposalSignerVoteAccount = (proposalId: string | undefined, enabled = true) =>
  useProposalVoterQuery(proposalId, enabled, voter => voter.voteAccount);
