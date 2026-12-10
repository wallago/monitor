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
  configFile = settingsFormat.generate "monitor.toml" cfg.settings;
  headscale = config.services.headscale;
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
        }
      '';
      description = ''
        Written to the server's `config.toml`; see `apps/server/config.example.toml`.
        Every key is optional: an omitted one keeps the built-in default.
      '';
    };

    verbose = lib.mkOption {
      type = lib.types.ints.between 0 3;
      default = 1;
      example = 2;
      description = "Log verbosity, passed as repeated `-v`: 0 warnings, 1 info, 2 debug, 3 traces.";
    };

    supabaseKeyFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "/run/secrets/monitor-supabase-key";
      description = ''
        File holding the Supabase project's secret key, such as a sops secret.
        With `settings.history.supabase.url`, the server saves its checks to
        Supabase. The service reads it as a credential, so it stays readable by
        root only.
      '';
    };

    firewallInterfaces = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "wg0" ];
      description = "Interfaces the server's port is opened on, such as the personal network's.";
    };
  };

  config = lib.mkIf cfg.enable {
    services.monitor.settings = lib.mkMerge [
      {
        server.port = lib.mkDefault 3000;
        # Absolute paths: the service doesn't rely on its PATH to find them.
        wireguard.command = lib.mkDefault (lib.getExe' pkgs.wireguard-tools "wg");
        headscale.command = lib.mkIf headscale.enable (lib.mkDefault (lib.getExe headscale.package));
      }
      # Whole, so that without a key no empty `[history.supabase]` table is
      # written: the server rejects one without `url`.
      (lib.mkIf (cfg.supabaseKeyFile != null) {
        history.supabase.key_file = "/run/credentials/monitor.service/supabase-key";
      })
    ];

    assertions = [
      {
        assertion = cfg.supabaseKeyFile == null || cfg.settings.history.supabase ? url;
        message = "services.monitor.supabaseKeyFile needs services.monitor.settings.history.supabase.url.";
      }
      {
        assertion = !(cfg.settings ? supabase);
        message = "services.monitor.settings.supabase: put it under settings.history.supabase (url), and the key in services.monitor.supabaseKeyFile.";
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
      serviceConfig = {
        ExecStart = lib.escapeShellArgs (
          [
            (lib.getExe cfg.package)
            "--config"
            configFile
          ]
          ++ lib.optional (cfg.verbose > 0) "-${lib.strings.replicate cfg.verbose "v"}"
        );
        Restart = "on-failure";
        LoadCredential = lib.optional (cfg.supabaseKeyFile != null) "supabase-key:${cfg.supabaseKeyFile}";
        DynamicUser = true;
        # `wg show` reads the interface over netlink, which needs CAP_NET_ADMIN.
        AmbientCapabilities = [ "CAP_NET_ADMIN" ];
        CapabilityBoundingSet = [ "CAP_NET_ADMIN" ];
        # `headscale nodes list` talks to headscale's socket, open to its group.
        SupplementaryGroups = lib.optional headscale.enable headscale.group;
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
    };
  };
}
