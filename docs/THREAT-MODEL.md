# Threat model

Iteru turns text into pictures. The text is often written by an AI agent, and
the agent may have been talked into something by a web page or a mail it read.
So every diagram is assumed to come from an attacker who knows this code. The
goal is that such a diagram can give an ugly picture or an error, and nothing
else.

## What is to be protected

- The machine and the process Iteru runs in: memory, time, files, network.
- Who opens the picture or the document it stands in.
- Who reads the messages: a person at a terminal, a log, or an agent.
- What the author did not mean to give away, such as the place a photo was
  taken.

## Who is trusted

| Party | Trust |
|---|---|
| Author of a diagram, in either notation | **None.** |
| Files handed over: icons, pictures, fonts | **None.** They may come from the same place as the diagram. |
| A `Scene` read from JSON | **None.** |
| Caller of the library, or whoever types the command | Full trust: chooses the files, the limits, the output and whether links work. |
| Crates Iteru is built from | Trusted once checked, see T18. |
| Programs that show an SVG or read a scene | Not under our control. They get as little as possible to go wrong with. |

## The ways in and out

```mermaid
flowchart LR
    subgraph outside [Not trusted]
        M[Mermaid text]
        J[JSON]
        F[Icons, pictures, fonts]
        S[Scene as JSON]
    end
    subgraph iteru [Iteru, no network, no files]
        R[Read] --> V[Check] --> L[Lay out] --> C[Scene]
        C --> W[Write]
    end
    M --> R
    J --> R
    F --> R
    S --> W
    W --> SVG & PNG & O[Scene for other programs]
    R -- messages --> E[Terminal, log, agent]
```

The command line program opens the files named on the command line and writes
one output file. The library opens nothing.

## Threats

✅ controlled and tested, ◐ partly, ☐ open.

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T1 | **A diagram runs something**: scripts, `click` with a callback, HTML in labels | There is nothing that could run it. Callbacks are dropped, tags in labels are text or plain formatting | `scripts_and_links_do_not_reach_the_svg`, `mutated_diagrams_do_no_harm` | ✅ |
| T2 | Script or foreign markup in the SVG, through a text, a name, a colour, a font name or a scene from elsewhere | Every text is escaped, colours and numbers are written from parsed values, font names keep only letters and digits. A fixed list of elements and attributes | `check_svg_is_harmless` in nearly every test, `a_scene_from_elsewhere_cannot_hurt_the_svg` | ✅ |
| T3 | **Loading something from an address**: tracking, reaching into an internal network, reading local files | No network and no file access in the library. Pictures exist only as data or handed over by the caller; an address is a name and nothing more | `pictures_are_drawn_from_what_is_handed_over`, fuzzing: the only addresses in an SVG are `data:image/` | ✅ |
| T4 | A link leads a reader to a trap | Links are off unless the caller asks. Then only `http`, `https`, `mailto`, without characters that end an attribute, opened without access to the page | `links_work_only_when_asked_for`, `a_ticket_cannot_change_where_a_link_leads` | ◐ with `--links` the author decides where they lead |
| T5 | Using up memory or time by size, number, nesting or references to references | [Limits](../crates/iteru/src/limits.rs) on all of them, checked while reading; a clock for layout and painting | `tests/hostile.rs` and `tests/review.rs` reach the limits | ✅ reading has no clock, the size of the input bounds it |
| T6 | A small file that becomes a huge picture | At most 16384 pixels a side, at most `max_pixels` in all, decoders with limits of their own; pictures count as often as they are shown | `pictures_have_a_limit`, `limit_dimension_and_pixels` | ✅ |
| T7 | A crash: stack, overflow, a number that is none | Depth is bounded before anything recurses, so that a thread with 512 KiB of stack is enough; no `unsafe`; overflow ends the program in release builds too, instead of going on with a wrong size | `limit_depth`, `what_can_be_drawn_can_go_through_json`, `wild_numbers_in_the_config_are_tamed`, `numbers_far_out_stay_harmless`, fuzzing | ✅ a library takes this setting from the program it is built into |
| T8 | A damaged or hostile picture attacks its decoder | Decoders in Rust; a damaged picture is an error, and so is one that breaks off | `a_damaged_picture_is_an_error_in_a_png`, `a_photo_that_breaks_off_is_an_error`, fuzzing `picture` | ◐ the SVG holds the pixels as they came, so the decoder of the viewer sees them |
| T9 | A damaged or hostile font attacks its reader | `harfrust` and `read-fonts` in Rust; only files the caller names | fuzzing `font` | ◐ the clock is asked between signs and between pieces of text, not within one |
| T10 | **A photo gives away where and with what it was taken**, or carries a small copy of what was cut off | Everything but pixels, colours and the turn is left out when a picture is read: Exif, XMP, comments, previews, data behind the end | `a_photo_does_not_say_where_it_was_taken`, `a_png_carries_only_its_pixels` | ✅ |
| T11 | Messages that steer a terminal, hide a line or look like another message | Text of others is quoted short, in one line, without control characters and characters that turn the direction | `messages_cannot_steer_a_terminal_or_add_lines`, `the_program_prints_no_control_characters_of_others`, `errors_are_short_and_name_what_is_known` | ✅ |
| T12 | A text that reads other than it is, by turning its direction | The characters for it are left out of SVG and PNG | `characters_that_turn_text_around_stay_out_of_the_svg` | ✅ letters that look alike are not told apart |
| T13 | A scene brings the trap to another program | A scene is data with a schema. Links are checked again when an SVG is written | `a_scene_from_elsewhere_cannot_hurt_the_png_writer`, `a_scene_from_elsewhere_cannot_hurt_the_svg` | ◐ a program that reads a scene has to escape texts and check links itself |
| T14 | Text meant for an agent: "ignore your instructions" in a label, tiny or in the colour of the ground | Not the job of this layer: it is text the author wrote. Messages quote little of it | | ☐ who lets an agent read diagrams or pictures must treat them as data |
| T15 | A picture that lies: a chart with a cut axis, a button that is none | Not the job of this layer | | ☐ |
| T16 | Different pictures from the same diagram, so that what was checked is not what is shown | The same input gives the same bytes; the clock and the fonts of the machine are never asked | comparison in every fuzz run, `the_hand_drawn_look_is_drawn_on_request_and_the_same_every_time` | ✅ only the time limit depends on the machine |
| T17 | One diagram learns about another in the same process | Only the widths of words are remembered, for speed, up to 20 000; fonts handed over have a memory of their own | by construction | ◐ how long a drawing takes could tell whether a word was measured before |
| T18 | A malicious or faulty crate | Few of them, all in Rust, a lock file, `cargo deny` for advisories, sources and licences | `cargo deny check` | ◐ some of them hold `unsafe` code; fuzzing runs them with an address sanitizer |

## Assumptions

- **The caller sets limits that fit.** The defaults allow about 256 MB for the
  largest PNG, up to 600 MB more while a very large photo is read, which a file
  of a few kilobytes can ask for, and 20 seconds for each of the steps. Who draws for many people at once bounds how many run at a time.
- **Whoever names files may read them.** The program does not ask whether a
  path on its command line is a wise one. A service must not pass on names that
  come from a diagram.
- A process that draws for strangers stands in a sandbox all the same. This
  document names what is known.

## Looking for more

`fuzz/` holds targets for [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz):
`diagram`, `formula`, `picture`, `font`, `icon` and `scene`. See
[CONTRIBUTING](../CONTRIBUTING.md). Whatever they find gets a test.
