# FilamentBro

FilamentBro is a local-first filament catalogue and workflow app built with Rust, Axum, and SQLite. It combines a searchable product catalogue with personal spool inventory, printer configurations, print profiles, drying records, test results, and print history.

## Run locally

Requirements:

- Rust and Cargo
- Windows, macOS, or Linux

From the repository root:

```powershell
cargo run --release
```

Open http://127.0.0.1:3000.

The app listens only on the local interface. Local-host checks also reject cross-site form submissions.

## Main features

- Search and filter active or archived filament products
- Add brands and filament products with manufacturer links
- Edit, archive, restore, and delete filament products
- Compare nozzle ranges on a shared temperature scale
- Save print profiles with nozzle, bed, fan, and speed settings
- Record drying sessions and print tests
- Track physical spools, purchases, remaining weight, storage, and lifecycle status
- Log spool events and update measured remaining weight
- Maintain printer/hardware configurations
- Link print history to printers, profiles, and physical spools
- View recent spool timelines and print history
- Highlight spools at or below 250 g
- Import and export FilamentBro JSON
- Export filament data as CSV
- Automatically migrate the SQLite schema

## Data and backups

Application data is stored in `filamentbro.db` in the working directory.

Stop the app before copying the database. For a portable backup, use the JSON export from the app as well as the database file. Keep backups outside the repository.

## Development

```powershell
cargo fmt --check
cargo test
cargo build --release
```

GitHub Actions runs formatting checks, tests, and a release build for pushes and pull requests.

## Project scope

The current implementation covers the local catalogue, personal inventory, printer/hardware context, print profiles, drying, tests, and print history. Community accounts, public moderation, cloud sync, plugin support, and remote printer control are not part of the local core.

## Licence 
MIT - do what you want with this abomination