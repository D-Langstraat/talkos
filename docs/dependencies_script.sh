# Purpose: Install TalkOS dev dependencies on Ubuntu/Pop!_OS (fresh machine bootstrap)
# Run: bash ./scripts/dev-deps-ubuntu.sh
#!/usr/bin/env bash

set -e
sudo apt update
sudo apt install -y \
  libssl-dev \
  pkg-config \
  libasound2-dev \
  libclang-dev \
  cmake \
  mpg123
