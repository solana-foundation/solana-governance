use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
    thread,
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

/// Starts an RPC server that answers one request with `genesis_hash`, and returns its URL.
fn rpc_with_genesis_hash(genesis_hash: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut content_length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                content_length = value.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; content_length]).unwrap();

        let body = format!(r#"{{"jsonrpc":"2.0","id":0,"result":"{genesis_hash}"}}"#);
        write!(
            reader.get_mut(),
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    url
}

/// A provider URL such as Helius's cannot be matched to a network by name.
#[test]
fn signing_is_refused_when_a_custom_rpc_serves_another_cluster() {
    let home = tempfile::tempdir().unwrap();
    let rpc_url = rpc_with_genesis_hash("5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d");

    let output = svmgov(
        home.path(),
        &["--network", "devnet", "--rpc-url", &rpc_url, "init-index"],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("the RPC serves mainnet"), "{stderr}");
}
