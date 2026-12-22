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
one output file. The library opens nothing: a program that has Iteru built in,
such as an agent, hands over the diagram as text and icons, pictures and fonts
as bytes through `iteru::make` and `iteru::check`, and gets bytes back.

## Threats

✅ controlled and tested, ◐ partly, ☐ open.

| ID | Threat | Control | Test | Status |
|---|---|---|---|---|
| T1 | **A diagram runs something**: scripts, `click` with a callback, HTML in labels | There is nothing that could run it. Callbacks are dropped, tags in labels are text or plain formatting | `scripts_and_links_do_not_reach_the_svg`, `mutated_diagrams_do_no_harm` | ✅ |
| T2 | Script or foreign markup in the SVG, through a text, a name, a colour, a font name or a scene from elsewhere | Every text is escaped, the only thing that moves is the offset of dashes (checked by name and value in every test), colours and numbers are written from parsed values, font names keep only letters, digits, spaces and `-_.+`. A fixed list of elements and attributes | `check_svg_is_harmless` in nearly every test, `a_scene_from_elsewhere_cannot_hurt_the_svg` | ✅ |
| T3 | **Loading something from an address**: tracking, reaching into an internal network, reading local files | No network and no file access in the library. Pictures exist only as data or handed over by the caller; an address is a name and nothing more | `pictures_are_drawn_from_what_is_handed_over`, fuzzing: the only addresses in an SVG are `data:image/` | ✅ |
| T4 | A link leads a reader to a trap | Links are off unless the caller asks. Then only `http`, `https`, `mailto`, without characters that end an attribute, opened without access to the page | `links_work_only_when_asked_for`, `a_ticket_cannot_change_where_a_link_leads` | ◐ with `--links` the author decides where they lead |
| T5 | Using up memory or time by size, number, nesting or references to references | [Limits](../crates/iteru/src/limits.rs) on all of them, checked while reading; a clock for layout and painting, asked also within a line of many pieces or dashes. A job (`make`, `check`) has one clock for all it does: the files handed over, the icons taken from packs, the drawing and the PNG. The end of a line is looked for once, however many statements stand in it | `tests/hostile.rs` and `tests/review.rs` reach the limits, `a_photo_that_claims_long_lists_is_read_at_once`, `a_line_of_many_statements_is_not_read_again_for_each`, `the_files_of_a_job_are_read_within_its_time`, `icons_are_taken_from_packs_within_the_time_of_the_step` | ◐ reading a diagram is not stopped by the clock: its work should grow with the size of the input, which is limited. Lines of many statements once took far longer; that is mended and tested, and long inputs of every kind were tried, but it is not proven for every reader |
| T6 | A small file that becomes a huge picture | At most 16384 pixels a side, at most `max_pixels` for a PNG and for each picture in a diagram, whatever the output; decoders with limits of their own; the bytes of pictures count as often as they are shown | `pictures_have_a_limit`, `limit_dimension_and_pixels`, `a_picture_too_large_to_open_does_not_get_into_an_svg` | ✅ who shows an SVG with many large pictures needs memory for all of them |
| T7 | A crash: stack, overflow, a number that is none | Depth is bounded before anything recurses, so that a thread with 512 KiB of stack is enough (1 MiB without optimisation); no `unsafe`; overflow ends the program in release builds too, instead of going on with a wrong size | `limit_depth`, `what_can_be_drawn_can_go_through_json`, `diagrams_in_diagrams_go_through_json_at_any_depth_that_is_read`, `wild_numbers_in_the_config_are_tamed`, `numbers_far_out_stay_harmless`, fuzzing | ✅ a library takes this setting from the program it is built into |
| T8 | A damaged or hostile picture attacks its decoder | Decoders in Rust; a damaged picture is an error, and so is one that breaks off | `a_damaged_picture_is_an_error_in_a_png`, `a_photo_that_breaks_off_is_an_error`, fuzzing `picture` | ◐ the SVG holds the pixels as they came, so the decoder of the viewer sees them |
| T9 | A damaged or hostile font attacks its reader, or a coloured glyph has endless layers | `harfrust` and `read-fonts` in Rust; only files the caller names. A coloured glyph has at most 16 384 steps, 64 nested clips, 24 million pixels in all its layers, 400 000 points and pictures of 4 million pixels, and is worked out with at most 1536 pixels a side | fuzzing `font`, `a_damaged_coloured_font_does_no_harm` | ◐ the clock is asked between signs, pieces of text and layers, not within one. A picture in a font that cannot be read is not tried again for each sign (`a_file_that_cannot_be_read_is_not_tried_again`) |
| T10 | **A photo gives away where and with what it was taken**, or carries a small copy of what was cut off | Only parts known to be about pixels, colours and the turn are kept when a picture is read. Exif, XMP, comments, previews, data behind the end and everything unknown are left out | `a_photo_does_not_say_where_it_was_taken`, `a_png_carries_only_its_pixels`, `nothing_hides_in_the_parts_of_a_photo_that_are_kept`, `nothing_hides_in_a_png_that_breaks_off` | ◐ the profile of the colours is kept as it is, and its description may name the kind of screen or camera |
| T11 | Messages that steer a terminal, hide a line or look like another message | Text of others is quoted short, in one line, without control characters, characters that turn the direction and characters that cannot be seen | `messages_cannot_steer_a_terminal_or_add_lines`, `the_program_prints_no_control_characters_of_others`, `errors_are_short_and_name_what_is_known`, `names_cannot_add_a_line_to_a_message`, `messages_show_where_something_cannot_be_seen` | ✅ |
| T12 | A text that reads other than it is, by turning its direction | The characters that force a direction are left out of SVG and PNG. The marks that only hint at one count in a text with Hebrew, Arabic or similar letters, which need them, and are left out of all others | `characters_that_turn_text_around_stay_out_of_the_svg`, `marks_for_the_direction_count_only_beside_letters_that_have_it` | ◐ beside such letters, signs and numbers stand where the rules of that script put them; letters that look alike are not told apart |
| T13 | A scene brings the trap to another program | A scene is data with a schema. Links are checked again when an SVG is written | `a_scene_from_elsewhere_cannot_hurt_the_png_writer`, `a_scene_from_elsewhere_cannot_hurt_the_svg` | ◐ a program that reads a scene has to escape texts and check links itself |
| T14 | Text meant for an agent: "ignore your instructions" in a label, tiny or in the colour of the ground | Not the job of this layer: it is text the author wrote. Messages quote little of it | | ☐ who lets an agent read diagrams or pictures must treat them as data |
| T15 | A picture that lies: a chart with a cut axis, a button that is none | Not the job of this layer | | ☐ |
| T16 | Different pictures from the same diagram, so that what was checked is not what is shown | The same input gives the same bytes; the clock and the fonts of the machine are never asked | fuzzing draws every SVG of a diagram twice, `the_hand_drawn_look_is_drawn_on_request_and_the_same_every_time` | ✅ only the time limit depends on the machine |
| T17 | One diagram learns about another in the same process | Only the widths of words are remembered, for speed, up to 20 000; fonts handed over have a memory of their own | by construction | ◐ how long a drawing takes could tell whether a word was measured before |
| T18 | A malicious or faulty crate | Few of them, all in Rust, a lock file, `cargo deny` for advisories, sources and licences, run with every push. The build script only packs the bundled fonts with `flate2`; a test compares them with the published files | `cargo deny check`, `the_bundled_fonts_are_unpacked_as_they_were_published`, and the same for `fuzz/`, which is not shipped | ◐ some of them hold `unsafe` code; fuzzing runs them with an address sanitizer |
| T19 | An SVG icon that never ends, holds itself or is far larger than its file | At most 1 MB, 20 000 elements, 5000 drawn with every use counted, 100 000 steps of outlines, 20 000 bytes of text with every use counted and also where it is not seen, 64 levels, 40 steps of a filter. Of style: 2000 rules and 20 000 properties, both counted for each selector, 8 classes in one step, the properties of a rule kept once, the rules of an element looked for once, and that work counted. All pictures in it have 16 million pixels together; one that is used many times is read once. What holds itself is refused. 512 pixels a side, and five seconds for reading and painting together, asked for each element and each part that is painted, and never more than the step has left. A drawing of a pack with many names is made once in a step, and painted icons count as the pictures of the diagram do | `no_drawing_takes_long_or_does_harm`, `text_in_a_drawing_is_counted_with_every_use_and_where_it_is_not_seen`, `the_pictures_in_a_drawing_have_a_size_together`, `the_rules_of_style_in_a_drawing_are_work_that_is_counted`, `the_properties_of_a_rule_are_kept_once_for_all_its_selectors`, `properties_are_counted_for_each_selector_they_hold_for`, `the_rules_of_an_element_are_looked_for_once_and_the_work_is_counted`, `a_picture_that_is_shown_many_times_is_read_once`, `no_picture_is_read_once_the_time_is_over`, `the_end_of_a_name_is_looked_for_nearby_only`, `a_drawing_with_many_names_is_read_once_in_a_step`, `a_drawing_is_not_read_once_the_time_of_the_step_is_over`, `painted_icons_from_packs_count_as_pictures`, fuzzing `icon` | ◐ splitting the file into its elements is not stopped by the clock, the size of the file bounds it; one element between two looks at the clock can take as long as its attributes are |
| T20 | A program that has Iteru built in is handed many or large files with a diagram, or icons that a diagram could not hold | The number of files (`max_files`), each file of icons (`max_icon_file_bytes`), each picture (`max_picture_bytes`) and all fonts together (`max_font_bytes`) have limits; icons and pictures handed over are checked as if they stood in the diagram, also their number and names; a diagram written out with its icons is read again before it is given back; the fonts hold for the one call only. No file, connection, thread or variable of the environment is touched | `files_handed_over_are_named_and_counted`, `the_limits_of_a_job_hold`, `a_job_has_a_scale_that_works`, `the_files_of_a_job_are_read_within_its_time` | ◐ the drawings handed over are read within the time of the job; the JSON of packs, the pictures and the fonts are read without asking the clock: their size bounds the time |

## Assumptions

- **The caller sets limits that fit.** The defaults allow about 256 MB for the
  largest PNG, up to 1 GB more while a very large photo is read, which a file
  of a few kilobytes can ask for, and 20 seconds for each of the steps, or for a whole job. Who
  draws for many people at once bounds how many run at a time.
- **Whoever names files may read them.** The program does not ask whether a
  path on its command line is a wise one. A service must not pass on names that
  come from a diagram.
- A process that draws for strangers stands in a sandbox all the same. This
  document names what is known.

## Looking for more

`fuzz/` holds targets for [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz):
`diagram`, `formula`, `picture`, `font`, `icon` and `scene`. See
[CONTRIBUTING](../CONTRIBUTING.md). GitHub runs them once a week. Whatever they
find gets a test.
