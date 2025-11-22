# TalkOS

Voice-first. Inference-native. Human-aligned computing.

🎤 TalkOS

TalkOS is a next-generation, voice-first operating environment designed by Douglas Langstraat under TacoShell Technologies.

It is built for a world where conversation is the primary interface and AI inference is a native OS primitive — not an add-on.

TalkOS provides:

A natural language operating shell (Rust)

A local + cloud inference engine

A Python-based skills runtime

A structured IPC layer

Clean configuration, memory, and policy systems

Extensibility through “skills” rather than apps

TalkOS aims to make computing feel more like talking to a capable assistant, and less like navigating a machine.

## 📦 Project Structure (TalkOS)

<details>
<summary><strong>Click to expand folder tree</strong></summary>

<br>

[`talkos/`](https://github.com/D-Langstraat/talkos)  
├── [`/.vscode/`](https://github.com/D-Langstraat/talkos/tree/main/.vscode) — Editor settings (formatting, linting)  
├── [`/docs/`](https://github.com/D-Langstraat/talkos/tree/main/docs)  
│   └── [`ARCHITECTURE.md`](https://github.com/D-Langstraat/talkos/blob/main/docs/ARCHITECTURE.md) — Full system architecture & design notes  
├── [`/talkos-core/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core) — Core OS logic (Rust)  
│   ├── [`src/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src)  
│   │   ├── [`core/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src/core) — Inference, memory, policy, tasks  
│   │   ├── [`ipc/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src/ipc) — Message bus & data structures  
│   │   └── [`main.rs`](https://github.com/D-Langstraat/talkos/blob/main/talkos-core/src/main.rs) — Entry point for backend routing  
│   └── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-core/Cargo.toml)  
├── [`/talkos-shell/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-shell) — Voice/Text shell (Rust)  
│   ├── [`src/main.rs`](https://github.com/D-Langstraat/talkos/blob/main/talkos-shell/src/main.rs)  
│   └── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-shell/Cargo.toml)  
├── [`/talkos-skills-runtime/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime) — Python “skills” engine  
│   ├── [`skills/system/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime/skills/system) — Built-in system skills  
│   ├── [`talkos_skills/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime/talkos_skills) — Skills registry & base modules  
│   │   └── [`registry.py`](https://github.com/D-Langstraat/talkos/blob/main/talkos-skills-runtime/talkos_skills/registry.py)  
│   └── [`pyproject.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-skills-runtime/pyproject.toml)  
├── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/Cargo.toml) — Top-level Rust workspace  
└── [`talkos.code-workspace`](https://github.com/D-Langstraat/talkos/blob/main/talkos.code-workspace) — VSCode multi-folder workspace

</details>




🚀 Core Principles
🗣 1. Conversation is the Interface

TalkOS treats natural language as the entry point for system commands, actions, and workflows.

🧠 2. Inference is a Primitive

Inference routing (local or cloud) is part of the OS itself, not an app.

🔒 3. Privacy is the Default

TalkOS supports a full Local-Only Mode:

No cloud calls

No telemetry

All inference done on your machine

🧩 4. Extensible Through Python Skills

Skills act like modular “capabilities” the system can call through natural language.

⚡ 5. Fast, predictable Rust for the core

Safety, speed, and reliability come from a Rust-based backend.

🛠 Components Overview
talkos-core (Rust)

The orchestration engine:

Inference router

NL-syscall (natural language → system action) layer

Policy manager

Memory subsystem

IPC messaging

talkos-shell (Rust)

The voice-first user interface:

Microphone capture

STT handoff

Command dispatch

Spoken TTS responses

talkos-skills-runtime (Python)

Extensible runtime for:

Skills

Automations

Tooling

External APIs

Lightweight agents

Skills are defined with simple manifests and registered automatically.

🔄 Execution Flow (High Level)

User speaks or types

Shell captures input

STT transcribes (local, using whisper.cpp or cloud fallback)

Core performs:

Intent parsing

NL-syscall matching

Inference routing

Policy + memory checks

Core sends structured action

Result flows back to shell

Shell speaks or displays the final output

📦 Installation (Developer Mode)

TalkOS is currently in early development.
To get started:

Rust

Install Rust toolchain:

rustup install stable

Python (for skills runtime)
pip install -r requirements.txt

Run the shell
cargo run -p talkos-shell

Run the core
cargo run -p talkos-core

📘 Documentation

The complete system architecture lives here:

👉 docs/ARCHITECTURE.md

It covers:

Voice pipeline

Inference routing

Memory subsystem

Skills system

Security modes

Roadmap

🛤 Roadmap (Early Draft)
v0.1 — Alpha

Rust workspace compiles

Basic inference router

Basic STT + TTS

Python skills baseline

v0.2 — Alpha

Full NL-syscall engine

Memory system

Shell UX polish

Config profile system

v0.3 — Beta

Local-only mode

Cloud routing

Skill marketplace prototype

v1.0 — Public Release

Installer + ISO builder

Docs site

Stable voice runtime

🤝 Contributing

TalkOS will soon open to contributors.
Until then, feel free to open issues or discussions.

⚖️ License (Planned)

TalkOS will be released under Apache 2.0.

🧩 Status

🚧 Early Development — Not Ready for Production

This repository contains early prototypes of core components.
Expect rapid change.

🎤 “Voice-first computing that works the way you think.”

TalkOS is the next step in natural, AI-native computing.
