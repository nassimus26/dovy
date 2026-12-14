-- The first tables.
create table todos (id integer primary key, title text not null, "owner" text);
create table if not exists people (id integer primary key, name text, unique (name));
create table tags (id integer primary key, label text);
create table todo_tags (todo_id integer, tag_id integer, primary key (todo_id, tag_id));
create table scratch (id integer);
