# Memory safety: what Dovy guarantees, and where it stops. Short versions

## Intro

Most serious security bugs in C and C++ are memory bugs. In Dovy, code without `unsafe` cannot have them: the bug does not compile, or the program stops before any harm.

This page lists each guarantee, and says honestly where they stop. They are tested, but have not been audited by a third party.
