# Contributing

Iteru is meant to be a project of its community. Issues, ideas and pull
requests are welcome: a diagram that is drawn wrongly, a kind of Mermaid
diagram that is missing, a better message. A vulnerability goes to the private
report described in [SECURITY.md](SECURITY.md), not to an issue. Please check
your change as below before you send it.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check
```

To look for inputs that break something, with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and a nightly compiler:

```sh
mkdir -p fuzz/corpus/diagram
cp crates/iteru/tests/fixtures/*.mmd fuzz/corpus/diagram/
cargo +nightly fuzz run diagram -- -max_total_time=600 -max_len=8192
```

The other targets are `formula`, `picture`, `font`, `icon` and `scene`;
`fuzz/seeds/` has something to begin with for some, and
`.github/workflows/fuzz.yml` runs all of them once a week. The
code in `fuzz/` stands apart from the workspace; libFuzzer, which is C++, is
needed for nothing else. Its crates are checked apart, with the licence of
libFuzzer (NCSA) allowed in `fuzz/deny.toml` and only there:

```sh
cargo deny --manifest-path fuzz/Cargo.toml check
```

To see how well a model writes diagrams, `evals/tasks.json` has tasks in plain
words. `python3 -I evals/check.py prepare FOLDER` makes a folder for each, and
`python3 -I evals/check.py check FOLDER` looks at what the model left there.
`python3 -I evals/check.py selftest` sees whether the check itself tells right
answers from wrong ones (`evals/answers`).

- No C or C++ dependencies. A new dependency needs a reason.
- Every feature has a test that looks at the result: the file is read
  back, and shown as a picture where that is possible.
- Every limit has a test that reaches it, and every fault a review finds
  gets a test with the input that showed it (`tests/review.rs`).
- Code adapted from another project keeps its licence notice and is listed in
  `NOTICE`.
- A new way in for input, or a new way out, has its place in the
  [threat model](docs/THREAT-MODEL.md).
- A roadmap item is ticked when it works, is tested and is documented.
