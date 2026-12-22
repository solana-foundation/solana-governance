import type { Address } from "@solana/kit";

import { fetchVoteDelegations } from "../programAccounts";
import { resolveSignerSnapshotVoteAccount, resolveSignerVoteAccount } from "../voteDelegations";

jest.mock("../programAccounts", () => ({ fetchVoteDelegations: jest.fn() }));

const mockFetchVoteDelegations = jest.mocked(fetchVoteDelegations);
const rpc = {} as Parameters<typeof resolveSignerVoteAccount>[0];

const WALLET = "Wallet1111111111111111111111111111111111111" as Address;
const VOTE_A = "VoteA11111111111111111111111111111111111111" as Address;
const VOTE_B = "VoteB11111111111111111111111111111111111111" as Address;
const STAKER = "Staker1111111111111111111111111111111111111" as Address;

const account = (votePubkey: string, nodePubkey: string, activatedStake = 1n) => ({
  activatedStake,
  nodePubkey,
  votePubkey,
});

/** On-chain vote delegations naming WALLET as delegate. */
function delegationsOf(...entries: { subject: Address; accepted: boolean }[]) {
  mockFetchVoteDelegations.mockResolvedValue(
    entries.map(({ subject, accepted }) => ({
      data: { delegate: WALLET, delegationAccepted: accepted, subject },
    })) as unknown as Awaited<ReturnType<typeof fetchVoteDelegations>>,
  );
}

beforeEach(() => {
  mockFetchVoteDelegations.mockReset();
});

describe("resolveSignerVoteAccount", () => {
  it("resolves a validator identity to its own vote account without reading delegations", async () => {
    const voteAccounts = { current: [account(VOTE_A, WALLET)], delinquent: [] };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_A);
    expect(mockFetchVoteDelegations).not.toHaveBeenCalled();
  });

  it("resolves the identity of a delinquent vote account, which the program lets vote", async () => {
    const voteAccounts = { current: [], delinquent: [account(VOTE_A, WALLET)] };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_A);
  });

  it("prefers a validator's current vote account over a delinquent one holding more stake", async () => {
    const voteAccounts = {
      current: [account(VOTE_B, WALLET, 1n)],
      delinquent: [account(VOTE_A, WALLET, 100n)],
    };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_B);
  });

  it("picks the delinquent vote account with the most stake when none is current", async () => {
    const voteAccounts = {
      current: [],
      delinquent: [account(VOTE_A, WALLET, 1n), account(VOTE_B, WALLET, 100n)],
    };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_B);
  });

  it("resolves an accepted delegate of a delinquent vote account", async () => {
    // The role lookup once read only current vote accounts, so this delegate
    // was shown the stake override flow and could not support proposals.
    delegationsOf({ subject: VOTE_A, accepted: true });
    const voteAccounts = { current: [], delinquent: [account(VOTE_A, "IdentityA")] };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_A);
  });

  it("resolves an accepted delegate to the vote account it acts for", async () => {
    delegationsOf(
      { subject: VOTE_A, accepted: true },
      // A pending delegation grants nothing, and a staker wallet is not a vote account.
      { subject: VOTE_B, accepted: false },
      { subject: STAKER, accepted: true },
    );
    const voteAccounts = {
      current: [account(VOTE_A, "IdentityA")],
      delinquent: [account(VOTE_B, "IdentityB")],
    };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).resolves.toBe(VOTE_A);
  });

  it("refuses to pick one when the wallet is the delegate of several vote accounts", async () => {
    delegationsOf({ subject: VOTE_A, accepted: true }, { subject: VOTE_B, accepted: true });
    const voteAccounts = {
      current: [account(VOTE_A, "IdentityA"), account(VOTE_B, "IdentityB")],
      delinquent: [],
    };

    await expect(resolveSignerVoteAccount(rpc, voteAccounts, WALLET)).rejects.toThrow(
      "accepted vote delegate of 2 vote accounts",
    );
  });
});

describe("resolveSignerSnapshotVoteAccount", () => {
  // After a node identity change from A to B, the program still authorizes
  // votes on proposals snapshotted before the change by A, so the vote account
  // must be resolved from the snapshot rather than the live identity.
  const rotated = { current: [account(VOTE_A, "IdentityB")], delinquent: [] };

  it("resolves the identity recorded in the snapshot after the vote account's identity changed", async () => {
    await expect(resolveSignerSnapshotVoteAccount(rpc, rotated, [VOTE_A], WALLET)).resolves.toBe(VOTE_A);
    expect(mockFetchVoteDelegations).not.toHaveBeenCalled();
  });

  it("rejects the live identity when the snapshot recorded a different one", async () => {
    delegationsOf();

    await expect(resolveSignerSnapshotVoteAccount(rpc, rotated, [], "IdentityB" as Address)).rejects.toThrow(
      "was not the validator identity of any vote account at this proposal's snapshot",
    );
  });

  it("resolves an accepted delegate of a vote account whose identity changed", async () => {
    delegationsOf({ subject: VOTE_A, accepted: true });

    await expect(resolveSignerSnapshotVoteAccount(rpc, rotated, [], WALLET)).resolves.toBe(VOTE_A);
  });
});
