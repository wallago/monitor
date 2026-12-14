-- Run by `supabase test db` (`just db-test`), each file in a rolled-back
-- transaction, so it leaves the database as it found it.
begin;
select plan(8);

select has_table('public', 'monitor_samples', 'monitor_samples exists');
select col_is_pk(
  'public', 'monitor_samples', array['device', 't'],
  'one sample per device and time'
);
select is(
  (select relrowsecurity from pg_class where oid = 'public.monitor_samples'::regclass),
  true,
  'monitor_samples has row level security on'
);

set local role service_role;
insert into public.monitor_samples (device, t, up, age)
  values ('personal:test', 1, true, null);
select ok(
  exists (select from public.monitor_samples where device = 'personal:test'),
  'a server holding the secret key writes and reads the history'
);
select lives_ok(
  $$ delete from public.monitor_samples where t <= 1 $$,
  'a server holding the secret key prunes the history'
);

reset role;
set local role anon;
select throws_ok(
  $$ select from public.monitor_samples $$,
  '42501',
  null,
  'an anonymous visitor cannot read the history'
);
select throws_ok(
  $$ insert into public.monitor_samples (device, t, up) values ('x', 2, true) $$,
  '42501',
  null,
  'an anonymous visitor cannot add a sample'
);

reset role;
set local role authenticated;
select throws_ok(
  $$ select from public.monitor_samples $$,
  '42501',
  null,
  'a signed-in user cannot read the history either'
);

select * from finish();
rollback;
