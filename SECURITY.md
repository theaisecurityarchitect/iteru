# Security

The input, with its pictures and fonts, is treated as hostile: it may come from
an AI agent that has been taken over.

- Nothing in a document is executed.
- Iteru opens no network connection, and no file a document names unless the
  caller handed it over.
- Size, nesting, the number of things, image dimensions and time are
  limited. Reaching a limit is an error, not a crash.
- Photos lose what they say besides their pixels, such as where they were
  taken.
- No `unsafe` code in Iteru's own crates.

What could go wrong, what is done about it and what stays open is in the
[threat model](docs/THREAT-MODEL.md).

Report a vulnerability privately, not in a public issue: on GitHub, under
**Security**, choose **Report a vulnerability**. Say what input shows it and
what happens; a diagram that crashes Iteru, runs too long or uses too much
memory counts. A fix comes with a test that uses that input, and the threat
model is brought up to date.
