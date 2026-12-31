\set r random(0, 1000000000)
select id, v from g where id = :r % 60000 + 1;
