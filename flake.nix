{
  description = "Typed keyboard-first modal GUI framework for GPUI";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      linuxSystems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      systems = linuxSystems ++ [ "aarch64-darwin" ];

      pkgsFor =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ (import rust-overlay) ];
        };
      forSystems = names: f: lib.genAttrs names (system: f (pkgsFor system));

      # gpui-macros 0.3.0 uses str::trim_prefix, stabilized in Rust 1.100.0.
      rustToolchain =
        pkgs:
        pkgs.rust-bin.stable."1.100.0".default.override {
          extensions = [
            "rust-src"
            "rust-analyzer"
            "clippy"
            "rustfmt"
          ];
        };

      gpuiLinuxLibs =
        pkgs:
        lib.optionals pkgs.stdenv.hostPlatform.isLinux [
          pkgs.wayland
          pkgs.libxkbcommon
          pkgs.libxcb
          pkgs.vulkan-loader
          pkgs.fontconfig
          pkgs.freetype
          pkgs.expat
        ];

      sableDemo =
        pkgs:
        let
          toolchain = rustToolchain pkgs;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
          libs = gpuiLinuxLibs pkgs;
        in
        rustPlatform.buildRustPackage {
          pname = "sable-demo";
          version = "0.1.0";
          src = lib.cleanSource self;
          cargoLock = {
            lockFile = ./Cargo.lock;
            outputHashes."vim-engine-rs-0.1.0" = "sha256-10pf1uJWTp4j9SCo44SgXkN6ucGz5SAjtrXZHY2dZe0=";
          };

          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.makeWrapper
          ];
          buildInputs = libs ++ [ pkgs.zlib ];

          cargoBuildFlags = [
            "--package"
            "sable-demo"
          ];
          cargoTestFlags = [
            "--workspace"
            "--features"
            "sable/testkit"
          ];

          postFixup = ''
            wrapProgram $out/bin/sable-demo --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath libs}
          '';

          meta = {
            description = "Four-screen reference application for the sable modal GUI framework";
            homepage = "https://github.com/jlavelle/sable";
            license = lib.licenses.mit;
            mainProgram = "sable-demo";
            platforms = lib.platforms.linux;
          };
        };
      sableDrive =
        pkgs:
        pkgs.runCommand "sable-drive"
          {
            nativeBuildInputs = [ pkgs.makeWrapper ];
            meta = {
              description = "Headless Sway visual and state-invariant driver for sable applications";
              homepage = "https://github.com/jlavelle/sable";
              license = lib.licenses.mit;
              mainProgram = "sable-drive";
              platforms = lib.platforms.linux;
            };
          }
          ''
            install -Dm755 ${./scripts/sable-drive} $out/bin/sable-drive
            install -Dm644 ${./scripts/sable_pointer.py} $out/bin/sable_pointer.py
            wrapProgram $out/bin/sable-drive --prefix PATH : ${lib.makeBinPath [ pkgs.python3 ]}
          '';
      sableFeedback =
        pkgs:
        pkgs.runCommand "sable-feedback"
          {
            nativeBuildInputs = [ pkgs.makeWrapper ];
            meta = {
              description = "Reads and resolves the notes that F8 saves in sable applications";
              homepage = "https://github.com/jlavelle/sable";
              license = lib.licenses.mit;
              mainProgram = "sable-feedback";
              platforms = lib.platforms.linux;
            };
          }
          ''
            install -Dm755 ${./scripts/sable-feedback} $out/bin/sable-feedback
            wrapProgram $out/bin/sable-feedback --prefix PATH : ${lib.makeBinPath [ pkgs.python3 ]}
          '';
    in
    {
      packages = forSystems linuxSystems (pkgs: {
        default = sableDemo pkgs;
        sable-demo = sableDemo pkgs;
        sable-drive = sableDrive pkgs;
        sable-feedback = sableFeedback pkgs;
      });

      apps = forSystems linuxSystems (pkgs: {
        sable-drive = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.sable-drive}/bin/sable-drive";
        };
      });

      checks = forSystems linuxSystems (pkgs: {
        sable-demo = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        fmt = pkgs.runCommand "sable-fmt" { nativeBuildInputs = [ (rustToolchain pkgs) ]; } ''
          cd ${self}
          cargo fmt --all -- --check
          touch $out
        '';
      });

      devShells = forSystems systems (
        pkgs:
        let
          linuxLibs = gpuiLinuxLibs pkgs;
        in
        {
          default = pkgs.mkShell {
            packages = [
              (rustToolchain pkgs)
              pkgs.pkg-config
              pkgs.zlib
              (pkgs.python3.withPackages (ps: [ ps.pillow ]))
              pkgs.ripgrep
              pkgs.nixfmt
            ]
            ++ linuxLibs
            ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              pkgs.sway
              pkgs.grim
              pkgs.wl-clipboard
              pkgs.wtype
            ];

            env = {
              # Static faces for a reproducible weight and figure comparison.
              SABLE_EXAMPLE_LATO = "${pkgs.lato}/share/fonts/lato";
            }
            // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              LD_LIBRARY_PATH = lib.makeLibraryPath linuxLibs;
            };
          };
        }
      );

      formatter = forSystems systems (pkgs: pkgs.nixfmt-tree);
    };
}
