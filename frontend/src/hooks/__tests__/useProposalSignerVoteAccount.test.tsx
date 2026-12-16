import { fetchProposal } from "@solana/svmgov";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";

import { NoVoteAccountError } from "@/lib/governance/voteDelegations";

import { useProposalSignerVoteAccount } from "../useProposalSignerVoteAccount";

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

function render() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(() => useProposalSignerVoteAccount(PROPOSAL), { wrapper });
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
    const { result } = render();

    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toBeNull();
  });

  it("surfaces a verifier outage as an error rather than as no vote account", async () => {
    // A swallowed outage made a validator that had voted look as if it had
    // not, offering Cast and disabling Modify for the cache lifetime.
    mockResolve.mockRejectedValue(new Error("voter summary request failed"));
    const { result } = render();

    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.data).toBeUndefined();
  });
});
