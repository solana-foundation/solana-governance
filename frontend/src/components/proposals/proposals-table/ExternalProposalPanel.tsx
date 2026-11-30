'use client';

import { useConnector } from '@solana/connector/react';
import type { Address } from '@solana/kit';
import { Spade } from 'lucide-react';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import type { MouseEvent } from 'react';
import { toast } from 'sonner';

import { GitHubIcon } from '@/components/icons/SvgIcons';
import { AppButton } from '@/components/ui/AppButton';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useModal } from '@/contexts/ModalContext';
import { getProposalDetailPagePath } from '@/helpers/proposalPage';
import { useChainVoteAccount, useWalletRole } from '@/hooks';
import { getVoteModalNames } from '@/lib/governance/role-detection';
import { ProposalRecord, ProposalStatus } from '@/types';

import { ProposalDescription } from '../ProposalDescription';
import { ProposalHeading } from '../ProposalHeading';
import { SupportButton } from '../SupportButton';

const VOTE_STATE_LABEL: Record<ProposalRecord['status'], string> = {
    supporting: 'Supporting',
    discussion: 'Discussion',
    voting: 'In Progress',
    finalized: 'Finished',
    failed: 'Failed',
};

const getVoteStateLabel = (proposal: ProposalRecord): string => {
    if (proposal.status === 'failed') {
        return 'Ended';
    }
    return VOTE_STATE_LABEL[proposal.vote.state];
};

const getHeaderLabel = (proposal: ProposalRecord): string => {
    if (proposal.status === 'failed') {
        return 'Stage';
    }
    return proposal.status === 'finalized' ? 'Vote' : 'Stage';
};

function ProposalInfo({ proposal }: { proposal: ProposalRecord }) {
    return (
        <div className="flex min-w-0 flex-1 flex-col justify-between gap-6">
            <div className="min-w-0 space-y-3">
                <Link href={getProposalDetailPagePath(proposal.publicKey)} className="block">
                    <h3 className="h3 whitespace-pre-wrap text-lg font-semibold tracking-tight text-white sm:text-xl hover-gradient-text transition-all duration-200">
                        <ProposalHeading
                            url={proposal.description}
                            fallback={proposal.proposalRef}
                            title={proposal.title}
                        />
                    </h3>
                </Link>
                <ProposalDescription githubUrl={proposal.description} />
            </div>

            <AppButton
                asChild
                variant="outline"
                size="sm"
                className="w-fit border-white/20  text-[11px] font-medium uppercase tracking-[0.1em] text-white/70 hover:bg-white/20"
            >
                <Link
                    href={proposal.description}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-2"
                >
                    <GitHubIcon />
                    Link to proposal
                </Link>
            </AppButton>
        </div>
    );
}

function LifecycleStageBar({ stage }: { stage: ProposalStatus }) {
    const stages: ProposalStatus[] = ['supporting', 'discussion', 'voting', 'finalized'];
    const activeIndex = stages.indexOf(stage);

    return (
        <div className="flex items-center gap-2">
            {stages.map((s, index) => (
                <div
                    key={s}
                    className={`h-1.5 flex-1 rounded-full transition-colors ${
                        index <= activeIndex ? 'bg-green-600' : 'bg-white/10'
                    }`}
                />
            ))}
        </div>
    );
}

function VoteActions({
    state,
    proposalId,
    consensusResult,
    disabled,
}: {
    state: ProposalStatus;
    proposalId?: string;
    consensusResult?: Address;
    disabled?: boolean;
}) {
    const { openModal } = useModal();
    const { account } = useConnector();
    const publicKey = account ?? undefined;
    const { isLoading: isLoadingWalletRole } = useWalletRole(publicKey);
    const { data: chainVoteAccount, isLoading: isLoadingChainVoteAccount } = useChainVoteAccount(publicKey);

    const isLoadingVoteIdentity = isLoadingWalletRole || isLoadingChainVoteAccount;
    const { castModalName, modifyModalName } = getVoteModalNames(chainVoteAccount);

    const isVoting = state === 'voting';

    return (
        <div className="flex flex-col gap-3">
            {isVoting && (
                <>
                    <AppButton
                        variant="outline"
                        text="Modify Vote"
                        className="w-full justify-center border-white/15 bg-white/10 text-sm font-medium text-white/75 hover:text-white"
                        disabled={disabled || consensusResult === undefined || isLoadingVoteIdentity}
                        onClick={() => {
                            if (consensusResult && proposalId) {
                                openModal(modifyModalName, { proposalId, consensusResult });
                            } else if (isLoadingVoteIdentity) {
                                toast.error('Loading wallet voting identity');
                            } else {
                                toast.error("Couldn't obtain consensus result");
                            }
                        }}
                    />
                    <AppButton
                        variant="gradient"
                        text="Cast Vote"
                        className="w-full justify-center text-sm font-semibold text-foreground"
                        disabled={disabled || consensusResult === undefined || isLoadingVoteIdentity}
                        onClick={() => {
                            if (consensusResult && proposalId) {
                                openModal(castModalName, { proposalId, consensusResult });
                            } else if (isLoadingVoteIdentity) {
                                toast.error('Loading wallet voting identity');
                            } else {
                                toast.error("Couldn't obtain consensus result");
                            }
                        }}
                    />
                </>
            )}
            <SupportButton proposalStatus={state} proposalId={proposalId} disabled={disabled} />
        </div>
    );
}

