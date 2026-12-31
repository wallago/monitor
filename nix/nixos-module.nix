# `services.monitor`: runs the server as a systemd service, with what it needs
# to read the personal (WireGuard) and external (Headscale) networks.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.monitor;
  settingsFormat = pkgs.formats.toml { };
  # `settings.supabase.key_file`, such as a sops secret, readable by root only.
  supabaseKeyFile = cfg.settings.supabase.key_file or null;
  # Where the service finds it: systemd reads the file as root and hands it
  # to the service, which runs as a dynamic user and couldn't read it itself.
  supabaseCredential = "/run/credentials/monitor.service/supabase-key";
  # `settings.ntfy.token_file`, handed over the same way.
  ntfyTokenFile = cfg.settings.ntfy.token_file or null;
  ntfyCredential = "/run/credentials/monitor.service/ntfy-token";
  configFile = settingsFormat.generate "monitor.toml" (
    lib.foldl' lib.recursiveUpdate cfg.settings [
      (lib.optionalAttrs (supabaseKeyFile != null) { supabase.key_file = supabaseCredential; })
      (lib.optionalAttrs (ntfyTokenFile != null) { ntfy.token_file = ntfyCredential; })
    ]
  );
  headscale = config.services.headscale;
  inherit (cfg) agent;
  # Where the agent service finds its token, handed over like the Supabase key.
  agentCredential = "/run/credentials/monitor-agent.service/token";
  # `agent.settings.media.<app>.key_file`, by app, handed over the same way.
  mediaKeyFiles = lib.mapAttrs (_: app: app.key_file) (
    lib.filterAttrs (_: app: lib.isAttrs app && app ? key_file) (agent.settings.media or { })
  );
  agentConfigFile = settingsFormat.generate "monitor-agent.toml" (
    lib.foldl' lib.recursiveUpdate agent.settings [
      {
        agent = {
          inherit (agent) url;
          token_file = agentCredential;
        };
      }
      (lib.optionalAttrs (mediaKeyFiles != { }) {
        media = lib.mapAttrs (name: _: {
          key_file = "/run/credentials/monitor-agent.service/${name}-key";
        }) mediaKeyFiles;
      })
    ]
  );
  # Reads the state of the units `settings.services.checks` lists, over D-Bus,
  # which any user may do.
  systemctl = lib.getExe' config.systemd.package "systemctl";
  # Options every service of the module runs with.
  hardening = {
    Restart = "on-failure";
    DynamicUser = true;
    NoNewPrivileges = true;
    ProtectSystem = "strict";
    ProtectHome = true;
    PrivateTmp = true;
    PrivateDevices = true;
    ProtectKernelTunables = true;
    ProtectKernelModules = true;
    ProtectControlGroups = true;
    RestrictNamespaces = true;
    LockPersonality = true;
    RestrictRealtime = true;
    SystemCallArchitectures = "native";
  };
  # `-v` repeated `verbose` times.
  verbosity = lib.optional (cfg.verbose > 0) "-${lib.strings.replicate cfg.verbose "v"}";
