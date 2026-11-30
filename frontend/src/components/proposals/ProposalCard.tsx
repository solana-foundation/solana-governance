'use client';

import { useConnector } from '@solana/connector/react';
import { motion } from 'framer-motion';
import { useRouter } from 'next/navigation';
import { Fragment, MouseEvent, type MouseEventHandler } from 'react';
import { toast } from 'sonner';

import { AppButton } from '@/components/ui/AppButton';
import LifecycleIndicator from '@/components/ui/LifecycleIndicator';
import StatusBadge from '@/components/ui/StatusBadge';
import { useModal } from '@/contexts/ModalContext';
import { getProposalDetailPagePath } from '@/helpers/proposalPage';
import { useChainVoteAccount, useWalletRole } from '@/hooks';
import { getVoteModalNames } from '@/lib/governance/role-detection';
import type { NetworkMetaResponse } from '@/lib/ncnProofs';
import { WalletRole, type ProposalRecord } from '@/types';

import { ProposalRefLabel } from './ProposalRefLabel';
import { getProposalVoteStats, ProposalVoteShare } from './ProposalVoteStats';

type ProposalStatus = ProposalRecord['status'];
interface VotingDetailItem {
    label: string;
    value: string;
}

interface VotingDetailsProps {
    items: VotingDetailItem[];
    layout: 'mobile' | 'tablet';
}
interface ActionButtonsProps {
    layout: 'mobile' | 'tablet';
    showModifyButton: boolean;
    actionConfig: ProposalActionConfig | null;
    onAction: (action: ProposalAction) => void;
    disabled?: boolean;
    disabledErrorMessage?: string;
}
interface ProposalCardProps {
    proposal: ProposalRecord;
    /** Metadata for the snapshot the proposal votes on, used for participation. */
    snapshotMeta: NetworkMetaResponse | undefined;
    isLoadingSnapshotMeta: boolean;
}

const getVotingStatusValue = (status: ProposalStatus, votingAvailableThroughText: string | null) => {
    if (status === 'finalized' || status === 'failed') {
        return 'Ended';
    }
    if (!votingAvailableThroughText || votingAvailableThroughText === '-') {
        return 'Not Started Yet';
    }
    if (votingAvailableThroughText) {
        return votingAvailableThroughText;
    }
    return 'Not Started Yet';
};

/**
 * Explicit identifier for what a card button does. Dispatching on this —
 * rather than on the button's rendered text — keeps behavior stable if
 * labels change, and lets read-only actions skip the wallet gate.
 */
type ProposalAction = 'cast-vote' | 'modify-vote' | 'support' | 'view-details';

interface ProposalActionConfig {
    action: ProposalAction;
    label: string;
}

const getProposalAction = (status: ProposalStatus): ProposalActionConfig | null => {
    if (status === 'voting') {
        return { action: 'cast-vote', label: 'Cast Vote' };
    }

    if (status === 'supporting') {
        return { action: 'support', label: 'Support' };
    }

    if (status === 'discussion') {
        return { action: 'view-details', label: 'View Details' };
    }

    return null;
};

/** Do not gate navigation actions on the wallet status */
const actionRequiresWallet = (action: ProposalAction) => action !== 'view-details';

const shouldShowModifyButton = (status: ProposalStatus) => status === 'voting';

const hasVotingStarted = (status: ProposalStatus) => status === 'voting' || status === 'finalized';

const getParticipationValue = (stats: ReturnType<typeof getProposalVoteStats>, isLoading: boolean) => {
    if (isLoading) {
        return '…';
    }
    if (!stats.quorum.known) {
        return '—';
    }
    const percent = `${stats.quorum.participationPercent.toFixed(2)}%`;
    return stats.quorum.isMet ? `${percent} · Quorum met` : percent;
};

const VotingDetails = ({ items, layout }: VotingDetailsProps) => {
    if (items.length === 0) {
        return null;
    }

    if (layout === 'mobile') {
        return (
            <div className="grid grid-cols-2 gap-4 text-xs">
                {items.map(item => (
                    <div key={`${item.label}-${item.value}`} className="flex flex-col gap-1">
                        <span className="text-white/40 text-[10px] uppercase tracking-wide">{item.label}</span>
                        <span className="text-white/60 font-semibold">{item.value}</span>
                    </div>
                ))}
            </div>
        );
    }

    return (
        <div className="flex gap-4 text-sm text-white/60">
            {items.map((item, index) => (
                <Fragment key={`${item.label}-${item.value}`}>
                    <span>
                        <span className="text-white/40">{item.label}: </span>
                        <span>{item.value}</span>
                    </span>
                    {index < items.length - 1 && <span className="text-white/20">|</span>}
                </Fragment>
            ))}
        </div>
    );
};

