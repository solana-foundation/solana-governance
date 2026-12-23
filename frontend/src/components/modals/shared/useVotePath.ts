import { useConnector } from "@solana/connector/react";
import type { Address } from "@solana/kit";
import { useEffect } from "react";

import { useModal } from "@/contexts/ModalContext";
import { useOverrideStakeAccounts, useProposalVoter, type VoteDistribution } from "@/hooks";

const VOTE_MODALS = {
  "cast-vote": { forValidator: true, counterpart: "override-vote" },
  "modify-vote": { forValidator: true, counterpart: "modify-override-vote" },
  "override-vote": { forValidator: false, counterpart: "cast-vote" },
  "modify-override-vote": { forValidator: false, counterpart: "modify-vote" },
} as const;

/**
 * Swaps a vote modal for the right one when the connected wallet cannot use it
 * on the selected proposal.
 *
 * On each proposal, a wallet votes in one of two ways:
 * - As a validator, if it was the validator identity of a vote account with
 *   stake at the proposal's snapshot, or a vote account has accepted it as vote
 *   delegate. It uses `cast-vote` and `modify-vote`.
 * - Otherwise as a staker, overriding its validator's vote for its own stake.
 *   It uses `override-vote` and `modify-override-vote`.
 *
 * A validator that stakers have delegated their override vote to votes both
 * ways, so it is left on `override-vote` and `modify-override-vote`.
 *
 * If `modal` belongs to the other group, this opens the matching one (cast for
 * cast, modify for modify) with the same proposal and `distribution`, and lets
 * the user still change the proposal there.
 *
 * @param modal The vote modal that is calling.
 * @param proposalId The proposal selected in the modal, if any.
 * @param consensusResult That proposal's consensus result account. No swap
 * happens without it.
 * @param distribution The for, against and abstain percentages entered so far.
 * @returns `true` if the wallet can submit from `modal`. `false` if it must use
 * the other group's modal, or if that is not known yet: no proposal is selected,
 * no wallet is connected, or the lookup is still loading or has failed. For a
 * validator on a stake override modal, it is also `false` while delegated stake
 * is still loading.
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
  const { account } = useConnector();
  const delegated = useOverrideStakeAccounts(forValidator ? undefined : (account ?? undefined));
  const isValidatorOnOverride = !forValidator && !!voter?.isValidator;
  const isAwaitingStake = isValidatorOnOverride && delegated.isLoading;
  const isOtherPath =
    !!voter && voter.isValidator !== forValidator && !(isValidatorOnOverride && delegated.hasDelegatedStake);

  useEffect(() => {
    if (isOtherPath && !isAwaitingStake && proposalId && consensusResult) {
      openModal(counterpart, {
        proposalId,
        consensusResult,
        initialVoteDist: distribution,
        canChangeProposal: true,
      });
    }
  }, [isOtherPath, isAwaitingStake, proposalId, consensusResult, distribution, counterpart, openModal]);

  return !!voter && !isOtherPath && !isAwaitingStake;
}
