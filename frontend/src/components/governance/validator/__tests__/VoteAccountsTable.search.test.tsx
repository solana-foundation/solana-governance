import { fireEvent, render, screen } from "@testing-library/react";
import type { PropsWithChildren } from "react";

import { useVoteAccountsWithValidators } from "@/hooks";
import type { VoteValidatorEntry } from "@/hooks";
import type { OldVoteAccountData, Validator } from "@/types";

import { VoteAccountsTable } from "../VoteAccountsTable";

jest.mock("@/hooks", () => ({
  useVoteAccountsWithValidators: jest.fn(),
  useCopyToClipboard: () => ({ copied: false, copyToClipboard: jest.fn() }),
}));

// Radix Select doesn't open in jsdom, so drive the same props with a native select.
jest.mock("@/components/ui/select", () => ({
  Select: ({
    value,
    onValueChange,
    children,
  }: PropsWithChildren<{
    value: string;
    onValueChange: (value: string) => void;
  }>) => (
    <select value={value} onChange={e => onValueChange(e.target.value)}>
      {children}
    </select>
  ),
  SelectTrigger: () => null,
  SelectValue: () => null,
  SelectContent: ({ children }: PropsWithChildren) => <>{children}</>,
  SelectItem: ({ value, children }: PropsWithChildren<{ value: string }>) => <option value={value}>{children}</option>,
}));

const validator = (name: string): Validator => ({
  name,
  identity: `${name}IdentityAddress`,
  vote_identity: `${name}VoteAccountAddress`,
  activated_stake: 5_000_000_000n,
  commission: 5,
  credits: 100,
  epoch_credits: 100n,
  last_vote: 1_000n,
});

// One governance vote record. `validator` is undefined when StakeWiz has no
// metadata for the identity the record stores.
const record = (recordAddress: string, identity: string, validator?: Validator): VoteValidatorEntry => ({
  votePDA: recordAddress,
  voteAccount: {
    voteAccount: recordAddress,
    identity,
    name: validator?.name,
    activeStake: 5_000_000_000n,
  } as OldVoteAccountData,
  validator,
});

const alpha = validator("Alpha");
const beta = validator("Beta");
const delta = validator("Delta");

// Alpha voted on two proposals, so it owns two vote records.
const RECORDS = {
  alphaFirst: "Rec1AlphaFirstProposalRecord",
  alphaSecond: "Rec2AlphaSecondProposalRecord",
  beta: "Rec3BetaProposalRecord",
  unknown: "Rec4UnknownValidatorRecord",
  deltaByVoteAccount: "Rec5DeltaVoteAccountKeyedRecord",
};

const entries = [
  record(RECORDS.alphaFirst, alpha.identity!, alpha),
  record(RECORDS.alphaSecond, alpha.identity!, alpha),
  record(RECORDS.beta, beta.identity!, beta),
  record(RECORDS.unknown, "GammaIdentityAddress"),
  // Some records store the validator's vote account in the identity field.
  // The hook still matches the validator, whose real identity differs.
  record(RECORDS.deltaByVoteAccount, delta.vote_identity, delta),
];

const search = (value: string) =>
  fireEvent.change(screen.getByPlaceholderText("Search vote accounts..."), {
    target: { value },
  });

// Each row renders its record address shortened to the first and last 4
// characters, so the 4 character prefix identifies the record.
const shownRecords = () =>
  screen
    .getAllByRole("row")
    .slice(1)
    .map(row => Object.values(RECORDS).find(address => row.textContent?.includes(address.slice(0, 4))))
    .sort();

beforeEach(() => {
  jest.mocked(useVoteAccountsWithValidators).mockReturnValue({
    data: {
      voteMap: Object.fromEntries(entries.map(e => [e.votePDA, e])),
      validatorMap: {},
    },
    isLoading: false,
  } as unknown as ReturnType<typeof useVoteAccountsWithValidators>);
});

describe("VoteAccountsTable search", () => {
  it("lists every record before searching", () => {
    render(<VoteAccountsTable />);

    expect(shownRecords()).toEqual(Object.values(RECORDS).sort());
  });

  it("finds every record of a validator by its vote account", () => {
    render(<VoteAccountsTable />);

    search(alpha.vote_identity);

    expect(shownRecords()).toEqual([RECORDS.alphaFirst, RECORDS.alphaSecond]);
  });

  it("finds every record of a validator by its identity", () => {
    render(<VoteAccountsTable />);

    search(alpha.identity!);

    expect(shownRecords()).toEqual([RECORDS.alphaFirst, RECORDS.alphaSecond]);
  });

  it("finds a record keyed by vote account when searching the validator identity", () => {
    render(<VoteAccountsTable />);

    search(delta.identity!);

    expect(shownRecords()).toEqual([RECORDS.deltaByVoteAccount]);
  });

  it("finds a validator by name, ignoring case and surrounding spaces", () => {
    render(<VoteAccountsTable />);

    search("  beta ");

    expect(shownRecords()).toEqual([RECORDS.beta]);
  });

  it("still finds a record by its own address", () => {
    render(<VoteAccountsTable />);

    search(RECORDS.alphaSecond);

    expect(shownRecords()).toEqual([RECORDS.alphaSecond]);
  });

  it("finds a record with no validator metadata by its identity", () => {
    render(<VoteAccountsTable />);

    search("GammaIdentity");

    expect(shownRecords()).toEqual([RECORDS.unknown]);
  });

  it("shows no results when nothing matches", () => {
    render(<VoteAccountsTable />);

    search("NotAnAddressOrName");

    expect(screen.getByText("No results.")).toBeInTheDocument();
  });
});
