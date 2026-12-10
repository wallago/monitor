-- The table `[history.supabase]` saves checks to. Paste it into the Supabase
-- project's SQL editor once.

-- One check of one device.
create table public.monitor_samples (
  -- "personal:<name>" or "external:<name>".
  device text not null,
  -- Seconds since the Unix epoch.
  t bigint not null,
  up boolean not null,
  -- Seconds since the device was last seen, null if never.
  age bigint,
  primary key (device, t)
);

-- The server reads and prunes by time.
create index monitor_samples_t on public.monitor_samples (t);

-- No policies: the publishable key can neither read nor write. The server's
-- secret key bypasses row level security.
alter table public.monitor_samples enable row level security;

-- The tables the `resources` component saves this machine's CPU, GPU,
-- memory, power, temperatures, disks and network to, with the same project
-- and key as `[history.supabase]`. One row sums up a minute (kept a day) or
-- an hour (kept a year): `avg` and `max` hold each value's mean and peak,
-- by name (`cpu_pct`, `package_w`, ...), null where the machine reports none.
create table public.resource_minutes (
  host text not null,
  -- Start of the minute, in seconds since the Unix epoch.
  t bigint not null,
  avg jsonb not null,
  max jsonb not null,
  primary key (host, t)
);
create index resource_minutes_t on public.resource_minutes (t);
alter table public.resource_minutes enable row level security;

create table public.resource_hours (
  host text not null,
  -- Start of the hour, in seconds since the Unix epoch.
  t bigint not null,
  avg jsonb not null,
  max jsonb not null,
  primary key (host, t)
);
create index resource_hours_t on public.resource_hours (t);
alter table public.resource_hours enable row level security;
