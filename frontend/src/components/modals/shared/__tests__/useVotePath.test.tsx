import type { Address } from "@solana/kit";
import { renderHook } from "@testing-library/react";

import { useVotePath } from "../useVotePath";

const mockOpenModal = jest.fn();
jest.mock("@/contexts/ModalContext", () => ({ useModal: () => ({ openModal: mockOpenModal }) }));
jest.mock("@solana/connector/react", () => ({ useConnector: () => ({ account: "delegate" }) }));
jest.mock("@/hooks", () => ({
  useProposalVoter: () => ({ data: { isValidator: true } }),
  useOverrideStakeAccounts: () => ({ hasDelegatedStake: true, isLoading: false }),
}));

describe("useVotePath", () => {
  it("lets a validator override for stakers who delegated to it", () => {
    const distribution = { for: 100, against: 0, abstain: 0 };

    const { result } = renderHook(() => useVotePath("override-vote", "proposal", "consensus" as Address, distribution));

    expect(result.current).toBe(true);
    expect(mockOpenModal).not.toHaveBeenCalled();
  });
});
