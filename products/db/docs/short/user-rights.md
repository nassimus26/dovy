# Users and their rights. Short versions

## Intro

Who may connect to a Dovy-DB server, and what each user may read or change, in PostgreSQL's statements. A new user has no right until you grant one: here `reporting` can read one table, and nothing else.

{example}

## Existing databases

An upgrade changes nothing: the users your server is started with keep every right. You can take rights away from one of them, then grant only what it needs.

{example}

## Roles

A role is a user, or a group of users.

{table}

## Rights

Grant and revoke rights on tables, views, sequences, queues and counters. A change counts at once, also for users who are already connected.

{table}

## Owners

Who creates a table owns it: the owner has every right on it, and can grant them. A view reads with its owner's rights, which is how to show a user only some columns or rows.

## Limits

No rights on single columns: use a view. Rights protect a database behind its server, not its files: encrypt them if others can read the disk.
