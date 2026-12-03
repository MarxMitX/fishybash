# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), versions follow [Semantic Versioning](https://semver.org/).

## [1.0.0] – 2026-12-03

First public version.

### Added
- Loadable Bash builtin (`enable -f`) that keeps Readline in charge of input, key bindings, history and `~/.inputrc`;
  activation with `eval "$(fishybash init bash)"`.
- Grey autosuggestions at the end of the line, accepted with `→` or `Ctrl-F`: from atuin (successful commands,
  preferring the current directory) or Bash's history, otherwise from Bash's completion after a typing pause; slow
  completions are skipped for suggestions.
- TAB completion with a list below the line: cycling with TAB / `Shift-TAB`, filtering by typing, arrow-key
  navigation, `Enter` to accept without running the line.
- Fuzzy matching like fish (case-insensitive, substring, subsequence) when Bash finds nothing for the prefix.
- Descriptions for options (`--help`), subcommands, command names (`whatis`) and variables.
- Syntax highlighting of the input with configurable colors (`fishybash color`), `LS_COLORS` or eza file colors in
  the list, `NO_COLOR` support.
- Emacs and vi mode; previous key bindings (e.g. atuin) are kept and passed on.
- Installer (`install.sh`) with prebuilt archives for x86_64 and aarch64 Linux, building from source as fallback,
  `--prefix`, `--system`, `--version` and `--uninstall`.
