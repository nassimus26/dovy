\set r random(0, 1000000000)
insert into g (who, v) values (:r % 20000, 'x');
