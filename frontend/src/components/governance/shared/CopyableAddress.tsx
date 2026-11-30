'use client';

import { useCopyToClipboard } from '@/hooks';
import { formatAddress } from '@/lib/governance/formatters';
import { cn } from '@/lib/utils';

interface CopyableAddressProps {
    address: string;
    shortenedLength?: number;
    copyLabel?: string;
    className?: string;
}

export function CopyableAddress({ address, shortenedLength = 4, copyLabel = 'Copy', className }: CopyableAddressProps) {
    const { copied, copyToClipboard } = useCopyToClipboard();

    const shortened = formatAddress(address, shortenedLength);

    return (
        <div className={cn('space-y-1', className)}>
            <p className="font-mono text-white/90 text-xs lg:text-sm">{shortened}</p>
            <button
                type="button"
                onClick={() => copyToClipboard(address)}
                className="text-xs text-blue-400 hover:text-blue-300 transition-colors inline-flex items-center gap-1 hover:cursor-pointer"
            >
                {copied ? 'Copied!' : copyLabel}
            </button>
        </div>
    );
}
