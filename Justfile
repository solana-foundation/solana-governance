set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Each Rust workspace or standalone crate must be formatted separately.
cargo_manifests := "Cargo.toml ncn/Cargo.toml svmgov/cli/Cargo.toml ncn-router/Cargo.toml squads-client/Cargo.toml"

# Format every TypeScript, JavaScript, JSON, Markdown, YAML, TOML, and Rust file in place.
fmt:
    pnpm exec oxfmt
    for manifest in {{cargo_manifests}}; do cargo fmt --manifest-path "$manifest" --all; done

# Fail if any file differs from `just fmt` output, without modifying files.
fmt-check:
    pnpm exec oxfmt --check
    for manifest in {{cargo_manifests}}; do cargo fmt --manifest-path "$manifest" --all -- --check; done

# Run the frontend static analysis checks.
lint:
    pnpm --dir frontend run lint

codegen_paths := "svmgov/cli/idls svmgov/idl svmgov/generated ncn/idl ncn/generated"

# Regenerate the Anchor IDLs, Codama IDLs, and TypeScript clients from the program sources.
codegen:
    mkdir -p svmgov/program/target/idl ncn/target/idl
    cd svmgov/program && anchor idl build -p svmgov_program -o "{{justfile_directory()}}/svmgov/program/target/idl/svmgov_program.json"
    cd ncn && anchor idl build -p ncn_snapshot -o "{{justfile_directory()}}/ncn/target/idl/ncn_snapshot.json"
    cp svmgov/program/target/idl/svmgov_program.json svmgov/cli/idls/svmgov_program.json
    cp ncn/target/idl/ncn_snapshot.json ncn/idl/ncn_snapshot.json
    pnpm generate:codama-idl
    pnpm generate:clients

# Fail if `just codegen` changes, adds, or removes any committed IDL or client file.
codegen-check: codegen
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -n "$(git status --porcelain -- {{codegen_paths}})" ]; then
        git status --short -- {{codegen_paths}}
        git --no-pager diff -- {{codegen_paths}}
        echo "Generated IDLs or clients are out of date. Run 'just codegen' and commit the result." >&2
        exit 1
    fi

ncn_router_infra := "infra/ncn-router"
ncn_router_bootstrap := ncn_router_infra + "/bootstrap"
ncn_router_state_bucket := env_var_or_default("NCN_ROUTER_TF_STATE_BUCKET", "ncn-router-terraform-state")
ncn_router_plan := env_var_or_default("NCN_ROUTER_TF_PLAN", "/tmp/ncn-router.tfplan")
ncn_router_doppler_project := "solana-governance"
ncn_router_doppler_config := "prd_infra"

# Run paced requests through the router and against every configured verifier.
[positional-arguments]
ncn-network-loadtest *args:
    cargo run --locked --manifest-path ncn-router/Cargo.toml --bin ncn-network-loadtest -- "$@"

# Exercise reporting and network failures using local HTTP fixtures.
ncn-network-loadtest-test:
    cargo test --locked --manifest-path ncn-router/Cargo.toml --bin ncn-network-loadtest

# Check formatting and lint the load test binary.
ncn-network-loadtest-check:
    rustfmt --edition 2021 --check ncn-router/src/bin/network_loadtest.rs
    cargo clippy --locked --manifest-path ncn-router/Cargo.toml --bin ncn-network-loadtest -- -D warnings

# Create the remote-state bucket once with the infrastructure service account.
ncn-router-tf-bootstrap:
    doppler run --project {{ncn_router_doppler_project}} --config {{ncn_router_doppler_config}} -- bash -euo pipefail -c ': "${NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY:?Set NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY in Doppler prd_infra}"; export GOOGLE_CREDENTIALS="$NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY"; unset NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY; TF_VAR_state_bucket_name="{{ncn_router_state_bucket}}" terraform -chdir={{ncn_router_bootstrap}} init -input=false; TF_VAR_state_bucket_name="{{ncn_router_state_bucket}}" terraform -chdir={{ncn_router_bootstrap}} apply -input=false'

# Format both NCN router Terraform stacks.
ncn-router-tf-fmt:
    doppler run --project {{ncn_router_doppler_project}} --config {{ncn_router_doppler_config}} -- bash -euo pipefail -c ': "${NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY:?Set NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY in Doppler prd_infra}"; export GOOGLE_CREDENTIALS="$NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY"; unset NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY; terraform fmt -recursive {{ncn_router_infra}}'

# Validate without contacting the remote-state bucket.
ncn-router-tf-validate:
    doppler run --project {{ncn_router_doppler_project}} --config {{ncn_router_doppler_config}} -- bash -euo pipefail -c ': "${NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY:?Set NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY in Doppler prd_infra}"; export GOOGLE_CREDENTIALS="$NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY"; unset NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY; terraform -chdir={{ncn_router_bootstrap}} init -backend=false -input=false; terraform -chdir={{ncn_router_bootstrap}} validate; terraform -chdir={{ncn_router_infra}} init -backend=false -input=false; terraform -chdir={{ncn_router_infra}} validate'

# Save a production infrastructure plan outside the repository.
ncn-router-tf-plan:
    doppler run --project {{ncn_router_doppler_project}} --config {{ncn_router_doppler_config}} -- bash -euo pipefail -c ': "${NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY:?Set NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY in Doppler prd_infra}"; export GOOGLE_CREDENTIALS="$NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY"; unset NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY; terraform -chdir={{ncn_router_infra}} init -input=false -reconfigure -backend-config="bucket={{ncn_router_state_bucket}}"; terraform -chdir={{ncn_router_infra}} plan -input=false -out={{ncn_router_plan}}'

# Apply the plan saved by ncn-router-tf-plan.
ncn-router-tf-apply:
    test -f {{ncn_router_plan}}
    doppler run --project {{ncn_router_doppler_project}} --config {{ncn_router_doppler_config}} -- bash -euo pipefail -c ': "${NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY:?Set NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY in Doppler prd_infra}"; export GOOGLE_CREDENTIALS="$NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY"; unset NCN_ROUTER_TERRAFORM_SERVICE_ACCOUNT_KEY; terraform -chdir={{ncn_router_infra}} apply -input=false {{ncn_router_plan}}'
