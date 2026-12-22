import { focusManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";

import { fetchVoteDelegations } from "@/lib/governance/programAccounts";
import { fetchRawVoteAccounts } from "@/lib/rpcVoteAccounts";

import { useChainVoteAccount } from "../useChainVoteAccount";

jest.mock("@/contexts/EndpointContext", () => ({
  useEndpoint: () => ({ endpointUrl: "https://rpc.example" }),
}));
jest.mock("@/lib/rpcVoteAccounts", () => ({ fetchRawVoteAccounts: jest.fn() }));
jest.mock("@/lib/governance/programAccounts", () => ({ fetchVoteDelegations: jest.fn() }));

const DELEGATE = "SysvarC1ock11111111111111111111111111111111";
const VOTE_ACCOUNT = "Vote111111111111111111111111111111111111111";

afterEach(() => {
  focusManager.setFocused(undefined);
  jest.restoreAllMocks();
});

describe("useChainVoteAccount", () => {
  it("picks up a delegation accepted elsewhere when the user returns to the tab 30 seconds later", async () => {
    // The acceptance changes nothing in the query key, so a cached "no vote
    // account" kept the new delegate on the staker path.
    jest.mocked(fetchRawVoteAccounts).mockResolvedValue({
      current: [{ nodePubkey: "node", votePubkey: VOTE_ACCOUNT, activatedStake: 1n }],
      delinquent: [],
    } as unknown as Awaited<ReturnType<typeof fetchRawVoteAccounts>>);
    jest.mocked(fetchVoteDelegations).mockResolvedValue([]);
    const client = new QueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(() => useChainVoteAccount(DELEGATE), { wrapper });
    await waitFor(() => expect(result.current.data).toBeNull());

    jest
      .mocked(fetchVoteDelegations)
      .mockResolvedValue([
        { data: { subject: VOTE_ACCOUNT, delegate: DELEGATE, delegationAccepted: true } },
      ] as unknown as Awaited<ReturnType<typeof fetchVoteDelegations>>);
    const later = Date.now() + 31_000;
    jest.spyOn(Date, "now").mockReturnValue(later);
    act(() => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });

    await waitFor(() => expect(result.current.data?.voteAccount).toBe(VOTE_ACCOUNT));
  });
});
