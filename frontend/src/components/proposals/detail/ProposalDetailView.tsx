'use client';

import { useConnector } from '@solana/connector/react';

import type { ProposalRecord } from '@/types';

import CastVoteWrapper from './CastVote';
import PhaseTimeline from './phase-timeline';
import ProposalBreadcrumb from './ProposalBreadcrumb';
import ProposalDetailHeader from './ProposalDetailHeader';
import { SupportPhaseProgress } from './support-phase-progress';
import SupportProposalSection from './SupportProposalSection';
import TopSupportersTable from './TopSupportersTable';
import TopVotersTable from './TopVotersTable';
import VoteBreakdown from './VoteBreakdown';

interface ProposalDetailViewProps {
    proposal: ProposalRecord | undefined;
    isLoading: boolean;
}

export default function ProposalDetailView({ proposal, isLoading }: ProposalDetailViewProps) {
    const { isConnected } = useConnector();

    const isSupporting = proposal?.status === 'supporting';
    const isDiscussion = proposal?.status === 'discussion';
    const isFailed = proposal?.status === 'failed';
    const isFinalized = proposal?.status === 'finalized';

    const isSupportPhaseView =
        proposal?.status === 'supporting' || proposal?.status === 'discussion' || proposal?.status === 'failed';

    return (
        <div className="space-y-6 sm:space-y-8">
            <ProposalBreadcrumb />
            <ProposalDetailHeader proposal={proposal} isLoading={isLoading} />

            {/* Support phase layout: stacked on tablet/iPad Pro, side-by-side on desktop */}
            {isSupportPhaseView ? (
                <>
                    {/* Mobile only: SupportProposal above SupportPhaseProgress (supporting phase only) */}
                    {isSupporting && (
                        <div className="md:hidden">
                            <SupportProposalSection
                                proposalId={proposal?.publicKey}
                                proposalStatus={proposal?.status}
                                disabled={!isConnected}
                            />
                        </div>
                    )}
                    <div className="flex flex-col gap-6 xl:grid xl:grid-cols-[2fr_1fr]">
                        <SupportPhaseProgress proposal={proposal} />
                        {/* Supporting phase: show on tablet and desktop */}
                        {isSupporting && (
                            <SupportProposalSection
                                proposalId={proposal?.publicKey}
                                proposalStatus={proposal?.status}
                                disabled={!isConnected}
                                className="hidden md:flex"
                            />
                        )}
                        {/* Discussion phase: show only on desktop with discussion variant */}
                        {isDiscussion && (
                            <SupportProposalSection
                                proposalId={proposal?.publicKey}
                                proposalStatus={proposal?.status}
                                variant="discussion"
                                className="hidden xl:flex"
                            />
                        )}
                        {/* Failed status: show only on desktop with failed variant */}
                        {isFailed && (
                            <SupportProposalSection
                                proposalId={proposal?.publicKey}
                                proposalStatus={proposal?.status}
                                variant="failed"
                                className="hidden xl:flex"
                            />
                        )}
                    </div>
                </>
            ) : (
                <div className="grid gap-6 md:grid-cols-[2fr_1fr]">
                    <VoteBreakdown proposal={proposal} isLoading={isLoading} />
                    {isFinalized ? (
                        <SupportProposalSection
                            proposalId={proposal?.publicKey}
                            proposalStatus={proposal?.status}
                            variant="finalized"
                            className="hidden md:flex"
                        />
                    ) : (
                        // In the single-column phone layout, voters reach the vote
                        // buttons before scrolling past the breakdown chart.
                        <div className="order-first md:order-none">
                            <CastVoteWrapper proposal={proposal} isLoading={isLoading} />
                        </div>
                    )}
                </div>
            )}
            <PhaseTimeline proposal={proposal} isLoading={isLoading} />
            {/* Before voting activates the proposal has no votes, only support
          pledges — show the supporters instead of an empty voters table. */}
            {isSupportPhaseView ? <TopSupportersTable proposal={proposal} /> : <TopVotersTable proposal={proposal} />}
        </div>
    );
}
