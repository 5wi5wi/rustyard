{
  description = "Rustyard: the app store for applications written in Rust";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      # nixpkgs no longer builds for Intel Macs; they have the Homebrew cask.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        rustyard = pkgs.callPackage ./nix/package.nix { };
        default = rustyard;
      });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.rustyard;
          meta.description = "Open Rustyard, or run its command line when given arguments";
        };
      });

      overlays.default = final: _prev: {
        rustyard = final.callPackage ./nix/package.nix { };
      };

      devShells = forAllSystems (
        pkgs:
        let
          rustyard = self.packages.${pkgs.stdenv.hostPlatform.system}.rustyard;
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ rustyard ];
            packages = [
              pkgs.clippy
              pkgs.rustfmt
            ];
            # `cargo run` builds are not patched like the package is.
            env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              LD_LIBRARY_PATH = lib.makeLibraryPath rustyard.runtimeLibs;
            };
          };
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
