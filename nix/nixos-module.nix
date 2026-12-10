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
  configFile = settingsFormat.generate "monitor.toml" (
    lib.recursiveUpdate cfg.settings (
      lib.optionalAttrs (supabaseKeyFile != null) { supabase.key_file = supabaseCredential; }
    )
  );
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
          supabase = {
            url = "https://<ref>.supabase.co";
            key_file = config.sops.secrets.monitor-supabase-key.path;
          };
        }
      '';
      description = ''
        Written to the server's `config.toml`; see `apps/server/config.example.toml`.
        Every key is optional: an omitted one keeps the built-in default.
        `supabase.key_file` is handed to the service as a systemd credential,
        so it can stay readable by root only.
      '';
    };

    verbose = lib.mkOption {
      type = lib.types.ints.between 0 3;
      default = 1;
      example = 2;
      description = "Log verbosity, passed as repeated `-v`: 0 warnings, 1 info, 2 debug, 3 traces.";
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
    };

    assertions = [
      {
        assertion = !(cfg.settings ? supabase) || (cfg.settings.supabase ? url && supabaseKeyFile != null);
        message = "services.monitor.settings.supabase needs both `url` and `key_file`.";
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
        LoadCredential = lib.optional (supabaseKeyFile != null) "supabase-key:${toString supabaseKeyFile}";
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
