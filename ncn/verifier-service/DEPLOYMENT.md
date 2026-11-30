## Verifier Service Operator Deployment Guide (AWS EC2)

This guide walks an operator through provisioning an AWS EC2 instance and running the Verifier Service in Docker. It includes security group settings, environment variables, and verification steps.

[← Back to Project README](../README.md)
[→ Verifier Service README](README.md)

## General Requirements

While this guide uses AWS as the reference deployment, the verifier service runs on any Linux server meeting these minimum requirements:

| Requirement | Minimum       | Recommended      |
| ----------- | ------------- | ---------------- |
| CPU         | 2 cores       | 4+ cores         |
| RAM         | 4 GB          | 8 GB             |
| Storage     | 40 GB SSD     | 100+ GB NVMe     |
| Network     | 100 Mbps      | 1 Gbps           |
| OS          | Ubuntu 22.04+ | Ubuntu 24.04 LTS |

The 40 GB minimum matches the AWS gp3 sizing in step 1; provision more headroom on providers without elastic volume expansion. Storage grows with the database and retained snapshot uploads: `governance.db` reaches a few GB over months of operation, and each uploaded MetaMerkleSnapshot is up to the `UPLOAD_BODY_LIMIT` (100 MB default). Monitor `storage.free_storage_mb` via `/admin/stats`.

### Non-AWS Deployment Notes

