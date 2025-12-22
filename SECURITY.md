TalkOS Security Policy

Security is a core priority for TalkOS.
As a voice-first, inference-native operating environment, it’s essential that vulnerabilities are reported responsibly and handled privately.

This document explains how to report security issues, what to expect, and how we manage disclosures.

🛡️ Supported Versions

TalkOS is currently in early development.
Security issues should still be reported, even if the project is not yet stable.

Once versioning begins:

Active versions will receive security updates.

Older versions may or may not receive fixes depending on severity.

A full support table will be added after v1.0.

📣 Reporting a Vulnerability

If you discover a security vulnerability in TalkOS or any official TalkOS component, please contact us directly and privately:

talkos.dev@gmail.com

Please include:

A clear description of the issue

Steps to reproduce

Potential impact

Any suggested fixes

Whether the issue has been publicly disclosed elsewhere

We ask that you do not create a public GitHub issue for security-related topics.

⏱️ Response Expectations

We will aim to:

Acknowledge your report within 72 hours

Provide an initial assessment within 7 days

Work with you on validation and resolution

Coordinate a responsible disclosure timeline

If the vulnerability is severe, we may request a longer coordination window before public disclosure.

🔒 Scope

This security policy applies to:

talkos-core (Rust)

talkos-shell (Rust)

talkos-skills-runtime (Python)

IPC systems

Skills architecture

Configuration systems

Memory + policy subsystems

Build / CI pipelines

It does not cover:

Third-party skills made by community developers

Unofficial forks or modified builds

Out-of-tree plugins

🧪 Responsible Disclosure Principles

We ask researchers to follow these guidelines:

Do not publicly disclose vulnerabilities until coordinated with maintainers

Avoid tests that could harm real users

Do not attempt to access private data or servers

Use proof-of-concepts responsibly

Report issues promptly

We will always:

Give credit to researchers if desired

Treat all reports with respect

Never pursue legal action against good-faith research

🔑 Security Philosophy

TalkOS is founded on:

Privacy by default

Local-first inference

User agency and transparency

Minimal data collection

We treat security not as an afterthought, but as a core operating principle.

🙏 Thank You

Thank you for helping keep TalkOS secure.
Your effort directly contributes to a safer, voice-first future.
