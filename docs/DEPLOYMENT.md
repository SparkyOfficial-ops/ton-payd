# Deployment Guide

## 1. Quick Start (Single Server + SQLite WAL)

```bash
# Generate encrypted Argon2id+AES-256-GCM keystore and starter ton-payd.toml
export TONPAY_KEYSTORE_PASSPHRASE="strong-passphrase"
ton-payd init --output-dir ./data

# Start daemon (Swagger at /docs, Admin UI at /ui, Prometheus at /metrics)
ton-payd --config ./data/ton-payd.toml serve --enable-ui=true
```

## 2. Docker Compose Stack (PostgreSQL + Prometheus + Grafana)

```bash
cd deploy
cp ton-payd.example.toml ton-payd.toml
# Edit merchant/wallet addresses & secrets
docker compose up -d --build
```

- `ton-payd`: `http://localhost:8080` (`/docs`, `/ui`, `/metrics`, `/pay/{id}`)
- `Prometheus`: `http://localhost:9090`
- `Grafana`: `http://localhost:3000` (auto-provisioned **ton-payd** dashboard)

## 3. Kubernetes Multi-Replica (Split-Brain Safe)

Apply [`deploy/k8s/deployment.yaml`](../deploy/k8s/deployment.yaml) against PostgreSQL. Only the replica holding `pg_advisory_lock` drives Highload Wallet v3 payouts; if it terminates, PostgreSQL automatically releases the lock and a standby replica takes over with startup crash recovery.