- **SSL/TLS:** If not using Cloudflare or AWS ALB, configure a reverse proxy (nginx or caddy) with [Let's Encrypt](https://letsencrypt.org/) for HTTPS termination. Raise the proxy's body limit and read timeout for `/upload` — nginx defaults to `client_max_body_size 1m` and rejects a snapshot with 413 before the service sees it. See [Usage Notes](./README.md#usage-notes)
- **DNS:** Point your verifier domain to your server's public IP via an A record
- **Firewall:** Open ports 80 (HTTP, required for Let's Encrypt HTTP-01 challenge and HTTP→HTTPS redirects) and 443 (HTTPS) and any custom ports for the verifier API. Restrict SSH (port 22) to known IPs
- **Process management:** The recommended Docker deployment (`setup.sh`) already uses `--restart unless-stopped`, so Docker handles crash and reboot recovery. A systemd unit is only needed if you run the binary natively
- **Bare metal / VPS providers:** Tested on Leaseweb. Any provider with the above specs will work

### Prerequisites

- AWS account with permissions to create EC2 instances, Security Groups, and Elastic IPs
- An SSH key pair for access
- The operator's base58 Solana public key to authorize uploads (`OPERATOR_PUBKEY`)

### 1) Launch an EC2 instance

1. In the AWS Console, go to EC2 → Launch instance
2. Name: "verifier-service"
3. AMI: Ubuntu Server 22.04 LTS (x86_64)
4. Instance type: x86_64 class (e.g., c6a.xlarge) or similar
5. Key pair: Select or create one for SSH access
6. Network settings (Security Group):
    - Allow SSH on port 22 (Anywhere for testing; preferably restrict to your IP)
    - Allow HTTP on port 80 from Anywhere (0.0.0.0/0, ::/0)
    - If using Cloudflare proxy for rate limiting: no AWS change required. Optionally restrict inbound 80 to Cloudflare IP ranges to block direct origin hits
7. Storage: gp3 volume, at least 40 GB (headroom for growth and DB indices)
8. Launch instance

### 2) Allocate and associate an Elastic IP (recommended)

- EC2 → Elastic IPs → Allocate Elastic IP address → Associate with the instance
- This makes your server’s address stable across reboots

### 3) Connect to the instance

Use the EC2 console "Connect" button or SSH:

```bash
ssh -i /path/to/key.pem ubuntu@<EC2_PUBLIC_DNS_OR_IP>
```

### 4) Run the Verifier Service in Docker

The repository includes `verifier-service/src/scripts/setup.sh` which installs Docker, prepares the data directory, pulls the image, and starts the container. Set the environment variables in the script, copy it to the server and run it.

### 5) Verify the deployment

From the instance:

```bash
curl -i http://127.0.0.1/healthz
curl -i http://127.0.0.1/version
sudo docker ps
sudo docker logs --tail=200 verifier
```

From your workstation (replace with your public DNS/IP):

```bash
curl -i http://<EC2_PUBLIC_DNS>/healthz
curl -i http://<EC2_PUBLIC_DNS>/version
```

Example public DNS: `ec2-18-221-54-191.us-east-2.compute.amazonaws.com`

### 6) Environment variables (supported)

- IMAGE: Docker image to use
- OPERATOR_PUBKEY: base58 operator public key (required)
- DB_PATH: SQLite path inside container; default `/data/governance.db`
- PORT: container listen port; default `3000` (we map host 80 → container 3000)
- RUST_LOG: e.g. `info`
- SQLITE_MAX_CONNECTIONS: default 4 for file DB
- UPLOAD_BODY_LIMIT: bytes; default 100MB
- GLOBAL_REFILL_INTERVAL, GLOBAL_RATE_BURST: request rate limiting (defaults 10/10)
- UPLOAD_REFILL_INTERVAL, UPLOAD_RATE_BURST: upload route rate limiting (defaults 60/2)
- NCN_SNAPSHOT_MAX_MB: decompressed snapshot cap in MiB for CLI/readers (default 256)
- TRUSTED_PROXY_CIDRS: peer IPs whose forwarded client-IP headers are trusted for rate-limit keying.
  Unset or `cloudflare` → fetch Cloudflare's ranges at startup; a comma/newline CIDR/IP list → use
  verbatim; `none`/empty → disable (key on peer IP). See section 7.
- TRUSTED_PROXY_CACHE_PATH: cache file for the fetched Cloudflare list (default in DB_PATH's directory)
- CLOUDFLARE_IPS_V4_URL, CLOUDFLARE_IPS_V6_URL: override the fetch endpoints (advanced/testing)

### 7) Cloudflare

- Enable proxy on DNS (orange cloud) to route traffic through Cloudflare
- Configure Cloudflare rate limiting rules for your paths (e.g., /upload, /proof/\*)
- Optional: restrict EC2 Security Group 80/443 to Cloudflare IP ranges to block direct-to-origin
- Decide TLS mode (Full Strict recommended) and set up origin TLS (Nginx/ALB) if using HTTPS

Cloudflare's origin timeout is 100 seconds and is not configurable below Enterprise, so a
proxied snapshot upload returns 504. Upload from this host against the port the container
publishes instead; see [Usage Notes](./README.md#usage-notes) for why, and for the
remote-upload alternative.

**In-app rate-limit keying.** The verifier keys its rate-limit buckets on the real client IP
(`CF-Connecting-IP` / `X-Forwarded-For`), but only honors those headers when the connecting peer is
in `TRUSTED_PROXY_CIDRS`; otherwise it keys on the peer IP so a direct-to-origin client cannot forge
headers to evade limits. By default (`TRUSTED_PROXY_CIDRS` unset) the service fetches Cloudflare's
published ranges at startup and caches them; if the fetch fails it falls back to the cache, and if
neither is available it refuses to start (fail-closed) rather than silently collapse all clients into
one shared bucket. Keep `TRUSTED_PROXY_CIDRS` aligned with whatever proxy actually fronts the origin,
and restricting the Security Group to Cloudflare IPs (above) is recommended defense-in-depth.

If you front the origin with a **non-Cloudflare** proxy via `TRUSTED_PROXY_CIDRS`, it must set
`CF-Connecting-IP`/`X-Real-IP` or **append** the connecting client to `X-Forwarded-For` (the service
trusts only the rightmost XFF entry, since leftmost entries are client-spoofable). This assumes a
single trusted proxy hop in front of the service.

The following steps are intended for a deployment of the verifier service when
there are no existing domains or Cloudflare setup using HTTP connection.

1. Create a new Cloudflare account
2. Purchase a domain name
3. Connect a new domain to Cloudflare
4. Add a new DNS record to Cloudflare

```
Type: A
Name: api
Content: 18.222.222.232 (IP from EC2)
Proxy status: Proxied (orange cloud ON) ✅
TTL: Auto
```

5. Replace current nameserver with Cloudflare nameserver
6. In SSL/TLS Overview, set mode to Full (Strict). This requires a valid TLS certificate on the origin server (e.g., via Let's Encrypt or a Cloudflare Origin Certificate).
7. In Security -> Security Rules, create new Rate Limiting Rule for each API path. Note that the free tier only allows 1 rule, with granularity of requests per 10s, and blocking duration of 10s.

### 8) Start the database cleanup cron

This repository includes `verifier-service/src/scripts/cleanup.sh` which installs a cron job that periodically prunes old rows from the SQLite database. Set the environment variables in the script, copy it to the server and run it.

- To check that cron is running and view logs:

```bash
# Is cron active?
systemctl is-active cron 2>/dev/null || systemctl is-active crond 2>/dev/null

# Inspect the installed entry
sudo cat /etc/cron.d/verifier-cleanup

# View cleanup logs (file appears on first cron run)
sudo tail -n 100 /var/log/verifier-cleanup.log || echo "Log not created yet; trigger a run or wait for the next schedule."

# Follow live once it exists
sudo tail -f /var/log/verifier-cleanup.log

# Cron service logs (Ubuntu/Debian)
sudo journalctl -u cron --since "1 hour ago" | tail -n 200
# Or via syslog
grep CRON /var/log/syslog | tail -n 200
```

- To trigger a cleanup immediately (same as cron runs):

```bash
DB=/srv/verifier/data/governance.db DAYS=60 SLOTS_PER_DAY=216000 /usr/bin/bash /usr/local/bin/verifier-cleanup-sql.sh
```

- Remove/kill the cleanup cron

```bash
# Remove the cron entry and reload cron
sudo rm -f /etc/cron.d/verifier-cleanup
sudo service cron reload 2>/dev/null || sudo service crond reload 2>/dev/null || true

# (Optional) remove the runner script
sudo rm -f /usr/local/bin/verifier-cleanup-sql.sh

# If a cleanup is currently running, stop it
pgrep -fa 'verifier-cleanup-sql.sh|sqlite3' | awk '{print $1}' | xargs -r sudo kill
```

### 9) Upgrade using setup.sh (recommended)

If you deployed with `verifier-service/src/scripts/setup.sh`, upgrading is just editing the image tag and re-running the script. The data volume at `/srv/verifier/data` is preserved.

1. Update the image tag in the script

Edit `verifier-service/src/scripts/setup.sh` and set the new published tag:

```bash
IMAGE="username/verifier-service:v0.1.1"
```

2. Re-run the script on the server

This pulls the new image, removes any existing `verifier` container, and starts the new one with the same env vars and volume.

3. Verify the upgrade

```bash
curl -i http://127.0.0.1/healthz
curl -i http://127.0.0.1/version
sudo docker ps
sudo docker logs --tail=200 verifier
```

Notes:

- No changes are required for the cleanup cron; it runs on the host and continues to manage `/srv/verifier/data/governance.db`.
- For zero-downtime, you can adapt the script to start a secondary container (different port) and flip traffic via a proxy/ALB once healthy.

## Monitoring & Alerting

### What the service exposes

The verifier service provides these monitoring surfaces:

- `GET /healthz` — liveness check (no auth)
- `GET /version` — crate version and git hash
- `GET /meta` — metadata for the most recent snapshot, including its slot
- `GET /admin/stats` — requires the `x-metrics-token` header, matched against the `METRICS_AUTH_TOKEN` environment variable. Returns `401` if the token is missing or wrong, and `503` if `METRICS_AUTH_TOKEN` is unset on the service. Response shape (from [`src/metrics.rs`](./src/metrics.rs)):

    - `upload_total` — array of `{outcome, count}`; outcomes are `success`, `bad_request`, `unauthorized`, `internal`
    - `proofs_not_found_total` — array of `{kind, count}`; kinds are `vote`, `stake`
    - `storage.free_storage_mb` — free space in MB on the filesystem holding `DB_PATH`
    - `storage.db_size_mb` — current size of the SQLite database
    - `storage.db_path` — resolved database path

    Note the storage fields are nested under `storage`, not top level.

### Recommended Alerts

All conditions below are derivable from the endpoints above plus container status:

| Alert          | Source                                   | Condition                                                         | Severity |
| -------------- | ---------------------------------------- | ----------------------------------------------------------------- | -------- |
| Service down   | `docker ps` / `/healthz`                 | Container not running or `/healthz` failing for >5 min            | Critical |
| Snapshot stale | `/meta`                                  | Most recent snapshot slot older than ~2 epochs behind cluster tip | Warning  |
| Upload errors  | `/admin/stats` `upload_total`            | Error-outcome count increases across consecutive scrape intervals | Warning  |
| Low disk       | `/admin/stats` `storage.free_storage_mb` | Free space below a fixed floor (e.g., < 20480 MB)                 | Warning  |
| DB growth      | `/admin/stats` `storage.db_size_mb`      | Sustained growth beyond expected snapshot retention               | Info     |

Note: `storage.free_storage_mb` is an absolute value, not a percentage — set the threshold against your provisioned volume size. The counters are cumulative and held in process memory, so a container restart zeroes them: alert on the delta between scrapes rather than a "consecutive failures" count, which the service does not track, and treat a counter going backwards as a restart rather than an error.

### Logging

Under the recommended Docker deployment (`setup.sh`), logs go to the container:

```bash
sudo docker logs --tail=200 -f verifier
```

### Process Management

`setup.sh` already starts the container with `--restart unless-stopped`, so Docker handles crash and reboot recovery — no additional process manager is needed for the standard deployment.

If you instead run the binary natively (outside Docker), use a systemd unit, and note that the environment variables from section 6 (e.g., `OPERATOR_PUBKEY`) must be supplied via an `EnvironmentFile`:

```ini
[Unit]
Description=NCN Verifier Service
After=network.target

[Service]
User=sol
EnvironmentFile=/etc/ncn-verifier/env
ExecStart=/path/to/ncn-verifier
Restart=on-failure
RestartSec=10
LimitNOFILE=65535

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl enable --now ncn-verifier
journalctl -u ncn-verifier -f
```
