# fishyBash

_If you want your Bash to smell a bit fishy._

Fish-style autosuggestions and completion for Bash – without switching shells
and without replacing Readline.

fishyBash is loaded into the running Bash as a loadable builtin (`enable -f`).
Readline stays in charge of input, key bindings, history, `~/.inputrc` and
compatibility with other tools (fzf, atuin, …). fishyBash only takes over the
display and the key logic of completion.

The name says it all: Bash that behaves a little like fish.

## Usage

Exactly two mechanisms, as in fish:

1. **Grey suggestion** whenever the cursor is at the end of the line. `→` or
   `Ctrl-F` accepts it.
   - from the history first: if **atuin** is active
     (`eval "$(atuin init bash)"`), fishyBash asks atuin – preferring commands
     that already succeeded in the current directory, otherwise the newest
     successful command anywhere (including other shells). Failed commands
     are never suggested. Without atuin, Bash's history is used (including
     multi-line entries, e.g. with `shopt -s lithist`)
   - otherwise from Bash's completion, shortly after a typing pause:
     `cd Mu` → `cd Music/`, `cd Music/` → `cd Music/Album-`. If a command's
     completion takes longer than 0.25 s, fishyBash stops making such
     suggestions for that command for the rest of the session, so typing
     never stalls (`fishybash` shows which commands are affected; TAB works there
     as usual)
   - long suggestions wrap over several lines
2. **TAB with a list**
   - unique → complete directly (`cd Des` → `cd Desktop/`)
   - ambiguous → list below the line, nothing inserted
   - further TABs cycle through the **same** level, `Shift-TAB` backwards
   - while the list is open: **typing filters** the list (Backspace relaxes
     the filter), arrow keys navigate, `Enter` accepts the selection without
     running the line, space and all other keys close the list
   - the list is capped ("…and 9 more rows") and scrolls along
   - **fuzzy like fish:** if Bash finds nothing for the typed prefix, fishyBash
     searches case-insensitively, then as a substring, then as a subsequence
     – only the best kind of match counts:
     `cd doc` → `cd Documents/`, `cd dwn` → `cd Downloads/`,
     `ls --almst` → `ls --almost-all`, `cd o` → list of all directories that
     contain an "o" (matched characters highlighted, typing keeps filtering)
   - **descriptions** like in fish: for options from `--help`
     (`--all  (do not ignore entries starting with .)`), for subcommands
     (`git sta` → `status  (Show the working tree status)`, likewise cargo,
     apt, systemctl …), for command names from `whatis`, for variables their
     value (`$HOSTTYPE  (x86_64)`)

The candidates come unchanged from Bash's programmable completion
(bash-completion). That is why `cd` only offers directories.

On top of that, **multi-line prompts survive window resizes** (e.g. Starship):
plain Bash redraws only the last prompt line and leaves pieces of the upper
lines behind when the terminal rewraps; fishyBash redraws the whole prompt
(see `fishybash resize-redraw` below).

## Colors

As in fish, the input is colored while you type:

| Element                        | Default             |
|--------------------------------|---------------------|
| existing commands              | blue                |
| unknown commands               | bright red          |
| keywords (`if`, `for`)         | blue                |
| arguments and options          | cyan                |
| quoted text                    | yellow              |
| `$variables`, `$(…)`, `*`      | bright cyan         |
| redirections (`>`, `2>&1`)     | cyan, bold          |
| separators (`\|`, `;`, `&&`)   | green               |
| comments                       | red                 |
| existing paths                 | underlined          |

In the list the typed part is bold and underlined, files and directories have
their `ls` colors (`LS_COLORS`), descriptions are yellow, and the status line
has a background like in fish.

If you use **eza**, the files in the list can be colored exactly like eza
does it (including `EZA_COLORS`, `theme.yml` and eza's file kinds: images,
archives, source code, build files …) – fishyBash asks eza itself:

```bash
fishybash file-colors eza    # only possible if eza is installed
fishybash file-colors ls     # default: LS_COLORS
fishybash file-colors off
```

All colors are configurable, with specs like in fish (color names, `br…`,
`#rrggbb`, `--bold`, `--underline`, `--italic`, `--dim`, `--reverse`,
`--background=…`). Put them into `~/.bashrc` after `eval "$(fishybash init bash)"`:

```bash
fishybash color                         # show all elements with their current color
fishybash color command green --bold
fishybash color autosuggestion '#808080'
fishybash color command reset           # back to the default
fishybash highlight off                 # turn syntax colors off completely
```

