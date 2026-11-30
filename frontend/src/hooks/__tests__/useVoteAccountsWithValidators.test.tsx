import { getAddressDecoder, type Address } from '@solana/kit';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook, waitFor } from '@testing-library/react';
import * as React from 'react';

const mockUseGetValidators = jest.fn();
const mockUseVoteAccounts = jest.fn();

jest.mock('../useGetValidators', () => ({
    useGetValidators: () => mockUseGetValidators(),
}));
jest.mock('../useVoteAccounts', () => ({
    useVoteAccounts: () => mockUseVoteAccounts(),
}));

import { useVoteAccountsWithValidators } from '../useVoteAccountsWithValidators';

const key = (byte: number): Address => getAddressDecoder().decode(new Uint8Array(32).fill(byte));

/** A validator signs governance votes with its identity, not its vote account. */
const IDENTITY = key(1);
const VOTE_ACCOUNT = key(2);
const VOTE_PDA = key(3);

const validator = {
    name: 'Real Validator',
    vote_identity: VOTE_ACCOUNT,
    identity: IDENTITY,
    activated_stake: 25_000_000_000n,
    commission: 5,
    epoch_credits: 111n,
    last_vote: 222n,
    credits: 333,
};

/** A validator the vote record does not belong to. */
const OTHER_VALIDATOR = {
    ...validator,
    vote_identity: key(8),
    identity: key(9),
};

/** As mapVoteAccountDto builds it: validator metadata is left unset. */
const voteRecord = {
    voteAccount: VOTE_PDA,
    identity: IDENTITY,
    activeStake: 25_000_000_000n,
};

function wrapper({ children }: { children: React.ReactNode }) {
    const client = new QueryClient({
        defaultOptions: { queries: { retry: false } },
    });
    return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

function renderWith(validators: unknown[], votes: unknown[]) {
    mockUseGetValidators.mockReturnValue({
        data: validators,
        isLoading: false,
    });
    mockUseVoteAccounts.mockReturnValue({ data: votes, isLoading: false });

    return renderHook(() => useVoteAccountsWithValidators(), { wrapper });
}

beforeEach(() => {
    jest.clearAllMocks();
    jest.spyOn(console, 'warn').mockImplementation(() => {});
});

afterEach(() => {
    jest.restoreAllMocks();
});

describe('useVoteAccountsWithValidators', () => {
    it('matches a vote record on the validator identity it records', async () => {
        const { result } = renderWith([validator], [voteRecord]);

        await waitFor(() => expect(result.current.data).toBeDefined());

        const entry = result.current.data!.voteMap[VOTE_PDA];
        expect(entry.validator?.name).toBe('Real Validator');
        expect(entry.voteAccount.commission).toBe(5);
        expect(entry.voteAccount.lastVote).toBe(222n);
    });

    it('keeps the identity on a matched record', async () => {
        // The mobile drawer reads this field directly and has no name to fall back
        // on, so enriching a row must not cost it the address.
        const { result } = renderWith([validator], [voteRecord]);

        await waitFor(() => expect(result.current.data).toBeDefined());

        const entry = result.current.data!.voteMap[VOTE_PDA];
        expect(entry.voteAccount.identity).toBe(IDENTITY);
        expect(entry.voteAccount.name).toBe('Real Validator');
    });

    it('also matches on the vote account address', async () => {
        // Sibling hooks index both keys; a record carrying the vote account instead
        // of the identity has to resolve the same validator.
        const { result } = renderWith([validator], [{ ...voteRecord, identity: VOTE_ACCOUNT }]);

        await waitFor(() => expect(result.current.data).toBeDefined());

        expect(result.current.data!.voteMap[VOTE_PDA].validator?.name).toBe('Real Validator');
    });

    it('leaves metadata unset when no validator matches', async () => {
        const { result } = renderWith([OTHER_VALIDATOR], [voteRecord]);

        await waitFor(() => expect(result.current.data).toBeDefined());

        const entry = result.current.data!.voteMap[VOTE_PDA];
        expect(entry.validator).toBeUndefined();
        expect(entry.voteAccount.commission).toBeUndefined();
        expect(entry.voteAccount.lastVote).toBeUndefined();
        expect(entry.voteAccount.credits).toBeUndefined();
    });

    it('reports how many records went unmatched', async () => {
        const warn = jest.spyOn(console, 'warn');

        const { result } = renderWith([OTHER_VALIDATOR], [voteRecord]);
        await waitFor(() => expect(result.current.data).toBeDefined());

        expect(warn).toHaveBeenCalledWith(expect.stringContaining('1 of 1'));
    });
});
