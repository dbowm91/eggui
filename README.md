# EggUI

EggUI is a local-first chat workspace. It runs on your computer and connects to an OpenAI-compatible model provider that you choose. The web server listens on loopback only. Remote and LAN access are not supported.

## Get started

Download and unpack a release for [Linux x86_64 or ARM64 with GNU libc, or macOS Apple silicon](https://github.com/dbowm91/eggui/releases). Windows is not supported.

1. Run `eggui serve` from a terminal. If the binary is not on your `PATH`, run it from the extracted folder, for example `./eggui serve`.
2. Open [http://127.0.0.1:4173](http://127.0.0.1:4173).
3. Open **Connections**, add your local or remote OpenAI-compatible provider, then select a model and start a chat.

EggUI does not include a model provider. Provider setup is required before you can chat.

## What you can do

- Chat with streaming responses, edit or regenerate on a separate branch, and organize conversations into projects.
- Attach documents and images. Text is extracted locally from supported documents; image use depends on the selected model. The Library keeps references to uploaded files and generated research reports.
- Use optional web search and deep research with Eggsearch, a separate local service.
- Keep owner-controlled global or project memory, and schedule tasks that run while the EggUI server is running.
- Set up **Eggbot**, the unconfigured bot on a fresh install. Bots can use a daily token budget, schedule their own work, and run deterministic checks in an offline workspace. A check wakes its bot only when its configured condition matches.
- Use a coding workspace on macOS 26 or later with Apple silicon after setting up the coding runtime.

See the [feature overview](architecture/supported-features.md) for capabilities and limits, and [Local operations](docs/local-operations.md) for configuration, storage, backups, upgrades, and optional services.

## Data and privacy

Conversations and application data are stored locally, but attachment bytes may leave the node's disk and live in object storage when an account uses that backend. Reads are proxied through EggUI; the browser never gets a bucket credential. Prompts and attachments sent to a remote provider leave your computer and are subject to that provider's policies. EggUI itself does not accept connections from other devices.

Provider keys are stored in the local `providers.toml` configuration file. They are not encrypted at rest, but the file uses private permissions on Unix systems. Keys are excluded from conversation exports and local backups. Backups themselves are not encrypted.

Scheduled tasks and bots run inside the EggUI server process. They do not run while the server is stopped.

## Build from source

Requirements: Rust 1.89.0, Node.js 22.23.5, and npm. Build instructions and operational details are in [Local operations](docs/local-operations.md).

The packaged binary serves frontend files embedded at build time, so build `web/dist` before compiling or running the server:

```sh
npm ci --prefix web
npm --prefix web run build
cargo build --locked --release -p eggui-server
./target/release/eggui serve
```

For frontend development, run `npm ci --prefix web` and `npm --prefix web run dev`. In a second terminal, build the embedded assets once and run the server:

```sh
npm --prefix web run build
cargo run -p eggui-server -- serve --bind 127.0.0.1:4173
```

Open `http://127.0.0.1:5173` for the Vite development UI.

## Verify a release

Release archives include CycloneDX SBOMs for the Rust server and the embedded web UI. On a public release, verify provenance and the SBOM with GitHub CLI:

```sh
gh attestation verify ./eggui-<release>-<target>.tar.gz --repo dbowm91/eggui
shasum -a 256 -c ./eggui-<release>-<target>.tar.gz.sha256
```

The checksum file detects accidental download or storage changes, but it is not independent verification because it is published beside the archive. The macOS binary is not Developer ID signed or notarized; macOS may warn on first run. See [Release verification](docs/local-operations.md#release-verification) for the audit policy and limitations.
