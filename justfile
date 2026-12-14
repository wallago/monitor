import 'just/nix.just'
import 'just/supabase.just'
import 'just/udeps.just'
import 'just/deny.just'
import 'just/audit.just'
import 'just/codecov.just'
import 'just/editorconfig.just'
import 'just/typos.just'
import 'just/lychee.just'
import 'just/git.just'
import 'just/github.just'
import 'just/release.just'
mod web 'apps/web'
mod server 'apps/server'

# List all commands
default:
    @just --list

# Run every check before pushing
[group('ci')]
ci:
    @just nix-lint
    @just db-test
    @just udeps
    @just deny
    @just audit
    @just editorconfig
    @just typos
    @just links
    @just workflows
    @just web::ci
    @just server::ci
