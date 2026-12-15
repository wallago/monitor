-- Run by `supabase test db` (`just db-test`), each file in a rolled-back
-- transaction, so it leaves the database as it found it.
begin;
select plan(8);

select has_table('public', 'service_checks', 'service_checks exists');
select col_is_pk(
  'public', 'service_checks', array['host', 'service', 't'],
  'one check per host, service and time'
);
select is(
  (select relrowsecurity from pg_class where oid = 'public.service_checks'::regclass),
  true,
  'service_checks has row level security on'
);

set local role service_role;
insert into public.service_checks (host, service, t, up, latency_ms)
  values ('test', 'attic', 1, true, 12);
select ok(
  exists (select from public.service_checks where host = 'test' and service = 'attic'),
  'a server holding the secret key writes and reads the checks'
);
select lives_ok(
  $$ delete from public.service_checks where t <= 1 $$,
  'a server holding the secret key prunes the checks'
);

reset role;
set local role anon;
select throws_ok(
  $$ select from public.service_checks $$,
  '42501',
  null,
  'an anonymous visitor cannot read the checks'
);
select throws_ok(
  $$ insert into public.service_checks (host, service, t, up) values ('x', 'y', 2, true) $$,
  '42501',
  null,
  'an anonymous visitor cannot add a check'
);

reset role;
set local role authenticated;
select throws_ok(
  $$ select from public.service_checks $$,
  '42501',
  null,
  'a signed-in user cannot read the checks either'
);

select * from finish();
rollback;
