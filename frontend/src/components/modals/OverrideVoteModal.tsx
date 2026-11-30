'use client';

import { captureException } from '@sentry/nextjs';
import { useConnector } from '@solana/connector/react';
import type { Address } from '@solana/kit';
import { FormEvent, useEffect, useState } from 'react';
import { toast } from 'sonner';

import { AppButton } from '@/components/ui/AppButton';
import { Checkbox } from '@/components/ui/checkbox';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogFooter,
} from '@/components/ui/dialog';
import { GetVoteOverrideFilters } from '@/data';
import {
    useCastVoteOverride,
    useChainVoteAccount,
    useWalletStakeAccounts,
    useVoteDistribution,
    useWalletRole,
    VoteDistribution,
    useVoteOverrideAccounts,
} from '@/hooks';
import { hasOnChainValidatorIdentity } from '@/lib/governance/role-detection';
import { isNcnProofNotFound, NCN_PROOF_NOT_FOUND_MESSAGE } from '@/lib/ncnApi';
import { isWalletSigningCancellation, WALLET_SIGNING_CANCELLED_MESSAGE } from '@/lib/walletSigning';
import { WalletRole } from '@/types';

import { StakeAccountsDropdown } from '../StakeAccountsDropdown';
import { VotingProposalsDropdown } from '../VotingProposalsDropdown';
import ErrorMessage from './shared/ErrorMessage';
import { VoteDistributionControls } from './shared/VoteDistributionControls';

export type OverrideVoteModalDataProps =
    | {
          proposalId: string;
          consensusResult: Address;
          initialVoteDist?: VoteDistribution;
      }
    | {
          proposalId?: undefined;
          consensusResult?: undefined;
          initialVoteDist?: undefined;
      };

type OverrideVoteModalProps = {
    isOpen: boolean;
    onClose: () => void;
} & OverrideVoteModalDataProps;

/**
 * Builds vote override filters for a specific proposal and delegator
 */
function buildVoteOverrideFilters(
    proposalPublicKey: string | undefined,
    delegatorPublicKey: string | null,
): GetVoteOverrideFilters {
    const filters: GetVoteOverrideFilters = [];

    if (proposalPublicKey) {
        filters.push({
            name: 'proposal' as const,
            value: proposalPublicKey,
        });
    }

    if (delegatorPublicKey) {
        filters.push({
            name: 'delegator' as const,
            value: delegatorPublicKey,
        });
    }

    return filters;
}

