#!/usr/bin/env bash
# ============================================================================
# File: docs/dependencies_script.sh
# Module: Development Packages (setup script)
# ----------------------------------------------------------------------------
# PURPOSE
# --------
# Installs the system packages that building TalkOS needs, on a fresh Ubuntu or
# Pop!_OS computer. Run it with: bash docs/dependencies_script.sh
#
# These are libraries and tools from apt. Rust itself is not among them.
# ============================================================================

set -e
sudo apt update
sudo apt install -y \
  libssl-dev \
  pkg-config \
  libasound2-dev \
  libclang-dev \
  cmake \
  mpg123

# END OF FILE
