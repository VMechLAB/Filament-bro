# FilamentBro

FilamentBro is a local, private filament catalogue built with Axum and SQLite. It keeps your spool inventory, manufacturer nozzle ranges, print profiles, drying logs, and print test results in one responsive workspace.

## Run

```powershell
cargo run --release
```

Open http://127.0.0.1:3000.

## Features

- Search and filter active or archived filaments
- Add, edit, archive, restore, and delete filaments
- Add brands and manufacturer source links
- Save nozzle, bed, fan, and speed print profiles
- Log drying temperature, duration, and notes
- Record pass/fail print test results
- Track physical spool inventory, purchase details, remaining weight, storage, and lifecycle
- Record printer and hardware configurations
- Link print history to printers, profiles, and physical spools
- Log spool events and update measured remaining weight
- View recent spool timelines and print history
- Surface spools at or below 250 g
- Import FilamentBro JSON exports
- Export complete JSON or filament CSV
- Automatic SQLite schema migration
- Local-host protection against cross-site form posts

The database is `filamentbro.db`. Keep it backed up and stop the app before copying it.

## Development

```powershell
cargo test
cargo fmt --check
cargo build --release
```

GitHub Actions runs formatting, tests, and a release build on pushes and pull requests.

The expanded local data model follows the FilamentDB feature addendum's core inventory and workflow direction:
printer configuration, personal spool tracking, print history, and evidence-aware export. Community, cloud sync,
plugin, and remote printer-control features remain future modules.
