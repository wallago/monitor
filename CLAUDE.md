# monitor

Self-hosted service to monitor home network, devices and homelab from anywhere.

## Apps

Each app has its own folder, its own `justfile` and its own checks. The root
`justfile` loads each one as a module, and `just ci` runs every app's `ci`
after the repo-wide checks.

- `apps/web/`: its recipes run as `web::<recipe>`.
- `apps/server/`: its recipes run as `server::<recipe>`.

## Layout

- `flake.nix`: dev shell (`nix develop`) and the lean CI shell (`nix develop .#ci`). Tools the checks run go in `ciTools`, editor-only ones in `devTools`.
- `nix/package.nix`: the server package (`packages.default`). `nix/nixos-module.nix`:
  `services.monitor` (`nixosModules.default`), a systemd service with
  CAP_NET_ADMIN for `wg` and the `headscale` group for Headscale's socket.
  `nix flake check` builds the package and the module's unit.
- `src/main.rs`: parses `Args`, sets up tracing, calls `run`. Keep it thin.
- `src/lib.rs`: `run` builds every component from `Config`, then waits on all
  of them in one `tokio::select!` until Ctrl-C or the first one stops. A new
  component is a module, a field in `Config`, and an arm in that `select!`.
- `src/config/`: `Config`, read from TOML; one table per component, each
  listed in `config.example.toml` (a test loads it).
- `src/error.rs`: the crate's one `Error` enum; add a variant per new failure
  source, with `#[from]` where it wraps a library error.
- `tests/cli.rs`: runs the built binary the way a user would.
- `src/resources/`: samples this machine's CPU, GPU, memory, power and more,
  and takes in other hosts' through `POST /api/resources/push`, each agent
  checked against the SHA-256 of its token (`[resources.agents]`); every host
  keeps its own history, served with `?host=`, and `/api/resources/hosts`
  lists them. `src/agent.rs` is agent mode (`[agent]`, the NixOS module's
  `services.monitor.agent`): the same sampler, pushed to the server instead of
  served, with a day of samples kept while the server is out of reach.
- `src/services/`: checks the services `[services.checks]` lists (a systemd
  unit through `systemctl show`, an HTTP probe, or both) on a timer, and
  takes in agents' checks through `POST /api/services/push` with the same
  tokens; `/api/services` serves every host's states with their recent
  checks, `/api/services/history` one service's day, and `service_checks`
  in Supabase keeps them across restarts.
- `src/media/`: the media stack on an agent's machine (`[media]`). The agent
  asks Jellyfin, Radarr, Sonarr, Seerr and qBittorrent (`read.rs`), whose API
  keys stay there, and sends a summary through `POST /api/media/push`; the
  server keeps the newest one in memory. `GET /api/media` needs the key whose
  SHA-256 is `[media] access`, and serves nothing without one.
- `src/alerts.rs`: `[ntfy]`, alerts to an ntfy topic when a service goes down
  or an agent stops reporting, and once it recovers. It looks at the services'
  and agents' states on a timer and sends a change only once it has held
  `confirm` looks; alerts that fail to send wait for the next look.
- `src/server/`: axum server and its `/health` probe; routes are added in `routes()`.
- `supabase/`: the database. `config.toml` sets up the local stack,
  `migrations/` builds the schema, `seed.sql` fills the local database, and
  `tests/database/` holds pgTAP tests of the schema and its policies.
- `src/history/`: checks every device on a timer and keeps their past states,
  served at `/api/history`; with `[supabase]` it saves them to Supabase over
  its REST API with the secret key (`[supabase] key_file` or
  `$SUPABASE_SECRET_KEY`), which bypasses row level security: it stays on the
  server, and the web app reads the history from the server, never from
  Supabase. Its `#[ignore]`d test needs the local stack, and the
  `server::test-live` recipe runs it.
- `index.html`: the page shell Vite serves and builds; the app mounts on `#root`.
- `src/main.tsx`: mounts `App`. Keep it thin.
- `src/App.tsx`: the page. A new section is a component in `src/components/`,
  rendered from here.
- `src/components/`: one component per file, its test next to it
  (`Counter.tsx`, `Counter.test.tsx`).
- `public/`: files served as-is at the site root.
- `public/manifest.webmanifest`, `public/icons/`: what the browser shows when
  it offers to install the app. Paths in it are relative, so the site works
  under any base path.
