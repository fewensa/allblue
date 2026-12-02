#!/usr/bin/env bash
set -euo pipefail
# Install target D-Bus development libraries for the GNU release triples.
sudo dpkg --add-architecture arm64
sudo dpkg --add-architecture armhf
sudo sed -i '/^Types:/a Architectures: amd64' /etc/apt/sources.list.d/ubuntu.sources
echo 'deb [arch=arm64,armhf] http://ports.ubuntu.com/ubuntu-ports noble main' | sudo tee /etc/apt/sources.list.d/ports.list
echo 'deb [arch=arm64,armhf] http://ports.ubuntu.com/ubuntu-ports noble-updates main' | sudo tee -a /etc/apt/sources.list.d/ports.list
echo 'deb [arch=arm64,armhf] http://ports.ubuntu.com/ubuntu-ports noble-security main' | sudo tee -a /etc/apt/sources.list.d/ports.list
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  libdbus-1-dev libdbus-1-dev:arm64 libdbus-1-dev:armhf pkg-config \
  binutils-aarch64-linux-gnu binutils-arm-linux-gnueabihf
