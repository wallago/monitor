# Run the tests that need the local Supabase stack, starting it if it's down
[group('quality')]
test-live:
    supabase start
    supabase migration up --local
    cargo test -- --ignored
