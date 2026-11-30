'use client';

import { captureException } from '@sentry/nextjs';
import { useConnector } from '@solana/connector/react';
import * as React from 'react';
import { toast } from 'sonner';

import { AppButton } from '@/components/ui/AppButton';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogFooter,
} from '@/components/ui/dialog';
import { useGovernanceConfigContext } from '@/contexts/GovernanceConfigContext';
import { useCreateProposal } from '@/hooks';
import { validateProposalUrl } from '@/lib/github';
import { ProposalDocumentValidationError } from '@/lib/github';
import { cn } from '@/lib/utils';
import { isWalletSigningCancellation, WALLET_SIGNING_CANCELLED_MESSAGE } from '@/lib/walletSigning';

import ErrorMessage from './shared/ErrorMessage';

interface CreateProposalModalProps {
    isOpen: boolean;
    onClose: () => void;
}

interface CreateProposalData {
    title: string;
    description: string;
}

export function CreateProposalModal({ isOpen, onClose }: CreateProposalModalProps) {
    const [formData, setFormData] = React.useState<CreateProposalData>({
        title: '',
        description: '',
    });
    const [isLoading, setIsLoading] = React.useState(false);
    const [error, setError] = React.useState<string | undefined>();
    /** Keeps the field from turning red while the user is still typing the URL. */
    const [descriptionTouched, setDescriptionTouched] = React.useState(false);
    const [allowUnverified, setAllowUnverified] = React.useState(false);
    const [canSkipVerification, setCanSkipVerification] = React.useState(false);

    const { account } = useConnector();
    const publicKey = account ?? undefined;
    const { mutate: createProposal } = useCreateProposal();
    const { data: config } = useGovernanceConfigContext();

    const descriptionValidation = React.useMemo(
        () => validateProposalUrl(formData.description, config?.maxDescriptionLength),
        [formData.description, config?.maxDescriptionLength],
    );
    const showDescriptionIssues = descriptionTouched && formData.description.length > 0;

    React.useEffect(() => {
        if (!isOpen) {
            setFormData({
                title: '',
                description: '',
            });
            setError(undefined);
            setDescriptionTouched(false);
            setAllowUnverified(false);
            setCanSkipVerification(false);
        }
    }, [isOpen]);

    const handleSuccess = () => {
        toast.success('Proposal created successfully');
        onClose();
        setIsLoading(false);
    };

    const handleError = (err: Error) => {
        if (err instanceof ProposalDocumentValidationError) {
            setError(`${err.message} You may explicitly continue without document verification.`);
            setCanSkipVerification(true);
            setIsLoading(false);
            return;
        }
        if (isWalletSigningCancellation(err)) {
            toast.info(WALLET_SIGNING_CANCELLED_MESSAGE);
            setIsLoading(false);
            return;
        }
        console.log('error creating proposal:', err);
        captureException(err);
        setError(err instanceof Error ? err.message : 'Failed to create proposal');
        setIsLoading(false);
    };

    const handleSubmit = async (e: React.FormEvent) => {
        e.preventDefault();
        setDescriptionTouched(true);
        if (!formData.title || !descriptionValidation.ok) {
            return;
        }

        setIsLoading(true);
        setError(undefined);
        setCanSkipVerification(false);

        createProposal(
            {
                title: formData.title,
                description: formData.description,
                publicKey,
                skipDocumentCheck: allowUnverified,
            },
            {
                onSuccess: handleSuccess,
                onError: handleError,
            },
        );
    };

    const handleClose = () => {
        setFormData({
            title: '',
            description: '',
        });
        setError(undefined);
        setDescriptionTouched(false);
        setAllowUnverified(false);
        setCanSkipVerification(false);
        onClose();
    };

    const isFormValid = Boolean(formData.title) && descriptionValidation.ok;

    return (
        <Dialog open={isOpen} onOpenChange={open => !open && handleClose()}>
            <DialogContent className="app-modal-content" showCloseButton={false}>
                <div className="app-modal-scroll-region">
                    <div className="app-modal-body">
                        {/* Mobile handle bar */}
                        <div className="app-modal-handle" />

                        <DialogHeader>
                            <DialogTitle className="text-foreground">Create Proposal</DialogTitle>
                            <DialogDescription className="sr-only">
                                Create a new proposal by providing the required information
                            </DialogDescription>
                        </DialogHeader>

                        <form id="create-proposal-form" onSubmit={handleSubmit} className="space-y-6">
                            {/* Title Input */}
                            <div className="space-y-2">
                                <label htmlFor="proposal-title" className="text-sm font-medium text-white/80">
                                    Title
                                </label>
                                <input
                                    id="proposal-title"
                                    type="text"
                                    value={formData.title}
                                    onChange={e => setFormData({ ...formData, title: e.target.value })}
                                    placeholder="Enter proposal title"
                                    className={cn(
                                        'input',
                                        'w-full rounded-md border border-white/10 bg-white/5 px-3 py-1.5',
                                        'placeholder:text-sm placeholder:text-white/40 mt-1',
                                    )}
                                />
                            </div>

                            {/* Description/GitHub Link Input */}
                            <div className="space-y-2">
                                <label htmlFor="proposal-description" className="text-sm font-medium text-white/80">
                                    Description (GitHub Link)
                                </label>
                                <input
                                    id="proposal-description"
                                    type="url"
                                    value={formData.description}
                                    onChange={e => {
                                        setFormData({ ...formData, description: e.target.value });
                                        setAllowUnverified(false);
                                        setCanSkipVerification(false);
                                    }}
                                    onBlur={() => setDescriptionTouched(true)}
                                    aria-invalid={showDescriptionIssues && !descriptionValidation.ok}
                                    aria-describedby="proposal-description-issues"
                                    placeholder="https://github.com/org/repo/blob/<sha>/proposals/sgp-0001-title.md"
                                    className={cn(
                                        'input',
                                        'w-full rounded-md border bg-white/5 px-3 py-1.5',
                                        'placeholder:text-sm placeholder:text-white/40 mt-1',
                                        showDescriptionIssues && !descriptionValidation.ok
                                            ? 'border-red-500/60'
                                            : 'border-white/10',
                                    )}
                                />

                                <div id="proposal-description-issues" className="space-y-1">
                                    {showDescriptionIssues &&
                                        descriptionValidation.errors.map(issue => (
                                            <p key={issue.code} className="whitespace-pre-line text-xs text-red-400">
                                                {issue.message}
                                            </p>
                                        ))}
                                    {showDescriptionIssues &&
                                        descriptionValidation.ok &&
                                        descriptionValidation.warnings.map(issue => (
                                            <p key={issue.code} className="text-xs text-white/50">
                                                {issue.message}
                                            </p>
                                        ))}
                                </div>
                                {canSkipVerification && (
                                    <label className="flex items-center gap-2 text-xs text-white/60">
                                        <input
                                            type="checkbox"
                                            checked={allowUnverified}
                                            onChange={event => setAllowUnverified(event.target.checked)}
                                        />
                                        Create without document verification
                                    </label>
                                )}
                            </div>

                            {/* Error Message */}
                            {error && <ErrorMessage error={error} />}
                        </form>
                    </div>
                </div>

                <DialogFooter className="app-modal-footer">
                    <AppButton variant="outline" text="Cancel" size="lg" onClick={handleClose} disabled={isLoading} />
                    <AppButton
                        form="create-proposal-form"
                        size="lg"
                        disabled={!isFormValid || isLoading}
                        onClick={handleSubmit}
                        variant="gradient"
                        text={isLoading ? 'Creating...' : 'Create Proposal'}
                    />
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
