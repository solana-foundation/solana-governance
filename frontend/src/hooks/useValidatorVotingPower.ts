import { useChainVoteAccount } from "./useChainVoteAccount";

/**
 * The live active stake of the vote account `userPubKey` acts for, or zero when
 * it acts for none.
 */
export function useValidatorVotingPower(userPubKey: string | undefined) {
  const { data: voteAccount, isLoading } = useChainVoteAccount(userPubKey);

  return { votingPower: voteAccount?.activeStake ?? 0n, isLoading };
}
