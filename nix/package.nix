# The server, built from the Cargo workspace.
{
  lib,
  naersk',
  src,
  release ? true,
}:
naersk'.buildPackage {
  name = "monitor";
  inherit ((lib.importTOML ../apps/server/Cargo.toml).package) version;
  inherit src release;
  # Unit and CLI tests run in `just ci`; here they would need `wg` and `headscale`.
  doCheck = false;
  meta = {
    description = "Self-hosted service to monitor home network, devices and homelab from anywhere.";
    license = with lib.licenses; [
      asl20
      mit
    ];
    mainProgram = "server";
  };
}
