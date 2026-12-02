use anchor_lang::system_program;
use anyhow::Result;
use ncn_snapshot::{accounts, instruction, Ballot, MetaMerkleLeaf, ProgramConfig, StakeMerkleLeaf};
use solana_compute_budget_interface::ComputeBudgetInstruction;
use solana_keypair::Keypair;
use solana_sdk::{instruction::Instruction, pubkey::Pubkey, signature::Signature};
use solana_signer::Signer;
use solana_transaction::Transaction;

use crate::utils::{
    program::{ncn_instruction, Program},
    squads::{effective_signer, route_via_squads, RoutedOutcome, SquadsRoutingConfig},
};

pub struct TxSender<'a> {
    pub program: &'a Program<'a>,
    pub micro_lamports: Option<u64>,
    pub payer: &'a Keypair,
    pub authority: &'a Keypair,
    /// When set, transaction-creating commands are routed through this Squads multisig
    /// vault instead of being signed and sent locally.
    pub squads: Option<SquadsRoutingConfig>,
}

impl<'a> TxSender<'a> {
    pub fn send(&self, ixs: Vec<Instruction>) -> Result<Signature> {
        sign_and_send(
            ixs,
            self.micro_lamports,
            &[self.payer, self.authority],
            self.program,
        )
    }

    pub fn send_with_signers(
        &self,
        ixs: Vec<Instruction>,
        signers: &[&Keypair],
    ) -> Result<Signature> {
        sign_and_send(ixs, self.micro_lamports, signers, self.program)
    }

    /// Routes `ixs` either directly (local sign + send, preserving the historical
    /// behavior) or through the configured Squads multisig vault.
    ///
    /// The caller is responsible for refusing `--squads` for commands whose on-chain
    /// signer-identity check cannot be satisfied by a vault PDA; that gate lives in
    /// `main.rs` (`squads_refusal_for`) and runs before any handler is invoked.
    pub fn route(
        &self,
        ixs: Vec<Instruction>,
        direct_signers: &[&Keypair],
    ) -> Result<RoutedOutcome> {
        match self.squads.as_ref() {
            None => {
                let signature =
                    sign_and_send(ixs, self.micro_lamports, direct_signers, self.program)?;
                Ok(RoutedOutcome::Direct {
                    signature,
                    slot: None,
                })
            }
            Some(config) => route_via_squads(self.program, ixs, self.payer, config),
        }
    }
}

/// Signs `ixs` with `signers`, prepends a priority fee when `micro_lamports` is
/// set, and sends the transaction with the program payer as fee payer.
fn sign_and_send(
    mut ixs: Vec<Instruction>,
    micro_lamports: Option<u64>,
    signers: &[&Keypair],
    program: &Program,
) -> Result<Signature> {
    let payer = program.payer();
    let blockhash = program.rpc().get_latest_blockhash()?;

    if let Some(lamports) = micro_lamports {
        ixs.insert(
            0,
            ComputeBudgetInstruction::set_compute_unit_price(lamports),
        );
    }

    let tx = Transaction::new_signed_with_payer(&ixs, Some(&payer), signers, blockhash);
    Ok(program.rpc().send_and_confirm_transaction(&tx)?)
}

pub fn send_init_program_config(
    tx_sender: &TxSender,
    svmgov_program_pubkey: Pubkey,
) -> Result<RoutedOutcome> {
    // InitProgramConfig has two signer slots: `payer` (funds the ProgramConfig PDA rent)
    // and `authority` (becomes program_config.authority). When routed through Squads, the
    // wrapped instruction is signed solely by the vault PDA at execution time, so BOTH
    // slots must resolve to the vault PDA — otherwise the proposal would also require the
    // local payer's signature, which Squads cannot supply, leaving it unexecutable. In
    // direct mode they stay the local payer/authority keypairs.
    let payer = effective_signer(tx_sender.squads.as_ref(), tx_sender.program.payer());
    let authority = effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let ixs = vec![ncn_instruction(
        accounts::InitProgramConfig {
            payer,
            authority,
            program_config: ProgramConfig::pda().0,
            system_program: system_program::ID,
        },
        instruction::InitProgramConfig {
            svmgov_program_pubkey,
        },
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}

pub fn send_update_operator_whitelist(
    tx_sender: &TxSender,
    operators_to_add: Option<Vec<Pubkey>>,
    operators_to_remove: Option<Vec<Pubkey>>,
) -> Result<RoutedOutcome> {
    let authority = effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let ixs = vec![ncn_instruction(
        accounts::UpdateOperatorWhitelist {
            authority,
            program_config: ProgramConfig::pda().0,
        },
        instruction::UpdateOperatorWhitelist {
            operators_to_add,
            operators_to_remove,
        },
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}

pub fn send_update_program_config(
    tx_sender: &TxSender,
    proposed_authority: Option<Pubkey>,
    min_consensus_threshold_bps: Option<u16>,
    tie_breaker_admin: Option<Pubkey>,
    svmgov_program_pubkey: Option<Pubkey>,
) -> Result<RoutedOutcome> {
    let authority = effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let accounts = accounts::UpdateProgramConfig {
        authority,
        program_config: ProgramConfig::pda().0,
    };

    let ixs = vec![ncn_instruction(
        accounts,
        instruction::UpdateProgramConfig {
            proposed_authority,
            min_consensus_threshold_bps,
            tie_breaker_admin,
            svmgov_program_pubkey,
        },
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}

pub fn send_cast_vote(
    tx_sender: &TxSender,
    ballot_box: Pubkey,
    ballot: Ballot,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::CastVote {
            operator: tx_sender.authority.pubkey(),
            ballot_box,
        },
        instruction::CastVote { ballot },
    )];

    tx_sender.send(ixs)
}

pub fn send_cast_and_remove_votes(
    tx_sender: &TxSender,
    ballot_box: Pubkey,
    ballots: Vec<Ballot>,
) -> Result<Signature> {
    let mut ixs = Vec::new();
    for ballot in ballots {
        let cast_ix = vec![ncn_instruction(
            accounts::CastVote {
                operator: tx_sender.authority.pubkey(),
                ballot_box,
            },
            instruction::CastVote {
                ballot: ballot.clone(),
            },
        )];
        ixs.extend(cast_ix);
        let remove_ix = vec![ncn_instruction(
            accounts::RemoveVote {
                operator: tx_sender.authority.pubkey(),
                ballot_box,
            },
            instruction::RemoveVote {},
        )];
        ixs.extend(remove_ix);
    }
    tx_sender.send(ixs)
}

// Used for testing only. Sends init ballot box using a placeholder signer.
pub fn send_init_ballot_box(
    tx_sender: &TxSender,
    ballot_box: Pubkey,
    snapshot_slot: u64,
    vote_expiry_slot: u64,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::InitBallotBox {
            payer: tx_sender.payer.pubkey(),
            proposal: tx_sender.authority.pubkey(),
            ballot_box,
            program_config: ProgramConfig::pda().0,
            system_program: system_program::ID,
        },
        instruction::InitBallotBox {
            snapshot_slot,
            proposal_seed: 0,
            spl_vote_account: Pubkey::default(),
            vote_expiry_slot,
        },
    )];

    tx_sender.send(ixs)
}

pub fn send_remove_vote(tx_sender: &TxSender, ballot_box: Pubkey) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::RemoveVote {
            operator: tx_sender.authority.pubkey(),
            ballot_box,
        },
        instruction::RemoveVote {},
    )];

    tx_sender.send(ixs)
}

