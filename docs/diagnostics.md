# Local diagnostics edition

Use this edition to investigate slow operations or classified failures on your own machine. The normal **production** download omits Bdesk diagnostic probes, storage and collection. No setting activates them. Both editions still return ordinary command errors and keep operating state. Neither transmits diagnostic records.

## Select and restore

Verify the separately labeled DEVELOPMENT-LOGGING archive and its SHA-256 using the [build and installation guide](build.md). Use an idle desktop, stop both controllers and close old clients, tray and viewer before changing editions. Keep the matching standard archive. From the unpacked development directory run

```sh
bash install.sh --accept-local-diagnostics
bdesk version
bdesk health
```

Expect edition `diagnostics` and the development warning. Open fresh MCP clients. Only a selected packaged diagnostics executable writes events. CLI Stop and status remain available across editions. Restart a stale MCP process before calling tools. Restore production by following the same idle procedure and running `bash install.sh` in the standard package. Verify edition `production`. Restart clients. Switching back leaves existing records on disk.

## Local storage

Use a local, unsynced home and exclude the directory from external synchronization and backups. Bdesk cannot control other programs running as you. Supported filesystems are ext, XFS, btrfs and tmpfs with file creation timestamps. Unsafe directories, links, unknown filesystems and competing writers can cause dropped records. No fallback destination is used. Health reports selection and process-local degradation. A new CLI process cannot report another process’s losses.

The owner-only directory is `~/.local/state/bdesk/diagnostics`. A single JSONL stream rotates between bdesk.jsonl and bdesk.jsonl.1 at 50 MiB each. Files expire seven days after creation on subsequent writes. After an interrupted write the next writer discards an incomplete final line before appending. Dormant files remain until use or manual removal. Inspect locally with `less ~/.local/state/bdesk/diagnostics/bdesk.jsonl`. After stopping diagnostics clients, remove just these two files to clear history. Never attach them to an issue, provide them to a remote agent or include them in a release.

## Reading the events

Native operations distinguish reads, shortcuts, presses, invocations, clicks, screenshots and crops. The outcome is an allowlisted error code, ok or other. Controller Plan records include the requested count and ordered action categories for arrays of up to 12 steps. Use completed, failed_step, remaining, action, stage and effect when present. Requested actions after an interruption may never have executed. Arguments, shortcut chords, selectors and step results are excluded. Timing alone cannot establish intent.

- Operation and error records use fixed categories, wall time in Unix milliseconds, elapsed microseconds, response byte length where available (images omitted) and available result counts. Compact desktop and app calls use the same action categories as their expanded counterparts. Unknown names become other. A temporary trace number links client and controller work. Nested calls can overlap. Do not sum their durations. Infer repeated operations only within known task boundaries.
- Samples aggregate active viewer or controller work over at least one second. CPU fields are cumulative process ticks, RSS is in pages, pending counts queued records and lost counts dropped writes. Viewer render time is in microseconds and over_budget counts missed rendering deadlines. It cannot measure physical display refresh. Inactive periods may have no samples.
- No raw input, text, URLs, images, identifiers from sessions, arguments, clipboard, UI trees or free-form errors are recorded. Timing and frequency can still reveal usage patterns. All analysis stays local.

## Verification

Run `just check` with locked dependencies. Run the local storage test separately using `cargo test --locked --offline --features diagnostics --bin bdesk diagnostics::store -- --ignored`. In disposable homes run the [candidate gate](candidates.md). Confirm no network attempts for diagnostics, loss under contention without blocking Stop, the matched operation and error cases, and no further writes after switching back.

Compare warm repeated operations on the same host and commit. Require median overhead at most 5%, p95 at most 10%, idle CPU increase at most one percentage point, and unchanged Stop and takeover behavior. Record samples and variability locally. Investigate noisy results and misses before clearance.
