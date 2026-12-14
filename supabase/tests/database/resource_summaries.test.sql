-- Run by `supabase test db` (`just db-test`), each file in a rolled-back
-- transaction, so it leaves the database as it found it.
begin;
select plan(10);

select has_table('public', 'resource_minutes', 'resource_minutes exists');
select has_table('public', 'resource_hours', 'resource_hours exists');
select col_is_pk(
  'public', 'resource_minutes', array['host', 't'],
  'one minute per machine and time'
);
select col_is_pk(
  'public', 'resource_hours', array['host', 't'],
  'one hour per machine and time'
);
select is(
  (select bool_and(relrowsecurity) from pg_class
    where oid in ('public.resource_minutes'::regclass, 'public.resource_hours'::regclass)),
  true,
  'both tables have row level security on'
);

set local role service_role;
insert into public.resource_minutes (host, t, avg, max)
  values ('test', 60, '{"cpu_pct": 12.5}', '{"cpu_pct": 40}');
insert into public.resource_hours (host, t, avg, max)
  values ('test', 3600, '{"cpu_pct": 12.5}', '{"cpu_pct": 40}');
select is(
  (select (avg ->> 'cpu_pct')::numeric from public.resource_minutes where host = 'test'),
  12.5,
  'a server holding the secret key writes and reads minutes'
);
select ok(
  exists (select from public.resource_hours where host = 'test'),
  'a server holding the secret key writes and reads hours'
);
select lives_ok(
  $$ delete from public.resource_minutes where t < 120 $$,
  'a server holding the secret key prunes old minutes'
);

reset role;
set local role anon;
select throws_ok(
  $$ select from public.resource_minutes $$,
  '42501',
  null,
  'an anonymous visitor cannot read the minutes'
);

reset role;
set local role authenticated;
select throws_ok(
  $$ select from public.resource_hours $$,
  '42501',
  null,
  'a signed-in user cannot read the hours'
);

select * from finish();
rollback;