pub fn send_finalize_ballot(
    tx_sender: &TxSender,
    ballot_box: Pubkey,
    consensus_result: Pubkey,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::FinalizeBallot {
            payer: tx_sender.payer.pubkey(),
            ballot_box,
            consensus_result,
            system_program: system_program::ID,
        },
        instruction::FinalizeBallot {},
    )];

    tx_sender.send_with_signers(ixs, &[tx_sender.payer])
}

pub fn send_set_tie_breaker(
    tx_sender: &TxSender,
    ballot_box: Pubkey,
    ballot: Ballot,
) -> Result<RoutedOutcome> {
    let tie_breaker_admin =
        effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let ixs = vec![ncn_instruction(
        accounts::SetTieBreaker {
            tie_breaker_admin,
            ballot_box,
            program_config: ProgramConfig::pda().0,
        },
        instruction::SetTieBreaker { ballot },
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}

pub fn send_reset_ballot_box(tx_sender: &TxSender, ballot_box: Pubkey) -> Result<RoutedOutcome> {
    let tie_breaker_admin =
        effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let ixs = vec![ncn_instruction(
        accounts::ResetBallotBox {
            tie_breaker_admin,
            ballot_box,
            program_config: ProgramConfig::pda().0,
        },
        instruction::ResetBallotBox {},
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}

pub fn send_init_meta_merkle_proof(
    tx_sender: &TxSender,
    meta_merkle_proof_pda: Pubkey,
    consensus_result: Pubkey,
    meta_merkle_leaf: MetaMerkleLeaf,
    meta_merkle_proof: Vec<[u8; 32]>,
    close_timestamp: i64,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::InitMetaMerkleProof {
            payer: tx_sender.payer.pubkey(),
            merkle_proof: meta_merkle_proof_pda,
            consensus_result,
            system_program: system_program::ID,
        },
        instruction::InitMetaMerkleProof {
            meta_merkle_leaf,
            meta_merkle_proof,
            close_timestamp,
        },
    )];

    tx_sender.send(ixs)
}

pub fn send_verify_merkle_proof(
    tx_sender: &TxSender,
    consensus_result: Pubkey,
    meta_merkle_proof: Pubkey,
    stake_merkle_proof: Option<Vec<[u8; 32]>>,
    stake_merkle_leaf: Option<StakeMerkleLeaf>,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::VerifyMerkleProof {
            consensus_result,
            meta_merkle_proof,
        },
        instruction::VerifyMerkleProof {
            stake_merkle_proof,
            stake_merkle_leaf,
        },
    )];

    tx_sender.send(ixs)
}

pub fn send_close_meta_merkle_proof(
    tx_sender: &TxSender,
    meta_merkle_proof: Pubkey,
) -> Result<Signature> {
    let ixs = vec![ncn_instruction(
        accounts::CloseMetaMerkleProof {
            payer: tx_sender.payer.pubkey(),
            meta_merkle_proof,
            system_program: system_program::ID,
        },
        instruction::CloseMetaMerkleProof {},
    )];

    tx_sender.send(ixs)
}

pub fn send_finalize_proposed_authority(tx_sender: &TxSender) -> Result<RoutedOutcome> {
    let authority = effective_signer(tx_sender.squads.as_ref(), tx_sender.authority.pubkey());
    let ixs = vec![ncn_instruction(
        accounts::FinalizeProposedAuthority {
            authority,
            program_config: ProgramConfig::pda().0,
        },
        instruction::FinalizeProposedAuthority {},
    )];

    tx_sender.route(ixs, &[tx_sender.payer, tx_sender.authority])
}
