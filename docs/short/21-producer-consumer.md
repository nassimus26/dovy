# Producers and consumers. Short versions

## Intro

One part of the program makes work, another does it, and a queue stands between them, so that each goes at its own speed. In Dovy this queue is a `Channel<T>`.

For example: a web page adds an e-mail to the queue, and another task sends it.