The default colors only use the 16 basic colors and therefore follow the
terminal's color scheme. If `NO_COLOR` is set, the input stays uncolored.

Works in emacs and vi mode (`set -o vi`). Without an open list, all keys keep
their previous bindings: when loading, fishyBash remembers what was bound to a
key before (e.g. atuin's search on `↑`) and passes the key on to it. Other key
sequences that accept a line (for example in atuin's macros) also clear the
suggestion and the list first.

## Requirements

- Linux with Bash 5 whose Readline symbols are exported dynamically – that is
  the case e.g. on Debian and Ubuntu (Readline linked in statically) or on
  distributions that link Bash against the shared `libreadline`
- Rust 1.85 or newer (`cargo`) to build
- recommended: bash-completion; optional: `whatis` (man-db) for command
  descriptions, eza for eza-style file colors, atuin as a source of
  suggestions

## Installation and activation

With a single command, straight from GitHub:

```bash
curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh
```

The installer downloads a prebuilt release for your machine (x86_64 or
aarch64 Linux, checked against its SHA-256 checksum). If there is none, it
downloads the source and builds it, which needs Rust (`cargo`). Options are
passed after `sh -s --`:

```bash
curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh -s -- --prefix /opt/fishybash
#   --prefix DIR     install somewhere else (default ~/.local)
#   --system         for all users, into /usr/local (copies with sudo)
#   --version TAG    a specific release, e.g. 1.0.0
#   --from-source    always build from source
#   --binary         never build, only use a prebuilt release
```

From a checkout of the repository, the same script builds the working tree:

```bash
./install.sh
```

Either way it installs:

```
~/.local/bin/fishybash                    helper program for activation
~/.local/lib/fishybash/libfishybash.so    the Bash module
```

With `--system` the files go to `/usr/local/bin/fishybash` and
`/usr/local/lib/fishybash/libfishybash.so` instead. Downloading and building
still run as you; only copying the files uses `sudo`. Every user then
activates fishyBash in their own `~/.bashrc` (see below); for new accounts the
line can go into `/etc/skel/.bashrc`. A global line in `/etc/bash.bashrc` is
not recommended: it runs before each user's `~/.bashrc`, so tools like atuin
set up there would take the keys back.

The installer never touches any `.bashrc`.

To uninstall, run the installer with `--uninstall` (plus the same `--prefix`
or `--system` as for installing):

```bash
curl -fsSL https://raw.githubusercontent.com/MarxMitX/fishybash/main/install.sh | sh -s -- --uninstall
./install.sh --uninstall --system
```

It removes exactly the two installed files (and `lib/fishybash/` if it is
empty) and shows the line to delete from `~/.bashrc`. Shells that are already
running keep fishyBash until they exit.

fishyBash is activated like starship or atuin – put this line **at the end** of
`~/.bashrc`, i.e. after bash-completion and after tools like atuin, so fishyBash
can take over their key bindings and pass keys on to them:

```bash
eval "$(fishybash init bash)"
```

`fishybash init bash` only prints a short snippet that loads the library via
`enable -f` (only in interactive shells, only once). After that the builtin
`fishybash` of the same name shadows the program, so sourcing `.bashrc` again is
harmless. To update, simply run the installer again – running shells keep
their version, new shells get the new one.

The library is searched in `$FISHYBASH_LIB`, `<bin>/../lib/fishybash/libfishybash.so` and
`<bin>/libfishybash.so`. That is why it also works straight from the build
directory, without installing:

```bash
cargo build --release
eval "$(./target/release/fishybash init bash)"
```

To try it without your own configuration:

```bash
bash --norc
. /usr/share/bash-completion/bash_completion
eval "$(fishybash init bash)"
```

| Command                                  | Effect                                        |
|------------------------------------------|-----------------------------------------------|
| `fishybash`                              | show the status                               |
| `fishybash rows N`                       | height of the list (default 8 rows)           |
| `fishybash complete-suggestions on\|off` | suggestions from completions too (default on) |
| `fishybash descriptions on\|off`         | descriptions in the list (default on)         |
| `fishybash highlight on\|off`            | syntax colors of the input (default on)       |
| `fishybash file-colors ls\|eza\|off`     | file colors in the list (default ls)          |
| `fishybash history auto\|atuin\|bash`    | source of suggestions (default auto: atuin if it records the shell) |
| `fishybash resize-redraw auto\|full\|last` | prompt after a window resize (default auto, see below) |
| `fishybash color [NAME COLOR…\|reset]`   | show or change colors                         |
| `fishybash --version`                    | show the version                              |
| `enable -d fishybash`                    | turn fishyBash off, Readline is restored      |

After the window was resized, Bash redraws only the last line of a
multi-line prompt (e.g. Starship's). Terminals that rewrap their contents on
resize (VTE/GNOME Terminal, Konsole, WezTerm, Alacritty, …) then leave pieces
of the upper lines behind when the window gets narrower than the prompt.
`full` clears and redraws the whole prompt instead; `last` behaves like Bash.
`auto` uses `last` when kitty's or Ghostty's shell integration is active –
these terminals erase the prompt on resize themselves and expect Bash's
behavior – and in xterm, which does not rewrap; inside tmux (which rewraps)
and everywhere else it uses `full`. On another terminal that does not rewrap,
choose `last`.

You can also bind the Readline commands yourself (`bind`, `~/.inputrc`):
`fishybash-complete`, `fishybash-complete-backward`, `fishybash-up`, `fishybash-down`, `fishybash-left`,
`fishybash-right`, `fishybash-accept-line`.

fishyBash stays inactive in scripts, with `bash --noediting` and in `read -e`.

## Structure

```
crates/fishybash-core   pure logic without Bash: list (filter, layout, scrolling),
                        suggestions, fuzzy matching, lexer for the syntax colors,
                        parsing --help/whatis/eza output, colors, line wrapping.
                        Plain unit tests.
crates/fishybash        the Bash module (cdylib):
                          hooks       Readline calls into fishyBash (redisplay, match list, key input)
                          commands    fishyBash's Readline commands (TAB, arrows, Enter)
                          keys        key bindings, remembering and restoring them
                          menu        the completion list (open, filter, navigate)
                          suggestion  the grey suggestion (history, atuin, completion)
                          render      drawing suggestion and list
                          paint       syntax colors of the input
                          complete    Bash's completion without inserting, fuzzy search
                          describe    descriptions (whatis, --help, variables)
                          filecolors  file colors (LS_COLORS, eza)
                          atuin       querying atuin
                          builtin     the `fishybash` command
                          state       global state
                          ffi, rl, term, process   Bash/Readline, terminal, environment
                        End-to-end tests in tests/e2e/ (split by topic).
crates/fishybash-cli    the `fishybash` program for  eval "$(fishybash init bash)"
install.sh              installer (curl | sh, or from a checkout)
scripts/package.sh      build a release archive (dist/)
.github/workflows       release: checks and release archives for every version tag (1.2.3)
```

How it hooks into Readline:

- `rl_redisplay_function`: Readline draws the line as usual (without colors).
  Then fishyBash writes the same characters in color at the same positions – but
  only if its position calculation matches Readline's cursor exactly – and
  adds the grey suggestion at the end of the input (also for wrapped or
  multi-line input) as well as the list below. Everything is sent as
  synchronized output (DEC 2026), so nothing flickers.
- `rl_completion_display_matches_hook`: Readline hands the match list to
  fishyBash instead of printing it itself.
- Window resize: Readline's own redraw would print the whole prompt again
  below the old one, so fishyBash clears the prompt and redraws it itself
  (`resize`).
- `rl_getc_function`: when Readline needs the next key and a suggestion is
  pending, fishyBash waits up to 0.1 s for input; after that typing pause it
  asks atuin or Bash's completion. The key itself is always read by Readline's
  own `rl_getc` (see [Notes on compatibility](#notes-on-compatibility)).
- Inserting (including quoting and `/` for directories) is done by Readline's
  `menu-complete`; fishyBash only drives it.
- All Readline symbols are resolved from `/bin/bash` at runtime; no Bash
  headers are needed.
- Every entry point from C is guarded: an internal error turns fishyBash off and
  restores Readline, the shell keeps running.
- The library is built with `-z nodelete` because Readline keeps pointers to
  its commands.

## Development and tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all --check
cargo doc --workspace --no-deps --document-private-items
```

The end-to-end tests (`crates/fishybash/tests/e2e/`) start real interactive Bash
instances in a pseudo-terminal (80×20), load fishyBash, type keys and check the
screen through a terminal emulator. They need bash-completion under
`/usr/share/bash-completion/` and `whatis` (man-db); the eza and atuin tests
skip themselves if those programs are missing. With `FISHYBASH_SO=/path/libfishybash.so`
a specific library can be tested (e.g. the release build).

Every `unsafe` block carries a `SAFETY` comment (checked by clippy).

To publish a release, bump the version in `Cargo.toml`, add its entry to
[CHANGELOG.md](CHANGELOG.md) and push a tag:

```bash
git tag -m 1.0.0 1.0.0 && git push origin 1.0.0
```

The release workflow first runs the checks above (formatting, clippy, all
tests); if one fails, no release is created. Then it builds
`fishybash-<target>.tar.gz` (plus `.sha256`) for
x86_64 and aarch64 Linux with `scripts/package.sh` and attaches them to a
GitHub release, where `install.sh` finds them.

## Limitations

- Syntax highlighting uses a simple lexer, not a complete Bash parser (e.g.
  heredoc contents are colored like commands). If fishyBash's position
  calculation does not match the prompt (very exotic prompts,
  `horizontal-scroll-mode`), the line simply stays uncolored.
- Fuzzy search only applies to the last path component (`Music/alb` finds
  `Music/Album-…`, but `music/alb` does not) and only when Bash finds nothing
  for the prefix. Case can additionally be ignored for the prefix with
  Readline's `set completion-ignore-case on` (in `~/.inputrc`).
- Descriptions exist for command names (`whatis`), options and subcommands
  (`--help`, for git additionally `git help -a`) and variables – not for
  files. For security reasons `--help` is only run for programs in system
  directories (`/usr`, `/bin`, `/sbin`, `/opt`, `/snap`) and `~/.cargo/bin`,
  for at most 0.7 s each, and the result is cached.
- Suggestions from completions run inside Bash itself: the first time, a very
  slow completion function can delay input briefly; after that it is skipped
  for suggestions (turn them off entirely with `fishybash complete-suggestions off`).
- To underline paths, fishyBash reads each directory once per prompt, in the
  foreground. On very slow network drives the first key in a new directory can
  therefore stall briefly (`fishybash highlight off` turns highlighting off).

## Tested systems

| System    | Bash   | Readline                                  |
|-----------|--------|-------------------------------------------|
| Debian 13 | 5.2.37 | linked in statically, symbols exported    |
| Fedora 45 | 5.3.15 | linked in statically, symbols exported    |

Redrawing multi-line prompts after a window resize was tested in these
terminals:

| Terminal | `resize-redraw auto` uses                     |
|----------|-----------------------------------------------|
| Tilix    | `full`                                        |
| Konsole  | `full`                                        |
| Ghostty  | `last` (Ghostty's shell integration redraws)  |
| kitty    | `last` (kitty's shell integration redraws)    |
| xterm    | `last` (xterm does not rewrap)                |
| tmux     | `full` (in any terminal)                      |

In kitty, a window that grows taller keeps the prompt where it is and leaves
the rows below empty; plain Bash behaves the same there.

The automated tests also pass on Ubuntu 24.04 (Bash 5.2.21, GNU coreutils)
and Ubuntu 26.04 (Bash 5.3.9, uutils coreutils); the release workflow runs
them on GitHub's current Ubuntu runner.

## Notes on compatibility

fishyBash computes suggestions from atuin and Bash's completion during typing
pauses. Readline's intended interface for such idle work is `rl_event_hook`,
but with an event hook set, Readline reads keys through its internal function
`rl_gather_tyi` instead of `rl_getc`. In some Bash builds that function only
waits for input and never reads it – with Bash 5.3 on Fedora 45 the shell
would no longer react to any key. fishyBash therefore wraps
`rl_getc_function` instead: it waits for the typing pause itself and always
lets Readline's `rl_getc` read the key, which works in every build. It does
not set `rl_event_hook`; another tool that sets it switches Readline back to
the other path, and suggestions from atuin and completion are then no longer
computed.

Newer GNU coreutils (e.g. 9.11 on Fedora 45) print `--help` with bold option
names and hyperlinks; fishyBash removes these control sequences before reading
the option descriptions. uutils coreutils (the default since Ubuntu 25.10)
put each description on the line below the option, which fishyBash reads as
well. For command names, fishyBash only takes `whatis` entries from the manual
sections for commands (1, 6, 8): uutils installs no page for e.g. `basename`,
and the C function `basename(3)` would be the wrong description.

## License

MIT – see [LICENSE](LICENSE).
