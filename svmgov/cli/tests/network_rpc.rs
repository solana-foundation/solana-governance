use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn svmgov(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_svmgov"))
        .args(args)
        .env("HOME", home)
        .env_remove("SVMGOV_KEY")
        .env_remove("SVMGOV_RPC")
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// `devnet` once had no endpoint of its own and was saved with the mainnet one.
#[test]
fn selecting_devnet_saves_the_devnet_endpoint() {
    let home = tempfile::tempdir().unwrap();
    stdout(&svmgov(
        home.path(),
        &["config", "set", "network", "devnet"],
    ));
    assert_eq!(
        stdout(&svmgov(home.path(), &["config", "get", "rpc-url"])).trim(),
        "rpc-url = https://api.devnet.solana.com"
    );
}

/// Configs saved with `network = "devnet"` and the mainnet endpoint must not reach mainnet.
#[test]
fn saved_endpoint_of_another_network_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let config_dir = home.path().join(".svmgov");
    fs::create_dir(&config_dir).unwrap();
    fs::write(
        config_dir.join("config.toml"),
        r#"network = "devnet"
rpc_url = "https://api.mainnet-beta.solana.com"
operator_api_url = ""
"#,
    )
    .unwrap();

    let output = svmgov(home.path(), &["show-global-config"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("svmgov config set network devnet"),
        "{stderr}"
    );

    stdout(&svmgov(
        home.path(),
        &["config", "set", "network", "devnet"],
    ));
    assert_eq!(
        stdout(&svmgov(home.path(), &["config", "get", "rpc-url"])).trim(),
        "rpc-url = https://api.devnet.solana.com"
    );
}
