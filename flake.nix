{
  description = "aquarium-controller: JS/PCB tooling (the ESP firmware toolchain stays with espup)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in {
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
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
          '';
        };
      });
    };
}