const ActionButtons = ({
    layout,
    showModifyButton,
    actionConfig,
    onAction,
    disabled,
    disabledErrorMessage,
}: ActionButtonsProps) => {
    const showActionButton = actionConfig !== null;
    if (!showModifyButton && !showActionButton) {
        return null;
    }

    const isMobile = layout === 'mobile';
    const hasBothButtons = showModifyButton && showActionButton;
    const containerClassName = isMobile
        ? `flex flex-col ${hasBothButtons ? 'gap-4' : 'gap-2'}`
        : `flex ${hasBothButtons ? 'flex-row gap-4' : 'flex-col gap-2'}`;
    const buttonClassName = isMobile ? 'w-full rounded-full' : 'rounded-full';

    const handleDisabledClick = (e: MouseEvent) => {
        if (disabled && disabledErrorMessage) {
            toast.error(disabledErrorMessage);
            e.stopPropagation();
            return;
        }
    };

    const makeClickHandler =
        (action: ProposalAction): MouseEventHandler<HTMLButtonElement> =>
        event => {
            event.stopPropagation();
            onAction(action);
        };

    return (
        <div className={containerClassName} onClick={handleDisabledClick}>
            {showModifyButton && (
                <AppButton
                    text="Modify Vote"
                    variant="outline"
                    size="default"
                    className={buttonClassName}
                    onClick={makeClickHandler('modify-vote')}
                    disabled={disabled}
                />
            )}
            {actionConfig && (
                <AppButton
                    text={actionConfig.label}
                    variant={actionConfig.action === 'view-details' ? 'outline' : 'gradient'}
                    size="default"
                    className={buttonClassName}
                    onClick={makeClickHandler(actionConfig.action)}
                    disabled={disabled && actionRequiresWallet(actionConfig.action)}
                />
            )}
        </div>
    );
};

export default function ProposalCard({ proposal, snapshotMeta, isLoadingSnapshotMeta }: ProposalCardProps) {
    const router = useRouter();
    const { openModal } = useModal();

    const { account, isConnected: connected } = useConnector();
    const walletPubKey = account ?? undefined;
    const { walletRole, isLoading: isLoadingWalletRole } = useWalletRole(walletPubKey);
    const { data: chainVoteAccount, isLoading: isLoadingChainVoteAccount } = useChainVoteAccount(walletPubKey);

    const { status, title, proposalRef, description, publicKey, endEpoch, consensusResult } = proposal;

    const votingThroughEpoch = endEpoch > 0n ? endEpoch - 1n : null;
    const votingStatusValue = getVotingStatusValue(status, votingThroughEpoch?.toString() ?? null);
    const actionConfig = getProposalAction(status);
    const showModifyButton = shouldShowModifyButton(status);

    const voteStats = getProposalVoteStats(proposal, snapshotMeta);
    const showVoteStats = hasVotingStarted(status);

    const detailItems: VotingDetailItem[] = [{ label: 'Voting Through', value: votingStatusValue }];
    if (showVoteStats) {
        detailItems.push({
            label: 'Participation',
            value: getParticipationValue(voteStats, isLoadingSnapshotMeta),
        });
    }

    const voteShare =
        showVoteStats && voteStats.voteShare.known ? (
            <ProposalVoteShare proposal={proposal} snapshotMeta={snapshotMeta} />
        ) : null;

    const isLoadingVoteIdentity = isLoadingWalletRole || isLoadingChainVoteAccount;
    const { castModalName, modifyModalName } = getVoteModalNames(chainVoteAccount);

    const handleCardClick = () => {
        router.push(getProposalDetailPagePath(publicKey));
    };

    const handleAction = (action: ProposalAction) => {
        const proposalId = publicKey;

        if (action === 'view-details') {
            router.push(getProposalDetailPagePath(proposalId));
            return;
        }

        if (!connected) {
            toast.error('Wallet not connected, please connect your wallet to be able to perform these actions');
            return;
        }
        if (isLoadingVoteIdentity) {
            toast.error('Loading wallet voting identity');
            return;
        }

        if (walletRole === WalletRole.STAKER && proposal.status === 'supporting') {
            toast.error('Only validators are allowed to support');
            return;
        }

        if (action === 'modify-vote' && consensusResult) {
            openModal(modifyModalName, {
                proposalId,
                consensusResult,
            });
        } else if (action === 'cast-vote' && consensusResult) {
            openModal(castModalName, {
                proposalId,
                consensusResult,
            });
        } else if (action === 'support') {
            openModal('support-proposal', { proposalId });
        }
    };

    // Wallet gates only apply to buttons that end in a transaction; a card
    // whose only action is "View Details" is never disabled.
    const hasWalletGatedButton =
        showModifyButton || (actionConfig !== null && actionRequiresWallet(actionConfig.action));

    const disabledActionButtons =
        hasWalletGatedButton &&
        (!connected || isLoadingVoteIdentity || (walletRole === WalletRole.STAKER && proposal.status === 'supporting'));

    let disabledErrorMessage = '';
    if (disabledActionButtons) {
        if (!connected) {
            disabledErrorMessage =
                'Wallet not connected, please connect your wallet to be able to perform these actions';
        } else if (isLoadingVoteIdentity) {
            disabledErrorMessage = 'Loading wallet voting identity';
        } else if (walletRole === WalletRole.STAKER && proposal.status === 'supporting') {
            disabledErrorMessage = 'Only validators are allowed to support';
        }
    }

    return (
        <motion.div
            className="glass-card border p-6 transition-all cursor-pointer"
            role="link"
            tabIndex={0}
            onClick={handleCardClick}
            whileTap={{ scale: 0.95, backgroundColor: 'rgba(255, 255, 255, 0.05)' }}
            transition={{ duration: 0.15, ease: 'easeInOut' }}
        >
            {/* Mobile Layout*/}
            <div className="md:hidden space-y-4">
                <div className="space-y-3">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-3">
                            <ProposalRefLabel
                                url={description}
                                fallback={proposalRef}
                                className="text-xs font-plus-jakarta-sans font-semibold text-dao-color-gray"
                            />
                            <LifecycleIndicator status={status} />
                        </div>
                        <StatusBadge
                            status={status}
                            showDot={false}
                            className="bg-transparent justify-end! px-0! py-0! min-w-fit!"
                        />
                    </div>
                    <h4 className="h4 font-medium text-foreground leading-tight line-clamp-3 text-balance">{title}</h4>
                </div>

                <VotingDetails items={detailItems} layout="mobile" />

                {voteShare}

                <ActionButtons
                    layout="mobile"
                    showModifyButton={showModifyButton}
                    actionConfig={actionConfig}
                    onAction={handleAction}
                    disabled={disabledActionButtons}
                    disabledErrorMessage={disabledErrorMessage}
                />
            </div>

            {/* Tablet Layout */}
            <div className="hidden md:flex md:gap-4">
                <div className="flex-1 space-y-3">
                    <div className="flex items-center gap-3">
                        <ProposalRefLabel
                            url={description}
                            fallback={proposalRef}
                            className="text-xs font-plus-jakarta-sans font-semibold text-white/60"
                        />
                        <LifecycleIndicator status={status} />
                    </div>
                    <h4 className="h4 font-medium text-foreground leading-tight line-clamp-2 text-balance">{title}</h4>
                    <VotingDetails items={detailItems} layout="tablet" />
                    {voteShare && <div className="max-w-sm pt-1">{voteShare}</div>}
                </div>

                <div className="flex flex-col items-end justify-between gap-3 min-w-[140px]">
                    <StatusBadge
                        status={status}
                        showDot={false}
                        className="bg-transparent justify-end! px-0 py-0 min-w-fit!"
                    />
                    <ActionButtons
                        layout="tablet"
                        showModifyButton={showModifyButton}
                        actionConfig={actionConfig}
                        onAction={handleAction}
                        disabled={disabledActionButtons}
                        disabledErrorMessage={disabledErrorMessage}
                    />
                </div>
            </div>
        </motion.div>
    );
}

