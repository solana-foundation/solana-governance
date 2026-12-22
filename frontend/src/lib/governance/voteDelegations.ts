import type { Address, GetProgramAccountsApi, Rpc } from "@solana/kit";

import type { VoteDelegationData } from "@/types";

import { fetchVoteDelegations } from "./programAccounts";

/**
 * Lists the accepted vote delegations that name `delegate`, whatever their
 * subject (SPL vote accounts of validators and voting wallets of stakers alike).
 * A pending delegation grants no authority, so it is excluded.
 */
export async function fetchAcceptedVoteDelegations(
  rpc: Rpc<GetProgramAccountsApi>,
  delegate: Address,
): Promise<VoteDelegationData[]> {
  const delegations = await fetchVoteDelegations(rpc, { delegate });
  return delegations
    .filter(({ data }) => data.delegationAccepted)
    .map(({ data }) => ({
      subject: data.subject,
      delegate: data.delegate,
      delegationAccepted: data.delegationAccepted,
    }));
}

/**
 * Thrown when a wallet holds no governance authority over a single vote
 * account, as opposed to a failed request while finding out.
 */
export class NoVoteAccountError extends Error {
  override name = "NoVoteAccountError";
}

/**
 * Thrown when a wallet was the validator identity of several vote accounts at a
 * proposal's snapshot: it votes as a validator there, but not for any single
 * one of them.
 */
export class MultipleSnapshotVoteAccountsError extends NoVoteAccountError {}

type VoteAccountKeys = { activatedStake: bigint; nodePubkey: string; votePubkey: string };
type ClusterVoteAccounts = {
  current: readonly VoteAccountKeys[];
  delinquent: readonly VoteAccountKeys[];
};

/**
 * Finds the vote account `signer` acts for, given the cluster's `voteAccounts`:
 * the one whose node identity is `signer` (a current one if any, otherwise the
 * delinquent one with the most stake), or else the single vote account, current
 * or delinquent, with an accepted vote delegation naming `signer`. Delegations
 * whose subject is a staker wallet are ignored. Returns `null` when neither
 * applies.
 *
 * @throws NoVoteAccountError If the signer is not a validator identity and is
 * the accepted delegate of several vote accounts.
 */
export async function findSignerVoteAccount<T extends VoteAccountKeys>(
  rpc: Rpc<GetProgramAccountsApi>,
  voteAccounts: { current: readonly T[]; delinquent: readonly T[] },
  signer: Address,
): Promise<T | null> {
  const isOwn = (account: T) => account.nodePubkey === signer;
  const own =
    voteAccounts.current.find(isOwn) ??
    voteAccounts.delinquent.filter(isOwn).sort((a, b) => Number(b.activatedStake - a.activatedStake))[0];
  if (own) return own;

  const delegated = await resolveDelegatedVoteAccount(rpc, voteAccounts, signer);
  return (
    [...voteAccounts.current, ...voteAccounts.delinquent].find(account => account.votePubkey === delegated) ?? null
  );
}

/**
 * Resolves the address of the vote account `signer` acts for, as
 * {@link findSignerVoteAccount} finds it. Use it for actions the program
 * authorizes by the vote account's live identity (creating and supporting
 * proposals).
 *
 * @throws NoVoteAccountError If the signer is neither a validator identity nor
 * the accepted delegate of exactly one vote account.
 */
export async function resolveSignerVoteAccount(
  rpc: Rpc<GetProgramAccountsApi>,
  voteAccounts: ClusterVoteAccounts,
  signer: Address,
): Promise<Address> {
  const account = await findSignerVoteAccount(rpc, voteAccounts, signer);
  if (account) return account.votePubkey as Address;
  throw new NoVoteAccountError(
    `No SPL vote account found for validator identity ${signer}, and no accepted vote delegation names it`,
  );
}

/**
 * Resolves the SPL vote account `signer` votes for on a proposal: the single
 * vote account whose snapshot leaf names `signer` as its voting wallet (listed
 * in `snapshotVoteAccounts`), or otherwise the single vote account, current or
 * delinquent in `voteAccounts`, with an accepted vote delegation naming
 * `signer`. Use it for casting and modifying a validator vote, which the
 * program authorizes by the node identity recorded in the proposal's snapshot
 * rather than the vote account's live identity.
 *
 * @throws If the signer was neither the validator identity of exactly one vote
 * account at the snapshot nor the accepted delegate of exactly one vote account.
 */
export async function resolveSignerSnapshotVoteAccount(
  rpc: Rpc<GetProgramAccountsApi>,
  voteAccounts: ClusterVoteAccounts,
  snapshotVoteAccounts: readonly Address[],
  signer: Address,
): Promise<Address> {
  if (snapshotVoteAccounts.length === 1) return snapshotVoteAccounts[0];
  if (snapshotVoteAccounts.length > 1) {
    throw new MultipleSnapshotVoteAccountsError(
      `Wallet ${signer} was the validator identity of ${snapshotVoteAccounts.length} vote accounts at this proposal's snapshot; voting for several validators from one wallet is not supported here yet`,
    );
  }

  const delegated = await resolveDelegatedVoteAccount(rpc, voteAccounts, signer);
  if (delegated) return delegated;
  throw new NoVoteAccountError(
    `Wallet ${signer} was not the validator identity of any vote account at this proposal's snapshot, and no accepted vote delegation names it. After a node identity change, vote with the identity the snapshot recorded or through a vote delegate.`,
  );
}

/**
 * The single vote account in `voteAccounts` (current or delinquent) with an
 * accepted vote delegation naming `signer`, or `null` when there is none.
 *
 * @throws If the signer is the accepted delegate of several vote accounts.
 */
async function resolveDelegatedVoteAccount(
  rpc: Rpc<GetProgramAccountsApi>,
  voteAccounts: ClusterVoteAccounts,
  signer: Address,
): Promise<Address | null> {
  const votePubkeys = new Set<string>(
    [...voteAccounts.current, ...voteAccounts.delinquent].map(account => account.votePubkey),
  );
  const delegated = (await fetchAcceptedVoteDelegations(rpc, signer)).filter(({ subject }) => votePubkeys.has(subject));
  if (delegated.length > 1) {
    throw new NoVoteAccountError(
      `Wallet ${signer} is the accepted vote delegate of ${delegated.length} vote accounts; voting for several validators from one wallet is not supported here yet`,
    );
  }
  return delegated[0]?.subject ?? null;
}
