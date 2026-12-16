import { createSolanaRpc, type Address } from "@solana/kit";
import { fetchMaybeVote, findVotePda, type Vote } from "@solana/svmgov";

import { VoteAccountData } from "@/types";

/**
 * Fetches the validator vote recorded for SPL vote account `splVoteAccount` on
 * a proposal, or `null` when it has not voted or no vote account is given. The
 * vote is read from its PDA, which is keyed by the vote account rather than
 * the voting identity, so it is found whichever identity or delegate signed it.
 */
export const getValidatorProposalVoteAccount = async (
  endpoint: string,
  proposalPublicKey: string | undefined,
  splVoteAccount: string | undefined,
): Promise<VoteAccountData | null> => {
  if (proposalPublicKey === undefined) throw new Error("Proposal public key is not loaded");
  if (splVoteAccount === undefined) return null;

  const [votePda] = await findVotePda({
    proposal: proposalPublicKey as Address,
    splVoteAccount: splVoteAccount as Address,
  });
  const vote = await fetchMaybeVote(createSolanaRpc(endpoint), votePda);
  return vote.exists ? mapVoteAccountDto(vote.data) : null;
};

/**
 * Maps raw on-chain vote account to internal type.
 */
function mapVoteAccountDto(raw: Vote): VoteAccountData {
  return {
    validator: raw.validator,
    proposal: raw.proposal,
    forVotesBp: raw.forVotesBp,
    againstVotesBp: raw.againstVotesBp,
    abstainVotesBp: raw.abstainVotesBp,
    forVotesLamports: raw.forVotesLamports,
    againstVotesLamports: raw.againstVotesLamports,
    abstainVotesLamports: raw.abstainVotesLamports,
    stake: raw.stake,
    overrideLamports: raw.overrideLamports,
    voteTimestamp: raw.voteTimestamp,
    bump: raw.bump,
  };
}
