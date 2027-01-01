# Project-Specific Technical Contracts

## App reset

app_reset: true
reset_cutoff: 202612312135
set_by: specification

## Date and Time Formatting

- The Rust date and time library is Jiff, declared in `Cargo.toml`.
- Locale `format.date`, `format.time`, and `format.datetime` values use Jiff's
  `strftime` format syntax. The shared formatter applies them through Jiff's
  zoned date-time formatter.
- Human-facing timestamps use the operating-system time zone; machine-readable
  timestamps remain RFC 3339 UTC.
- Locale catalogs own display layout, localized month names, digits, and
  day-period wording. This file records the implementation contract; `IDEA.md`
  remains the owner of user-visible date/time behavior.
