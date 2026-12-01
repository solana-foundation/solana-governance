use std::{str::FromStr, sync::Arc};

use anchor_client::{DynSigner, Program};
use anchor_lang::system_program;
use anyhow::{Result, anyhow};
use ncn_snapshot::ID as SNAPSHOT_PROGRAM_ID;
use solana_compute_budget_interface::ComputeBudgetInstruction;
use solana_epoch_info::EpochInfo;
use solana_instruction::Instruction;
use solana_pubkey::Pubkey;
use solana_signer::Signer;

use crate::{
    constants::{MAX_SUPPORTERS_LIMIT, support_compute_unit_limit},
    svmgov_program::accounts::Proposal,
    svmgov_program::client::{accounts, args},
    utils::{
        squads::{RoutedOutcome, SquadsCliOpts, effective_signer, route},
        utils::{
            create_spinner, derive_global_config_pda, derive_program_config_pda,
            derive_support_pda, derive_vote_delegation_pda, fetch_global_config,
            proposal_snapshot_slot, setup_all,
        },
    },
};

/// Builds the instructions to support a proposal, deriving the snapshot slot
/// and all required PDAs from `epoch_info` and the global config. The ballot
/// box account is bound to `epoch_info.epoch`; the program checks it only when
/// this support crosses the activation threshold, and the instruction must
/// then execute in that same epoch.
pub async fn build_support_proposal_instructions(
    program: &Program<Arc<DynSigner>>,
    signer: Pubkey,
    proposal: Pubkey,
    vote_account: Pubkey,
    epoch_info: &EpochInfo,
) -> Result<Vec<Instruction>> {
    let global_config = fetch_global_config(program).await?;

    let snapshot_slot = proposal_snapshot_slot(
        epoch_info.epoch,
        epoch_info.absolute_slot,
        global_config.discussion_epochs,
        global_config.snapshot_epoch_extension,
        global_config.snapshot_slot_offset,
    )?;

    let ballot_box_pda = {
        let seeds = &[b"BallotBox".as_ref(), &snapshot_slot.to_le_bytes()];
        let (pda, _) = Pubkey::find_program_address(seeds, &SNAPSHOT_PROGRAM_ID);
        pda
    };

    let support_pda = derive_support_pda(&proposal, &vote_account, &program.id());
    let program_config_pda = derive_program_config_pda(&SNAPSHOT_PROGRAM_ID);
    let global_config_pda = derive_global_config_pda(&program.id());

    let instructions = program
        .request()
        .args(args::SupportProposal {})
        .accounts(accounts::SupportProposal {
            signer,
            proposal,
            support: support_pda,
            spl_vote_account: vote_account,
            vote_delegation: derive_vote_delegation_pda(&vote_account, &program.id()),
            ballot_box: ballot_box_pda,
            program_config: program_config_pda,
            ballot_program: SNAPSHOT_PROGRAM_ID,
            global_config: global_config_pda,
            system_program: system_program::ID,
        })
        .instructions();

    Ok(instructions)
}

/// Explains that a vault transaction whose support was built in `epoch` must
/// execute within that epoch to be able to activate voting.
pub fn squads_epoch_notice(epoch: u64) -> String {
    format!(
        "Execute this vault transaction by the end of epoch {epoch}. Its ballot box account is \
         bound to that epoch, so if it is the support that crosses the activation threshold in a \
         later epoch the program rejects it with InvalidBallotBox; cancel it in Squads and re-run \
         this command."
    )
}

pub async fn support_proposal(
    proposal_id: String,
    identity_keypair: Option<String>,
    rpc_url: Option<String>,
    _network: String,
    vote_account_override: Option<String>,
    squads: Option<SquadsCliOpts>,
) -> Result<()> {
    let proposal_pubkey = Pubkey::from_str(&proposal_id)
        .map_err(|_| anyhow!("Invalid proposal ID: {}", proposal_id))?;

    let (payer, vote_account, program, _merkle_proof_program) = setup_all(
        identity_keypair,
        rpc_url,
        vote_account_override,
        squads.as_ref(),
    )
    .await?;

    // The handler re-tallies every existing supporter, so the compute budget is
    // sized from the current list length rather than a flat worst case. If the
    // read fails the instruction itself may still succeed, so fall back to the
    // program's supporter cap rather than aborting on a budgeting detail.
    let num_supporters = match program.account::<Proposal>(proposal_pubkey).await {
        Ok(proposal) => {
            // Refuse before building a transaction the program will reject.
            // `voting` is set the moment support crosses the threshold, while
            // start_epoch is still in the future, so the useful next action is
            // to vote once voting opens — not to keep trying to support.
            if proposal.finalized {
                return Err(anyhow!(
                    "Proposal {proposal_pubkey} is finalized; support is closed."
                ));
            }
            if proposal.voting {
                return Err(anyhow!(
                    "Proposal {proposal_pubkey} has already reached its support threshold, so \
                     support is closed. Voting runs from epoch {} to {} — use `svmgov cast-vote` \
                     once epoch {} begins.",
                    proposal.start_epoch,
                    proposal.end_epoch,
                    proposal.start_epoch,
                ));
            }
            proposal.num_supporters
        }
        Err(e) => {
            log::warn!(
                "Could not read the supporter count for {proposal_pubkey}: {e}. Requesting the \
                 compute budget for a full {MAX_SUPPORTERS_LIMIT}-supporter list."
            );
            MAX_SUPPORTERS_LIMIT
        }
    };
    let compute_unit_limit = support_compute_unit_limit(num_supporters);

    // A compute budget instruction only applies to the transaction it is a
    // top-level instruction of. Inside a vault transaction it would do nothing,
    // so under Squads the budget is left to whoever executes the proposal.
    let mut instructions = match squads {
        None => vec![ComputeBudgetInstruction::set_compute_unit_limit(
            compute_unit_limit,
        )],
        Some(_) => Vec::new(),
    };

    let spinner = create_spinner("Supporting proposal...");

    let signer = effective_signer(squads.as_ref(), payer.pubkey());
    let epoch_info = program.rpc().get_epoch_info().await?;
    instructions.append(
        &mut build_support_proposal_instructions(
            &program,
            signer,
            proposal_pubkey,
            vote_account,
            &epoch_info,
        )
        .await?,
    );

    let rpc = program.rpc();
    let squads_config = squads.as_ref().map(|opts| opts.to_config(payer.pubkey()));
    let outcome = route(
        &rpc,
        instructions,
        Vec::new(),
        &[payer.as_ref()],
        squads_config.as_ref(),
    )
    .await?;

    spinner.finish_and_clear();
    println!("{}", outcome.format_structured());
    if matches!(outcome, RoutedOutcome::Squads { .. }) {
        println!(
            "Executing this vault transaction needs about {compute_unit_limit} compute units; \
             raise the compute unit limit when executing it in Squads."
        );
        println!("{}", squads_epoch_notice(epoch_info.epoch));
    }

    Ok(())
}
