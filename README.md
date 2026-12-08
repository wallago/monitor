# monitor

Self-hosted service to monitor home network, devices and homelab from anywhere.

## Development environment

Every tool comes from the Nix flake. Enter the dev shell with:

```sh
nix develop
```

`.envrc` is `use flake`, so with direnv, `direnv allow` once and the shell
loads on `cd`.

## Tasks

`just` is the entry point:

```sh
just          # list every recipe
just ci       # every check CI runs; run it before pushing
```

## Apps

- `apps/web/`: its recipes run as `web::<recipe>`.
- `apps/server/`: its recipes run as `server::<recipe>`.

`just --list <app>` shows what an app can do.

## Desktop and Android app

The web app also ships as a native app, built with Tauri:

```sh
just web::tauri-dev              # desktop window, reloading on change
just web::android-keystore       # once: the key that signs every APK
nix develop .#android --command just web::apk dist   # signed arm64 APK
```

The app has no server of its own: on first launch it asks for the server's
address (for example the homelab PC's WireGuard IP and port 3000).

## Running on NixOS

The flake exports the server and a NixOS module:

```nix
{
  inputs.monitor.url = "github:wallago/monitor";
  # in the host's modules:
  imports = [ inputs.monitor.nixosModules.default ];
  services.monitor = {
    enable = true;
    settings.wireguard.interface = "wg0";
  };
  # Reachable from the personal network only.
  networking.firewall.interfaces.wg0.allowedTCPPorts = [ 3000 ];
}
```

With `services.headscale` on the same host, the service joins its group and
uses its `headscale` binary.

## Releasing

A release takes two commands, with a PR between them, from an up-to-date
`main` (both need `gh auth login`):

```sh
just release 1.2.0          # opens the release PR: version bump + CHANGELOG.md
just release-publish 1.2.0  # once it is merged: tags main, creates the GitHub release
```

The tag starts `cd.yml`, which attaches the binaries and the signed APK to the
release.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

