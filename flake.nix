{
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-26.11";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = {
    nixpkgs,
    flake-utils,
    ...
  }:
    flake-utils.lib.eachDefaultSystem (system: let
      pkgs = import nixpkgs {inherit system;};

      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);

      package = pkgs.rustPlatform.buildRustPackage {
        pname = "shdn";
        src = ./.;
        version = cargoToml.package.version;
        nativeBuildInputs = [ pkgs.pkg-config ];
        buildInputs = [ pkgs.oniguruma pkgs.aws-lc ];
        PKG_CONFIG_PATH = "${pkgs.oniguruma}/lib/pkgconfig:${pkgs.aws-lc}/lib/pkgconfig";
        doCheck = false;
        cargoBuildFlags = [ "--bin" "shdn" ];
        cargoLock.lockFile = ./Cargo.lock;
      };
    in {
      packages.default = package;
      apps.default = {
        type = "app";
        program = "${package}/bin/shdn";
      };

      devShells.default = pkgs.mkShell {
        packages = [
          pkgs.cargo
          pkgs.rustc
          pkgs.rustfmt
          pkgs.clippy
          pkgs.rust-analyzer

          pkgs.python3
          pkgs.cargo-release

          (pkgs.writeShellScriptBin "ci" ''
            set -euo pipefail
            cargo fmt --all -- --check --color always
            cargo clippy --all-features --workspace --all-targets -- -D warnings
            cargo test --all-features --workspace
          '')
        ];
      };
    });
}
