TalkOS — Voice-First. Inference-Native. Human-Aligned.

TalkOS is a next-generation, voice-first operating environment designed by Douglas Langstraat under TacoShell Technologies.

Modern computers make people adapt to machines.
TalkOS flips the model — it lets computers adapt to people.

It is built for a world where conversation is the interface and AI inference is a native operating-system primitive, not an add-on.

✨ Key Features

Natural-language operating shell (Rust)

Local + cloud inference engine

Python-based skills runtime (modular & extensible)

Structured IPC message system

Configurable memory, policy, and task subsystems

Extendable through “skills,” not apps

Built with privacy, control, and clarity in mind

TalkOS aims to make computing feel like talking to a capable assistant — not navigating a machine.

🧠 Core Principles
1. 🗣 Conversation is the Interface

Natural language is treated as a first-class input system.

2. 🧠 Inference is a Primitive

Inference routing — whether offline or cloud — is a built-in OS concept.

3. 🔒 Privacy is the Default

Supports a Local-Only Mode:

No telemetry

No cloud calls

All inference stays on your machine

4. 🧩 Extensible Through Python Skills

Skills act like modular capabilities the system can call through natural language.

5. ⚡ Rust Powers the Core

Predictable, safe, fast backend infrastructure.

🛠 Components Overview
📦 talkos-core (Rust)

The orchestration engine responsible for:

Inference routing

NL-syscall layer (natural-language → system actions)

Policy enforcement

Memory subsystem

IPC messaging

🎤 talkos-shell (Rust)

The voice-first user shell:

Microphone capture

STT pipeline

Command dispatch

TTS responses

CLI-style interaction

🐍 talkos-skills-runtime (Python)

Flexible runtime powering:

Skills (capabilities)

Automations

Lightweight agents

External API integrations

Skills are defined with simple manifests and auto-registered.

🔄 High-Level Execution Flow

User speaks or types.

Shell captures input.

STT (local Whisper.cpp or cloud) transcribes it.

Core engine performs:

Intent parsing

NL-syscall matching

Inference routing

Policy + memory evaluation

Core sends a structured action.

Shell responds via voice or text.

Everything is routed through a modular, inspectable pipeline.

📦 Project Structure (TalkOS)

talkos/

Root of the entire TalkOS project. Contains Rust + Python components, configuration, and developer tooling.

├── /.vscode/                     — Editor settings (formatting, linting)
│   └── settings.json            — Shared VSCode config
│
├── /docs/                        — Documentation & architecture
│   └── ARCHITECTURE.md          — System design, inference flow, memory, policies
│
├── /talkos-core/                 — Core backend engine (Rust)
│   ├── src/
│   │   ├── core/                — Inference, memory, tasks, policies, type defs
│   │   ├── ipc/                 — IPC message bus + payload definitions
│   │   └── main.rs              — Entry point for backend runtime
│   └── Cargo.toml
│
├── /talkos-shell/                — Voice/Text shell (Rust)
│   ├── src/main.rs              — Shell entry point
│   └── Cargo.toml
│
├── /talkos-skills-runtime/       — Python “skills” engine
│   ├── skills/system/           — Built-in system skills + manifest
│   ├── talkos_skills/           — Registry + base modules
│   └── pyproject.toml
│
├── Cargo.toml                    — Top-level Rust workspace
└── talkos.code-workspace         — VSCode multi-root workspace

🧩 Installation (Developer Mode)

TalkOS is early in development — expect rapid iteration.

1. Install Rust
rustup install stable

2. Install Python dependencies
pip install -r requirements.txt

3. Run the shell
cargo run -p talkos-shell

4. Run the core
cargo run -p talkos-core

📘 Documentation

Full system architecture is here:

👉 docs/ARCHITECTURE.md

Includes:

Voice pipeline

Inference routing

Memory subsystem

Skills architecture

Security modes

Roadmap

🛤 Roadmap (Early Draft)
v0.1 — Alpha

Rust workspace compiles

Basic inference router

STT + TTS pipeline

Python skills baseline

v0.2 — Alpha

Full NL-syscall engine

Memory subsystem

Shell UX polish

Config profiles

v0.3 — Beta

Local-only mode

Cloud routing

Skill marketplace prototype

v1.0 — Public Release

Installer + ISO builder

Docs site

Stable voice runtime

🤝 Contributing

