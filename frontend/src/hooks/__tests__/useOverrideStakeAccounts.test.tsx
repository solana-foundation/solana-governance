import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";

import { getWalletStakeAccounts } from "@/data/getWalletStakeAccounts";
import { fetchVoteDelegations } from "@/lib/governance/programAccounts";

import { useOverrideStakeAccounts } from "../useOverrideStakeAccounts";

jest.mock("@/contexts/EndpointContext", () => ({
  useEndpoint: () => ({ endpointUrl: "https://rpc.example" }),
}));
jest.mock("@/data/getWalletStakeAccounts", () => ({ getWalletStakeAccounts: jest.fn() }));
jest.mock("@/lib/governance/programAccounts", () => ({ fetchVoteDelegations: jest.fn() }));

const DELEGATE = "SysvarC1ock11111111111111111111111111111111";
const STAKER = "SysvarRent111111111111111111111111111111111";
const PENDING_STAKER = "SysvarS1otHashes111111111111111111111111111";

const delegation = (subject: string, delegationAccepted: boolean) => ({
  data: { subject, delegate: DELEGATE, delegationAccepted },
});

describe("useOverrideStakeAccounts", () => {
  it("offers a delegate with no stake of its own the accounts of stakers it accepted", async () => {
    jest
      .mocked(fetchVoteDelegations)
      .mockResolvedValue([delegation(STAKER, true), delegation(PENDING_STAKER, false)] as unknown as Awaited<
        ReturnType<typeof fetchVoteDelegations>
      >);
    jest
      .mocked(getWalletStakeAccounts)
      .mockImplementation(async (_endpoint, owner) =>
        owner === DELEGATE
          ? []
          : [{ id: "0", stakeAccount: `stake of ${owner}`, activeStake: 1n, voteAccount: "vote" }],
      );
    const client = new QueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );

    const { result } = renderHook(() => useOverrideStakeAccounts(DELEGATE), { wrapper });

    await waitFor(() => expect(result.current.data).toHaveLength(1));
    expect(result.current.data?.[0]).toMatchObject({ stakeAccount: `stake of ${STAKER}`, votingWallet: STAKER });
    expect(result.current.votingWallets).toEqual([DELEGATE, STAKER]);
  });

  it("keeps delegated accounts when the delegate's own stake lookup fails", async () => {
    jest
      .mocked(fetchVoteDelegations)
      .mockResolvedValue([delegation(STAKER, true)] as unknown as Awaited<ReturnType<typeof fetchVoteDelegations>>);
    jest.mocked(getWalletStakeAccounts).mockImplementation(async (_endpoint, owner) => {
      if (owner === DELEGATE) throw new Error("RPC unavailable");
      return [{ id: "0", stakeAccount: `stake of ${owner}`, activeStake: 1n, voteAccount: "vote" }];
    });
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );

    const { result } = renderHook(() => useOverrideStakeAccounts(DELEGATE), { wrapper });

    await waitFor(() => expect(result.current.isError).toBe(true));
    await waitFor(() => expect(result.current.data).toHaveLength(1));
    expect(result.current.hasDelegatedStake).toBe(true);
  });
});
