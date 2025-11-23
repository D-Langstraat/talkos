#TalkOS — Voice-First. Inference-Native. Human-Aligned.

TalkOS is a next-generation, voice-first operating environment designed by **Douglas Langstraat** under **TacoShell Technologies**.

Modern computers make people adapt to machines.  
TalkOS flips the model — it lets computers adapt to people.

It is built for a world where **conversation is the interface** and **AI inference is a native operating-system primitive**, not an add-on.

<p align="center">
  <img src="https://img.shields.io/badge/Rust-stable-orange?logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Python-3.11-blue?logo=python" alt="Python">
  <img src="https://img.shields.io/badge/License-Apache_2.0-green.svg" alt="License">
  <img src="https://img.shields.io/badge/Status-Early_Development-yellow" alt="Status">
  <img src="https://img.shields.io/github/actions/workflow/status/D-Langstraat/talkos/ci.yml?label=Build" alt="Build Status">
  <img src="https://img.shields.io/github/issues/D-Langstraat/talkos" alt="Issues">
  <img src="https://img.shields.io/github/stars/D-Langstraat/talkos" alt="Stars">
</p>

---

# 📚 Table of Contents

- [✨ Key Features](#-key-features)
- [🧠 Core Principles](#-core-principles)
- [🛠 Components Overview](#-components-overview)
- [🔄 High-Level Execution Flow](#-high-level-execution-flow)
- [📦 Project Structure](#-project-structure-talkos)
- [🧩 Installation (Developer Mode)](#-installation-developer-mode)
- [📘 Documentation](#-documentation)
- [🛤 Roadmap](#-roadmap-early-draft)
- [🤝 Contributing](#-contributing)
- [⚖️ License](#-license)
- [🧩 Status](#-status)
- [🎤 Closing Note](#-closing-note)

---

# ✨ Key Features

- Natural-language operating shell (Rust)  
- Local + cloud inference engine  
- Python-based skills runtime (modular & extensible)  
- Structured IPC message system  
- Configurable memory, policy, and task subsystems  
- Extendable through “skills,” not apps  
- Built with privacy, control, and clarity in mind  

TalkOS aims to make computing feel like talking to a capable assistant — not navigating a machine.

---

# 🧠 Core Principles

### 🗣 Conversation is the Interface  
Natural language is treated as a first-class input system.

### 🧠 Inference is a Primitive  
Inference routing — whether offline or cloud — is a built-in OS concept.

### 🔒 Privacy is the Default  
Supports a **Local-Only Mode**:
- No telemetry  
- No cloud calls  
- All inference stays on your machine  

### 🧩 Extensible Through Python Skills  
Skills act like modular capabilities the system can call through natural language.

### ⚡ Rust Powers the Core  
Predictable, safe, fast backend infrastructure.

---

# 🛠 Components Overview

## 📦 talkos-core (Rust)  
The orchestration engine responsible for:
- Inference routing  
- NL-syscall layer  
- Policy enforcement  
- Memory subsystem  
- IPC messaging  

## 🎤 talkos-shell (Rust)  
Voice-first user shell:
- Microphone capture  
- STT pipeline  
- Command dispatch  
- TTS responses  
- CLI-style interaction  

## 🐍 talkos-skills-runtime (Python)  
Flexible runtime powering:
- Skills  
- Automations  
- Lightweight agents  
- External APIs  

Skills are defined with simple manifests and auto-registered.

---

# 🔄 High-Level Execution Flow

1. User speaks or types  
2. Shell captures input  
3. STT (local Whisper.cpp or cloud) transcribes  
4. Core engine performs:
   - Intent parsing  
   - NL-syscall matching  
   - Inference routing  
   - Policy + memory evaluation  
5. Core returns structured action  
6. Shell responds with voice or text  

Everything is routed through a modular, inspectable pipeline.

---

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


Rust Module Tree (The Logical Namespace)
This is how Rust sees the code, after mod declarations.

crate (talkos_core)
│
├── main                         ← src/main.rs
│
├── core                         ← src/core/mod.rs
│   ├── inference_router         ← src/core/inference_router.rs
│   ├── memory                   ← src/core/memory.rs
│   ├── policy                   ← src/core/policy.rs
│   ├── tasks                    ← src/core/tasks.rs
│   └── typres                   ← src/core/typres.rs
│
├── ipc                          ← src/ipc/mod.rs
│   ├── bus                      ← src/ipc/bus.rs
│   └── messages                 ← src/ipc/messages.rs
│
├── util (future)                ← src/util/*
│   └── logging                  ← src/util/logging.rs
│
└── engines (future)             ← src/engines/*


### Filesystem Path → Rust Module Path

| Filesystem Path              | Rust Module Path                  |
|------------------------------|-----------------------------------|
| `src/main.rs`                | `crate::main`                     |
| `src/core/mod.rs`            | `crate::core`                     |
| `src/core/memory.rs`         | `crate::core::memory`             |
| `src/core/inference_router.rs` | `crate::core::inference_router` |
| `src/ipc/mod.rs`             | `crate::ipc`                      |
| `src/ipc/messages.rs`        | `crate::ipc::messages`            |
| `src/util/logging.rs`        | `crate::util::logging`            |





-------------------

# 🧩 Installation (Developer Mode)

TalkOS is early in development — expect rapid iteration.

### **Install Rust**


rustup install stable


### **Install Python dependencies**


pip install -r requirements.txt


### **Run the shell**


cargo run -p talkos-shell


### **Run the core**


cargo run -p talkos-core


---

# 📘 Documentation

Full architecture:  
👉 **docs/ARCHITECTURE.md**

Covers:
- Voice pipeline  
- Inference routing  
- Memory subsystem  
- Skills system  
- Security modes  
- Roadmap  

---

# 🛤 Roadmap (Early Draft)

### **v0.1 — Alpha**
- Rust workspace compiles  
- Basic inference router  
- STT + TTS  
- Python skills baseline  

### **v0.2 — Alpha**
- Full NL-syscall  
- Memory subsystem  
- Shell UX improvements  
- Config profiles  

### **v0.3 — Beta**
- Local-only mode  
- Cloud routing  
- Skill marketplace prototype  

### **v1.0 — Release**
- Installer  
- Docs site  
- Stable voice runtime  

---

# 🤝 Contributing

TalkOS will open to contributors soon.  
Feel free to open issues, ask questions, or propose features.

---

# ⚖️ License

TalkOS will be released under **Apache 2.0**.

---

# 🧩 Status

🚧 **Early Development — Not Ready for Production**  
This repository contains early prototypes of core components.

---

# 🎤 Closing Note

**“Voice-first computing that works the way you think.”**  
TalkOS is the next step in natural, AI-native computing.
