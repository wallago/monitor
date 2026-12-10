-- This machine's resources, which the server's `resources` component saves
-- with the same `[supabase]` project and key as the device history. A row
-- sums up a minute (kept a day) or an hour (kept a year) of samples: `avg`
-- and `max` hold each value's mean and peak by name (`cpu_pct`,
-- `package_w`, ...), null where the machine reports none.
create table public.resource_minutes (
  host text not null,
  -- Start of the minute, in seconds since the Unix epoch.
  t bigint not null,
  avg jsonb not null,
  max jsonb not null,
  primary key (host, t)
);

create table public.resource_hours (
  host text not null,
  -- Start of the hour, in seconds since the Unix epoch.
  t bigint not null,
  avg jsonb not null,
  max jsonb not null,
  primary key (host, t)
);

-- The server prunes by time.
create index resource_minutes_t on public.resource_minutes (t);
create index resource_hours_t on public.resource_hours (t);

-- No policies, as for the device history: only the server, with the secret
-- key, reads and writes them.
alter table public.resource_minutes enable row level security;
alter table public.resource_hours enable row level security;
revoke all on public.resource_minutes, public.resource_hours from anon, authenticated;
grant select, insert, delete on public.resource_minutes, public.resource_hours to service_role;
