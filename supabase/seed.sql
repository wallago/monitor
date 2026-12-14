-- Rows for the local stack, loaded by `just db-reset`: two devices, checked
-- a minute apart, one of them dropping off.
insert into public.monitor_samples (device, t, up, age) values
  ('personal:squid', extract(epoch from now())::bigint - 120, true, 5),
  ('personal:squid', extract(epoch from now())::bigint - 60, true, 10),
  ('external:sponge', extract(epoch from now())::bigint - 120, true, 30),
  ('external:sponge', extract(epoch from now())::bigint - 60, false, 400);
