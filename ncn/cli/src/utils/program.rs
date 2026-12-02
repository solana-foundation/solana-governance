//! Client access to the ncn-snapshot program over RPC.

use anchor_lang::{AccountDeserialize, InstructionData, ToAccountMetas};
use anyhow::{anyhow, Result};
use solana_commitment_config::CommitmentConfig;
use solana_keypair::Keypair;
use solana_rpc_client::rpc_client::RpcClient;
use solana_sdk::{instruction::Instruction, pubkey::Pubkey};
use solana_signer::Signer;

/// An RPC connection to the ncn-snapshot program, together with the keypair
/// that pays for the transactions sent through it.
pub struct Program<'a> {
    rpc: RpcClient,
    payer: &'a Keypair,
}

impl<'a> Program<'a> {
    /// Connects to `rpc_url` at `confirmed` commitment on behalf of `payer`.
    pub fn new(rpc_url: String, payer: &'a Keypair) -> Self {
        Self {
            rpc: RpcClient::new_with_commitment(rpc_url, CommitmentConfig::confirmed()),
            payer,
        }
    }

    /// Address of the fee payer.
    pub fn payer(&self) -> Pubkey {
        self.payer.pubkey()
    }

    /// The underlying RPC client.
    pub fn rpc(&self) -> &RpcClient {
        &self.rpc
    }

    /// Fetches the account at `address` and deserializes it as `T`. Fails if
    /// the account does not exist or does not hold a `T`.
    pub fn account<T: AccountDeserialize>(&self, address: Pubkey) -> Result<T> {
        let account = self
            .rpc
            .get_account_with_commitment(&address, self.rpc.commitment())?
            .value
            .ok_or_else(|| anyhow!("Account not found"))?;
        Ok(T::try_deserialize(&mut account.data.as_slice())?)
    }
}

/// Builds the ncn-snapshot instruction that calls `args` on `accounts`.
pub fn ncn_instruction(accounts: impl ToAccountMetas, args: impl InstructionData) -> Instruction {
    Instruction {
        program_id: ncn_snapshot::id(),
        accounts: accounts.to_account_metas(None),
        data: args.data(),
    }
}
