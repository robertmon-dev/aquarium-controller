{
  description = "aquarium-controller: firmware, core, contract, API client, web, mobile and PCB tooling";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            pkgs.rustup
            pkgs.espup
            pkgs.espflash
            pkgs.ldproxy
            pkgs.cargo-watch

            pkgs.python312
            pkgs.cmake
            pkgs.ninja
            pkgs.ccache
            pkgs.gperf
            pkgs.flex
            pkgs.bison
            pkgs.dfu-util
            pkgs.pkg-config
            pkgs.clang
            pkgs.gcc
            pkgs.openssl
            pkgs.libusb1
            pkgs.udev
            pkgs.git
            pkgs.curl
            pkgs.unzip
            pkgs.xz
            pkgs.jq
            pkgs.kubectl
            pkgs.kustomize
            pkgs.kubeconform
            pkgs.k3d
            pkgs.gh

            pkgs.nodejs_22
            pkgs.corepack
            pkgs.bun

            pkgs.gnumake
          ];

          shellHook = ''
            export COREPACK_HOME="$PWD/.direnv/corepack"
            export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
            mkdir -p "$COREPACK_HOME/bin"
            corepack enable --install-directory "$COREPACK_HOME/bin"
            export PATH="$COREPACK_HOME/bin:$PATH"
          '' + pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath [ pkgs.stdenv.cc.cc.lib pkgs.zlib ]}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
          '' + ''

            if [ -f "$HOME/export-esp.sh" ]; then
              . "$HOME/export-esp.sh" >/dev/null 2>&1
            elif ! rustup toolchain list 2>/dev/null | grep -q '^esp'; then
              echo "aquarium-controller: the Xtensa toolchain is missing - run: espup install" >&2
            fi
          '';
        };
      });
    };
}
