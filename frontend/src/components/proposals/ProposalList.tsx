'use client';

import { useMemo, useState } from 'react';

import { useProposals } from '@/hooks';
import { useSnapshotMetas } from '@/hooks/useSnapshotMeta';

import FilterPanel from './FilterPanel';
import ProposalCard, { ProposalCardSkeleton } from './ProposalCard';
import { FilterState } from './ProposalFilterModal';

export default function ProposalList() {
    // const [showEligibleOnly, setShowEligibleOnly] = useState(false);
    // const [statusFilter, setStatusFilter] = useState("all");
    const [searchQuery, setSearchQuery] = useState('');
    const [filterState, setFilterState] = useState<FilterState>({
        onlyEligible: false,
        status: 'all',
        lifecycle: 'all',
        timeWindow: 'all',
        minimumSOL: 0,
    });

    const { data: proposals = [], isLoading } = useProposals();

    const snapshotSlots = useMemo(() => proposals.map(proposal => proposal.snapshotSlot), [proposals]);
    const { bySlot: snapshotMetasBySlot, isLoading: isLoadingSnapshotMeta } = useSnapshotMetas(snapshotSlots);

    const filteredProposals = useMemo(() => {
        return proposals.filter(proposal => {
            if (filterState.status !== 'all' && proposal.status.toLowerCase() !== filterState.status) {
                return false;
            }
            if (searchQuery && !proposal.title.toLowerCase().includes(searchQuery.toLowerCase())) {
                return false;
            }
            return true;
        });
    }, [filterState, searchQuery, proposals]);

    return (
        <div className="space-y-4 -mt-6">
            <FilterPanel
                searchQuery={searchQuery}
                onSearchQueryChange={setSearchQuery}
                filterState={filterState}
                onFilterStateChange={setFilterState}
                disabled={isLoading}
            />

            {isLoading ? (
                <>
                    <ProposalCardSkeleton />
                    <ProposalCardSkeleton />
                    <ProposalCardSkeleton />
                </>
            ) : (
                <div className="space-y-4">
                    {filteredProposals.map(proposal => (
                        <ProposalCard
                            key={proposal.id}
                            proposal={proposal}
                            snapshotMeta={snapshotMetasBySlot.get(proposal.snapshotSlot)}
                            isLoadingSnapshotMeta={isLoadingSnapshotMeta}
                        />
                    ))}
                </div>
            )}

            {!isLoading && filteredProposals.length === 0 && (
                <div className="text-center py-12 text-dao-color-gray text-default">No proposals available.</div>
            )}
        </div>
    );
}
