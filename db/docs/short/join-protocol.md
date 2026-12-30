# The Dovy join protocol. Short versions

## Intro

An open protocol, in JSON over HTTPS. Any product that answers its four calls can take part in a transaction of Dovy-DB.

## How a commit goes

Dovy-DB asks everyone to prepare. When all are ready it commits, and then tells them. If one refuses, nothing is saved anywhere.

## When something stops

After `ready`, a part is never lost and never decided alone. Dovy-DB tells each participant again until it answers.