TalkOS will open to contributors soon.
You’re welcome to create issues, ask questions, or propose features.

⚖️ License

TalkOS will be released under Apache 2.0.

🧩 Status

🚧 Early Development — Not Ready for Production
This repo contains early prototypes of TalkOS core components.

🎤 “Voice-first computing that works the way you think.”

TalkOS is the next step in natural, AI-native computing.









----------------------------------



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

[`talkos/`](https://github.com/D-Langstraat/talkos)  
Root of the entire TalkOS project. Contains both Rust and Python components, all workspace configuration, and developer tooling.

├── [`/.vscode/`](https://github.com/D-Langstraat/talkos/tree/main/.vscode)  
│   VSCode project settings for consistent formatting, linting, and editor behavior.  
│   └── `settings.json` — Shared editor configuration (tabs, autosave, Rust analyzer, Python linting).

├── [`/docs/`](https://github.com/D-Langstraat/talkos/tree/main/docs)  
│   Documentation for architecture, design philosophy, and system overview.  
│   └── [`ARCHITECTURE.md`](https://github.com/D-Langstraat/talkos/blob/main/docs/ARCHITECTURE.md)  
│       — High-level system design, inference flow, memory model, policies, and module descriptions.

├── [`/talkos-core/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core)  
│   Core backend engine written in Rust. Handles inference routing, policies, memory, and OS-level internal logic.  
│   ├── [`src/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src)  
│   │   Main Rust source code for backend services.  
│   │   ├── [`core/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src/core)  
│   │   │   Core TalkOS modules: inference router, memory engine, task system, type definitions, policy enforcement.  
│   │   │   ├── `inference_router.rs` — Routes user requests to the appropriate skill or model.  
│   │   │   ├── `memory.rs` — Centralized memory manager for TalkOS sessions.  
│   │   │   ├── `policy.rs` — Rules and constraints governing actions, inference, and safety.  
│   │   │   ├── `tasks.rs` — Background task system and async workflows.  
│   │   │   └── `typres.rs` — Type definitions and shared structs.  
│   │   ├── [`ipc/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-core/src/ipc)  
│   │   │   Inter-process communication layer for TalkOS modules.  
│   │   │   ├── `bus.rs` — Message bus system for exchanging events and data.  
│   │   │   ├── `messages.rs` — Definitions of message payloads and IPC schema.  
│   │   │   └── `mod.rs` — IPC module export file.  
│   │   └── [`main.rs`](https://github.com/D-Langstraat/talkos/blob/main/talkos-core/src/main.rs)  
│   │       — Entry point for TalkOS backend runtime.  
│   └── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-core/Cargo.toml)  
│       Rust package manifest for talkos-core (dependencies, features, metadata).

├── [`/talkos-shell/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-shell)  
│   Rust-based voice/text shell — the user interface layer for interacting with TalkOS.  
│   ├── [`src/main.rs`](https://github.com/D-Langstraat/talkos/blob/main/talkos-shell/src/main.rs)  
│   │   Entry point for the TalkOS shell (CLI/UI).  
│   └── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-shell/Cargo.toml)  
│       Shell module manifest (binary target, dependencies).

├── [`/talkos-skills-runtime/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime)  
│   Python runtime responsible for loading, executing, and managing TalkOS “skills.”  
│   ├── [`skills/system/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime/skills/system)  
│   │   Built-in system-level skills shipped with TalkOS (e.g., core utilities, default behaviors).  
│   │   └── `manifest.json` — Metadata describing available system skills.  
│   ├── [`talkos_skills/`](https://github.com/D-Langstraat/talkos/tree/main/talkos-skills-runtime/talkos_skills)  
│   │   Python package implementing the skill registry + base skill APIs.  
│   │   ├── `__init__.py` — Package initializer.  
│   │   └── `registry.py` — Central registry for discovering, loading, and executing skills.  
│   └── [`pyproject.toml`](https://github.com/D-Langstraat/talkos/blob/main/talkos-skills-runtime/pyproject.toml)  
│       Python project metadata + build system configuration.

├── [`Cargo.toml`](https://github.com/D-Langstraat/talkos/blob/main/Cargo.toml)  
│   Top-level Rust workspace file that links all Rust crates (core + shell).

└── [`talkos.code-workspace`](https://github.com/D-Langstraat/talkos/blob/main/talkos.code-workspace)  
    VSCode multi-root workspace to open all TalkOS modules at once.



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
