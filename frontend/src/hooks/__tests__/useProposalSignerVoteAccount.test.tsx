import { fetchProposal } from "@solana/svmgov";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";

import { MultipleSnapshotVoteAccountsError, NoVoteAccountError } from "@/lib/governance/voteDelegations";

import { useProposalSignerVoteAccount, useProposalVoter } from "../useProposalSignerVoteAccount";

const mockResolve = jest.fn();

jest.mock("@solana/connector/react", () => ({
  useConnector: () => ({ account: "SysvarC1ock11111111111111111111111111111111", isConnected: true }),
}));
jest.mock("@/contexts/EndpointContext", () => ({
  useEndpoint: () => ({ endpointUrl: "https://rpc.example" }),
}));
jest.mock("@solana/svmgov", () => ({ fetchProposal: jest.fn() }));
jest.mock("../useResolveSignerVoteAccount", () => ({
  useResolveSignerSnapshotVoteAccount: () => mockResolve,
}));

const PROPOSAL = "Vote111111111111111111111111111111111111111";

function render<T>(useHook: (proposalId: string) => T) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useHook(PROPOSAL), { wrapper });
}

beforeEach(() => {
  mockResolve.mockReset();
  jest.mocked(fetchProposal).mockResolvedValue({
    data: { snapshotSlot: 1_000n },
  } as unknown as Awaited<ReturnType<typeof fetchProposal>>);
});

describe("useProposalSignerVoteAccount", () => {
  it("reports no vote account when the wallet holds no authority on the proposal", async () => {
    mockResolve.mockRejectedValue(new NoVoteAccountError("not a voter"));
    const { result } = render(useProposalSignerVoteAccount);

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toBeNull();
  });

  it("surfaces a verifier outage as an error rather than as no vote account", async () => {
    // A swallowed outage made a validator that had voted look as if it had
    // not, offering Cast and disabling Modify for the cache lifetime.
    mockResolve.mockRejectedValue(new Error("voter summary request failed"));
    const { result } = render(useProposalSignerVoteAccount);

    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.data).toBeUndefined();
  });

  it("keeps a validator of several vote accounts on the validator vote path", async () => {
    // Sending it to stake override would hide why its validator vote fails.
    mockResolve.mockRejectedValue(new MultipleSnapshotVoteAccountsError("several vote accounts"));
    const { result } = render(useProposalVoter);

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toMatchObject({ isValidator: true, voteAccount: null });
  });
});
