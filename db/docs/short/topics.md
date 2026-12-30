# Topics: messages in your transactions. Short versions

## Intro

A topic is a list of messages. In Dovy-DB it is one more kind of data: one transaction changes a row and sends a message, and both happen or neither does.

## Read the messages

A consumer reads with a name of its own and gets what it has not read yet.

## When the nodes have the message

By default a commit succeeds only when the stream nodes have the messages too. With `delivery = 'later'` it does not wait for them.
