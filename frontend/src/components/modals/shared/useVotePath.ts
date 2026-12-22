import type { Address } from "@solana/kit";
import { useEffect } from "react";

import { useModal } from "@/contexts/ModalContext";
import { useProposalVoter, type VoteDistribution } from "@/hooks";

const VOTE_MODALS = {
  "cast-vote": { forValidator: true, counterpart: "override-vote" },
  "modify-vote": { forValidator: true, counterpart: "modify-override-vote" },
  "override-vote": { forValidator: false, counterpart: "cast-vote" },
  "modify-override-vote": { forValidator: false, counterpart: "modify-vote" },
} as const;

/**
 * Keeps a vote modal on the path the connected wallet has on the selected
 * proposal: when the wallet votes the other way there, the counterpart modal
 * replaces it with that proposal selected and `distribution` filled in.
 *
 * @returns Whether `modal` is confirmed to be the wallet's path, so it may submit.
 */
export function useVotePath(
  modal: keyof typeof VOTE_MODALS,
  proposalId: string | undefined,
  consensusResult: Address | undefined,
  distribution: VoteDistribution,
): boolean {
  const { openModal } = useModal();
  const { data: voter } = useProposalVoter(proposalId);
  const { forValidator, counterpart } = VOTE_MODALS[modal];
  const isOtherPath = !!voter && voter.isValidator !== forValidator;

  useEffect(() => {
    if (isOtherPath && proposalId && consensusResult) {
      openModal(counterpart, {
        proposalId,
        consensusResult,
        initialVoteDist: distribution,
        canChangeProposal: true,
      });
    }
  }, [isOtherPath, proposalId, consensusResult, distribution, counterpart, openModal]);

  return !!voter && !isOtherPath;
}
