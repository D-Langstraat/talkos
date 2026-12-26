Contributing to TalkOS

Thank you for your interest in contributing to TalkOS — a voice-first, inference-native operating environment built in Rust and Python under TacoShell Technologies.

This guide outlines how to contribute effectively and consistently.
TalkOS is designed to be clear, predictable, and welcoming to new contributors.

🧩 1. Code of Conduct

By participating in this project, you agree to:

be respectful and constructive

assume good intent

welcome new contributors

keep discussions technical and professional

This project follows a simple rule:

“We build together. We improve together.”

The full text is in CODE_OF_CONDUCT.md.

🛠 2. Getting Started
Clone the repository
git clone https://github.com/D-Langstraat/talkos.git
cd talkos

Rust Setup (Core + Shell)

Install Rust (stable):

https://rustup.rs


Check the toolchain:

rustc --version
cargo --version


Build the parts most work happens in. They need no audio libraries:

cargo build -p talkos-service -p talkos-overlay

Building the whole workspace also builds the original shell with voice, which needs:

sudo apt install libasound2-dev libclang-dev cmake pkg-config

New here? docs/ADDING-A-SKILL.md has small first contributions and the rules that hold for all of them. The most important one: people control their own data, so any place TalkOS stores something about them must be registered in talkos-core/src/core/stores.rs, where it can be shown and deleted.

Python Setup (Skills Runtime)

Inside talkos-skills-runtime:

pip install -r requirements.txt

🧼 3. Code Style Guidelines

TalkOS enforces consistent formatting across Rust and Python.

Rust (talkos-core, talkos-shell)

Before committing:

cargo fmt
cargo clippy --all


Clippy warnings should be treated as actionable feedback.

Python (skills runtime)
black .
flake8 .

🔄 4. Branching Strategy

All work should happen on feature branches:

feature/<short-description>
bugfix/<short-description>
experiment/<short-description>


Examples:

feature/add-skill-registry
feature/inference-router-v2
bugfix/fix-ipc-bus-error


Never commit directly to main.

🔀 5. Pull Requests

Every PR should follow this structure:

Title

Short and clear.

Description

Include:

purpose of the change

what subsystem it affects

any relevant issue numbers

reasoning for design decisions

Checklist

 Code formatted (Rust: cargo fmt, Python: black)

 Linting clean (Rust: clippy, Python: flake8)

 Tests added/updated if needed

 No large, unrelated changes

Review Philosophy

PR reviews follow Protocol C:

balanced

beginner-friendly

professional

consistent

explain “why,” not just “what”

🧪 6. Running Tests

Testing infrastructure will be added soon.
Once added:

cargo test --workspace
pytest

🧠 7. Architecture Notes

TalkOS consists of:

talkos-core (Rust): inference router, NL-syscalls, IPC, memory

talkos-shell (Rust): voice/text UX layer

talkos-skills-runtime (Python): skills & automations

docs: specs, architecture, philosophy

Read docs/ARCHITECTURE.md before working on major features.

🗣 8. Opening Issues

When opening an issue, please include:

Bug Reports

expected behavior

actual behavior

steps to reproduce

system details

relevant logs (if any)

Feature Requests

what the feature does

why it matters

which subsystem it touches

initial proposal (optional)

🤝 9. Becoming a Contributor

Regular contributors may be invited to:

discussion groups

roadmap planning

deeper architectural proposals

Contributions of all sizes are valued.

🚀 10. Thank You

TalkOS exists because of builders like you.

Welcome to the next generation of voice-native computing.
Let’s build something that changes how people think about operating systems.

🎤 “Voice-first computing that works the way you think.”
