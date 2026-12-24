{
  inputs = {
    naersk.url = "github:nix-community/naersk/master";
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    nixpkgs-master.url = "github:NixOS/nixpkgs/master";
    utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, nixpkgs-master, utils, naersk }:
    utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };
        pkgs-master = import nixpkgs-master { inherit system; };
        naersk-lib = pkgs.callPackage naersk {
          cargo = pkgs-master.cargo;
          rustc = pkgs-master.rustc;
        };
      in
      {
        defaultPackage = naersk-lib.buildPackage ./.;
        devShell = with pkgs; mkShell {
          buildInputs = [
            # languages
            pkgs-master.cargo
            pkgs-master.rustc
            pkgs-master.rustfmt
            pre-commit
            pkgs-master.rustPackages.clippy
            pkgs-master.rust-analyzer

            # tools
            pkg-config
            sqlite
            openssl
            d2
            inkscape
            ffmpeg
            pkgs-master.yt-dlp
            pkgs-master.scdl

            # utilities
            id3v2
            glibcLocales
            git-cliff

            # ai
            pkgs-master.opencode
            pkgs-master.rtk

          ];

          RUST_SRC_PATH = pkgs-master.rustPlatform.rustLibSrc;
          PKG_CONFIG_PATH = "${pkgs.openssl.dev}/lib/pkgconfig";
          LOCALE_ARCHIVE = "${pkgs.glibcLocales}/lib/locale/locale-archive";

          shellHook = ''
            # export TEMPDIR="$(mktemp -d /tmp/nix-shell-XXXXXX)"
            export PATH=$HOME/.cargo/bin:$PATH

            if [[ ! -d data ]]; then
              mkdir -p ./data
              if [[ ! -f ./data/soundome.db ]]; then
                cargo install diesel_cli --no-default-features --features sqlite
                diesel setup
                diesel migration run
              fi
            fi

            # export PATH="/home/coder/.local/bin:$PATH"

            # if ! (echo >/dev/tcp/127.0.0.1/1080) 2>/dev/null; then
            #   ssh -C -N -D 1080 vps.public >/dev/null 2>&1 &
            # fi
          '';
        };
      }
    );
}
