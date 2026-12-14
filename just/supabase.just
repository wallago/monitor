# ── Database ──────────────────────────────────────────────────
# The local Supabase stack runs in Docker, from `supabase/config.toml`.

# Start the local stack and apply new migrations (needs Docker)
[group('db')]
db-start:
    supabase start
    supabase migration up --local

# Stop the local stack, keeping its data
[group('db')]
db-stop:
    supabase stop

# Rebuild the local database from the migrations and `supabase/seed.sql`
[group('db')]
db-reset:
    supabase db reset --local

# Add an empty migration. Usage: just db-new add_tags
[group('db')]
db-new NAME:
    supabase migration new {{ NAME }}

# Write the local schema changes made outside a migration into one. Usage: just db-diff NAME
[group('db')]
db-diff NAME:
    supabase db diff --local --file {{ NAME }}

# Apply the migrations to the hosted project linked with `supabase link`
[group('db')]
db-push:
    supabase db push

# Check the schema and its policies with the pgTAP tests in `supabase/tests/`
[group('quality')]
db-test: db-start
    supabase test db
