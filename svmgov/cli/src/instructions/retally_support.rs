use std::str::FromStr;

use anchor_lang::system_program;
use anyhow::{Result, anyhow};
use ncn_snapshot::ID as SNAPSHOT_PROGRAM_ID;
use solana_pubkey::Pubkey;
use solana_signer::Signer;

use crate::{
    constants::{MAX_SUPPORTERS_LIMIT, support_compute_unit_limit},
    svmgov_program::accounts::Proposal,
    svmgov_program::client::{accounts, args},
    utils::{
        transaction::send_instructions,
        utils::{
            create_spinner, derive_global_config_pda, derive_program_config_pda,
            fetch_global_config, proposal_snapshot_slot, setup_signer_and_program,
        },
    },
};

pub async fn retally_support(
    proposal_id: String,
    identity_keypair: Option<String>,
    rpc_url: Option<String>,
    _network: String,
) -> Result<()> {
    let proposal_pubkey = Pubkey::from_str(&proposal_id)
        .map_err(|_| anyhow!("Invalid proposal ID: {}", proposal_id))?;

    let (payer, program, _client) = setup_signer_and_program(identity_keypair, rpc_url)?;

    let global_config = fetch_global_config(&program).await?;

    // The handler re-tallies every existing supporter, so the compute budget is
    // sized from the current list length rather than a flat worst case. If the
    // read fails the instruction itself may still succeed, so fall back to the
    // program's supporter cap rather than aborting on a budgeting detail.
    let num_supporters = match program.account::<Proposal>(proposal_pubkey).await {
        Ok(proposal) => proposal.num_supporters,
        Err(e) => {
            log::warn!(
                "Could not read the supporter count for {proposal_pubkey}: {e}. Requesting the \
                 compute budget for a full {MAX_SUPPORTERS_LIMIT}-supporter list."
            );
            MAX_SUPPORTERS_LIMIT
        }
    };
    let compute_unit_limit = support_compute_unit_limit(num_supporters);

    let spinner = create_spinner("Re-tallying proposal support...");

    // Same prospective snapshot slot as support_proposal: if this retally
    // crosses the threshold, the program binds the ballot box derived from it.
    let clock = program.rpc().get_epoch_info().await?;
    let snapshot_slot = proposal_snapshot_slot(
        clock.epoch,
        clock.absolute_slot,
        global_config.discussion_epochs,
        global_config.snapshot_epoch_extension,
        global_config.snapshot_slot_offset,
    )?;

    let ballot_box_pda = {
        let seeds = &[b"BallotBox".as_ref(), &snapshot_slot.to_le_bytes()];
        let (pda, _) = Pubkey::find_program_address(seeds, &SNAPSHOT_PROGRAM_ID);
        pda
    };

    let program_config_pda = derive_program_config_pda(&SNAPSHOT_PROGRAM_ID);
    let global_config_pda = derive_global_config_pda(&program.id());

    let retally_support_ixs = program
        .request()
        .args(args::RetallySupport {})
        .accounts(accounts::RetallySupport {
            signer: payer.pubkey(),
            proposal: proposal_pubkey,
            ballot_box: ballot_box_pda,
            ballot_program: SNAPSHOT_PROGRAM_ID,
            program_config: program_config_pda,
            global_config: global_config_pda,
            system_program: system_program::ID,
        })
        .instructions();

    let sig = send_instructions(
        &program.rpc(),
        &retally_support_ixs,
        &[payer.as_ref()],
        Some(compute_unit_limit),
    )
    .await?;

    spinner.finish_with_message(format!(
        "Proposal support re-tallied. https://explorer.solana.com/tx/{}",
        sig
    ));

    Ok(())
}
