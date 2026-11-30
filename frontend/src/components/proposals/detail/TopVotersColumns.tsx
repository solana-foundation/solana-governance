'use client';

import { ColumnDef } from '@tanstack/react-table';

import { CopyableAddressIcon } from '@/components/governance/shared/CopyableAddressIcon';
import { SortableHeaderButton } from '@/components/governance/shared/SortableHeaderButton';
import { formatDate } from '@/helpers';
import { formatAddress, formatLamportsDisplay } from '@/lib/governance/formatters';
import { humanizeText } from '@/lib/helpers';
import { TopVoterRecord } from '@/types';

import { ValidatorLogo } from './ValidatorLogo';

const LABELS = {
    for: 'For',
    against: 'Against',
    abstain: 'Abstain',
};

const compareBigint = (a: bigint, b: bigint) => (a < b ? -1 : a > b ? 1 : 0);

interface TopVoterColumnsOptions {
    /** Number of staker overrides of each validator vote, keyed by `validatorVoteAddress`. */
    overrideCounts: ReadonlyMap<string, number>;
    /** Called when a validator row's override count is clicked. */
    onShowOverrides: (voter: TopVoterRecord) => void;
}

/** Shortened stake account address with a copy button. */
function StakeAccountAddress({ stakeAccount }: { stakeAccount: string }) {
    return (
        <span className="flex gap-1 text-xs font-mono text-white/30">
            {formatAddress(stakeAccount, 6)}
            <CopyableAddressIcon size={13} address={stakeAccount} copyLabel="Copy full stake account address" />
        </span>
    );
}

/** Button showing how many stakers overrode a validator's vote; opens them on click. */
function OverridesButton({ count, onClick }: { count: number; onClick: () => void }) {
    return (
        <button
            type="button"
            onClick={onClick}
            className="w-fit text-xs text-white/40 underline decoration-dotted underline-offset-2 hover:text-white transition-colors"
        >
            {count} {count === 1 ? 'override' : 'overrides'}
        </button>
    );
}

/**
 * Builds the Top Voters table columns. Validator rows with staker overrides
 * show the override count as a button that calls `onShowOverrides`.
 */
export const createTopVoterColumns = ({
    overrideCounts,
    onShowOverrides,
}: TopVoterColumnsOptions): ColumnDef<TopVoterRecord>[] => {
    const getOverrideCount = ({ walletType, validatorVoteAddress }: TopVoterRecord) =>
        walletType === 'validator' ? (overrideCounts.get(validatorVoteAddress) ?? 0) : 0;

    return [
        {
            accessorKey: 'validatorName',
            header: ({ column }) => (
                <SortableHeaderButton
                    column={column}
                    label="Voter"
                    className="flex items-center justify-start gap-1.5 hover:text-white transition-colors"
                />
            ),
            cell: ({ row }) => {
                const {
                    validatorName,
                    validatorIdentity,
                    validatorImage,
                    accentColor,
                    stakedLamports,
                    walletType,
                    stakeAccount,
                } = row.original;
                const overrideCount = getOverrideCount(row.original);

                return (
                    <div className="flex items-center gap-3 md:gap-4">
                        <ValidatorLogo
                            validatorName={validatorName}
                            validatorImage={validatorImage}
                            accentColor={accentColor}
                        />
                        <div className="flex flex-col text-left">
                            <span className="text-sm font-medium text-white/60">{validatorName}</span>
                            <span className="flex gap-1 text-xs font-mono text-white/30">
                                {formatAddress(validatorIdentity, 6)}
                                <CopyableAddressIcon
                                    size={13}
                                    address={validatorIdentity}
                                    copyLabel="Copy full validator address"
                                />
                            </span>
                            {/* Phones hide the Voted as and Staked columns, so their
                details ride along here. */}
                            <div className="flex flex-col md:hidden">
                                <span className="text-xs text-white/50">
                                    {humanizeText(walletType)} · {formatLamportsDisplay(stakedLamports).value}
                                </span>
                                {stakeAccount && <StakeAccountAddress stakeAccount={stakeAccount} />}
                                {overrideCount > 0 && (
                                    <OverridesButton
                                        count={overrideCount}
                                        onClick={() => onShowOverrides(row.original)}
                                    />
                                )}
                            </div>
                        </div>
                    </div>
                );
            },
            sortingFn: 'alphanumeric',
            enableHiding: false,
        },
        {
            accessorKey: 'walletType',
            header: 'Voted as',
            cell: ({ row }) => {
                const { walletType, stakeAccount } = row.original;
                const overrideCount = getOverrideCount(row.original);

                return (
                    <div className="flex items-center gap-4 justify-center">
                        <div className="flex flex-col">
                            <span className="text-sm font-medium text-white/60">{humanizeText(walletType)}</span>
                            {stakeAccount && <StakeAccountAddress stakeAccount={stakeAccount} />}
                            {overrideCount > 0 && (
                                <OverridesButton count={overrideCount} onClick={() => onShowOverrides(row.original)} />
                            )}
                        </div>
                    </div>
                );
            },
            sortingFn: 'alphanumeric',
            enableHiding: false,
        },
        {
            accessorKey: 'stakedLamports',
            header: ({ column }) => <SortableHeaderButton column={column} label="Staked" />,
            cell: ({ row }) => (
                <div className="text-sm text-white/60">{formatLamportsDisplay(row.original.stakedLamports).value}</div>
            ),
            sortingFn: 'basic',
        },
        {
            id: 'voteSplit',
            accessorFn: row => Number(row.voteData.forVotesBp),
            header: ({ column }) => <SortableHeaderButton column={column} label="Voter Split" />,
            cell: ({ row }) => {
                const { forVotesBp, againstVotesBp, abstainVotesBp } = row.original.voteData;
                return (
                    <div className="flex flex-col items-center gap-1 md:flex-row md:items-center md:justify-center md:gap-4">
                        {/* <div className="h-1.5 w-24 overflow-hidden rounded-full">
            <div
              className="h-full w-full"
              style={{ backgroundImage: BAR_GRADIENTS[outcome] }}
            />
          </div> */}
                        <span className="text-xs font-medium text-primary">
                            <b>{Number(forVotesBp) / 100}%</b> {LABELS.for}
                        </span>
                        <span className="text-xs font-medium text-destructive">
                            <b>{Number(againstVotesBp) / 100}%</b> {LABELS.against}
                        </span>
                        <span className="text-xs font-medium text-white/30">
                            <b>{Number(abstainVotesBp) / 100}%</b> {LABELS.abstain}
                        </span>
                    </div>
                );
            },
            sortingFn: (rowA, rowB) => {
                const a = rowA.original.voteData;
                const b = rowB.original.voteData;
                return (
                    compareBigint(a.forVotesBp, b.forVotesBp) ||
                    compareBigint(a.againstVotesBp, b.againstVotesBp) ||
                    compareBigint(a.abstainVotesBp, b.abstainVotesBp)
                );
            },
        },
        {
            accessorKey: 'votePercentage',
            header: ({ column }) => <SortableHeaderButton column={column} label="Percentage" />,
            cell: ({ row }) => <span className="text-sm text-white/60">{row.original.votePercentage.toFixed(2)}%</span>,
        },
        {
            accessorKey: 'voteTimestamp',
            header: ({ column }) => <SortableHeaderButton column={column} label="Vote Date" />,
            cell: ({ row }) => <span className="text-sm text-white/60">{formatDate(row.original.voteTimestamp)}</span>,
            sortingFn: 'datetime',
        },
    ];
};
