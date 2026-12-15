-- Checks of the services each host lists in `[services]`, which the server
-- saves with the same `[supabase]` project and key as the device history:
-- one row per check of one service of one host.
create table public.service_checks (
  host text not null,
  -- The service's name in `[services.checks]`, such as "attic".
  service text not null,
  -- Seconds since the Unix epoch.
  t bigint not null,
  up boolean not null,
  -- How long its HTTP probe took, null without a probe or an answer.
  latency_ms integer,
  primary key (host, service, t)
);

-- The server reads and prunes by time.
create index service_checks_t on public.service_checks (t);

-- No policies, as for the device history: only the server, with the secret
-- key, reads and writes it.
alter table public.service_checks enable row level security;
revoke all on public.service_checks from anon, authenticated;
grant select, insert, delete on public.service_checks to service_role;