function DiscussionMessage({ proposalId }: { proposalId: string }) {
    return (
        <div className="space-y-3">
            <p className="text-sm leading-relaxed text-white/70">
                This proposal is in the discussion phase.
                <br />
                No actions are available at this time.
            </p>
            <AppButton
                asChild
                variant="outline"
                className="w-full justify-center border-white/15 bg-white/10 text-sm font-medium text-white/75 hover:text-white"
            >
                <Link href={getProposalDetailPagePath(proposalId)}>View Details</Link>
            </AppButton>
        </div>
    );
}

function VotingPanel({ proposal }: { proposal: ProposalRecord }) {
    const { isConnected: connected } = useConnector();

    const isVoting = proposal.status === 'voting';
    const isSupporting = proposal.status === 'supporting';
    const isDiscussion = proposal.status === 'discussion';

    return (
        <aside className="w-full glass-card p-6 lg:w-80 xl:w-80">
            <header className="mb-6">
                <span className="block text-[11px] uppercase tracking-[0.24em] text-white/45 mb-3">
                    {getHeaderLabel(proposal)}
                </span>
                <div className="flex items-center justify-between gap-4">
                    <span className="text-lg font-semibold text-white">{getVoteStateLabel(proposal)}</span>
                    <div className="w-20">
                        <LifecycleStageBar stage={proposal.status} />
                    </div>
                </div>
            </header>

            {/* Discussion is read-only (View Details navigation) — always shown,
          wallet or not. Only transaction actions are wallet-gated. */}
            {isDiscussion ? (
                <DiscussionMessage proposalId={proposal.publicKey} />
            ) : connected ? (
                (isSupporting || isVoting) && (
                    <VoteActions
                        state={proposal.status}
                        proposalId={proposal.publicKey}
                        consensusResult={proposal.consensusResult}
                    />
                )
            ) : (
                <Tooltip>
                    <TooltipTrigger asChild>
                        <span>{(isSupporting || isVoting) && <VoteActions state={proposal.status} disabled />}</span>
                    </TooltipTrigger>
                    <TooltipContent side="bottom">
                        <p className="text-sm text-red-500/80">
                            Wallet not connected, please connect your wallet to be able to perform these actions
                        </p>
                    </TooltipContent>
                </Tooltip>
            )}
        </aside>
    );
}

// Main component
type ExternalProposalPanelProps = {
    proposal: ProposalRecord;
};

export default function ExternalProposalPanel({ proposal }: ExternalProposalPanelProps) {
    const router = useRouter();

    // Whole-card click navigation is a mouse convenience; keyboard and
    // assistive-technology users navigate via the proposal title link, which
    // avoids nesting the card's buttons inside another focusable control.
    // Clicks on links and buttons (including disabled ones), and clicks that
    // end a text selection, are left alone.
    const handleCardClick = (e: MouseEvent<HTMLDivElement>) => {
        const target = e.target as HTMLElement;
        // React bubbles events from portals (tooltips, modals) through the card.
        if (!e.currentTarget.contains(target)) {
            return;
        }
        if (target.closest('a, button')) {
            return;
        }
        // Disabled buttons have pointer-events: none, so their clicks land on
        // whatever is behind them; hit-test them by position instead.
        const disabledButtons = e.currentTarget.querySelectorAll<HTMLElement>('button:disabled');
        const hitDisabledButton = Array.from(disabledButtons).some(button => {
            const rect = button.getBoundingClientRect();
            return (
                e.clientX >= rect.left && e.clientX <= rect.right && e.clientY >= rect.top && e.clientY <= rect.bottom
            );
        });
        if (hitDisabledButton) {
            return;
        }
        if (window.getSelection()?.toString()) {
            return;
        }
        router.push(getProposalDetailPagePath(proposal.publicKey));
    };

    return (
        <div
            className="flex min-w-0 w-full flex-col gap-6 p-6 cursor-pointer lg:flex-row lg:items-stretch xl:gap-8"
            onClick={handleCardClick}
        >
            <div className="w-32 shrink-0 self-stretch flex items-center justify-center">
                <Spade className="size-15 text-muted/70 animate-pulse" />
            </div>
            <ProposalInfo proposal={proposal} />
            <div className="w-full shrink-0 lg:w-80">
                <VotingPanel proposal={proposal} />
            </div>
        </div>
    );
}