in
{
  options.services.monitor = {
    enable = lib.mkEnableOption "the monitor server";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "monitor.packages.\${system}.default";
      description = "The monitor server package.";
    };

    settings = lib.mkOption {
      inherit (settingsFormat) type;
      default = { };
      example = lib.literalExpression ''
        {
          server.port = 3000;
          wireguard.interface = "wg0";
          wireguard.peers.squid = "<public key>";
          services.checks.attic = {
            unit = "atticd.service";
            url = "http://127.0.0.1:8080/";
          };
          supabase = {
            url = "https://<ref>.supabase.co";
            key_file = config.sops.secrets.monitor-supabase-key.path;
          };
          ntfy = {
            url = "https://ntfy.example.com";
            topic = "monitor";
            token_file = config.sops.secrets.monitor-ntfy-token.path;
          };
        }
      '';
      description = ''
        Written to the server's `config.toml`; see `apps/server/config.example.toml`.
        Every key is optional: an omitted one keeps the built-in default.
        `supabase.key_file` and `ntfy.token_file` are handed to the service as
        systemd credentials, so they can stay readable by root only.
      '';
    };

    verbose = lib.mkOption {
      type = lib.types.ints.between 0 3;
      default = 1;
      example = 2;
      description = "Log verbosity, passed as repeated `-v`: 0 warnings, 1 info, 2 debug, 3 traces.";
    };

    readPower = lib.mkOption {
      type = lib.types.bool;
      default = false;
      example = true;
      description = ''
        Let the server, or the agent, read Intel RAPL energy counters, so the
        Resources page shows CPU package and iGPU power. They are root-only by
        default: a udev rule opens them to a `monitor-power` group the service joins.
      '';
    };

    firewallInterfaces = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "wg0" ];
      description = "Interfaces the server's port is opened on, such as the personal network's.";
    };

    agent = {
      enable = lib.mkEnableOption ''
        the monitor agent: sends this machine's resources to a monitor server
        elsewhere, which shows them next to its own. The server lists the
        host, with the SHA-256 of its token, in `settings.resources.agents`
      '';

      url = lib.mkOption {
        type = lib.types.str;
        example = "http://10.100.0.1:5506";
        description = "The monitor server's address, over the personal network or its public URL.";
      };

      tokenFile = lib.mkOption {
        type = lib.types.str;
        example = lib.literalExpression "config.sops.secrets.monitor-agent-token.path";
        description = ''
          File holding this host's token, such as a sops secret readable by
          root only: systemd hands it to the agent as a credential. The
          server's `settings.resources.agents.<host>` holds its SHA-256
          (`printf %s "$token" | sha256sum`).
        '';
      };

      settings = lib.mkOption {
        inherit (settingsFormat) type;
        default = { };
        example = lib.literalExpression ''
          {
            resources.mounts = [ "/" "/nix" ];
            services.checks.todo.unit = "todo.service";
            agent.push_secs = 30;
            media = {
              drive = "/data";
              radarr = {
                url = "http://127.0.0.1:7878";
                key_file = config.sops.secrets.radarr-key.path;
              };
            };
          }
        '';
        description = ''
          Written to the agent's `config.toml`, next to `agent.url` and its
          token; see `apps/server/config.example.toml`. The `key_file` of each
          `media` app is handed over as a systemd credential, so it can stay
          readable by root only.
        '';
      };
    };
  };

  config = lib.mkMerge [
    (lib.mkIf cfg.readPower {
      users.groups.monitor-power = { };

      # Every RAPL zone's counter, as it appears (udev replays them at boot).
      services.udev.extraRules = ''
        ACTION=="add", SUBSYSTEM=="powercap", KERNEL=="intel-rapl:*", RUN+="${pkgs.coreutils}/bin/chgrp monitor-power /sys%p/energy_uj", RUN+="${pkgs.coreutils}/bin/chmod g+r /sys%p/energy_uj"
      '';
    })

    (lib.mkIf agent.enable {
      # Absolute path: the agent doesn't rely on its PATH to find it.
      services.monitor.agent.settings.services.systemctl = lib.mkDefault systemctl;

      systemd.services.monitor-agent = {
        description = "monitor agent";
        wantedBy = [ "multi-user.target" ];
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        serviceConfig = hardening // {
          ExecStart = lib.escapeShellArgs (
            [
              (lib.getExe cfg.package)
              "--config"
              agentConfigFile
            ]
            ++ verbosity
          );
          LoadCredential = [
            "token:${agent.tokenFile}"
          ]
          ++ lib.mapAttrsToList (name: file: "${name}-key:${toString file}") mediaKeyFiles;
          SupplementaryGroups = lib.optional cfg.readPower "monitor-power";
          # A server that can't be reached is retried by the agent itself.
          RestartSec = 10;
        };
      };
    })

    (lib.mkIf cfg.enable {
      services.monitor.settings = {
        server.port = lib.mkDefault 3000;
        # Absolute paths: the service doesn't rely on its PATH to find them.
        wireguard.command = lib.mkDefault (lib.getExe' pkgs.wireguard-tools "wg");
        services.systemctl = lib.mkDefault systemctl;
        headscale.command = lib.mkIf headscale.enable (lib.mkDefault (lib.getExe headscale.package));
      };

      assertions = [
        {
          assertion = !(cfg.settings ? supabase) || (cfg.settings.supabase ? url && supabaseKeyFile != null);
          message = "services.monitor.settings.supabase needs both `url` and `key_file`.";
        }
        {
          assertion = !(cfg.settings ? ntfy) || (cfg.settings.ntfy ? url && cfg.settings.ntfy ? topic);
          message = "services.monitor.settings.ntfy needs both `url` and `topic`.";
        }
      ];

      networking.firewall.interfaces = lib.genAttrs cfg.firewallInterfaces (_: {
        allowedTCPPorts = [ cfg.settings.server.port ];
      });

      systemd.services.monitor = {
        description = "monitor server";
        wantedBy = [ "multi-user.target" ];
        after = [ "network-online.target" ] ++ lib.optional headscale.enable "headscale.service";
        wants = [ "network-online.target" ];
        serviceConfig = hardening // {
          ExecStart = lib.escapeShellArgs (
            [
              (lib.getExe cfg.package)
              "--config"
              configFile
            ]
            ++ verbosity
          );
          LoadCredential =
            lib.optional (supabaseKeyFile != null) "supabase-key:${toString supabaseKeyFile}"
            ++ lib.optional (ntfyTokenFile != null) "ntfy-token:${toString ntfyTokenFile}";
          # `wg show` reads the interface over netlink, which needs CAP_NET_ADMIN.
          AmbientCapabilities = [ "CAP_NET_ADMIN" ];
          CapabilityBoundingSet = [ "CAP_NET_ADMIN" ];
          # `headscale nodes list` talks to headscale's socket, open to its group.
          SupplementaryGroups =
            lib.optional headscale.enable headscale.group ++ lib.optional cfg.readPower "monitor-power";
        };
      };
    })
  ];
}
