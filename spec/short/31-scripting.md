# 31. Short versions

## Intro

Your program can run Dovy files while it is running, without being rebuilt. Its users can then add their own rules, prices or reports.

## 31.1

- A script is written in ordinary Dovy.
- It can only do what you allow.
- Its time and its memory are limited.

## 31.2

| You need | Use |
|---|---|
| Rules that users change often | Scripts |
| Trusted extensions, at full speed | [Plugins](23-targets-and-execution.md) |
| Fast code that you do not trust | WebAssembly |

## 31.3

Say what a script may call, with a trait:

{example}

The script imports it by its name:

{example}

## 31.4

Load the script, then call its functions:

{example}

A mistake in a script never stops your program: it comes back as an error.

## 31.5

| A script can | By default |
|---|---|
| Call your API | Yes |
| Read the time, use random numbers | Yes |
| Use other packages | Only those you list |
| Read or write files, use the network | No, unless you allow it |
| Start processes, read the environment | Never |

## 31.6

Save the file, and the new version is used at the next call. If it has a mistake, the previous version stays:

{example}

## 31.7

`api.writeDovyi` writes a file that describes your API. With it, the editor helps those who write scripts: completion, documentation and errors.

## 31.8

A script that is used a lot can be built ahead of time into a WebAssembly file, with no change to its code.

## 31.9

Goals: load a script of 200 lines in less than 20 ms, and call it in less than 1 µs.

## 31.10

Two engines run scripts. The first is light and is inside your program. The second runs the whole language, in a separate process.

## 31.11

Put your pages in a folder, and `dovy serve` answers with them, as PHP does:

{example}

{example}

- `x.dovy` answers `/x`.
- `x.dhtml` is an HTML page with Dovy inside.
- `page` gives the request, the form and the session.

Follow [the tutorial](../tutorials/16-scripting-and-web-pages.md) to try it.