- `sw.ts`: the service worker. `vite-sw.ts` builds it to `dist/sw.js` and
  writes the list of built files into it; `tsconfig.sw.json` type-checks it
  against the WebWorker lib. A new worker takes over once every tab of the
  old build is closed.
- `src/register-sw.ts`: registers the worker, in production builds only.
- `src/media.ts`, `src/components/Media.tsx`: the Media page, in the sidebar once
  an agent reports a media stack. Its access key is saved on the device.
- `src/server.ts`: the server's address, saved on the device. Empty means the
  page's own origin; the Tauri app has none, so it asks for one first, and the
  server allows the app's origins through CORS (`apps/server/src/server/`).
- `src-tauri/`: the Tauri crate that wraps the built site in a native window.
  `tauri.conf.json` points it at `dist/` and reads the version from
  `package.json`; `capabilities/` lists what the page may call in Rust (only
  Tauri's core). It is its own Cargo workspace, with its own `Cargo.lock`.
- `.github/workflows/ci.yml`: one job per `just ci` recipe, each run in the flake's CI shell, plus the Nix flake check and the commit-format check.
- `just/release.just`: `just release X` opens the release PR (version bump and `CHANGELOG.md`), `just release-publish X` tags main once it is merged.
- `.github/workflows/cd.yml`: on a `v*` tag, builds the binaries and the signed Android APK (`just web::apk`, in `nix develop .#android`) and attaches them to the GitHub release.

<!-- TODO: what this project is for, and where a typical change lands. Claude
     reads this file before every task, so keep it true. -->

## Rules

Standalone rules live in `.claude/rules/` and are imported here. Only files
reachable from `CLAUDE.md` get loaded, so a new rule needs a line below.

@.claude/rules/nix.md

## Commands

`just` is the entry point, not the raw toolchain; `just --list` shows every
recipe.

- `just ci`: the gate. It runs every check CI runs, recipe by recipe, so a
  green `just ci` is a green CI. Run it before calling a change done.
- `just --list <app>` lists an app's recipes; run them as `<app>::check`,
  `<app>::test`, `<app>::lint`, `<app>::fmt` for the fast loop.

## Constraints

- The local Supabase stack runs in Docker: start it (`supabase start`) before
  anything that reads the database.
- Change the schema with a new migration (`supabase migration new NAME`), never
  by editing one that is already applied. A new table gets row level security,
  its policies, and explicit grants: the API sees nothing that isn't granted.
- `supabase db push` changes the hosted database: it is the user's to run.
- Clippy runs with `-D warnings` and `Cargo.toml` warns on `unwrap_used`,
  `expect_used`, `panic`, `todo`, `print_stdout` and
  `missing_docs_in_private_items`: no `.unwrap()`, no `.expect()`, no bare
  `panic!`, and every item gets a doc comment.
- `cargo machete` fails on a dependency nothing uses; drop it in the change that orphans it.
- A new crate has to clear `cargo deny check`: licences, bans, sources and advisories.
- `cargo audit` fails on a dependency with a RustSec advisory.
- TypeScript is `strict` with `noUncheckedIndexedAccess`: no `any`, no `!`
  non-null assertions; narrow instead.
- Biome lints with warnings as errors and owns formatting and import order:
  let `biome check --write` format, don't hand-format.
- Tests use Testing Library: query by role or text, as a user would, not by
  class name or test id.
- Dependencies are locked in `pnpm-lock.yaml`; add one with `pnpm add`, and say
  what it buys before pulling it in.
- The service worker only runs from a production build: check offline
  behaviour with `vite build` then `vite preview`, never the dev server.
- The page doesn't import `@tauri-apps/api`: it stays a plain web app that also
  runs in a browser. Add the package, and a capability, only for a native call.
- The Tauri CLI is `cargo tauri`, from the flake, not an npm package.
- `editorconfig-checker` holds every file to `.editorconfig`: indentation, final newline, no trailing spaces.
- `typos` runs over the repo. Add a real term to `typos.toml` rather than rewording around it.
- Every link in Markdown is checked. A placeholder URL fails the gate.
- Commit messages are Conventional Commits (`type(scope): subject`); CI checks every commit of a PR with `committed`, and `git-cliff` builds the changelog from them.
- `CHANGELOG.md` is generated by `git-cliff` from the commit subjects: never edit it by hand. `just release` and `just release-publish` push and publish, so they are the user's to run: print the command.

## Verifying a change

`just ci` green is the bar. Say which recipes ran when reporting a change.

<!-- TODO: what the gate cannot catch here (hardware, a UI, a remote service),
     and how it gets checked instead. -->