export function OverrideVoteModal({
    proposalId: initialProposalId,
    consensusResult,
    initialVoteDist,
    isOpen,
    onClose,
}: OverrideVoteModalProps) {
    const [selectedProposal, setSelectedProposal] = useState({
        id: initialProposalId,
        consensusResult,
    });

    const [selectedStakeAccount, setSelectedStakeAccount] = useState<string | undefined>(undefined);
    const [isLoading, setIsLoading] = useState(false);
    const [error, setError] = useState<string | undefined>();
    const [hasConfirmedValidatorOverride, setHasConfirmedValidatorOverride] = useState(false);
    const {
        distribution,
        totalPercentage,
        isValidDistribution,
        handleOptionChange,
        handleQuickSelect,
        resetDistribution,
    } = useVoteDistribution(initialVoteDist);

    const { account } = useConnector();
    const publicKey = account ?? undefined;

    const { data: stakeAccounts } = useWalletStakeAccounts(publicKey);
    const { data: chainVoteAccount, isLoading: isLoadingChainVoteAccount } = useChainVoteAccount(publicKey);
    const voteOverrideFilters = buildVoteOverrideFilters(selectedProposal.id, publicKey ?? null);

    const { data: voteOverrideAccounts = [] } = useVoteOverrideAccounts(voteOverrideFilters);

    const { walletRole } = useWalletRole(publicKey);

    const { mutate: castVoteOverride } = useCastVoteOverride();

    const isValidStakeAccount = selectedStakeAccount !== undefined;
    const hasValidatorIdentity = hasOnChainValidatorIdentity(chainVoteAccount);
    const requiresValidatorOverrideConfirmation = hasValidatorIdentity;

    useEffect(() => {
        if (isOpen) {
            setSelectedProposal({ id: initialProposalId, consensusResult });
            setSelectedStakeAccount(undefined);
            setHasConfirmedValidatorOverride(false);
            resetDistribution();
            setError(undefined);
        }
    }, [isOpen, initialProposalId, resetDistribution, consensusResult]);

    const handleProposalChange = (proposalId: string, consensusResult: Address) => {
        setSelectedProposal({ id: proposalId, consensusResult });
    };

    const handleSuccess = () => {
        toast.success('Vote cast successfully');
        onClose();
        setIsLoading(false);
    };

    const handleError = (err: Error) => {
        if (isNcnProofNotFound(err)) {
            toast.info(NCN_PROOF_NOT_FOUND_MESSAGE);
            setIsLoading(false);
            return;
        }
        if (isWalletSigningCancellation(err)) {
            toast.info(WALLET_SIGNING_CANCELLED_MESSAGE);
            setIsLoading(false);
            return;
        }
        console.log('error mutating override vote:', err);
        captureException(err);
        toast.error(`Error voting for proposal ${initialProposalId}`);
        setError(err instanceof Error ? err.message : 'Failed to cast vote');
        setIsLoading(false);
    };

    const handleVote = (voteDistribution: VoteDistribution) => {
        if (!publicKey) {
            toast.error('Wallet not connected');
            setIsLoading(false);
            return;
        }
        if (!selectedProposal.id) {
            toast.error('No Proposal ID provided');
            setIsLoading(false);
            return;
        }
        if (!selectedProposal.consensusResult) {
            toast.error("Couldn't obtain consensus result");
            setIsLoading(false);
            return;
        }
        if (isLoadingChainVoteAccount) {
            toast.error('Loading wallet voting identity');
            setIsLoading(false);
            return;
        }
        if (requiresValidatorOverrideConfirmation && !hasConfirmedValidatorOverride) {
            toast.error('Confirm the stake override vote path before signing');
            setIsLoading(false);
            return;
        }

        if (walletRole === WalletRole.NONE || walletRole === WalletRole.VALIDATOR || walletRole === WalletRole.BOTH) {
            toast.error('You are not authorized to override vote');
            setIsLoading(false);
        } else if (walletRole === WalletRole.STAKER) {
            if (stakeAccounts === undefined) {
                toast.error('No stake accounts found');
                setIsLoading(false);
                return;
            }

            const stakeAccount = selectedStakeAccount;

            if (stakeAccount === undefined) {
                toast.error('Not able to determine stake account');
                setIsLoading(false);
                return;
            }

            // The validator vote account is derived server-side from the stake proof's snapshot
            // delegation inside castVoteOverride, not from the live on-chain delegation, so a
            // redelegated stake account can still override using its snapshot-time validator.
            castVoteOverride(
                {
                    publicKey,
                    proposalId: selectedProposal.id,
                    forVotesBp: voteDistribution.for * 100,
                    againstVotesBp: voteDistribution.against * 100,
                    abstainVotesBp: voteDistribution.abstain * 100,
                    stakeAccount,
                    consensusResult: selectedProposal.consensusResult,
                },
                {
                    onSuccess: handleSuccess,
                    onError: handleError,
                },
            );
        }
    };

    const handleSubmit = async (e: FormEvent) => {
        e.preventDefault();
        if (!selectedProposal.id || !isValidDistribution || !isValidStakeAccount || isLoading) return;

        setIsLoading(true);
        setError(undefined);

        console.log('Overriding vote:', {
            proposalId: selectedProposal.id,
            stakeAccount: selectedStakeAccount,
            consensusResult,
            distribution,
        });
        handleVote(distribution);
    };

    const handleClose = () => {
        setSelectedProposal({ id: undefined, consensusResult: undefined });
        setSelectedStakeAccount('');
        setHasConfirmedValidatorOverride(false);
        resetDistribution();
        setError(undefined);
        onClose();
    };

    return (
        <Dialog open={isOpen} onOpenChange={open => !open && handleClose()}>
            <DialogContent className="app-modal-content" showCloseButton={false}>
                <div className="app-modal-scroll-region">
                    <div className="app-modal-body">
                        {/* Mobile handle bar */}
                        <div className="app-modal-handle" />

                        <DialogHeader>
                            <DialogTitle className="text-foreground">Cast Vote</DialogTitle>
                            <DialogDescription className="sr-only">
                                Cast your vote on a proposal as a staker
                            </DialogDescription>
                        </DialogHeader>

                        <form id="cast-vote-staker-form" onSubmit={handleSubmit} className="space-y-6">
                            {/* Proposal ID Input */}
                            <VotingProposalsDropdown
                                value={selectedProposal.id}
                                onValueChange={handleProposalChange}
                                disabled={!!initialProposalId}
                            />

                            <div className="rounded-lg bg-white/5 p-4">
                                <p className="text-xs text-white/60">Vote path</p>
                                <p className="text-sm font-semibold text-foreground">Stake override</p>
                            </div>

                            {/* Stake Account Selection */}
                            <div className="space-y-3">
                                {/* Specify Stake Account Option */}
                                <label className="flex items-start gap-3 cursor-pointer">
                                    <div className="flex-1">
                                        <p className="text-sm text-white/80">Select stake account</p>
                                        <p className="text-xs text-white/60">
                                            Provide a specific stake account address
                                        </p>
                                    </div>
                                </label>
                                {/* Custom Stake Account Input */}
                                <StakeAccountsDropdown
                                    value={selectedStakeAccount}
                                    onValueChange={setSelectedStakeAccount}
                                    disabledAccounts={voteOverrideAccounts.map(voa => voa.stakeAccount)}
                                />
                            </div>

                            <VoteDistributionControls
                                distribution={distribution}
                                totalPercentage={totalPercentage}
                                isValidDistribution={isValidDistribution}
                                onOptionChange={handleOptionChange}
                                onQuickSelect={handleQuickSelect}
                                invalidTotalMessage="Total must equal 100%"
                                className="space-y-3"
                            />

                            {hasValidatorIdentity && (
                                <div className="rounded-lg border border-amber-400/30 bg-amber-500/10 p-4">
                                    <label htmlFor="validator-override-confirmation" className="flex items-start gap-3">
                                        <Checkbox
                                            id="validator-override-confirmation"
                                            className="mt-0.5"
                                            checked={hasConfirmedValidatorOverride}
                                            onCheckedChange={checked =>
                                                setHasConfirmedValidatorOverride(checked === true)
                                            }
                                        />
                                        <span className="block space-y-1">
                                            <span className="block text-sm font-semibold text-foreground">
                                                Submit stake override instead of validator vote
                                            </span>
                                            <span className="block text-xs leading-5 text-white/70">
                                                This wallet has an on-chain validator vote account. This transaction
                                                uses only the override weight for the selected stake account.
                                            </span>
                                        </span>
                                    </label>
                                </div>
                            )}

                            {/* Error Message */}
                            {error && <ErrorMessage error={error} />}
                        </form>
                    </div>
                </div>

                <DialogFooter className="app-modal-footer">
                    <AppButton variant="outline" text="Cancel" size="lg" onClick={handleClose} disabled={isLoading} />
                    <AppButton
                        form="cast-vote-staker-form"
                        size="lg"
                        disabled={
                            !selectedProposal.id ||
                            !isValidDistribution ||
                            !isValidStakeAccount ||
                            isLoadingChainVoteAccount ||
                            (requiresValidatorOverrideConfirmation && !hasConfirmedValidatorOverride) ||
                            isLoading
                        }
                        onClick={handleSubmit}
                        variant="gradient"
                        text={isLoading ? 'Casting...' : 'Cast Vote'}
                    />
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