export const ProposalCardSkeleton = () => {
    return (
        <div className="glass-card border p-6 animate-pulse space-y-4">
            {/* Mobile Layout */}
            <div className="md:hidden space-y-4">
                <div className="space-y-3">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-3">
                            <div className="h-3 w-10 rounded bg-white/10" />
                            <div className="h-3 w-3 rounded-full bg-white/10" />
                        </div>
                        <div className="h-4 w-12 rounded bg-white/10" />
                    </div>
                    <div className="h-5 w-3/4 rounded bg-white/10" />
                </div>

                <div className="flex items-center gap-5 pb-4 text-xs">
                    <div className="h-3 w-16 rounded bg-white/10" />
                    <div className="h-3 w-20 rounded bg-white/10" />
                    <div className="h-3 w-24 rounded bg-white/10" />
                </div>

                <div className="flex flex-col gap-2">
                    <div className="h-9 w-full rounded-full bg-white/10" />
                    <div className="h-9 w-full rounded-full bg-white/10" />
                </div>
            </div>

            {/* Tablet / Desktop Layout */}
            <div className="hidden md:flex md:gap-4">
                <div className="flex-1 space-y-3">
                    <div className="flex items-center gap-3">
                        <div className="h-3 w-12 rounded bg-white/10" />
                        <div className="h-3 w-3 rounded-full bg-white/10" />
                    </div>
                    <div className="h-5 w-3/4 rounded bg-white/10" />
                    <div className="flex gap-4">
                        <div className="h-3 w-16 rounded bg-white/10" />
                        <div className="h-3 w-20 rounded bg-white/10" />
                        <div className="h-3 w-24 rounded bg-white/10" />
                    </div>
                </div>

                <div className="flex flex-col items-end justify-between gap-3 min-w-[140px]">
                    <div className="h-4 w-14 rounded bg-white/10" />
                    <div className="flex gap-2 w-full">
                        <div className="h-9 w-full rounded-full bg-white/10" />
                        <div className="h-9 w-full rounded-full bg-white/10" />
                    </div>
                </div>
            </div>
        </div>
    );
};
