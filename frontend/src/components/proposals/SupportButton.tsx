import { useConnector } from '@solana/connector/react';
import { toast } from 'sonner';

import { useModal } from '@/contexts/ModalContext';
import { useWalletRole } from '@/hooks';
import { useHasUserSupported } from '@/hooks/useHasUserSupported';
import { ProposalStatus, WalletRole } from '@/types';

import { AppButton } from '../ui/AppButton';
import { Tooltip, TooltipContent, TooltipTrigger } from '../ui/tooltip';

interface Props {
    proposalId?: string;
    proposalStatus?: ProposalStatus;
    disabled?: boolean;
}

export const SupportButton = ({ proposalId, proposalStatus, disabled: disabledProps }: Props) => {
    const { openModal } = useModal();
    const { account, isConnected: connected } = useConnector();
    const publicKey = account ?? undefined;
    const { walletRole } = useWalletRole(publicKey);

    const { data: hasUserSupported, isLoading: isLoadingHasUserSupported } = useHasUserSupported(proposalId);

    const isValidator = [WalletRole.VALIDATOR, WalletRole.BOTH].includes(walletRole);

    const disabled = disabledProps || isLoadingHasUserSupported || hasUserSupported || !connected || !isValidator;

    const isSupporting = proposalStatus === 'supporting';

    let tooltipText =
        !isValidator && connected
            ? 'You are not authorized to support this proposal, only validators can support proposals'
            : 'Wallet not connected, please connect your wallet to be able to perform these actions';

    if (hasUserSupported) {
        tooltipText = 'You have already supported this proposal';
    }

    const showTooltip = !(connected && publicKey && isValidator) || hasUserSupported;

    if (!isSupporting) {
        return null;
    }

    if (!proposalId) {
        return (
            <AppButton
                variant="gradient"
                text="Support"
                className="w-full justify-center text-sm font-semibold text-foreground"
                disabled={disabled}
                onClick={() => {
                    openModal('support-proposal');
                }}
            />
        );
    }

    const handleDisabledClick = () => {
        if (disabled) {
            toast.error(tooltipText);
        }
    };

    if (showTooltip) {
        return (
            <Tooltip>
                <TooltipTrigger asChild>
                    <span onClick={handleDisabledClick}>
                        <AppButton
                            variant="gradient"
                            text="Support"
                            className="w-full justify-center text-sm font-semibold text-foreground"
                            disabled={disabled}
                            onClick={() => {
                                openModal('support-proposal', { proposalId });
                            }}
                        />
                    </span>
                </TooltipTrigger>
                <TooltipContent side="bottom">
                    <p className="text-sm text-red-500/80">{tooltipText}</p>
                </TooltipContent>
            </Tooltip>
        );
    }

    return (
        <>
            <AppButton
                variant="gradient"
                text="Support"
                className="w-full justify-center text-sm font-semibold text-foreground"
                disabled={disabled}
                onClick={() => {
                    openModal('support-proposal', { proposalId });
                }}
            />
        </>
    );
};
