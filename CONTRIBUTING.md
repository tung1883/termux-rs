# Contributing to termux-rs

Thank you for helping.

## Where to start

New here? Do the [first tutorial](docs/tutorials/01-build-and-draw.md), then pick
an issue from the [starter issues](.github/good-first-issues/README.md).
The [documentation](docs/README.md) has how-to guides for the usual tasks.

## Reporting a problem with the screen

**Keep the bytes.** Most problems are one program printing something that the
engine draws wrongly. Record the output (for example with `script`), open an
issue with the *Bug* template ([how to](docs/how-to/report-a-bug.md)) and give:

- what you expected and what you saw, with a screenshot if you can;
- the program and its version;
- the recording, or the shortest part of it that still shows the problem.

Do not attach a recording that holds passwords or personal text.

## Proposing a change

Open an issue first for anything larger than a small fix. A change to the
parser or the screen needs a test, and a change that makes it faster needs a
measurement before and after (see [Developing](HACKING.md)).

## Pull requests

- One change per pull request.
- Tests pass.
- Say how you tried it by hand, and on which phone.
- Be able to explain every line you send.
