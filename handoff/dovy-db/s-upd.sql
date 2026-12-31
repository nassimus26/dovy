\set r random(0, 1000000000)
update g set v = 'changed text' where id = :r % 60000 + 1;
