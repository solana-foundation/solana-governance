use std::fs;
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use dirs::home_dir;
use serde::{Deserialize, Serialize};

use crate::constants::{
    DEFAULT_DEVNET_RPC_URL, DEFAULT_MAINNET_RPC_URL, DEFAULT_OPERATOR_API_URL,
    DEFAULT_TESTNET_RPC_URL,
};

const PUBLIC_RPC_URLS: [(&str, &str); 3] = [
    ("mainnet", DEFAULT_MAINNET_RPC_URL),
    ("testnet", DEFAULT_TESTNET_RPC_URL),
    ("devnet", DEFAULT_DEVNET_RPC_URL),
];

const GENESIS_HASHES: [(&str, &str); 3] = [
    ("mainnet", "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d"),
    ("testnet", "4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY"),
    ("devnet", "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum UserType {
    Validator,
    Staker,
}

impl std::fmt::Display for UserType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UserType::Validator => write!(f, "Validator"),
            UserType::Staker => write!(f, "Staker"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub user_type: Option<UserType>,
    pub identity_keypair_path: Option<String>,
    pub staker_keypair_path: Option<String>,
    pub network: String,
    pub rpc_url: Option<String>,
    pub operator_api_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            user_type: None,
            identity_keypair_path: None,
            staker_keypair_path: Some(default_staker_keypair_path()),
            network: "mainnet".to_string(),
            rpc_url: None,
            operator_api_url: DEFAULT_OPERATOR_API_URL.to_string(),
        }
    }
}

fn default_staker_keypair_path() -> String {
    if let Some(home) = home_dir() {
        home.join(".config")
            .join("solana")
            .join("id.json")
            .to_string_lossy()
            .to_string()
    } else {
        "~/.config/solana/id.json".to_string()
    }
}

impl Config {
    pub fn config_dir() -> Result<PathBuf> {
        let home = home_dir().ok_or_else(|| anyhow!("Could not find home directory"))?;
        Ok(home.join(".svmgov"))
    }

    pub fn config_file_path() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    pub fn load() -> Result<Config> {
        let config_path = Self::config_file_path()?;

        if !config_path.exists() {
            return Ok(Config::default());
        }

        let content = fs::read_to_string(&config_path).map_err(|e| {
            anyhow!(
                "Failed to read config file {}: {}",
                config_path.display(),
                e
            )
        })?;

        let config: Config = toml::from_str(&content).map_err(|e| {
            anyhow!(
                "Failed to parse config file {}: {}",
                config_path.display(),
                e
            )
        })?;

        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        let config_dir = Self::config_dir()?;
        let config_path = Self::config_file_path()?;

        // Create config directory if it doesn't exist
        if !config_dir.exists() {
            fs::create_dir_all(&config_dir).map_err(|e| {
                anyhow!(
                    "Failed to create config directory {}: {}",
                    config_dir.display(),
                    e
                )
            })?;
        }

        let toml_string = toml::to_string_pretty(self)
            .map_err(|e| anyhow!("Failed to serialize config: {}", e))?;

        fs::write(&config_path, toml_string).map_err(|e| {
            anyhow!(
                "Failed to write config file {}: {}",
                config_path.display(),
                e
            )
        })?;

        Ok(())
    }

    /// Returns the saved RPC URL, or the public endpoint of the saved network if none is saved.
    /// Errors only in the second case, when the saved network is unsupported.
    pub fn get_rpc_url(&self) -> Result<String> {
        match &self.rpc_url {
            Some(rpc_url) => Ok(rpc_url.clone()),
            None => get_default_rpc_url(&self.network),
        }
    }

    pub fn get_identity_keypair_path(&self) -> Option<String> {
        match &self.user_type {
            Some(UserType::Validator) => self.identity_keypair_path.clone(),
            Some(UserType::Staker) => self.staker_keypair_path.clone(),
            None => None,
        }
    }
}

/// Returns the public RPC endpoint of `network` (`mainnet`, `testnet` or `devnet`, in any case).
/// Any other name is an error.
pub fn get_default_rpc_url(network: &str) -> Result<String> {
    PUBLIC_RPC_URLS
        .iter()
        .find(|(name, _)| network.eq_ignore_ascii_case(name))
        .map(|(_, url)| url.to_string())
        .ok_or_else(|| {
            anyhow!("Unsupported network '{network}': use 'mainnet', 'testnet' or 'devnet'")
        })
}

/// Returns the RPC endpoint to use on `network` when the command line and environment give none.
///
/// This is `saved_rpc_url` if there is one, otherwise the public endpoint of `network`. It is an
/// error if `saved_rpc_url` is the public endpoint of a different network, or if there is no saved
/// URL and `network` is unsupported. Any other saved URL is returned as it is.
pub fn resolve_rpc_url(network: &str, saved_rpc_url: Option<&str>) -> Result<String> {
    let Some(rpc_url) = saved_rpc_url else {
        return get_default_rpc_url(network);
    };

    let other_network = PUBLIC_RPC_URLS.iter().find(|(name, url)| {
        rpc_url.trim_end_matches('/') == *url && !network.eq_ignore_ascii_case(name)
    });
    match other_network {
        Some((other, _)) => Err(anyhow!(
            "The network is '{network}', but the saved RPC URL {rpc_url} is the public {other} \
             endpoint. Run `svmgov config set network {network}` to save a matching pair, or pass \
             --rpc-url to choose the endpoint for this command."
        )),
        None => Ok(rpc_url.to_string()),
    }
}

/// Checks the genesis hash reported by an RPC endpoint against `network`.
///
/// It is an error if `genesis_hash` is that of mainnet, testnet or devnet and `network` names a
/// different one. Any other cluster, such as a local validator, is accepted on every network.
pub fn check_genesis_hash(network: &str, genesis_hash: &str) -> Result<()> {
    let other_cluster = GENESIS_HASHES
        .iter()
        .find(|(name, hash)| genesis_hash == *hash && !network.eq_ignore_ascii_case(name));
    // The message omits the RPC URL, which can carry a provider's API key.
    match other_cluster {
        Some((cluster, _)) => Err(anyhow!(
            "The network is '{network}', but the RPC serves {cluster}. Nothing was sent. Use an \
             RPC endpoint for {network}, or pass --network {cluster} if you meant {cluster}."
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_and_unrecognized_clusters_are_accepted() {
        let devnet = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";
        assert!(check_genesis_hash("devnet", devnet).is_ok());
        assert!(check_genesis_hash("mainnet", devnet).is_err());
        // A local validator generates its own genesis hash.
        assert!(check_genesis_hash("testnet", "11111111111111111111111111111111").is_ok());
    }
}
