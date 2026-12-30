{
  description = "koillection-rs — Rust + Yew (WASM) drop-in replacement for Koillection";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      rust-overlay,
    }:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;

      mkPkgs =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ (import rust-overlay) ];
        };

      mkPackages =
        system:
        let
          pkgs = mkPkgs system;
          lib = pkgs.lib;

          rustToolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [
              "rustfmt"
              "clippy"
            ];
            targets = [ "wasm32-unknown-unknown" ];
          };

          craneLib = (crane.mkLib pkgs).overrideToolchain (_: rustToolchain);

          relativeTo = path: lib.removePrefix (toString ./. + "/") (toString path);

          # Include Cargo files, SQL migrations, and Yew HTML/CSS/font/Trunk files
          src = lib.cleanSourceWith {
            src = ./.;
            filter =
              path: type:
              let
                relPath = relativeTo path;
              in
              (craneLib.filterCargoSources path type)
              || (lib.hasPrefix "migrations" relPath)
              || (lib.hasInfix "/test_videos/" relPath)
              || (lib.hasPrefix "crates/web/fonts/" relPath)
              || (lib.hasSuffix ".html" relPath)
              || (lib.hasSuffix ".css" relPath)
              || (lib.hasSuffix "/github_pages/site/app.js" relPath)
              || (lib.hasSuffix "Trunk.toml" relPath);
          };

          # Server and web get only the files they need, so that an edit in one crate does not build the
          # other one again. The workspace needs both crates, so an empty one stands in for the other. It
          # has no dependencies, so that a change to the other Cargo.toml does not matter either. The
          # Dockerfile does the same.
          standIn = crate: ''
            mkdir -p crates/${crate}/src
            echo "fn main() {}" > crates/${crate}/src/main.rs
            printf '[package]\nname = "koillection-${crate}"\nversion.workspace = true\nedition.workspace = true\n' \
              > crates/${crate}/Cargo.toml
          '';
          serverSrc = lib.cleanSourceWith {
            inherit src;
            filter =
              path: type:
              let
                relPath = relativeTo path;
              in
              !(lib.hasPrefix "crates/web/" relPath)
              # The published website of the Git export uses the same fonts, and a test compares the colours
              || lib.hasPrefix "crates/web/fonts" relPath
              || relPath == "crates/web/styles"
              || relPath == "crates/web/styles/tokens.css";
          };
          webSrc = lib.cleanSourceWith {
            inherit src;
            filter =
              path: type:
              let
                relPath = relativeTo path;
              in
              !(lib.hasPrefix "migrations" relPath)
              && !(lib.hasPrefix "crates/server" relPath);
          };

          commonArgs = {
            strictDeps = true;
            # For AVIF images: dav1d decodes them, and the encoder rav1e needs nasm on x86-64
            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.nasm
            ];
            buildInputs = [ pkgs.dav1d ] ++ lib.optionals pkgs.stdenv.hostPlatform.isDarwin [
              pkgs.libiconv
            ];
          };

          # Backend (native) dependencies & binary
          serverArgs = commonArgs // {
            src = serverSrc;
            postPatch = standIn "web";
          };

          serverCargoArtifacts = craneLib.buildDepsOnly (
            serverArgs
            // {
              pname = "koillection-server-deps";
              cargoExtraArgs = "-p koillection-server";
            }
          );

          koillection-server = craneLib.buildPackage (
            serverArgs
            // {
              pname = "koillection-server";
              cargoArtifacts = serverCargoArtifacts;
              cargoExtraArgs = "-p koillection-server";
              doCheck = true;
              # The git_publisher tests run the git CLI
              nativeCheckInputs = [ pkgs.git ];
            }
          );

          # Frontend (Yew WASM) dependencies & Trunk bundle
          webCommonArgs = commonArgs // {
            src = webSrc;
            postPatch = standIn "server";
          };

          wasmArgs = webCommonArgs // {
            pname = "koillection-web";
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            cargoExtraArgs = "-p koillection-web";
            doCheck = false;
          };

          # Web unit tests run natively: the WASM build below cannot execute them
          webTestArgs = webCommonArgs // {
            pname = "koillection-web-native";
            cargoExtraArgs = "-p koillection-web";
          };

          koillection-web-tests = craneLib.cargoTest (
            webTestArgs
            // {
              cargoArtifacts = craneLib.buildDepsOnly webTestArgs;
            }
          );

          wasmCargoArtifacts = craneLib.buildDepsOnly (
            wasmArgs
            // {
              pname = "koillection-web-deps";
            }
          );

          koillection-web = craneLib.buildTrunkPackage (
            wasmArgs
            // {
              cargoArtifacts = wasmCargoArtifacts;
              trunkIndexPath = "crates/web/index.html";
              wasm-bindgen-cli = pkgs.wasm-bindgen-cli;
              passthru.tests.unit = koillection-web-tests;
              buildPhaseCargoCommand = ''
                (
                  cd crates/web
                  trunk build --release=true index.html
                )
              '';
            }
          );

          # Combined drop-in package containing binary + static WASM dist/
          koillection-rs = pkgs.stdenvNoCC.mkDerivation {
            pname = "koillection-rs";
            version = "0.1.0";
            dontUnpack = true;
            installPhase = ''
              runHook preInstall
              mkdir -p $out/bin $out/share/koillection-rs
              ln -s ${koillection-server}/bin/koillection-server $out/bin/koillection-rs
              ln -s ${koillection-server}/bin/koillection-server $out/bin/koillection-server
              cp -r ${koillection-web} $out/share/koillection-rs/dist
              runHook postInstall
            '';
            meta = with lib; {
              description = "Rust + Yew drop-in replacement for Koillection";
              license = licenses.mit;
              mainProgram = "koillection-rs";
              platforms = platforms.unix;
            };
          };
        in
        {
          inherit
            koillection-server
            koillection-web
            koillection-rs
            ;
          default = koillection-rs;
        };
    in
    {
      packages = forAllSystems mkPackages;

      checks = forAllSystems (
        system:
        let
          pkgs = mkPkgs system;
          pkgSet = self.packages.${system};
          evalNixos =
            settings:
            nixpkgs.lib.nixosSystem {
              inherit system;
              modules = [
                self.nixosModules.default
                {
                  system.stateVersion = "25.05";
                  fileSystems."/" = {
                    device = "nodev";
                    fsType = "ext4";
                  };
                  boot.loader.grub.enable = false;
                  services.koillection-rs = {
                    enable = true;
                    port = 1899;
                    listenAddress = nixpkgs.lib.mkDefault "127.0.0.1";
                    database.createLocally = true;
                  };
                }
                { services.koillection-rs = settings; }
              ];
            };
          failedAssertions =
            eval: map (a: a.message) (builtins.filter (a: !a.assertion) eval.config.assertions);
          # enableChromium was removed: setting it, even to false, must stop the build with an explanation
          nixosRemovedChromiumCheck =
            let
              environmentFile = "/run/secrets/koillection.env";
              build = eval: builtins.tryEval eval.config.system.build.toplevel.drvPath;
              without = evalNixos { inherit environmentFile; };
              isRejected =
                enableChromium:
                let
                  eval = evalNixos { inherit environmentFile enableChromium; };
                  messages = failedAssertions eval;
                in
                builtins.length messages == 1
                && pkgs.lib.hasInfix "koillection-rs never used Chromium" (builtins.head messages)
                && !(build eval).success;
            in
            assert without.config.systemd.services.koillection-rs.serviceConfig.MemoryDenyWriteExecute == true;
            assert (build without).success;
            assert isRejected true;
            assert isRejected false;
            pkgs.runCommand "koillection-rs-nixos-removed-chromium" { } "touch $out";
          nixosModuleCheck =
            let
              eval = evalNixos { environmentFile = "/run/secrets/koillection.env"; };
              dbUrl = eval.config.systemd.services.koillection-rs.environment.DATABASE_URL or "";
            in
            assert failedAssertions eval == [ ];
            assert eval.config.services.koillection-rs.database.useSocket == true;
            assert dbUrl == "postgresql:///koillection?host=/run/postgresql";
            pkgs.runCommand "koillection-rs-nixos-module-eval" { } "touch $out";
          nixosTrustedProxiesCheck =
            let
              trusted =
                settings:
                let
                  eval = evalNixos ({ environmentFile = "/run/secrets/koillection.env"; } // settings);
                in
                eval.config.systemd.services.koillection-rs.environment.TRUSTED_PROXIES or null;
              nginx = {
                enable = true;
                hostName = "collections.example.com";
              };
            in
            assert trusted { } == null;
            assert trusted { trustedProxies = [ "10.0.5.2" ]; } == "10.0.5.2";
            assert trusted { inherit nginx; } == "127.0.0.1,::1";
            assert
              trusted {
                inherit nginx;
                listenAddress = "0.0.0.0";
              } == "127.0.0.1,::1";
            assert
              trusted {
                inherit nginx;
                listenAddress = "10.0.5.1";
              } == "127.0.0.1,::1,10.0.5.1";
            assert
              trusted {
                inherit nginx;
                trustedProxies = [ "10.0.5.2" ];
              } == "127.0.0.1,::1,10.0.5.2";
            pkgs.runCommand "koillection-rs-nixos-trusted-proxies" { } "touch $out";
          # The system build must fail when no APP_SECRET is configured, and only then
          nixosAppSecretCheck =
            let
              withoutSecret = evalNixos { };
              withSecretFile = evalNixos { appSecretFile = "/run/secrets/koillection-app-secret"; };
              messages = failedAssertions withoutSecret;
              build = eval: builtins.tryEval eval.config.system.build.toplevel.drvPath;
            in
            assert builtins.length messages == 1;
            assert pkgs.lib.hasInfix "needs an APP_SECRET" (builtins.head messages);
            assert !(build withoutSecret).success;
            assert failedAssertions withSecretFile == [ ];
            assert (build withSecretFile).success;
            pkgs.runCommand "koillection-rs-nixos-app-secret" { } "touch $out";
        in
        {
          koillection-server = pkgSet.koillection-server;
          koillection-web = pkgSet.koillection-web;
          koillection-web-tests = pkgSet.koillection-web.tests.unit;
        }
        // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          nixos-removed-chromium = nixosRemovedChromiumCheck;
          nixos-module-eval = nixosModuleCheck;
          nixos-app-secret = nixosAppSecretCheck;
          nixos-trusted-proxies = nixosTrustedProxiesCheck;
        }
      );

      overlays.default = final: _prev: {
        koillection-rs = self.packages.${final.stdenv.hostPlatform.system}.default;
      };

      nixosModules = {
        koillection-rs = import ./nix/module.nix self;
        default = self.nixosModules.koillection-rs;
      };

      devShells = forAllSystems (
        system:
        let
          pkgs = mkPkgs system;
          rustToolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [
              "rustfmt"
              "clippy"
              "rust-src"
            ];
            targets = [ "wasm32-unknown-unknown" ];
          };
        in
        {
          default = pkgs.mkShell {
            packages = [
              rustToolchain
              pkgs.trunk
              pkgs.wasm-bindgen-cli
              pkgs.just
              pkgs.cargo-nextest
              pkgs.pkg-config
              pkgs.nasm
              pkgs.postgresql
            ];
            buildInputs = [ pkgs.dav1d ];
            # The server refuses to start without APP_SECRET. This value is for development only.
            shellHook = ''
              export APP_SECRET="''${APP_SECRET:-koillection-local-development}"
            '';
          };
        }
      );
    };
}
