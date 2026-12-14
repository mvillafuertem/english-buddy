{
  description = "English Buddy: multilingual writing assistant and language-learning platform";

  inputs.nixpkgs.url = "github:nixos/nixpkgs/nixpkgs-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "aarch64-darwin"
        "x86_64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      # Only the files the Rust build needs, so doc edits do not rebuild it.
      rustSrc =
        pkgs:
        pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./crates
            ./apps
            ./deny.toml
          ];
        };

      # nixpkgs' cargo hook links system libraries instead of vendored C:
      # aws-lc for rustls (post-quantum key exchange) and SQLite (>= 3.54.0,
      # which carries the CVE-2026-119375 fix; see security/DEPENDENCY_AUDIT.md).
      systemLibs = pkgs: {
        buildInputs = [
          pkgs.aws-lc
          pkgs.sqlite
        ];
        env = {
          AWS_LC_SYS_USE_SYSTEM = "1";
          AWS_LC_SYS_SYSTEM_DIR = "${pkgs.symlinkJoin {
            name = "aws-lc-joined";
            paths = [
              pkgs.aws-lc
              (pkgs.lib.getDev pkgs.aws-lc)
            ];
          }}";
        };
      };

      ebuddyFor =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "ebuddy";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
          src = rustSrc pkgs;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [
            "-p"
            "ebuddy"
          ];
          inherit (systemLibs pkgs) buildInputs env;
          meta = {
            description = "English Buddy core and CLI";
            license = with pkgs.lib.licenses; [
              mit
              asl20
            ];
            mainProgram = "ebuddy";
          };
        };
    in
    {
      packages = forAll (pkgs: rec {
        ebuddy = ebuddyFor pkgs;

        # The Claude Code mod, with the store path of `ebuddy` baked in so the
        # mod never resolves a binary from $PATH.
        claude-code-mod = pkgs.runCommand "english-buddy-claude-code-mod" { } ''
          cp -r ${./adapters/claude-code} $out
          chmod -R u+w $out
          rm -rf $out/node_modules $out/tests
          substituteInPlace $out/hooks/binary.ts \
            --replace-fail '@EBUDDY_BIN@' '${ebuddy}/bin/ebuddy'
        '';

        default = ebuddy;
      });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            cargo-audit
            cargo-deny
            cargo-cyclonedx
            nodejs_24
            typescript
            sqlite
            osv-scanner
            gitleaks
            nixfmt
          ];
          RUST_BACKTRACE = "1";
        };
      });

      checks = forAll (
        pkgs:
        let
          src = rustSrc pkgs;
          vendor = pkgs.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
          cargoCheck =
            name: cmd:
            pkgs.stdenv.mkDerivation {
              inherit name src;
              inherit (systemLibs pkgs) buildInputs env;
              cargoDeps = vendor;
              nativeBuildInputs = with pkgs; [
                rustPlatform.cargoSetupHook
                cargo
                rustc
                clippy
                rustfmt
              ];
              buildPhase = cmd;
              installPhase = "touch $out";
            };
        in
        {
          ebuddy = self.packages.${pkgs.system}.ebuddy;
          clippy = cargoCheck "clippy" "cargo clippy --workspace --all-targets --offline -- -D warnings";
          fmt = cargoCheck "fmt" "cargo fmt --all --check";
        }
      );

      formatter = forAll (pkgs: pkgs.nixfmt);
    };
}
