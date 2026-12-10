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

    readPower = lib.mkOption {
      type = lib.types.bool;
      default = false;
      example = true;
      description = ''
        Let the server read Intel RAPL energy counters, so the Resources page
        shows CPU package and iGPU power. They are root-only by default: a udev
        rule opens them to a `monitor-power` group the service joins.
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
    services.monitor.settings = {
      server.port = lib.mkDefault 3000;
      # Absolute paths: the service doesn't rely on its PATH to find them.
      wireguard.command = lib.mkDefault (lib.getExe' pkgs.wireguard-tools "wg");
      headscale.command = lib.mkIf headscale.enable (lib.mkDefault (lib.getExe headscale.package));
      history.supabase.key_file = lib.mkIf (
        cfg.supabaseKeyFile != null
      ) "/run/credentials/monitor.service/supabase-key";
    };

    users.groups = lib.mkIf cfg.readPower { monitor-power = { }; };

    # Every RAPL zone's counter, as it appears (udev replays them at boot).
    services.udev.extraRules = lib.mkIf cfg.readPower ''
      ACTION=="add", SUBSYSTEM=="powercap", KERNEL=="intel-rapl:*", RUN+="${pkgs.coreutils}/bin/chgrp monitor-power /sys%p/energy_uj", RUN+="${pkgs.coreutils}/bin/chmod g+r /sys%p/energy_uj"
    '';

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
        SupplementaryGroups =
          lib.optional headscale.enable headscale.group ++ lib.optional cfg.readPower "monitor-power";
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
