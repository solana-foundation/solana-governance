'use client';

import { ReactNode } from 'react';

import { ConnectorProvider } from '@/components/ConnectorProvider';
import { WalletProvider } from '@/contexts/WalletContext';

export default function AppWalletProvider({ children }: { children: ReactNode }) {
    return (
        <ConnectorProvider>
            <WalletProvider>{children}</WalletProvider>
        </ConnectorProvider>
    );
}
