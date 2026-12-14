-- The device history the server saves with `[supabase]`: one row per check
-- of one device. Only the server reads and writes it, with the secret key.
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

-- No policies: the history names the devices on the home network, so the
-- publishable key can neither read nor write it.
alter table public.monitor_samples enable row level security;
revoke all on public.monitor_samples from anon, authenticated;

-- A server holding the secret key acts as service_role, which skips row level
-- security but still needs the grant.
grant select, insert, delete on public.monitor_samples to service_role;
