# BooksCraft

A desktop accounting and finance app for a small company, built in Rust with [egui](https://github.com/emilk/egui). It keeps double-entry books, and covers receivables, payables, banking, revenue, fixed assets, tax, budgets and financial reporting in one window.

**Status:** working prototype (v0.1.0). Data lives in a local file. No server, no live bank feeds and no multi-user backend yet.

![BooksCraft financial dashboard](app/shots/now.png)

## What it does

The sidebar has 14 sections, and each maps to working screens:

- **Overview**: financial dashboard, health and cash position, outstanding receivables and payables, upcoming payments, alerts, activity feed.
- **General Accounting**: general ledger, journal entries, chart of accounts, trial balance, accounting periods, opening balances, recurring entries, account reconciliation, year-end close.
- **Banking & Cash**: bank, credit card and cash accounts; bank transactions; bank reconciliation.
- **Income & Revenue**: sales transactions, subscription and shop revenue, payment-processor events (deduplicated, so the same event is never posted twice).
- **Expenses / Accounts Payable / Accounts Receivable**: bills, expenses, employee reimbursements, invoices, customers, vendors, aging.
- **Assets & Liabilities**: fixed asset register and depreciation schedules.
- **Tax Center**: tax rates and liability tracking.
- **Budgeting & Forecasting**: budget grids and forecasts.
- **Financial Reports**: 23 reports, including P&L, balance sheet, cash flow, trial balance, AR/AP aging, revenue by source, financial ratios, and customer and vendor statements. Each one drills down to its source transactions and exports to CSV, Excel and PDF.
- **Documents & Records / Accounting Settings**: attached documents, permissions, and company and policy settings.

Items planned for later phases, such as purchase orders and recurring invoices, appear in the menu with a page that names the phase they belong to.

## Quick start

You need a Rust toolchain recent enough for edition 2024 (Rust 1.85 or newer).

```bash
git clone <this-repo> && cd <this-repo>/app
cargo run --release
```

The first launch creates a sample company, **BooksCraft Inc.**, with sample 2026 activity, so every screen has data to show.

On Linux, eframe needs the usual windowing and graphics libraries. On Debian or Ubuntu that typically means `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev` and `libgl1-mesa-dev`. This list is not verified against a clean machine.

## Usage

```bash
bookscraft                              # open your books (sample company on first run)
bookscraft --page "Trial Balance"       # open straight to a page, by its sidebar label
bookscraft --screenshot shot.png        # render the demo, save a PNG, exit
```

From a checkout, prefix with `cargo run --release --`. For example, run `cargo run --release -- --page "Profit & Loss"`.

- `--page` matches a sidebar label, ignoring case.
- `--screenshot` always uses the in-memory demo company on a fixed date (2026-11-30) and **writes nothing to your data folder**. It is safe to run against real books. It combines with `--page`.

## Data and configuration

| Setting | Default | Notes |
|---|---|---|
| `BOOKSCRAFT_DATA` (env var) | unset | Folder for the books. Overrides every default below. |
| Linux | `$XDG_DATA_HOME/bookscraft/finance`, else `~/.local/share/bookscraft/finance` | |
| macOS | `~/Library/Application Support/BooksCraft/finance` | |
| Windows | `%APPDATA%\BooksCraft\finance` | |

The books are one file, `books.json`. Every save goes to a temp file first and then gets renamed over the old one, so a crash cannot leave a half-written file. Timestamped backups go to `backups/` in the same folder. The integrity of the file is checked on load. If the file can't be read, the app shows demo data and **does not overwrite** the saved file.

To start a fresh trial set of books without touching your real ones:

```bash
BOOKSCRAFT_DATA=/tmp/bookscraft-trial cargo run --release
```

## How it's built

The project is one crate with two targets:

- **Library (`bookscraft`)**: the accounting engine. It contains no UI code.
- **Binary**: the egui desktop interface. It reads engine state only through shared references. Every change goes through a method on `Books` that checks permissions, validates, posts atomically and writes an audit trail entry.

Some rules the engine enforces:

- Money is stored as integer cents. Accounting math never uses floating point.
- Every journal entry must balance. Posted entries are immutable, and corrections are made by reversal.
- Nothing can post into a closed period.
- The trial balance always ties, and assets always equal liabilities plus equity.

```text
app/
├── Cargo.toml
├── shots/                 reference screenshots
└── src/
    ├── main.rs            CLI flags, window setup
    ├── lib.rs             library root
    ├── engine/            accounting engine (UI-free)
    │   ├── books.rs       ledger, periods, permissions, audit trail
    │   ├── model.rs       accounts, entries, parties, documents
    │   ├── money.rs       integer money type
    │   ├── date.rs        calendar dates, no external crate
    │   ├── operations.rs  invoices, bills, expenses, reimbursements
    │   ├── banking.rs     bank accounts, transactions, reconciliation
    │   ├── revenue.rs     subscription/shop revenue, processor events
    │   ├── planning.rs    fixed assets, tax, budgets, forecasts, documents
    │   ├── reports.rs     financial statements and the 23 reports
    │   ├── export.rs      CSV / Excel / PDF export
    │   ├── closing.rs     year-end close
    │   ├── storage.rs     atomic save, load, backups
    │   ├── seed.rs        demo company
    │   └── tests.rs       engine test suite
    └── ui/
        ├── mod.rs         app state, page dispatch
        ├── nav.rs         sidebar sections and top bar
        ├── widgets.rs     theme, tables, charts
        ├── pages_core.rs  dashboard, reports, journal, accounts, periods
        ├── pages_ops.rs   banking, sales, bills, expenses
        └── pages_more.rs  assets, tax, budgets, forecasts, documents, settings
```

## Development

All commands run from `app/`:

```bash
cargo build            # debug build
cargo test             # 30 engine tests
cargo run -- --screenshot shots/now.png   # refresh the README screenshot
```

The tests cover the core accounting rules: balanced and unbalanced entries, immutability, reversals, closed periods, idempotent processor events, the trial balance, and A = L + E.

## Limitations and open questions

- **Not connected to any platform.** Storage is a local JSON file. There is no auth, no database, and no live payment-processor or bank connection.
- **Accounting policy defaults need a CPA's sign-off.** These include the fiscal year start, recognition of annual subscriptions (ratable daily vs monthly), principal vs agent for shop sales, opening balances, and book vs tax depreciation.
- **Placeholders**: purchasing and procurement, payroll, multi-currency, and live bank feeds.
- **Tested on Linux only.** The code has macOS and Windows paths, but those builds haven't been run.
- Books saved under the app's earlier name are not migrated.

## Repository layout

`app/` is the product. The other top-level files (`craft.json`, `feed.json`, `investigation.cany/`, `checks/`, `capture/` and the session logs) are build-workspace records from the tool that generated the app. They are not needed to build or run it.

## License

[MIT](LICENSE). Anyone may use, copy, modify and redistribute the code, commercially or not, provided the copyright notice is kept.
