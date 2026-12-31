-- The table that every server reads and changes.
drop table if exists world;
create table world (id integer primary key, random_number integer not null) with (fillfactor = 50);
insert into world select n, 1 + (n * 7919) % 10000 from generate_series(1, 10000) n;
vacuum (analyze, freeze) world;
