import { useState, useEffect } from "react";

import { determineWalletRole, getDefaultView } from "@/lib/governance/role-detection";
import { WalletRole, type ViewType } from "@/types";

import { useChainVoteAccount } from "./useChainVoteAccount";
import { useOverrideStakeAccounts } from "./useOverrideStakeAccounts";
import { useVoterWalletSummary } from "./useVoterWalletSummary";

interface UseWalletRoleReturn {
  walletRole: WalletRole;
  selectedView: ViewType | undefined;
  setSelectedView: (view: ViewType | undefined) => void;
  isLoading: boolean;
}

export function useWalletRole(userPubKey: string | undefined): UseWalletRoleReturn {
  const [walletRole, setWalletRole] = useState<WalletRole>(WalletRole.STAKER);
  const [selectedView, setSelectedView] = useState<ViewType | undefined>("staker");

  const { data, isLoading: isLoadingWalletSummary } = useVoterWalletSummary(userPubKey);

  const { data: chainVoteAccount, isLoading: isLoadingChainVoteAccount } = useChainVoteAccount(userPubKey);

  // A validator needs the staker view to override for stakers who delegated to it.
  const { hasDelegatedStake, isLoading: isLoadingDelegatedStake } = useOverrideStakeAccounts(userPubKey);

  const isLoading = isLoadingWalletSummary || isLoadingChainVoteAccount || isLoadingDelegatedStake;

  useEffect(() => {
    if (isLoading || data === undefined) return;

    const stake = hasDelegatedStake ? [...(data.stake_accounts ?? []), "delegated"] : data.stake_accounts;
    const role = determineWalletRole(stake, data.vote_accounts, chainVoteAccount);

    setWalletRole(role);
    setSelectedView(getDefaultView(role));
  }, [isLoading, data, chainVoteAccount, hasDelegatedStake]);

  return { walletRole, selectedView, setSelectedView, isLoading };
}
