# ncn-route

`ncn-route` is a small Rust utility that monitors NCN verifier metadata off-chain and cross-checks it against the Solana NCN program on-chain. It runs an in-process cron job that regularly fetches `/meta?network=mainnet|testnet` from configured verifiers and produces JSON whitelist snapshots for use by frontends or other services.

### Binaries

- **`ncn-meta-cron`**: Periodically fetches verifier metadata and compares it to on-chain `BallotBox` state, writing logs and whitelist JSON snapshots.
- **`ncn-router`**: HTTP router binary (see `src/router.rs`) that can serve or forward NCN-related data.
- **`ncn-network-loadtest`**: Paced router and verifier probes with latency, consistency, and failure reports (see the [load test guide](loadtest/README.md)).

### Configuration

- **`config.toml`**: List of verifier names and `verification_domain` URLs.
  Each `verification_domain` should be the verifier base URL; the cron worker appends
  `/meta?network=mainnet|testnet` when polling.
  The public production router is `https://ncn-governance.solana.com`.

### Default verifier list

| Name            | Verification domain                      |
| --------------- | ---------------------------------------- |
| Ha1iad3         | `https://ncn.ha1iad3.com/`               |
| lantern         | `https://gov.lantern.one/`               |
| Titan Analytics | `https://verifier.titananalytics.io`     |
| Adra finance    | `https://solgov.com`                     |
| Blocksize       | `https://verifier.nops.blocksize.dev/`   |
| Digital Energy  | `https://ncn-verifier.digital-energy.io` |
| stakeware.xyz   | `https://ncn.stakeware.xyz:3000/`        |
| Prompt Logic    | `https://verifier.promptlogic.systems`   |
| Chainflow       | `https://ncn-verifier.chainflow.io`      |
| Brewlabs        | `https://ncn.brewlabs.so`                |

- **Env vars**:
    - `NCN_CONFIG` (optional): Path to config file (default: `config.toml`)
    - `NCN_LOG` (optional): Path to log file (default: `ncn_verifier_meta.log`)
    - `SOLANA_RPC_URL` (optional): Solana RPC endpoint (defaults to mainnet/testnet public RPCs)
    - `NCN_PROGRAM_ID` (required): NCN program ID on Solana
    - `NCN_WHITELIST_MAINNET_PATH` / `NCN_WHITELIST_TESTNET_PATH` (optional): Output paths for whitelist JSON (defaults to `ncn_whitelist.mainnet.json` / `ncn_whitelist.testnet.json`)
    - `NCN_MAX_VERIFIER_SLOT_LAG` (optional): How many slots a verifier's snapshot may trail the freshest whitelisted verifier before it is marked `stale` and dropped from routing (default: `432000`, one epoch / ~2 days). A verifier that stopped uploading still matches the on-chain ballot for its own old slot, so it stays `ok` without this bound and 404s every current proof request.

### Usage

Run the cron worker (this runs forever and schedules the job every 2 hours):

```bash
cargo run --bin ncn-meta-cron -- --network mainnet
# or
cargo run --bin ncn-meta-cron -- --network testnet
# or (both networks)
cargo run --bin ncn-meta-cron

cargo run -r --bin ncn-router # runs HTTP router for NCN data
```

### Production deployment

See [`infra/ncn-router/README.md`](../infra/ncn-router/README.md) for GCP bootstrap, IAM,
Doppler, Cloudflare, deployment, rollback, and verification procedures.

### Network load testing

Run `just ncn-network-loadtest` from the repository root to exercise the router
and every configured verifier. The [load test guide](loadtest/README.md) covers
request corpora, failure and latency reports, and daily/manual GitHub Actions runs.
