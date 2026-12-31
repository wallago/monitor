{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    naersk.url = "github:nix-community/naersk";
    rust-overlay.url = "github:oxalica/rust-overlay";
  };

  outputs =
    inputs:
    inputs.flake-utils.lib.eachSystem
      [
        "x86_64-linux"
        "aarch64-linux"
      ]
      (
        system:
        let
          overlays = [
            (import inputs.rust-overlay)
            # Its issue520 test expects cargo's pre-1.100 build-dir layout. Drop this
            # once nixos-unstable has the skip: https://github.com/NixOS/nixpkgs/issues/607195
            (_: prev: {
              cargo-llvm-cov = prev.cargo-llvm-cov.overrideAttrs (old: {
                checkFlags = old.checkFlags ++ [ "--skip=issue520" ];
              });
            })
          ];
          pkgs = import inputs.nixpkgs {
            inherit system overlays;
            config.allowUnfree = true;
          };

          # ── Toolchain ─────────────────────────────────────────────
          rust = pkgs.rust-bin.nightly.latest.default.override {
            extensions = [
              "llvm-tools-preview"
              "rust-src"
            ];
          };

          naersk' = pkgs.callPackage inputs.naersk {
            cargo = rust;
            rustc = rust;
          };

          # ── Build helper ──────────────────────────────────────────
          buildServer =
            { release }:
            pkgs.callPackage ./nix/package.nix {
              inherit naersk' release;
              src = ./.;
            };

          # ── Tooling shared ────────────────────────────────────────
          ciTools = with pkgs; [
            just
            statix
            deadnix
            supabase-cli
            rust
            taplo
            cargo-machete
            cargo-deny
            cargo-audit
            cargo-llvm-cov
            nodejs_24
            pnpm
            cargo-tauri
            # What the desktop webview links against.
            pkg-config
            webkitgtk_4_1
            libsoup_3
            openssl
            editorconfig-checker
            typos
            lychee
            committed
            actionlint
          ];
          devTools = with pkgs; [
            rust-analyzer
            git-cliff
            gh
            cargo-edit
          ];
        in
        {
          # ── Packages ────────────────────────────────────────────
          packages = rec {
            monitor = buildServer { release = true; };
            monitor-debug = buildServer { release = false; };
            default = monitor;
          };

          # ── Checks (nix flake check) ───────────────────────────
          checks = {
            build = inputs.self.packages.${system}.monitor-debug;
            # The systemd unit the NixOS module writes, for a host that enables it
            # with Headscale next to it, saves its history to Supabase, reads power,
            # checks a service and sends alerts to ntfy.
            # The unit loads the key and the ntfy token as credentials and the
            # config points there.
            nixos-module =
              let
                unit =
                  (inputs.nixpkgs.lib.nixosSystem {
                    inherit system;
                    modules = [
                      inputs.self.nixosModules.default
                      {
                        boot.isContainer = true;
                        system.stateVersion = "26.05";
                        services.headscale.enable = true;
                        services.monitor = {
                          enable = true;
                          firewallInterfaces = [ "wg0" ];
                          readPower = true;
                          settings = {
                            supabase = {
                              url = "https://example.supabase.co";
                              key_file = "/run/secrets/monitor-supabase-key";
                            };
                            services.checks.attic.unit = "atticd.service";
                            ntfy = {
                              url = "http://10.100.0.5:5507";
                              topic = "monitor";
                              token_file = "/run/secrets/monitor-ntfy-token";
                            };
                          };
                        };
                      }
                    ];
                  }).config.systemd.units."monitor.service".unit;
              in
              pkgs.runCommand "monitor-unit-loads-the-supabase-key" { } ''
                grep -q 'LoadCredential=supabase-key:/run/secrets/monitor-supabase-key' ${unit}/monitor.service
                config=$(grep -o '/nix/store/[^ ]*-monitor.toml' ${unit}/monitor.service)
                grep -q 'key_file = "/run/credentials/monitor.service/supabase-key"' "$config"
                grep -q 'LoadCredential=ntfy-token:/run/secrets/monitor-ntfy-token' ${unit}/monitor.service
                grep -q 'token_file = "/run/credentials/monitor.service/ntfy-token"' "$config"
                grep -q 'SupplementaryGroups=monitor-power' ${unit}/monitor.service
                grep -q 'unit = "atticd.service"' "$config"
                grep -q 'systemctl = "/nix/store/.*/bin/systemctl"' "$config"
                cp -r ${unit} $out
              '';
            # An agent's unit: its own service, the token handed over as a
            # credential, and the config naming the server and that credential.
            nixos-module-agent =
              let
                unit =
                  (inputs.nixpkgs.lib.nixosSystem {
                    inherit system;
                    modules = [
                      inputs.self.nixosModules.default
                      {
                        boot.isContainer = true;
                        system.stateVersion = "26.05";
                        services.monitor = {
                          readPower = true;
                          agent = {
                            enable = true;
                            url = "http://10.100.0.1:5506";
                            tokenFile = "/run/secrets/monitor-agent-token";
                            settings.resources.mounts = [ "/nix" ];
                            settings.media.radarr = {
                              url = "http://127.0.0.1:7878";
                              key_file = "/run/secrets/radarr-key";
                            };
                          };
                        };
                      }
                    ];
                  }).config.systemd.units."monitor-agent.service".unit;
              in
              pkgs.runCommand "monitor-agent-unit-loads-its-token" { } ''
                grep -q 'LoadCredential=token:/run/secrets/monitor-agent-token' ${unit}/monitor-agent.service
                grep -q 'LoadCredential=radarr-key:/run/secrets/radarr-key' ${unit}/monitor-agent.service
                grep -q 'SupplementaryGroups=monitor-power' ${unit}/monitor-agent.service
                config=$(grep -o '/nix/store/[^ ]*-monitor-agent.toml' ${unit}/monitor-agent.service)
                grep -q 'token_file = "/run/credentials/monitor-agent.service/token"' "$config"
                grep -q 'url = "http://10.100.0.1:5506"' "$config"
                grep -q '"/nix"' "$config"
                grep -q 'key_file = "/run/credentials/monitor-agent.service/radarr-key"' "$config"
                grep -q 'systemctl = "/nix/store/.*/bin/systemctl"' "$config"
                cp -r ${unit} $out
              '';
            # Without Supabase, the config file has no `[supabase]` table at
            # all: an empty one stops the server.
            nixos-module-without-supabase =
              let
                host = inputs.nixpkgs.lib.nixosSystem {
                  inherit system;
                  modules = [
                    inputs.self.nixosModules.default
                    {
                      boot.isContainer = true;
                      system.stateVersion = "26.05";
                      services.monitor.enable = true;
                    }
                  ];
                };
              in
              assert !(host.config.services.monitor.settings ? supabase);
              host.config.systemd.units."monitor.service".unit;
          };

          devShells = {
            # ── Dev Shell (nix develop) ────────────────────────────
            default =
              let
                banner = pkgs.writeShellApplication {
                  name = "project-banner";
                  runtimeInputs = with pkgs; [
                    gum
                    jq
                    git
                    coreutils
                    findutils
                  ];
                  text = ''
                    export CLICOLOR_FORCE=1
                    cd "$(git rev-parse --show-toplevel)"

                    created=$(git log --reverse --format=%as | sed -n 1p)
                    updated=$(git log -1 --format=%cr)
                    commits=$(git rev-list --count HEAD)
                    nixpkgs=$(date -d @"$(jq -r .nodes.nixpkgs.locked.lastModified flake.lock)" +%F)

                    title=$(gum style --foreground 111 --bold 'monitor')
                    desc=$(gum style --foreground 244 --italic "Self-hosted service to monitor home network, devices and homelab from anywhere.")
                    keys=$(gum style --foreground 80 --align right --padding "0 2 0 0" \
                      created updated commits nixpkgs)
                    vals=$(gum style --foreground 255 \
                      "$created" "$updated" "$commits" "$nixpkgs")

                    header=$(gum join --vertical --align center "$title" "" "$desc")

                    body=$(gum join --vertical --align center \
                      "$header" "" "$(gum join --horizontal "$keys" "$vals")")

                    gum style --border double --border-foreground 111 \
                      --margin "1 2" --padding "1 4" "$body"
                  '';
                };
              in
              pkgs.mkShell {
                PROJECT_BANNER = pkgs.lib.getExe banner;
                buildInputs = ciTools ++ devTools;
              };

            # ── CI Shell (nix develop .#ci) ────────────────────────
            # Lean: just the toolchain + checks, no editor/claude/shellHook.
            ci = pkgs.mkShell {
              buildInputs = ciTools;
            };

            # ── Android Shell (nix develop .#android) ──────────────
            # The CI tools plus the Android SDK and NDK, a JDK and the arm64 Rust
            # target: what `just apk` builds with. Its own nixpkgs, the only one
            # accepting the Android SDK licence. Versions are the ones the Tauri
            # CLI's Android project asks for.
            android =
              let
                androidPkgs = import inputs.nixpkgs {
                  inherit system overlays;
                  config = {
                    allowUnfree = true;
                    android_sdk.accept_license = true;
                  };
                };
                buildTools = "36.0.0";
                ndk = "29.0.14206865";
                android = androidPkgs.androidenv.composeAndroidPackages {
                  # 36: what Tauri's own Android library and its plugins compile against.
                  platformVersions = [
                    "36"
                    "37.0"
                  ];
                  buildToolsVersions = [ buildTools ];
                  includeNDK = true;
                  ndkVersions = [ ndk ];
                };
                sdk = "${android.androidsdk}/libexec/android-sdk";
                rustAndroid = pkgs.rust-bin.nightly.latest.default.override {
                  targets = [ "aarch64-linux-android" ];
                };
              in
              pkgs.mkShell {
                ANDROID_HOME = sdk;
                # GitHub runners set it to their own SDK; Gradle fails when the two differ.
                ANDROID_SDK_ROOT = sdk;
                NDK_HOME = "${sdk}/ndk/${ndk}";
                JAVA_HOME = pkgs.jdk17.home;
                # Gradle's own aapt2 is a generic Linux binary, which NixOS can't run.
                GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdk}/build-tools/${buildTools}/aapt2";
                # First, so its `cargo` and `rustc` win over the CI shell's.
                buildInputs = [
                  rustAndroid
                  pkgs.jdk17
                ]
                ++ ciTools;
                # zipalign and apksigner.
                shellHook = ''
                  export PATH="${sdk}/build-tools/${buildTools}:$PATH"
                '';
              };
          };
        }
      )
    // {
      # ── NixOS module (services.monitor) ──────────────────────────
      nixosModules.default = import ./nix/nixos-module.nix inputs.self;
    };
}
