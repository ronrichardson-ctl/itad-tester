# ITAD Tester ISO build
#
# Targets:
#   make iso           Build target/iso/itad-tester-<version>.iso on the
#                      current host. Requires live-build, debootstrap, and
#                      the rest of the toolchain (see README).
#   make iso-docker    Same, but inside a Debian Bookworm container — works
#                      on WSL2, non-Debian hosts, or any box where you don't
#                      want to install the ISO toolchain natively.
#   make binary        cargo build --release the agent.
#   make clean         Remove built artifacts.
#
# Native-host prerequisites (Debian/Ubuntu):
#   sudo apt install -y live-build debootstrap squashfs-tools xorriso \
#                       isolinux syslinux-common grub-efi-amd64-bin mtools \
#                       dosfstools build-essential pkg-config libssl-dev
#
# The build is split: cargo produces the agent binary first, then live-build
# bundles a minimal Debian filesystem with our binary baked in.

VERSION    := $(shell awk -F'"' '/^version/ {print $$2; exit}' ../Cargo.toml 2>/dev/null || echo 0.1.0)
BUILD_DATE := $(shell date -u +%Y%m%d)
OUT_DIR    := $(CURDIR)/out
ISO_NAME   := itad-tester-$(VERSION)-$(BUILD_DATE).iso

# Honor CARGO_TARGET_DIR if it's set (Dockerfile.iso-build sets this so the
# host's target/ doesn't get reused with a mismatched libc). Default to the
# workspace's normal target dir.
CARGO_TARGET ?= $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),$(CURDIR)/../target)

# Docker image tag and container engine. Override with `make iso-docker DOCKER=podman`
# if you'd prefer podman (works with the same args).
DOCKER_IMAGE       := itad-iso-builder
DOCKER             ?= docker
DOCKERFILE         := $(CURDIR)/../Dockerfile.iso-build
DOCKER_BUILD_CTX   := $(CURDIR)/..

.PHONY: iso binary clean prep iso-docker docker-image

binary:
	cd .. && ITAD_ISO_BUILD=$(BUILD_DATE) cargo build --release --bin itad-tester

prep: binary
	mkdir -p $(OUT_DIR)
	rm -rf live-build/config
	cd live-build && lb config \
		--distribution bookworm \
		--archive-areas "main contrib non-free non-free-firmware" \
		--apt-recommends false \
		--bootloaders "syslinux,grub-efi" \
		--binary-images iso-hybrid \
		--debian-installer false \
		--bootappend-live "boot=live components quiet toram noeject" \
		--iso-application "ITAD Tester" \
		--iso-volume "ITAD-BOOT" \
		--iso-publisher "Close The Loop" \
		--linux-flavours amd64
	# Custom package list (probe / test dependencies).
	mkdir -p live-build/config/package-lists
	cp overlays/packages.list.chroot live-build/config/package-lists/itad.list.chroot
	# Drop our binary + systemd unit into the chroot at /usr/local/...
	mkdir -p live-build/config/includes.chroot/usr/local/bin
	mkdir -p live-build/config/includes.chroot/etc/systemd/system
	mkdir -p live-build/config/includes.chroot/etc/systemd/system/getty.target.wants
	cp $(CARGO_TARGET)/release/itad-tester live-build/config/includes.chroot/usr/local/bin/
	cp overlays/itad-tester.service live-build/config/includes.chroot/etc/systemd/system/
	# Mask the login prompt on tty1 — we want our TUI there instead.
	rm -f live-build/config/includes.chroot/etc/systemd/system/getty.target.wants/getty@tty1.service
	ln -sf /usr/local/bin/itad-tester live-build/config/includes.chroot/usr/local/bin/itad-tester-bin
	# Hook: enable the service at boot.
	mkdir -p live-build/config/hooks/normal
	cp overlays/0001-enable-itad.hook.chroot live-build/config/hooks/normal/

iso: prep
	cd live-build && sudo lb build 2>&1 | tee build.log
	mkdir -p $(OUT_DIR)
	cp live-build/live-image-amd64.hybrid.iso $(OUT_DIR)/$(ISO_NAME)
	sha256sum $(OUT_DIR)/$(ISO_NAME) | tee $(OUT_DIR)/$(ISO_NAME).sha256
	@echo
	@echo "Built: $(OUT_DIR)/$(ISO_NAME)"

# Build the toolchain image. Reruns are fast (Docker layer cache) once the
# apt packages and rustup install have completed once.
docker-image:
	$(DOCKER) build -t $(DOCKER_IMAGE) -f $(DOCKERFILE) $(DOCKER_BUILD_CTX)

# Build the ISO inside the container. --privileged is required because
# debootstrap mounts /proc and /sys inside the chroot; without it lb build
# fails partway through.
iso-docker: docker-image
	$(DOCKER) run --rm --privileged \
		-v $(DOCKER_BUILD_CTX):/build \
		-w /build \
		$(DOCKER_IMAGE) \
		make -C iso iso
	@echo
	@echo "ISO available at: $(OUT_DIR)/$(ISO_NAME)"

clean:
	cd live-build && sudo lb clean --purge || true
	rm -rf $(OUT_DIR) live-build/config live-build/build.log
