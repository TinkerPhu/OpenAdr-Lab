# Key Learnings

## SQLx Offline Cache

- Hash = SHA-256 of the exact query string between `r#"` and `"#` (whitespace matters)
- File naming: `.sqlx/query-{hash}.json`, `hash` field inside must match
- When modifying SQL in Rust source, must update/rename `.sqlx` cache files with new hash
- **Preferred workflow** — generate cache on Node1 (safest, reads the exact bytes Rust will compile):
  1. Push Rust code changes to the fork
  2. Pull on Node1
  3. Run hash script on Node1 reading the actual `.rs` file:
     ```python
     import hashlib, re, json
     with open('openleadr-vtn/src/data_source/postgres/event.rs') as f: content = f.read()
     queries = re.findall(r'r#"(.*?)"#', content, re.DOTALL)
     for i, q in enumerate(queries): print(i, hashlib.sha256(q.encode()).hexdigest())
     ```
  4. Copy an existing `.sqlx/query-*.json`, update `hash` + `query` fields, save as new filename
  5. Commit from Node1 and push
- **Alternative (Windows-safe)** — define SQL inline in a Python `.py` script file, run on Windows with `python gen_sqlx_cache.py`. This avoids reading the `.rs` file (avoiding CRLF/LF ambiguity) because Python string literals use `\n` (LF), matching what Rust/SQLx sees on Node1. Verified working in Phase 17.
- **Risk**: if the Edit tool alters whitespace inside the SQL `r#"..."#` block (e.g. strips trailing spaces), the hash changes silently and the build fails 25 min later — always verify the generated hash against what Node1 computes
- **Symlink note**: `openleadr-vtn/.sqlx` → `../.sqlx`. Use `.sqlx/` path for `git add`, not `openleadr-vtn/.sqlx/`
- **When replacing a cache file**: (1) DELETE the old file (`git rm`), (2) create new file with correct hash as filename AND in `hash` field, (3) **update the `query` field** inside the JSON to match the actual current SQL text from the source. Copying an old file and only changing `hash` field leaves stale query text → SQLx "hash collision" error
- **The `query` field inside the cache JSON must match the SQL in the `.rs` file exactly** — if it doesn't, SQLx detects the mismatch and fails
- **Cross-platform hash verification for PRs** — when creating `.sqlx` cache files on Windows for GitHub CI (Linux), verify hashes account for CRLF→LF conversion
- A wrong hash wastes ~25 min per rebuild cycle on Node1
- **`cargo sqlx prepare --workspace` is the ground-truth alternative to hand-editing hashes** (GB-04, 2026-08-13) — heavier but authoritative: bring up just the `db` service from `tests/docker-compose.openleadr-test.yml`, apply `openleadr-vtn/migrations/*.sql` directly via `psql` (no sqlx-cli needed — `sqlx::migrate!` only runs at app-binary startup, which won't compile until the cache exists), then run `cargo sqlx prepare` from a container on the same docker network with a live `DATABASE_URL`. `sqlx-cli` isn't preinstalled in `tests/Dockerfile.openleadr-test`; its newest version needs a newer rustc than the pinned `rust:1.90-alpine` image, so pin the install version to match this repo's `sqlx` version (`cargo install sqlx-cli --version 0.8.6 --no-default-features --features postgres,rustls --locked`). Verify with a `SQLX_OFFLINE=true cargo build` before committing.
- **A DB column computed application-side and populated only by `create()`/`update()`** (like GB-04's `ends_at`) **is invisible to raw-SQL test fixtures** (`fixtures/*.sql`) — they insert rows directly, bypassing the Rust write path, so the new column silently defaults to `NULL` instead of the value the app would compute. Backfill the fixture's own INSERT statements by hand at the same time the migration lands, or fixture-based tests pass/fail for reasons that don't match production behavior.

## Windows Gotchas

- **NEVER use `2>nul`** in Bash tool on Windows — creates a literal file named `nul` that's hard to delete. Use `2>/dev/null` instead
- **Subst drive C:\DriveD (formerly D:) warning** — Vite/vitest resolves paths through the real filesystem, causing old `C:/DriveD/Tinker/...` subst aliases to break `setupFiles`, `resolve(__dirname)`, etc. Always run from the real path `C:\DriveD\...`.
  - **Fix for vite.config.ts**: do NOT use `resolve(__dirname)` for `root`. Omit `root` entirely.
  - **Fix for tests**: always run `npm test` from the real path: `cd C:\DriveD\Tinker\OpenAdr-Lab\...\ui && npm test`
  - **Docker builds are unaffected** (they run inside the container)

## Docker & Compose

- **nginx caches upstream hostnames at startup** — `proxy_pass http://hostname/` resolves the hostname once when nginx starts, not per-request. If upstream containers are rebuilt and get new IPs, nginx still routes to the old IP (now stale or pointing to a different container). Fix: restart the nginx container after rebuilding any upstream service. In this project: always restart `ven-ui-1` after rebuilding `ven-1`, `ven-2`, or `ven-3`. Symptom: wrong data served (e.g. ven-1 proxy returning heater data from ven-2).
- Docker Compose project name = directory name; don't duplicate in service names
- Docker Compose `.env` files silently override `${VAR:-default}` in YAML — always check for stale `.env` values after changing defaults
- `--abort-on-container-exit` kills everything when ANY container exits — don't use one-shot containers alongside it
- When multiple containers on a shared host need ports, pick a dedicated range (e.g. 82xx) to avoid conflicts with existing services
- Stale test DB can cause mass test failures — `docker compose down -v` removes ephemeral DB volumes
- **`docker compose` working directory matters** — `docker compose -f path/to/compose.yml run ...` resolves `context: .` relative to the compose file, but the entrypoint's `WORKDIR` and behave's `paths` setting depend on the build context being correct. Running `docker compose` from the wrong directory can cause `ConfigError: No steps directory` or similar path resolution failures. Always run from the project root: `cd /srv/docker/openadr_lab && docker compose -f tests/docker-compose.test.yml run ...`
- **`docker compose build <service>` is the reliable rebuild** — `docker compose run --build <service>` may rebuild only dependency images, not the named service itself. When source code changes, explicitly run `docker compose build <service>` first, then run normally
- **Named cargo volume + stale image = silent false-negative** — after source changes, if the Docker image hasn't been rebuilt, Cargo sees matching fingerprints in the named target volume and skips recompilation. New test functions silently don't appear in output (no error, no compilation). Always rebuild the image explicitly before relying on test results
- **`docker run` outlives the SSH session/Bash-tool call that started it** — even without `nohup`, a plain `docker run --rm` left running when the local tool call is killed or times out keeps running on the remote docker host, invisible until the next `docker ps`. `nohup ... & disown` over SSH can also appear to hang locally (SSH doesn't always return promptly even when the child is fully detached) — don't assume a "killed"/timed-out launch command means nothing started. Always `docker ps` to check for a stray prior container before relaunching a build that appeared to fail, and `docker stop` the redundant one — two builds sharing the same named cargo registry/git volumes race and waste memory on a constrained host.
- **A host-only working copy's git remote may have no push credentials configured** even when its commit author looks like the usual identity — push fails with `could not read Username for 'https://...'`. Rather than provisioning credentials on a shared host, fetch the new commit back to a machine that already has push access: `git fetch ssh://<host>/<path-to-repo> <branch>`, fast-forward merge, push from there.

## Testing

- **Gherkin `Background`** runs before EACH scenario, not once per feature — use unique test data names
- **Behave step ambiguity** — `{param}` captures greedily; use distinct wording (e.g. "targeting both") to avoid collisions between single/dual-param steps. Fix: use `use_step_matcher("re")` with `[^"]+` capture groups
- **Behave feature-level tags** — `scenario.tags` only has scenario-level tags; use `scenario.feature.tags` too for inherited tags
- **`poll_until()` with short intervals** is the right pattern for testing eventual consistency across services
- **Behave test-runner entrypoint already calls `python -m behave`** — the `entrypoint.sh` does `exec python -m behave "$@"`. Passing `python -m behave features/...` as the docker compose run command override causes double-invocation (`python -m behave python -m behave ...`), which fails. Correct invocation: `docker compose -f tests/docker-compose.test.yml run --build --rm test-runner features/<feature>.feature` — pass only the feature path as the argument. Never prefix with `python -m behave` when using the test-runner container.
- **`userEvent.type` treats `{` as a special key descriptor** — In `@testing-library/user-event`, curly braces are reserved for keyboard shortcuts. To type literal JSON with braces, use `fireEvent.change()` instead
- **Program/Event update mutations wrap payload as `{ id, input }`** — test assertions must match this shape, not just the inner input
- **Mock clearing in beforeEach** — without `mockClear()`, assertions on mocks accumulate across tests and match stale calls
- **Test race conditions** — if tests run alphabetically and a prior test leaves stale data, add a short wait or explicit cleanup before asserting

## Playwright (E2E UI Tests)

- **Playwright on Node1 ARM64** — works with Debian-slim + `playwright install chromium --with-deps` (~300MB); Alpine won't work (needs glibc)
- **MUI Select in Playwright** — `data-testid` is on hidden `<input>`; click parent div to open, then `li[role="option"]:has-text("...")` to select
- **MUI Slider `data-testid` via `slotProps.input`** — forwards the prop to the internal `<input type="range">` in JSDOM (unit tests pass), but does NOT reliably reach the DOM `<input>` in a real Chromium browser. Use a `<Box data-testid={...}>` wrapper around the `<Slider>` instead, then scope selectors to `[data-testid="..."] input[type="range"]`
- **MUI Slider disabled state in Playwright** — use `wait_for_selector` with CSS `:disabled` / `:not([disabled])` pseudo-classes scoped to the Box wrapper (`state="attached"` works on hidden inputs). `wait_for_function` JS polling is less reliable and harder to debug
- **`docker compose run --build` only rebuilds the target service** — `depends_on` images (e.g. `test-ven-ui`) are NOT rebuilt. After changing UI source, explicitly `docker compose build test-ven-ui` before running tests, or use `--no-cache` if Docker's layer cache is stale despite source changes
- **React 18 unhandled render errors cause empty root div** — if a React component throws during render without an Error Boundary, React 18 unmounts the entire tree, leaving an empty `<div id="root"></div>`. Playwright tests see only a timeout waiting for `data-testid` selectors with no obvious cause. Diagnose by adding `page.on("pageerror", lambda exc: print(f"[PAGE ERROR] {exc}"))` and `page.on("console", lambda msg: print(...) if msg.type in ("error","warning") else None)` in `before_scenario` — these capture the actual JS exception before the tree unmounts. Add these listeners in `environment.py` for all browser-based scenarios.
- **API contract mismatches are silent** — TypeScript types can diverge from actual backend responses (wrong field names, object vs array shape) without compiler warnings if the hook returns `unknown` or `any`. When a page crashes with `e.map is not a function` or `Cannot read properties of undefined (reading 'toFixed')`, verify the actual API response with `docker exec <container> curl -s <endpoint>` before editing TypeScript types. Never trust declared types without confirming against live data.
- **Long-lived test containers bleed state between scenarios** — any server-side state set in scenario N survives to scenario N+1 if the container keeps running. Reset it explicitly in a behave Background step (e.g. `POST /sim/override {}` to clear VEN force overrides)

## Rust / Axum

- **`Option<f64>` in Setpoints/TraceSetpoints serializes as JSON `null`** — when a control channel has no active command (e.g. `pv_export_limit_kw: None`), serde produces `"pv_export_limit_kw": null`. TypeScript types must use `number | null`, not just `number`. Access with `!= null` (loose equality) to catch both `null` and `undefined`
- **Binary constraints should not be interpolated** — a hard limit either applies or doesn't. Using `if factor > 0.0 { to.value } else { from.value }` in an `interpolate()` function is correct for `Option` fields; trying to blend `None` and `Some` is meaningless
- **Axum 0.7 uses `:id` path params, NOT `{id}`** — `{id}` syntax is axum 0.8+. Wrong syntax compiles but routes return 404
- **VEN poll retry logic** handles auth failures gracefully — safe to start before fixtures are loaded
- **Don't add `ORDER BY` when application code groups results** — if rows are collected into a `HashMap` keyed by ID, DB-side ordering is redundant overhead. Remove it; the grouping logic is unaffected by row order.
- **`Ok(sqlx::query_as!(...))` wrapper pattern** — `retrieve()` wraps the entire async chain in a single `Ok(...)`. The `)` before `?` closes `Ok(`, not just the inner expression. When inserting `.map(|e| transform(e))` or strip helpers, they go inside this chain before `?`: `Ok(query!(...).fetch_one(&db).await?.try_into().map(|e| strip(e, flag))?)`. Dropping the `Ok(` leaves a dangling `)` that causes a compile error ("unexpected closing delimiter") far from the actual deletion site
- **`Option<T>` cannot represent tri-state PATCH bodies (absent / null / value)** — `serde_json`'s blanket `Option<T>` impl collapses a top-level JSON `null` straight to Rust `None` for *any* `T`, including `Option<serde_json::Value>`, before `T::deserialize` ever runs. A field typed `Option<serde_json::Value>` therefore cannot distinguish "key absent from the JSON body" from "key present with value `null`" — both deserialize to `None`. This silently breaks any partial-merge endpoint whose contract is "absent = no change, null = clear the field, value = set it" (e.g. `POST /sim/inject`): the null-clear branch becomes structurally unreachable via real HTTP requests, even though it looks correct in code and in tests that construct the body struct directly in Rust. Fix: use the "double option" pattern — `Option<Option<T>>` with `#[serde(default, deserialize_with = "double_option")]`, where `double_option` wraps the field in an extra `Option::deserialize` call to preserve the third state. **Regression tests for this class of bug must deserialize an actual JSON string via `serde_json::from_str`, not construct the body struct by hand** — hand construction bypasses the exact serde behavior being tested and produces a false-positive pass. (VEN `routes/sim.rs`, fixed 2026-07-31 after the bug was found live on Node1 for `grid_export_limit_kw`/`pv_generation_limit_kw`.)

## OpenADR & VTN

- **programType**: NOT an enum. It's a free-text `Option<String>` in the spec. Example shows "PRICING_TARIFF" but any string is valid. No dropdown needed.
- **programDescriptions**: Array of URL entries. Each entry has one field: `url: String`. VTN UI maps single "Description URL" field to first array entry for simplicity.
- **openleadr-rs targets: one VEN per entry** — `extract_vens()` reads `values[0]` only. Must use `[{type:"VEN_NAME",values:["ven-1"]},{type:"VEN_NAME",values:["ven-2"]}]` NOT `[{type:"VEN_NAME",values:["ven-1","ven-2"]}]`
- **GB-02/GB-03 (Phase 0):** ven-1's legacy fixture-seeded row (id `ven-1`, venName `ven-1-name`) is superseded — ven-1 is now re-provisioned via the VTN API in `tests/entrypoint.sh` / `scripts/seed_vtn.py`, same as ven-2/ven-3, giving it a real UUID id and uniform venName `ven-1`. The SQL fixture itself (shared with openleadr-rs's own CI) was left untouched; only our E2E/demo bootstrap deletes and re-provisions those rows.
- **Token endpoint** is `/auth/token` (NOT `/oauth/token`), uses `application/x-www-form-urlencoded` (NOT JSON)
- **VTN auto-migrates** on first boot — no need for manual `cargo sqlx migrate run`
- **Role-based access is enforced**: wrong role = 403 Forbidden. `any-business` sees programs/events, `ven-manager` sees VENs — a BFF needing both must use multiple credentials
- **VTN POST /reports requires VEN role** — a BFF with business credentials cannot create reports on behalf of VENs
- **VTN returns 409 Conflict** when deleting events that have associated reports (FK constraint, no `ON DELETE CASCADE`). Must delete reports first, then events
- Credentials are argon2-hashed server-side; use API, not raw SQL INSERT
- To discover API shapes: create test data via curl, inspect JSON responses
- When API docs are unavailable, read Rust source (grep for route handlers, serde tags)
- **Events are permanent records** — deletion fails when reports exist. The correct pattern is to edit the event to add timing, marking it as completed
- **`ven_program` JOIN causes duplicate rows** — used for permission filtering but multiplies rows when a program has multiple enrollments. Fix with `DISTINCT`
- **Program enrollment (`ven_program`)** is appropriate for controlling program/event visibility (shared resources). Reports are VEN-private data and require direct ownership tracking (`ven_id`), not enrollment-based access
- **Timestamps must be RFC 3339** — VTN rejects naive timestamps (`2026-02-15T19:00:00` → 400 Bad Request). Use local time with offset: `2026-02-15T19:00:00+01:00` (CET). VTN normalizes to UTC internally; VEN UI displays in local time. CLI: `date -d '+0 min' +%Y-%m-%dT%H:%M:%S%:z`

- **Reactor FSM must track instruction changes, not just event presence** — a boolean `event_active` is insufficient for multi-interval events. When price changes between intervals (e.g., mid→high→mid), the FSM must detect the *effective* target changed and reset. Mid-range prices (between `price_low`/`price_high`) should be treated as inactive since target setpoints equal defaults.

## React / UI

- **MUI components provide native ARIA roles** — don't duplicate them (e.g. `<Button>` already has `role="button"`)
- Use `role="status"` and `role="alert"` on `<Typography>` for screen reader announcements
- **React Query `refetchInterval`** is a cleaner replacement for manual `setInterval` polling
- **`React.FC` is discouraged** — use plain `function` with typed props for cleaner component signatures
- **nginx reverse proxy (`proxy_pass`)** eliminates CORS issues — browser sees same-origin `/api/` calls
- Avoid DTO normalization across layers — pass through upstream field names as-is. One vocabulary reduces code and debugging friction
- **Rust `Option<T>` serializes as JSON `null`, not omitted** — `null !== undefined` is `true` in JS. Always use loose equality `!= null` (catches both) when checking whether an optional value from a Rust API is absent. `forceValue !== undefined` will treat a reset `null` as "set"
- **`tsc` is the only full type-check** — `npm test` (vitest) only type-checks files imported by tests. Pages with no dedicated test file (e.g. `Dashboard.tsx`, `Trace.tsx`) can have broken types that all unit tests miss. Run `npx tsc --noEmit` locally before pushing, or accept that the Docker build is the last line of defence
- **Chart guard condition must match data source** — after adding synthetic future points, `chartData.length === 0` is never true. Guard on `traceEntries.length === 0` (historical data only) to correctly show the "no data yet" placeholder and avoid rendering `ResponsiveContainer` in tests before any real data arrives

## Git & GitHub

- **Never push PRs from `main`** — always use feature branches. Pushing from `main` causes the fork to diverge from upstream
- **Signed-off-by (DCO)** — many open-source projects require `git commit --signoff`. Use `--author="Name <email>"` to control what appears publicly
- **GitHub noreply email** — use `username@users.noreply.github.com` to keep private email out of public commit history. Check `git config user.email` before committing — if it's not an email address, DCO will fail
- **DCO fix workflow** — amend the commit with `git commit --amend --signoff --reset-author --no-edit` (sets author+email from current git config), then force-push the branch. DCO re-checks on push
- **`git config user.email` persists per-repo** — set it once in the submodule: `git config user.email "username@users.noreply.github.com"`. It does not inherit from the parent repo's config
- **GitHub can't change PR head branch** — if a PR is on the wrong branch, must close and recreate
- **Cherry-pick conflicts** — commits built on top of each other can't be cleanly cherry-picked individually. Better to apply the combined diff manually as a single clean commit
- **Fork workflow**: keep `main` as upstream mirror, use `feature/*` branches for PRs, use `dev` branch for integration/deployment
- **rustfmt in upstream PRs** — always run `cargo fmt` before pushing. The CI Format check runs `cargo fmt --check` and fails fast. Long attribute lines like `#[sqlx::test(fixtures(...))]` get split to multiple lines by rustfmt
- **`#[sqlx::test(fixtures(...))]` fixture dependencies** — the `vens.sql` fixture inserts into `user_ven` which has a FK to `users`. Always include `"users"` before `"vens"` in the fixture list, exactly as all existing ven tests do
- **CI log access** — GitHub Actions logs for failed jobs are not accessible via `gh api .../logs` (returns redirect/403). Use `gh pr checks <n>` to see job names and URLs, then fetch log URLs via `gh api .../jobs --jq` to identify which specific job failed
- **`git reset --soft <base>` is the simplest squash** — unstages all commits back to index, then one `git commit -s` creates a single clean commit. Simpler than interactive rebase for squashing — no editor interaction needed
- **DCO email must match exactly** — `Signed-off-by` email must be identical to the commit author email. Using `git commit -s` with `git config user.email` set correctly handles this automatically. Always verify with `git log --format="%ae%n%(trailers:key=Signed-off-by,valueonly)"` before pushing
- **nohup over SSH returns exit code 1 but process runs** — when nohup writes to stderr ("nohup: ignoring input"), SSH reports exit code 1, but the background process started. Always verify with `docker ps` before concluding a background launch failed. Run `docker compose down` before any `docker compose run` to prevent accidental duplicate containers
- **Never assume upstream CI failures are pre-existing** — what looks like a pre-existing failure on main may be caused by your own commits (format differences, syntax bugs introduced during rebase, etc). Always investigate every CI failure properly rather than writing it off. So far, every "pre-existing" assumption turned out to be wrong
- **Codecov `}` line = implicit else-branch** — a closing brace reported as uncovered means the condition above it (e.g. `if let Some(...)`, `if condition`) was never false during tests. Identify what makes it false and add a test for that case (e.g. `if let Some(ref mut t) = targets` → add a test where `targets` is `None`)
- **`docker compose run --build` + `cargo clean` must happen in sequence** — `--build` rebuilds the image with new source, but the named cargo-target volume still has the old binary. Cargo compares source timestamps (from `COPY . .`, set at image build time) against binary timestamps (in the volume) and may consider the old binary fresh. Always clean after `--build`, not before

## Infrastructure

- **A green check that ran nothing is not a check.** The `full-suite-main` job handed off a branch equal to main; CI's suite selection runs the suites the changed paths need, and an unchanged branch changes no path, so the ticket came back green with `run: (none)` after only the audits. A recurring check needs its recipe verified once against what it reports (here: result.md's `run:` line must list every suite), and a selection mechanism needs an explicit "all" for the case where nothing changed (`ci-handoff.sh --all-suites`).

- **A bash loop or function that ends in `[ test ] && action` returns 1 when the test is false.** `ci/runner.sh` ended its ticket loop with `[ "$(board_status "$t")" = queued ] && break`, so every run that finished a ticket exited 1 and systemd logged `ci-runner.service` as failed, merged tickets included, which hid real runner failures. End such a body with `if ...; then ...; fi`, give `main` an explicit `return 0`, and pin the exit code with a test (`ci/test_runner.sh` "main").

- **Windows SSH PATH issue** — Git Bash SSH (`C:\Program Files\Git\usr\bin\ssh.exe`) takes PATH precedence over Windows OpenSSH and cannot find `C:\Users\<user>\.ssh\config`. Use full path `"C:/Windows/System32/OpenSSH/ssh.exe"` in Claude Code Bash commands when SSH connections fail silently.
- SSH to Pi has no interactive terminal — git credentials must be written directly to `~/.git-credentials`
- **BFF token refresh after VTN restart** — VTN regenerates JWT keys on restart; BFF's cached OAuth token becomes stale. BFF restart needed (or wait for token refresh)
- **Docker named volumes survive Pi power cycles** — volumes are stored in Docker's storage area on the filesystem, not in container layers. A mid-compilation crash does not corrupt them; the next build resumes incrementally with full cache hit rate
- **Two concurrent `cargo test --workspace` on Node1 = crash** — each Rust compile job can use 200-400 MB RAM. Two containers with default parallelism saturate 4 cores + 4 GB RAM → SSH unreachable → power cycle required. Always run `docker compose down` before `docker compose run`. Use `CARGO_BUILD_JOBS` and compose `deploy.resources.limits` as safety nets
- **`CARGO_BUILD_JOBS=N` limits parallelism per container** — controls how many crates compile in parallel within one cargo invocation. Does not prevent multiple containers from running, but caps the damage if they do

## React / Vitest / recharts (Phase 26)

- **MUI Switch click in Playwright** — `data-testid` on `<Switch>` goes on the root `<span>`. Clicking the span doesn't reliably fire `onChange`. Always target the inner `<input type="checkbox">`: `page.wait_for_selector('[data-testid="ctrl-..."] input[type="checkbox"]')`.
- **`globalThis` not `global` for jsdom mocks** — TypeScript projects targeting `browser` lib don't know `global`. Use `(globalThis as typeof globalThis & { ResizeObserver: unknown }).ResizeObserver = class ...` in `setup.ts`.
- **`dict.get(key, default)` returns `None` for explicit null** — Python's `.get()` only uses the default when the key is **absent**. If a JSON API returns `{"ev_plugged": null}`, `.get("ev_plugged", True)` returns `None`. Guard with `True if v is None else v`.
- **recharts `ResponsiveContainer` requires `ResizeObserver`** — jsdom doesn't include it. Mock in `setup.ts` with `globalThis`.
- **Bidirectional recharts stacking** — positive contributions use `stackId="positive"`, negative use `stackId="negative"`. Both are separate `Area` series derived from the same raw value.
- **MUI `Collapse` and Playwright `is_visible()`** — place `data-testid` on an element INSIDE `Collapse`, not outside. Otherwise `is_visible()` returns `true` even when collapsed.

## Rust (Phase 26)

- **One-shot overrides must be cleared outside `tick()`** — `tick()` receives `&UserOverrides` (immutable). Clear one-shot fields in `main.rs` after the tick block using a clone+patch posted back to shared state.

## Rust Simulator Reform (speckit 002)

- **`serde(flatten)` on HashMap merges keys into parent object** — `#[serde(flatten)]` on a `HashMap<String, f64>` field emits all its key-value pairs at the same JSON level as other named fields. Use this to flatten generic `state_values()` output alongside `power_kw` in the asset snapshot.
- **Backward-compat typed fields in API response** — when refactoring an API from named fields to a generic map, adding the old named fields back as derived/compat fields (reconstructed from the new generic data) allows zero UI changes. The old fields are cheap to derive and can be removed in a future speckit when the UI is updated.
- **`_resolve_nested` fallback for API shape migration** — when Python BDD step definitions use dotted paths like `"battery.soc"` against an API that moved `battery` under `assets.battery`, add a fallback in the resolver: try `data["assets"][first_part]` when `data[first_part]` is None. No feature file changes needed.
- **user_request.rs uses SimSnapshot not SimState** — code that receives `Option<&SimSnapshot>` must access per-asset state through `sim.assets.get("ev").and_then(|a| a.values.get("soc_pct"))`, not through typed helper methods like `.ev()` (which only exist on `SimState`).
- **Serde internally-tagged enum for YAML** — `#[serde(tag = "type", rename_all = "snake_case")]` on an enum allows `type: ev` in YAML to deserialize to `AssetConfig::Ev(EvConfig {...})`. The inner struct fields are sibling keys of `type` in the YAML map. The `id` field must also be in the inner config struct.
- **Profile dual-field transition** — keep `devices: DeviceConfig` for backward compat AND add `assets: Vec<AssetConfig>`. Add accessor methods (`ev_config()`, `battery_config()`, etc.) that check `assets` first then fall back to `devices`. Enables incremental migration without breaking existing callers.

## Controller Reform (speckit 004)

- **recharts drops reference lines outside XAxis domain** — `<ReferenceLine x={value}>` is silently omitted when `value` falls outside the computed domain. Always specify an explicit `domain` that includes the reference value: `domain={[Math.min(refValue - margin, ...data.ts), Math.max(refValue + margin, ...data.ts)]}`.
- **ResponsiveContainer ResizeObserver timing is test-load-bearing** — `ResponsiveContainer` uses `ResizeObserver` which fires asynchronously. Replacing it with a fixed-width `ComposedChart` eliminates this async delay, which can break tests that rely on MUI `Collapse` animation timing. Never swap `ResponsiveContainer` for a fixed-width wrapper without checking animation-dependent test behavior.
- **`docker compose down` before `run` after rebuilding services** — `docker compose run --rm test-runner` reuses already-running dependency containers (e.g., `test-ven-ui`). After rebuilding a dependency, `down` first to force fresh containers with the new image.
- **Deleted Rust modules don't fail builds if not in `mod` declarations** — orphaned `.rs` files (not listed via `mod foo;`) compile silently even if they have broken imports. Always search for `use crate::<deleted_module>::` in all source files when deleting a module.
- **`serde(tag = "type")` enum makes events directly JSON-serializable** — use a tagged enum for controller events instead of a string parameter. The tag field (`"type": "PlanCycle"`) is added automatically by serde and makes the event log self-describing in the API response.
- **Clone+modify+writeback for synchronous functions that need shared state** — when a synchronous function needs to mutate state held behind an async `RwLock`, clone the state out, pass `&mut` to the sync function, then write back. Avoids async-in-sync complexity and makes the function purely testable.
- **Active interval detection must handle missing `intervalPeriod`** — OpenADR events created without explicit `intervalPeriod.start` are always-active. A reporter that only fires for intervals with a matching time window will never fire for these events. Default: treat missing `intervalPeriod` or missing `start` as always-active.

## Timeline UI (speckit 005)

- **Server-side `max_points` downsampling is essential for timeline APIs** — a 3600-row ring buffer (1 sample/sec × 1 hour) sent raw to a browser chart on Node1 ARM freezes the JS thread. Add a `max_points` parameter (default 120) and stride through the buffer with `step_by(ceil(n / max_points))`, always preserving the last point. A fresh VEN returns ~62 points; a 1-hour-old VEN returns exactly 120.
- **Playwright "locator resolved to visible" with timeout = JS frozen, not missing element** — when `wait_for_selector` times out but the call log shows `locator resolved to visible`, the DOM has the element but the JS thread is blocked (CPU overload). Confirms a performance/data-size issue, not a missing testid.
- **Rust `serde(rename_all = "snake_case")` vs TypeScript string unions** — serde produces `"switch"`, `"slider"`, `"number_input"`. If TypeScript defines `ControlKind = "Switch" | "Slider" | "NumberInput"`, all comparisons fail silently (no TS error on string union mismatch). Always verify serde output format against TS type values.
- **Schema-driven Switch must reflect sim state, not assume false** — when a boolean override is absent from `UserOverrides`, the control should display the sim's current hardware state as its initial value. Defaulting to `Boolean(null) = false` causes a click to toggle in the wrong direction (sends `true` instead of `false`). Add a per-key sim-snapshot fallback in `getValue` for any boolean control whose absent-override semantic is "use hardware default".
- **Stale test-ven-ui image silently runs old code** — `docker compose run --build test-runner` does NOT rebuild `test-ven-ui`. Must explicitly `docker compose build test-ven-ui` before the run whenever React source changes. The image bakes source at build time via `COPY`.
- **Uncommitted files cause Node1 build failure, not local failure** — TypeScript files modified locally but not staged pass local `npm test` because the dev server uses the filesystem directly. The Node1 Docker build fails because `COPY . .` copies only committed files. Always stage and commit all changed source files before pushing and deploying.

## OpenADR reportDescriptor Fields

- **VTN (openleadr-rs) does not store arbitrary reportDescriptor fields** — only the OpenADR 3.0 schema fields are persisted: `payloadType`, `readingType`, `aggregate`, `startInterval`, `numIntervals`, `historical`, `frequency`, `repeat`. Custom fields like `duration` are silently dropped.
- **Use `frequency` (integer seconds) for report interval duration** — `frequency` is the correct OpenADR 3.0 field for specifying how often a VEN should report. It's an integer, not an ISO 8601 duration string. Default to 3600 if not specified.

## Docker Test Infrastructure

- **`docker compose run --build` only rebuilds the run target** — dependent services (test-ven-1, test-ven-2, etc.) are NOT rebuilt. After changing VEN Rust source, must explicitly `docker compose -f tests/docker-compose.test.yml build --no-cache test-ven-1` to ensure the new binary is baked into the image. Without `--no-cache`, Docker's layer cache may reuse stale `COPY src ./src` layers if the build context hash hasn't changed (e.g., due to intermediate cached layers).
- **Timer-driven and obligation-driven reports must use distinct reportNames** — if both paths use the same `reportName`, `upsert_report()` causes one to overwrite the other. Use `ob-{ven}-{event}-{type}` for obligation reports vs `auto-{ven}-{event}` for timer reports. Events with `reportDescriptors` should be skipped by the timer path entirely.

## Planner Tariff Lookup

- **`resample_uniform` + epoch-aligned HashMap lookup never works for real-time slots** — `resample_uniform` aligns output to epoch-based grid boundaries (multiples of 5 min since Unix epoch). Planner slots start at the current second, so `import_map.get(&epoch)` always returns `None`. Use `TimeSeries::interpolate_at(slot_start)` for per-slot tariff lookup instead.
## BDD Test Polling

- **Don't poll for "any steps exist" when you need a specific plan state** — A step like `When I wait for plan to have steps for X` satisfies on the very first (stale) plan. When the scenario depends on a VTN event being reflected in the plan, poll for the specific assertion condition rather than mere existence of steps.
- **Post-scenario cleanup doesn't instantly update VEN plan** — After `after_scenario` deletes a VTN event, the VEN needs 2s (poll interval) to detect the deletion, then up to 20s for the planner to re-run. The next scenario may see the old plan if it polls immediately. Use a poll step that waits for the expected post-cleanup state.

## VEN State Architecture (016-refactor-ven-backend)

- **InnerState → 3-lock split requires `PersistedVenState` helper for JSON compat**: When splitting a single `Arc<RwLock<InnerState>>` into `polling`, `ctrl_sim`, and `hems` sub-locks, the existing `state.json` format is preserved by introducing a private `PersistedVenState` struct that contains only the fields that were actually serialised (non-`#[serde(skip)]`) in the old `InnerState`. `to_json` assembles this struct from the two relevant locks; `load_from_json` distributes back. No migration needed for existing state files.

- **`ControllerSimState` naming avoids collision with `simulator::SimState`**: When adding a controller-side state struct in a crate that already has `crate::simulator::SimState`, use a distinct name. `ControllerSimState` is unambiguous. Note: it requires explicit `impl Default` (not `#[derive(Default)]`) because `SensorSnapshot::empty_now()` is not the unit constructor.

- **Startup guard belongs in `try_load()` not `load()`**: The `Profile::try_load()` path is called by `main.rs` for production use; `Profile::load()` is used in tests that build synthetic profiles. Adding `if profile.assets.is_empty() { bail!(...) }` in `try_load()` keeps the test entry point clean.

- **Dead `TimeWindow` in `assets/mod.rs` coexists with live `TimeWindow` in `controller/timeline.rs`**: SC-002 verification grep for `TimeWindow` produces hits in the timeline module — these are a completely different struct used by the `/timeline` route feature. Only the dead `TimeWindow` in `assets/mod.rs` (used solely by `AssetCapabilities`) is removed. The grep pattern is correct but results require human triage.

- **INVARIANT: no RwLock guard held across a second lock acquisition** — even read guards. While two simultaneous `read()` calls can't deadlock, holding a guard across an `.await` of a second lock violates the stated INVARIANT and makes the code harder to audit. Always use the acquire-clone-drop pattern: `let val = { lock.read().await.field.clone() };` before acquiring the next lock.

## Deviation Absorber (017-add-deviation-absorber)

- **`impl Default` vs. `pub fn default()` is a Rust trait bound distinction**: A struct with `pub fn default() -> Self` as an associated function does NOT satisfy `T: Default`. Struct spread `..Default::default()` requires the `Default` trait to be implemented. When adding a new field to such a struct in test literals, you must write the field explicitly (e.g., `absorber: Default::default()` using the nested struct's real trait impl) rather than relying on spread syntax.

- **Private re-export at module boundary**: `crate::simulator::EnergyCounter` is not available because `simulator/mod.rs` uses `use energy::EnergyCounter` (private), not `pub use`. To use it from outside `simulator`, import through the public sub-module: `use crate::simulator::energy::EnergyCounter`. Before assuming a re-export exists, check whether the mod.rs line is `pub use` or just `use`.

- **VEN unit tests were never run in CI**: The first `cargo test` run on Node1 revealed multiple stale tests referencing removed types (`DeviationState`, `apply_deviation_correction`) and non-existent fields. New features should ensure unit tests run in the BDD pipeline (or a parallel cargo-test job). Test infrastructure gaps accumulate silently.

- **Residual vs. raw deviation for Tier 2 triggers**: Accumulating the raw grid deviation (post-net) into a Tier 2 counter causes spurious MILP replans for transient deviations the absorber handles in real-time. Accumulate `residual_kw` (what the absorber could NOT cover) instead. The trigger becomes "absorber exhausted for N consecutive ticks" — a semantically meaningful and less noisy escalation signal.

- **SSE deduplication by magnitude delta**: Emitting a `CorrectionActive` event every tick floods SSE subscribers with near-identical messages. A threshold (0.2 kW change since last emission) suppresses noise during steady-state correction. State-transition events (`CorrectionCleared`) should always be emitted regardless of magnitude — they signal a discrete change in control state.

- **Docker build context includes `target/` by default**: On a Node1 with 2.1 GB in VEN/target/, every `docker compose run --build` spent 3 minutes just sending the build context before compilation started. Fix: add `VEN/.dockerignore` with `target/`. Named volumes (`ven-cargo-target`) then keep the compiled artifacts across runs without re-sending them through the Docker socket.

- **EV departure guard: skipping charge curtailment, not charge addition**: The guard blocks the absorber from reducing EV charge when departure is imminent and SoC < target. It does NOT block increasing EV charge to absorb surplus. When no session exists (unknown departure), the guard is disabled — conservative assumption is that absorption takes priority. Guard only triggers for positive deviation (import excess → curtail load).

- **Absorber BDD deviation injection via PV irradiance is time-of-day dependent**: The MILP plan computes `plan_signed_net_kw` from battery/EV/base_load allocation without forecasting PV. Actual net is therefore `plan_net - pv_actual`. When PV generates, `deviation_kw = actual - plan = -pv < 0` (always surplus). PV irradiance injection creates surplus-magnitude change, not positive-shortage deviation. BDD tests using "PV drop = positive deviation" produce inverted or near-zero absorber response. Fix: drive BDD deviation via `/plan` endpoint baseline comparison, or add a physics-independent inject field (e.g., `deviation_override_kw`). Unit tests remain the reliable validation layer for absorber logic.

- **`AssetSnapshot` exposes `power_kw` (actual delivered), not `setpoint_kw` (commanded)**: The `/sim` response under `assets.<id>` contains `power_kw` (from `AssetEntry.last_power_kw`) plus flattened state values (`soc`, `plugged`, etc.). The commanded setpoint is internal to the dispatcher loop and not exposed in the API. BDD assertions on absorber behavior must use `power_kw` with relative-change semantics (delta from baseline), not absolute setpoint comparisons.


## Deterministic MILP BDD Tests (022-deterministic-test-env)

- **pv_irradiance vs pv_plan_kw are two separate overrides**: pv_irradiance
  is a physics-tick inject — it affects what PV produces NOW and lets the EMA decay
  model forward-extrapolate into the horizon.  pv_plan_kw is a MILP-forecast
  inject — it pins every slot in the 24h horizon to a constant kW, completely
  replacing the sin-model forecast.  Tests that need deterministic planner output
  (e.g., stable battery headroom) must use pv_plan_kw, not pv_irradiance.

- **MILP planning-only overrides must NOT trigger a replan**: Including pv_plan_kw
  in the should_replan guard in 
outes/sim.rs causes a T1+T2 double-solve race:
  the Background step fires T1 (replan), the subsequent absorber step fires T2, and
  the second plan is adopted during the 8 s assertion window.  Overrides that only
  affect future planning (not current device state) must be excluded from
  should_replan — same rationale as \base_load_kw.

- **Read inject snapshot before spawn_blocking**: pv_plan_kw (like all inject
  fields) must be captured from inject_snap BEFORE the spawn_blocking call in
  planning.rs.  The one-shot fields (pv_irradiance, \base_load_kw) are cleared
  by the sim tick; reading them inside the closure risks a stale zero value.

- **Architecture ring naming at domain boundary**: The infra ring calls the field
  pv_plan_kw; the domain ring calls the parameter pv_forecast_override.  This
  rename at the boundary is intentional: it preserves the domain ring's independence
  from infrastructure field names and makes the distinction from pv_irradiance
  self-documenting in the function signature.

- **Clamp planning overrides at the point of use**: pv_forecast_override.max(0.0)
  in \build_milp_inputs prevents a BDD test injecting a negative value (e.g., by
  mistake) from producing unphysical negative PV generation in the MILP model.
  Validate at the boundary, not in the route handler.

- **No-replan BDD assertion pattern**: To verify an inject does NOT trigger a solve,
  capture plan["created_at"] BEFORE the inject (via Given the system is idle),
  then poll GET /plan for N seconds after the inject and assert created_at does
  not change.  This is more reliable than log-string matching and works across both
  the replan_interval-based periodic solve and the watch-channel-based reactive solve.

- **Reward variables need a lower coupling to act** (Phase 4, WP4.1-b): a reward
  on a slack variable that only appears in upper-bound constraints
  (`ev_energy <= core + e_ev_extra`) is free money — the solver maxes the slack
  without moving the physical variable. To make a reward drive behaviour, put it
  on the physical quantity itself (per-slot `p_ev`) or couple the slack from
  below. Audit any `-reward * aux_var` objective term for this shape.

- **Phase 2 friction smoothing competes with soft incentives** (Phase 4, WP4.1-c):
  any objective preference weaker than `phase2_epsilon_eur` over the affected
  slots can be traded away by the friction phase (it may spend exactly that
  budget on ramp smoothing). Either make the incentive dominate the epsilon
  (ASAP's 10 EUR/kWh·h lateness) or specify and test the weaker invariant
  ("front-loaded up to the friction budget"), never assert the strong one.

- **Gate timing-sensitive test phases on actual host load, not ordering**
  (Phase 4): running the @isolated E2E tail "after" the main suite still means
  running at load 5+. Containers see the host /proc/loadavg — poll it and start
  the sensitive phase only below a threshold (entrypoint.sh waits for 1-min
  load < 2.0, capped). Two flaky runs became deterministic.

- **When a backlog entry's premise is wrong, say so in its resolution**
  (Phase 4, BL-19): the entry assumed a live comfort-curve consumption path;
  implementation found the resolved curve was dropped. The resolution records
  the gap (curve→MILP tiers still open) instead of silently absorbing or
  silently expanding scope.

- **vitest and eslint do not typecheck — run `npm run build` before shipping UI
  changes** (Phase 4, WP4.6): a type-predicate error passed the full UI test
  suite and lint locally, then failed `tsc && vite build` inside the Docker
  image build on Node1, killing the E2E run before any test executed. The tsc
  gate only exists in the image build unless you run it locally.

- **Never pipe docker build output through `tail -1`** (Phase 4): a failed
  `docker compose build` was invisible because only the last line survived;
  `compose up -d` then silently kept the old image running ("Container …
  Running" instead of "Recreated"). Check for ERROR lines explicitly, or let
  the full output through.

- **A MILP with cost-equal integer choices is nondeterministic across builds —
  break ties in the objective** (Phase 3/4 review): shiftable-load start slots
  were only pinned by cost; the x86 HiGHS build happened to pick the earliest
  slot while the Node1 ARM build picked a later one, producing an E2E flake that
  no local run could reproduce. Any binary choice the system's observable
  behaviour depends on needs an explicit (tiny) objective bias — in BOTH
  phases of a two-phase solve, or the phase-2 epsilon budget undoes it.

- **Attach a one-line state diagnostic to E2E poll timeouts** (Phase 3/4
  review): wrapping `poll_until` failures with a `/plan` summary (trigger,
  allocated assets, warnings) turned four unreproducible "flakes" into a
  single attributable planner defect on the first failing run afterwards.
  A timeout that only says "timed out" blames the infrastructure by default.

- **A pre-physics snapshot is last tick's state, not this tick's — a control
  loop that reads it for an uncontrolled/physics-driven asset (no real
  setpoint, e.g. PV) is always one tick behind** (Phase 3/4 review): the
  EV-surplus overlay's tiny, persistent grid-residual toggle traced back to
  exactly this. Fix pattern: preview what physics is about to compute for
  `now` (a pure, read-only function mirroring the mutating formula) and pass
  that into the control loop instead of the pre-tick snapshot. Guard the
  preview against drifting from the real formula with an equivalence test
  that calls both with identical arguments and asserts they agree.

- **A "derived" simulator quantity can't be used to test for the deviation it
  was derived from** (Phase 5 WP5.1): SITE_RESIDUAL is defined as
  `grid_meter_kw − Σ modelled_asset_kw`, but the simulator's own
  `grid.net_power_kw` is computed *as* the sum of its modelled assets each
  tick — so in simulation the two terms can never disagree, and residual is
  mathematically guaranteed to read 0. Caught only by tracing the physics
  engine's "derive grid meter" step, not by the unit tests (which correctly
  pass against hand-built snapshots that assert nothing about what the real
  simulator can produce). Before writing an integration/adapter-contract
  test for a formula involving two "independent" signals, verify they really
  are independent in the system under test — one may be defined in terms of
  the other, silently making the interesting case untestable end-to-end.
  **Follow-up (2026-08-21): the same result holds in production, not just in
  simulation — and SITE_RESIDUAL has now been removed entirely.** The
  simulator-side argument above ("the meter is computed as the asset sum, so
  residual is 0 *in simulation*") left the implicit hope that a real site with
  real metering would produce a meaningful non-zero residual. It cannot. In a
  real deployment `base_load` is itself derived *externally* as
  `grid_meter_true − Σ(other real asset measurements)` and fed to the VEN as
  `base_load`'s own measurement, so substituting gives
  `residual = grid − ((grid − Σothers) + Σothers) = 0` — a tautology
  independent of which assets are simulated vs. metered. The lesson generalizes:
  when a derived quantity is defined as "the leftover after subtracting
  everything we know", check how the *inputs* were themselves produced — if any
  input is already defined as that same leftover, the quantity is structurally
  zero by construction and no amount of better instrumentation will change it.
  A "gap detector" is only meaningful when an independent truth source exists
  that the other inputs do not already fully explain. See
  [../architecture/forecasting_model.md](../architecture/forecasting_model.md)
  for the resulting model (exogenous driver vs. endogenous response, and why
  divergence is handled by receding-horizon replanning plus
  `forecast_accuracy_samples`, not by a correction channel).

- **Threading a new "distinct but structurally identical" term through a
  solver (residual_kw parallel to base_kw) touches every site that already
  special-cases the original term, not just its declaration** (Phase 5
  WP5.1): `p_base_kw` alone appeared in the shared power-balance constraint,
  two independent PV-surplus heuristics in a separate interactions module,
  and two result-reporting call sites — all needed the same treatment.
  `grep -n "p_base_kw"` across the whole subsystem before starting is faster
  than discovering each site via compile errors one at a time.


## Total Project Review (docs/plans/total_review_plan.md, 2026-07)

- **Unit tests + tsc cannot see production-bundle breakage — only a real
  browser can.** vite 8's rolldown bundler mis-resolved a MUI default-import
  interop in the VTN UI so the built bundle threw React #130 at runtime,
  while vitest (jsdom, unbundled modules) and `tsc` stayed fully green.
  After any bundler/toolchain major upgrade, the Node1 browser E2E is the
  gate that matters; alternatively `vite preview` + one manual page load
  before merging. Conservative pin (vite ^7) chosen over debugging a
  brand-new bundler.

- **Review findings expire — re-verify each one against current main
  immediately before fixing.** A review conducted on a baseline commit that
  intervening merges outran produced an obsolete finding (an "unused"
  StaleRatePolicy that WP4.4 had since fully wired) which survived into an
  owner decision before being caught. The cost of one grep per finding at
  fix time is trivially cheaper than reverting a wrong fix.

- **cargo audit reports the lockfile, not the compiled graph.** Cargo.lock
  pins dependencies of *optional, disabled* features (e.g. sqlx-mysql's
  `rsa` behind `default-features = false`); `cargo tree -i <crate>` is the
  arbiter of whether an advisory is actually in the build.

- **vitest 4: mocks called with `new` must be implemented with
  `function`/`class`.** Arrow-function `mockImplementation(() => ({...}))`
  for class mocks (VenApi/BffApi pattern) is not constructable and fails
  at render, not at mock definition.

- **On this 8 GB host, WSL cargo builds must be throttled** (`-j 2`, one
  build at a time, check free RAM first) — two host crashes via pagefile
  exhaustion during this review. Rule lives in `.claude/CLAUDE.md`
  (memory-budget).

- **A dead endpoint can hide behind a plausible empty state.** The Planner
  tab's packet board polled a route deleted months earlier; react-query's
  error state left `data` undefined, `?? []` rendered the same UI as "no
  work scheduled", and every unit test stayed green because tests mock the
  hook. When removing a backend abstraction, grep the UI/consumer side for
  its whole chain (types → client method → hook → component → tests), and
  prefer empty states that distinguish "nothing to show" from "fetch
  failed".

- **DTO pass-through types drift unless audited against the owning
  struct.** The UI's `FlexibilityEnvelope` carried a `packet_id` field the
  Rust wire struct never had and lacked four real fields — harmless only
  because nothing consumed the type. When a wire struct changes, its UI
  mirror must change in the same commit.

- **When a wide, multi-call-site refactor can't be compile-verified in the
  same pass (host memory constraint, no build available), ship the
  fully-tested pure building blocks and defer the wiring as documented
  debt rather than risk an unverifiable edit across several existing test
  suites.** Applied during the weather-forecast-plugin build: the domain
  physics/port/adapter layers landed fully tested, but threading a new
  field through `SolveRequest`/`build_milp_inputs` (6+ call sites) was
  deferred to a follow-up, recorded as R-50 in `docs/reference/TECHNICAL_DEBTS.md`
  instead of silently left undone.

- **Read the vendor's own API documentation before reverse-engineering
  codes from a small observed sample.** SRF Meteo's icon-code legend
  (fetched from the PDF linked in `SrfWeatherToInfluxDb.py`'s own source
  comment) revealed sign=day/night, magnitude=condition — not guessable
  from the handful of codes seen in one day's data.

- **This project already has two reusable patterns for "staged but not
  yet wired" work**: a module-level `#![allow(dead_code)]` with a doc
  comment (`entities/design_vocabulary.rs`'s "type-level sketches" header)
  for Rust code, and a `@wip` BDD tag (`behave.ini`'s `tags = ~@wip`, per
  `ven_reports.feature`) for committed-but-not-yet-passing scenarios. Reuse
  these before inventing a new "not implemented yet" convention.

- **Re-verify a prior session's "too risky, deferred" call before
  accepting it as settled — the risk may have been overestimated, and any
  blocking prerequisite may have since landed.** R-50 (weather → planner
  wiring) was deferred as "6+ risky call sites"; tracing the actual call
  graph on a follow-up pass found only 9, most of the apparent call sites
  being local test-wrapper functions rather than the production functions
  themselves. Don't let an earlier deferral decision calcify into an
  assumption.

- **A file already flagged near its size cap (an existing watch-list
  debt note) will tip over on the very next real change — plan the split
  the note already called for, don't spend cycles manually shaving
  comment lines to survive one more feature.** `tasks/planning.rs` was at
  ~198/200 per a pre-existing debt note recommending a split "when next
  touched." That next touch arrived; the fix was the directory-module
  split the note had already specified, not line-by-line compaction.

- **Verify document structure immediately after any edit that inserts a
  new section into an existing file with prior content — not just that
  the diff looks right in isolation.** An edit meant to append a new
  journal section instead landed mid-list inside an earlier entry,
  orphaning an unrelated bullet. Caught by grepping the file's heading
  structure right after, before reporting the edit done.

- **`#[allow(dead_code)]` markers need revisiting once code actually gets
  wired in** — they're not "set and forget." When `GET /weather` started
  calling the weather-forecast-plugin's physics functions, clippy stopped
  flagging them as dead on its own; the stale `#[allow(dead_code)]`
  attributes and their "not yet wired" doc comments had to be found and
  removed by hand (clippy doesn't warn about an unnecessary `allow`).
  Treat every such marker as a follow-up-change checklist item, not a
  permanent annotation.

- **When adding a new config type to an existing profile file, check
  `ci/audits/audit_file_sizes.py` before, not after, deciding where it goes.**
  ~55 lines pushed `profile/schema.rs` over its 500-line cap; every other
  asset in this codebase already keeps its profile-entry-to-domain-struct
  mapping (`AssetProfile::to_params`) in one place, but nothing
  stops a new one from being the file that finally tips the cap. Run the
  audit script immediately after a green build, before calling any phase
  "done."

- **A profile-to-params mirror goes away with `#[serde(flatten)]` plus `#[serde(skip)]` for what
  is derived (R-156, R-159).** The domain struct derives `Deserialize` with a container-level
  `#[serde(default)]` (its `Default` becomes the one default list); the profile struct keeps only
  the keys the domain struct does not carry as such and flattens the rest. A domain field whose
  value is derived from other keys (a heater's thermal mass from `volume_l`, PV's inverter rating
  defaulting to `rated_kw`) is `#[serde(skip)]` there and set by the profile struct, so a YAML key
  of the same name is read once, by the profile struct. To prove such a refactor, dump every real
  profile's resulting params (`{:#?}`) on main and on the branch and diff them: identical output
  over all `VEN/profiles/*.yaml` is stronger than any hand-picked test. Watch
  `clippy::large_enum_variant` on the tagged enum afterwards; box the variant that grew.

- **vitest's 5 s default test timeout is a laptop's budget.** The same VEN UI suite that passes in about a minute
  on the laptop needed 10.5 minutes on a Raspberry Pi, and 15 render-heavy page tests hit the 5 s limit with no
  assertion failing. On the CI hosts run vitest with `--testTimeout=30000` (`tests/ui-unit-test.Dockerfile`): long
  enough for a slow host, short enough that a hung test still fails. Try a new CI step on a real lab host before
  handing it off; the laptop's timing says nothing about a Pi's.

## Heater Safety Envelope (see docs/architecture/VEN_ARCHITECTURE.md's Heater section)

- **A comfort/service band and a true physical safety limit are two
  different kinds of constraint, even when the code only has one field for
  each edge.** `temp_min_c`/`temp_max_c` looked like "the" physical bounds;
  they're actually a user-configured comfort target. The real physical
  ceiling sits *above* `temp_max_c` (scalding/relief-valve risk), and there
  is no physical floor at all — the tank can drift to ambient with zero
  harm. Conflating the two meant `emergency_active` was treating a comfort
  edge as if defending it were a safety requirement.
- **Removing a doc's backlog entry is a "done" signal — don't emit it
  before the work is actually done.** Caught mid-session: the entry was
  deleted from the analysis doc's backlog right when a renumbering pass
  touched that section, before any code existed yet. Restored it and only
  removed it again once Node1 validation actually passed. Doc bookkeeping
  and completion are separate steps.
- Every new struct field needs a literal-construction site audit, not just
  the `Default` impl. `HeaterParams`/`HeaterConfig` are constructed via
  full struct literals (no `..Default::default()`) in several test files;
  `grep -rn "HeaterParams {" / "HeaterConfig {"` found all of them before
  `cargo check` did, which was faster than iterating on compiler errors
  one file at a time.

## PV Weather-Override Decay Bug

- **A one-shot field's "is this override active" check must track the
  field's whole lifecycle, including decay, not just its instantaneous
  value on the current tick.** `pv_irradiance` auto-clears from
  `SimInjectState` one tick after being posted, then its offset EMA-decays
  back toward the natural sin model — deliberately slowly (tuned for
  slider-drag smoothness over a 300 s window). The precedence rule ("manual
  override beats weather") was correctly *stated*; it broke because
  "override active" was implemented as "is the field `Some` this exact
  tick" instead of "is there still a perturbation in flight." Those two
  only coincide for fields that don't decay.
- **Reproduce live before trusting a code review of precedence logic.**
  The suppression check read correctly in isolation; only `curl`-ing a
  running instance (`POST /sim/inject`, then polling `/capability/pv`) and
  watching `irradiance` drift while `power_kw` stayed pinned to the weather
  value revealed the override was clearing far sooner than its own doc
  comments assumed.
- **`run_all_tests.sh --e2e` pulls the Node1 checkout from `origin` before
  building — it does not test local uncommitted changes.** The first E2E
  run in this session validated `origin/main`, not the working tree with
  the heater feature in it; the PV bug found there was real but unrelated
  to what was supposedly being tested. Confirmed via `git status --branch`
  before drawing conclusions. Use `scp` (per `.claude/skills/deploy-node1`)
  to test uncommitted local work against the Node1 E2E stack instead.
- A twin/preview function (`peek_pv_kw` mirroring `SimState::tick`) needs
  the same fix as its counterpart, found by grep, not by assumption — the
  equivalence test between them only catches *output* divergence for
  scenarios it actually exercises, not a shared logic bug present in both.

## PV-Export Decision Variable (openspec/changes/pv-export-curtailment/)

- **A field that "looks wired" (has a doc comment describing its intended
  path) can still be completely dead in production.** Scoping "give the
  planner a PV-export decision variable" surfaced that
  `PvInverter.export_limit_kw` — the field `step_inner` actually clamps
  against — was never written by any live tick-pipeline code path, only by
  unit tests. `dispatcher.rs` computed a clamped `setpoints["pv"]` value
  intending to enforce it, but `PvInverter::step()` ignores its
  `setpoint_kw` argument entirely (already flagged dead by its `_` prefix
  and a doc comment) — so VTN `EXPORT_CAPACITY_LIMIT` events had no
  physical effect on simulated PV output until this change. A doc comment
  asserting a mechanism works is a claim, not evidence; trace the actual
  call graph before building on top of it.
- **Adding a free decision variable to a MIP can surface a pre-existing
  MIP-gap-tolerance artifact immediately, even with zero real incentive to
  exploit it.** Every real cost term already favored *not* curtailing PV
  (export revenue exceeds the small `w_grid` friction cost), yet a test
  with **no export cap at all** still came back with PV curtailed by a
  small amount — `solve_phase1`'s pre-existing `with_mip_gap(0.02)` let
  HiGHS accept a "good enough" incumbent on the `u_grid` binary rather than
  the true optimum. Separately, Phase 2's objective is friction-only and
  had *zero* opinion on the new variable, so it could drift arbitrarily
  within the epsilon cost budget. Fixed with a tiny tie-break
  (`PV_USE_TIEBREAK_EUR_PER_KWH`), the same pattern already established by
  `SHIFT_TIEBREAK_EUR_PER_SLOT` for shiftable-load start slots — this
  codebase's second confirmed case of "a real cost difference should
  dominate, but a tiny nudge is still needed to make HiGHS actually find
  it."
- **A per-tick "effective" value computed inside one function isn't
  automatically available to a second function called alongside it.**
  `build_tick_setpoints` composes `effective_capacity` (VTN capacity state
  merged with sim-injected overrides) as a local variable and never
  exposed it; the new PV export-limit resolver, called separately in
  `tick.rs`, initially read the raw un-merged `capacity_snap` instead —
  compiling and unit-testing fine, but silently ignoring the
  `grid_export_limit_kw` sim-inject path in production. Caught only by a
  live Node1 `curl` test (`POST /sim/inject` with `grid_export_limit_kw`,
  then `GET /capability/pv`), not by any unit test, since the unit tests
  each exercised the resolver and the capacity-composition logic
  separately, never together through the real tick path. Fixed by
  extracting the composition into a shared `effective_capacity()` helper
  both call. Lesson: when two code paths both need "the same effective
  value," share the function that computes it — don't let each caller
  reconstruct it from raw inputs.

## PV Curtailment History & Inverter Capability (openspec/changes/pv-curtailment-history/)

- **Don't persist a modeled quantity as if it were a measurement.** A first
  draft proposed storing `curtailed_kw` (potential vs. actual output). Real
  inverters under a curtailment command report actual output and the
  commanded limit — never "what would have been produced," which is a
  model, not something measurable. Persisting it as ground truth wouldn't
  have generalized past the simulator. Store only the facts the system
  actually knows (the limit, its source); derive anything else (e.g.
  whether a limit is currently binding) at render/query time from those
  facts.
- **"A limit is active" and "a limit is actually reducing output" are
  different questions — conflating them breaks on real hardware.**
  Checking only whether `export_limit_kw` was set (ignoring the inverter's
  own AC capability) would have misclassified ordinary DC/AC-oversizing
  clipping as imposed curtailment. `rated_kw` (DC panel peak) and
  `inverter_max_kw` (AC output capability) are genuinely different values
  in real installations; a profile field for one doesn't stand in for the
  other.
- **Self-review an openspec spec before implementing it, even a spec you
  just wrote.** A dedicated review pass on `spec.md` found six real gaps —
  a missing tie-break scenario, a "binding" concept leaking into a
  requirement that shouldn't have known about it, no aggregation rule for
  a categorical field sampled across a time window, no scenario for the
  actual motivating case, a requirement with no way to satisfy it
  (`inverter_max_kw` needed live-visibility but nothing required it), and a
  proposal/spec disagreement over a validation rule. None were wording —
  each would have let two implementers build different, incompatible
  behavior from the same document.
- **`run_in_background: true` on a `wsl bash -lc "cargo test ..."` call
  can get silently killed mid-compile even with ample free memory and
  `-j 1`, while the identical command run synchronously (foreground, large
  timeout) succeeds immediately.** Four consecutive manually-backgrounded
  attempts died at the same "Compiling ven-app" line regardless of host
  memory (checked immediately before each: 1.0–2.2 GB free) or WSL's own
  internal memory (always healthy, 4.8+ GiB free). Running the same command
  in the foreground with a large timeout — even when it later exceeded the
  timeout and got auto-backgrounded by the harness — completed cleanly. The
  failure was specific to *manually requesting* background execution for
  this class of command, not to system resources. Default to synchronous
  invocation for WSL cargo commands; only rely on auto-backgrounding when a
  command genuinely runs long.
- Adding a new field to a persisted struct (`PvState`, written to
  `sim_state.json`) needs `#[serde(default)]` on the new fields for
  backward compatibility with already-persisted state on disk — the same
  pattern already used for config structs, just not yet needed on a *state*
  struct before this change.
- The file-size audit can fail on a file nobody touched in the current
  change — `tasks/sim_tick/helpers.rs` was already over its 200-line cap
  from a previous, unrelated feature merge, and `history_store/mod.rs`
  crossed 500 lines from this change's own two new columns. Per the "fix
  what the audit reports, don't triage by blame" rule: extracted
  `dispatch_override.rs` and `ticks.rs` respectively, following the
  existing `pv_smoothing.rs`/`notifications.rs` split pattern (free
  functions taking `&Connection`/`&mut Connection`, delegated to from the
  trait impl).
- **`docker compose run <service>` without `--build` silently reuses the
  last-built image**, including stale test fixtures/step files `COPY`'d in
  at build time — it is not a bind mount. Two verification cycles wasted
  scp'ing a fix to the Node1 host filesystem and rerunning, without noticing
  the container's behavior hadn't changed at all. Always pass `--build`
  when verifying a fix to Dockerfile-`COPY`'d files.
- **An E2E assertion that "happens to pass" isn't the same as an
  invariant.** `ven_heater_tank.feature`'s "no full-tier heater allocation
  anywhere in the first 12 slots near T_max" looked like it tested the
  trajectory model's overheating guard, but `E[t] ≤ E_max` is enforced for
  *every* slot unconditionally — the tank legitimately cools during
  idle/mid-tier slots and reopens headroom for a later full-power burst,
  which is correct behavior, not a bug. Only slot 0 is provably
  headroom-constrained; which later slot (if any) gets a burst depends on
  MILP solver tie-breaking, and this session's own always-on
  `PV_USE_TIEBREAK_EUR_PER_KWH` objective term nudged that tie-breaking
  even for a scenario with no PV curtailment involved at all. Confirmed via
  direct manual repro (`/sim/inject` + `/plan` fetch, bypassing behave)
  before narrowing the assertion — verify a suspected over-broad assertion
  against real solver output, don't just guess and weaken it.
- Node1 is shared with other active sessions; host load spikes to 7-8 are
  real and cause genuine timeouts on scenarios that are otherwise correct.
  Before concluding a timeout is a regression, check `uptime`/`ps aux
  --sort=-%cpu` for concurrent load, and rerun the specific failing
  scenario(s) in isolation once load drops — don't rerun the entire ~45min
  suite repeatedly hoping for a quiet window.
- **A "wait for fresh plan" step that captures its cutoff timestamp *after*
  the triggering action can race the trigger it's waiting on.**
  `ven_heater_tank.feature`'s near-T_max scenario intermittently timed out
  at 300s (previously passed in 81s) even though nothing in the planner or
  dispatcher changed for it. Root cause: `POST /sim/inject` with
  `heater_temp_c` synchronously fires `PlanTrigger::AssetStateChange` — but
  the "Given I inject" step blocks for up to 15s *after* that POST, waiting
  for the sim tick to reflect the injected temperature (a real, separate,
  already-fixed race — see that step's own docstring). By the time the next
  step captured `cutoff = datetime.now()`, the AssetStateChange-triggered
  plan (built almost immediately after the POST) was already older than
  cutoff — so the test was never actually waiting on its own injection's
  plan, only on some unrelated later trigger that might or might not arrive
  within the timeout. Fixed by capturing the cutoff *before* sending the
  triggering POST (`context.plan_freshness_cutoff`, `phase_a_physics_steps.py`)
  and having the wait step consume it when present. General lesson: when a
  test waits for "a plan/state created after X," X must be captured before
  the action that can cause that creation — not after any step that itself
  blocks, however briefly.
- **HiGHS (via `good_lp`) returns all-zero row/column duals for any model
  containing an integer-flagged column — even one pinned to a single value
  via an added equality constraint.** Building the `solver-marginal-cost`
  dual LP by keeping mode variables `variable().binary()` and adding
  `constraint!(x == fixed_value)` on top compiled, solved, and silently
  returned zeros for every dual, in scenarios where the hand-derived
  answer was clearly non-zero. Disabling presolve didn't fix it either
  (which was itself the signal the bug was at the declaration/model-type
  level, not a presolve-eliminated-row artifact). The fix: declare the
  variable directly as continuous with `min == max == fixed_value` instead
  — "integer column pinned to a constant" and "continuous column fixed at
  a constant" are not equivalent for dual availability, even though they
  describe the same feasible region. Any future code reading LP duals out
  of a MILP by fixing its integers must declare those decisions as
  continuous `[v, v]` outright.
- When validating a solver-derived economic quantity (a shadow
  price/dual), don't just assert "differs from X" against a scenario
  picked by intuition — derive the expected value by hand via the LP's
  KKT stationarity condition first. A "battery pinned at its own power
  bound" scenario looked like it should move the balance row's dual (per
  the design doc's worked example), but it doesn't: KKT only pulls another
  constraint's dual into a variable's own equation when that variable
  participates in the constraint, and `p_imp` never touches the battery's
  power-bound row directly. Redesigned the test around a scenario where
  `p_imp` itself is party to a binding constraint (an import-violation
  penalty), which matched the hand-derived value exactly on the first try.
- **A storage asset's "available capacity" has two independent dimensions —
  power rating and energy headroom — and a capacity check that only tests
  one will silently offer a lever that's actually unusable.** The
  deviation arbiter's battery lever (`controller::arbiter`) initially
  checked only `cap_max_import/export_kw`, which stays nonzero regardless
  of SoC — so a battery at 100% SoC would still have been offered as a
  charge lever, violating the arbiter's own "zero-capacity levers must be
  excluded outright, not deprioritized" rule (see
  `docs/architecture/VEN_ARCHITECTURE.md`'s Deviation Arbiter section). Caught by a test for the
  "everything else is exhausted, only the backstop lever remains" case,
  which only works if the battery is genuinely excluded — not by reasoning
  about the battery lever in isolation. Fix: also gate on
  `available_charge/discharge_kwh <= 0.0`. General lesson: when modelling
  "how much more can this asset do right now," enumerate every resource
  dimension that can independently reach zero (rate limit, energy/SoC
  limit, thermal limit, etc.) rather than checking the one that's most
  obviously relevant to the lever's direction.

## Comfort-Curve MILP Wiring (BL-34, openspec/changes/comfort-curve-milp-constraints/)

- **A MILP reward term can be syntactically correct and semantically inert at the same
  time — verify the variable it rewards is actually load-bearing in the constraint set
  before writing a test around it.** The plan was to test the EV's comfort curve by
  asserting `e_ev_extra_kwh` differs between two curves. It never did, at any reward
  value: `e_ev_extra` is bounded only *above* by `e_extra_max_kwh × z_ev_core`
  (`ev_milp.rs::constraints`) — nothing lower-bounds it by real charged power, so the
  solver "banks" the reward without moving `p_ev`. This was an already-filed debt item
  (R-18, `docs/reference/TECHNICAL_DEBTS.md`), independently rediscovered here via a
  binary-search probe on the reward coefficient before the pattern made sense. The fix
  was to trace which variable the constraint set actually couples to real allocation
  (`z_ev_core`, via `ev_energy ≥ e_core_kwh × z_ev_core`) and test that instead. Before
  wiring a new reward into an existing MILP objective, read the constraints, not just the
  objective — the two can disagree about what a variable actually controls.
- **A "reward gated behind the same binary as another degenerate reward" confounds any
  test of the first reward.** Once `z_ev_core=1`, the free-banked `e_ev_extra` reward
  (above) subsidizes committing to core regardless of the core-side reward's own value —
  so a naive core-price threshold test kept committing even when the core price alone
  was clearly unprofitable, until the confounding extra-price was pinned to `0.0`
  independently. When two reward terms share a gating variable, isolate one by neutralizing
  the other, not just varying the one under test.
- **An "obviously correct" objective-coefficient estimate (tariff × energy) can be off by
  a wide margin against the real solved threshold** — Phase 2 friction terms and other
  objective contributions shift the true breakeven point. A short empirical binary search
  on the actual solved output (a handful of `cargo test -- --nocapture` runs at different
  coefficient values) found the real threshold faster and more reliably than deriving it
  by hand from the objective's listed terms.
- **A backlog item scoped as new external-integration work can already be ~built under a
  different name — check before scoping.** BL-17 ("grid CO2-intensity forecast
  ingestion") was filed and estimated as `Large` effort, blocked on choosing a
  third-party API provider. It was actually already delivered: the VTN's generic
  OpenADR rate-event mechanism (`collect_interval_groups`, called with
  `&["PRICE","EXPORT_PRICE","GHG"]`) had zero GHG-specific code — the same pipeline
  that parses `PRICE` already parsed `GHG` into a full `TariffTimeSeries`, and the
  planner already consumed it per-slot. The only real gap was staleness-policy parity
  with the import tariff (2026-08-16, BL-17 closeout + CO2 comfort bidding). Before
  scoping a backlog item as new integration work, grep for the target signal's
  consumers first — a generic mechanism built for one event type may already carry
  others through unmodified.
- **A CO2 comfort-bid reward needs a real counterweight in the baseline case, or the
  "no reward" test is a degenerate LP tie, not a deterministic assertion** (2026-08-16).
  Mirroring `battery_arbitrage_driven_by_ghg_intensity_alone`'s pattern for the
  session-level CO2 bid (`heater_co2_comfort_bid_shapes_phase2_full_tier_usage`): with
  `w_tier_penalty_eur = 0.0` and `comfort_full_co2_reward_eur_kwh = 0.0`, an unrewarded
  full-tier slot costs the friction objective exactly the same as staying off (both
  contribute `0.0`) — HiGHS is free to pick either, making the "reward=0 → full_tier=0"
  half of the assertion solver-implementation-dependent rather than proven. Setting
  `w_tier_penalty_eur` to a small nonzero value gives the zero-reward baseline a real,
  unambiguous reason to prefer staying off, so both halves of the before/after
  comparison are deterministic.

## Node1 Operational Gotchas (BL-41 final verification, 2026-08-01)

- **Never wrap `docker_host_lock.sh` in an outer `ssh Node1 "..."` call.** The script does its own
  internal `ssh "$LOCK_TARGET_HOST"` round-trip so the lock check/mutate runs atomically
  server-side. Nesting it (running it from inside a shell already SSH'd into Node1) makes
  Node1 try to SSH to itself via the alias `Node1` — an alias that only exists in the
  *local* machine's `~/.ssh/config`, not on Node1 — producing intermittent, confusing
  "Host key verification failed" errors that look like a real host-key problem but
  aren't. Always run `docker_host_lock.sh` directly from the local worktree.
- **A long-running detached Node1 test suite can be silently killed by an unattended
  reboot**, not just by the local session's background-task lifecycle. Node1 rebooted
  twice unprompted during one session (likely `unattended-upgrades`), each time wiping
  `/tmp` (killing the `nohup`-launched suite's log *and* `docker_host_lock`'s lock file — the
  next acquire has to be a fresh `acquire`, not `refresh`, since the lease is gone).
  Detect via `uptime` or a kernel-version change in restarted containers' startup logs,
  not any explicit error. Always wait for an explicit `ALL_DONE` marker before trusting a
  background run finished, and check `ps aux`/`docker ps` for orphaned duplicate
  `docker compose` process trees after any resume — both a reboot and a locally-killed
  wrapper leave the remote side able to keep running (or half-running) undetected.
- **`run_all_tests.sh --e2e` only `git pull`s Node1's checkout — it never checks out a
  feature branch.** Running it while working on an unmerged branch silently E2E-tests
  whatever Node1's checkout is currently on (typically `main`), not the branch under
  test, with no error — the run just "passes" against stale code. To E2E-test a feature
  branch before merging: `git push origin <branch>`, then on Node1
  `git fetch origin <branch> && git checkout <branch>` (verify with `git log --oneline -1`)
  before invoking the script; switch back to `main` (`git checkout main && git pull`)
  afterward. Also watch for a stale scp'd working tree from an earlier `deploy-node1`-skill
  session blocking the pull/checkout (`git status`; `git checkout -- <files>` to discard —
  safe once those files' content is already merged into `main`).
- **Node1's mDNS name is `node1.local`** (lowercase, explicit `host-name=node1` in
  `/etc/avahi/avahi-daemon.conf` — Avahi otherwise falls back to the static hostname
  `Node1` → `Node1.local`, capitalized). Older docs/journal entries said `node1server.local`,
  a fossil from a hostname the box had before an earlier rename to `Node1`; `/etc/hosts`
  still carried two matching stale `127.0.1.1` lines (`old-tinker`, `node1server`) that
  never got cleaned up at rename time. `nslookup name.local` will report "non-existent
  domain" even when the name is fine — `nslookup` only queries regular DNS, not mDNS;
  verify `.local` names with `curl`/a browser instead.
- **A background shell task's local tracker can die early** (observed on both a multi-minute
  `ssh`-wrapped sampling loop and a `docker compose build`) **without the remote work actually
  stopping.** `ssh Node1/Node2 "docker compose build ..."` runs server-side in the Docker
  daemon and survives the local SSH client disappearing — check `ps aux` on the remote host
  before assuming a "killed" notification means the build failed. A bare shell loop
  (`for ...; do ...; sleep 30; done`) run directly over `ssh`, by contrast, has no life
  independent of that SSH session and dies with it. For anything that must survive, launch it
  with `nohup ... </dev/null >logfile 2>&1 & disown` *on the remote host itself*, then poll the
  logfile — don't rely on the local background-task tracker for long-running remote loops.
- **Nested shell quoting through `ssh "..."` → `bash -c "..."` → escaped `awk`/heredocs is
  fragile enough to silently produce empty output** (e.g. a field that should hold a number
  comes back blank) **rather than fail loudly.** Burned two full sampling attempts before
  switching to writing the script as a plain file with the `Write` tool and `scp`-ing it over —
  sidesteps the quoting entirely and should be the default for any multi-line remote script.

## Fleet Memory Diagnosis — malloc_trim after MILP Solves (BL-fleet-memory, 2026-08-02)

- **A 10x memory spread across identically-configured VEN containers correlated almost
  exactly with `solver_ms`** (the MILP solve duration logged per plan cycle), not with
  uptime, database/WAL file size, or profile/state.json size. Harder solves (bigger asset
  mix → bigger HiGHS problem) leave proportionally more resident memory behind. Check the
  per-instance workload metric first, before reaching for heap-profiling tools, whenever
  "identical" containers show wildly different RSS.
- **`pmap -x`'s resident/dirty-vs-virtual split distinguishes "bigger working set" from
  "bigger reservation."** Virtual size reserved was similar (~525-700 MB) across VENs with
  30 MB vs 330 MB RSS — only the *touched* (dirtied) portion differed, confirming the
  variance was in how much of the reserved space a solve actually used, not in what was
  requested upfront.
- **glibc's malloc does not return a thread's freed-but-dirtied heap pages to the OS on its
  own** — RSS ratchets up to a solve's high-water mark and plateaus there indefinitely. This
  looks exactly like a leak from outside (steady climb, never drops) but isn't one: a
  10-minute observation window wasn't long enough to see the plateau-then-step pattern and
  wrongly looked like unbounded growth; a 30-minute trace across multiple full solve cycles
  was needed to confirm it. Fix: call `libc::malloc_trim(0)` on the same thread right after
  the allocation-heavy work completes (here: the `tokio::spawn_blocking` closure running the
  HiGHS solve, in `VEN/src/services/planning.rs`) — verified this returns RSS to a flat
  baseline within 15-45s of each solve instead of leaving it at the peak.

## Real Measurements Feed the Planner Forecast Indirectly (real-measurement-mqtt × BL-14, 2026-08-04)

- **Two independently-built features compose into one nobody designed on purpose.** The
  real-measurement-mqtt feature (live-tick-only, by design) and the pre-existing
  `learn_asset_heuristics` daily job (WP5.2/BL-14, trains the planner's base-load forecast
  from `tick_samples` history) were never meant to interact — but `tick_samples` records
  whatever `entry.last_power_kw` was that tick, without caring whether it came from a real
  measurement or the synthetic heuristic. So once a measured baseline-load reading starts
  winning the live tick's substitution, it starts silently flowing into the planner's
  *forecast* too, not just the live "now" value — no code change needed for that to happen.
  Before shipping a "make X real" feature, check whether an existing history/learning
  pipeline already downstream-consumes X's output; the two may already compose without
  anyone asking them to.
- **No measured/synthetic provenance tag on stored samples is a real gap, not a hypothetical
  one.** `tick_samples` has no column distinguishing "this row came from a live MQTT reading"
  vs. "this row is the synthetic fallback because the feed was stale." A feed outage
  silently re-mixes synthetic-era behavior back into the EWMA-weighted learned heuristic for
  up to the full `rolling_window_days` (42) afterward, with no way to audit which samples
  caused it. Not fixed here (deliberately out of scope — see
  `docs/architecture/real_measurement_mqtt.md`'s "Indirect path into the forecast" section)
  but worth remembering before treating a "converged" learned heuristic as trustworthy after
  any known outage window.

## Base-Load Dropout Fallback & Heuristic Error-Feedback (BL-40 / R-60, base-load-dropout-fallback, 2026-08-12)

- **The exact gap flagged in the "Real Measurements..." entry above got closed, not just
  documented.** BL-40 is the direct fix for the "no measured/synthetic provenance" fallout
  described two entries up: a dropout no longer falls straight to the invented
  `baseline_kw_profile + appliance_noise_kw(now)` spike model — it now tries the site's own
  learned `AssetHeuristics::sample_kw(now)` first, only reaching the synthetic model as a true
  last resort (cold start, before any heuristic has ever been learned). The missing
  provenance *tag* on `tick_samples` is still not fixed (still no column marking a row's
  origin, still explicitly out of scope) — but the thing that tag-less gap actually damaged
  (re-learning invented behavior during an outage) is now structurally smaller, because the
  fallback itself is derived from real history instead of a guess.
- **Preview/commit parity across an async pre-lock boundary is a pattern worth naming.**
  `peek_base_load_kw` (pre-lock preview, feeds the deviation arbiter) and `SimState::tick`
  (in-lock commit) must resolve the exact same heuristic-tier value for the same `now`, or
  the arbiter and the physics engine silently disagree during a dropout. The fix isn't
  "make both query `state.asset_heuristics()`" — that would need an `.await` inside
  `tick.rs`'s no-`.await` sim-lock block. It's: resolve the value **once**, pre-lock, in
  `resolve_tick_context` (mirroring how `weather_pv_kw_now`/`base_load_measured_kw_now`
  already work), store it on `TickContext`, and pass the *same* `Option<f64>` into both
  functions as a new trailing parameter. One value, two consumers, no divergence possible —
  the general shape for any "the arbiter must see what the physics engine is about to
  commit" requirement, not just this one.
- **A file-size-cap failure can show up in a file you didn't touch's neighbor.** Adding two
  new tests to `simulator/tests.rs`'s `base_load_noise_tests` module pushed that *file*
  (518 non-blank production lines pre-change, cap 500) over the top — even though
  `simulator/mod.rs` itself (the file design.md's own Risk section flagged as the one to
  watch) stayed comfortably under. `ci/audits/audit_file_sizes.py` only exempts by *path*
  (any directory component literally named `tests`, e.g. `simulator/tests/*.rs`) — a
  sibling file merely named `tests.rs` next to `mod.rs` doesn't qualify. Fix followed the
  file's own established precedent (`peek_pv_kw_tests.rs`, `peek_base_load_kw_tests.rs`):
  moved the whole `base_load_noise_tests` module out to
  `simulator/tests/base_load_noise_tests.rs`. Always re-run the audit script after adding
  tests to an already-large test file, not just after touching production files.
- **R-60's split-or-proceed gate resolved to "proceed" because the check was concrete, not
  a vibe.** design.md's D5 explicitly gated R-60 (heuristic error-feedback) on whether
  `learn_asset_heuristics` needed the *previous* run's `AssetHeuristics` as a new input
  without new persistence. Tracing the two actual call sites
  (`tasks/heuristics_job::run_heuristics_once`, `routes/debug::preload_heuristics`) showed
  both already read `state.asset_heuristics()` (the very thing being overwritten) right
  there in the same function — moving that read one step earlier and passing it as
  `previous: Option<&AssetHeuristics>` was the entire plumbing cost. No new storage, no new
  port. The lesson: a scoping gate written as "trace the actual call sites, not the
  abstract requirement" is verifiable in minutes and produces a real proceed/defer decision
  instead of a guess.

## Container Restarts Masqueraded as Mystery PV Injections (ven-1, 2026-08-05 & 2026-08-07)

- **A months-long "unexplained `/sim/inject` call" mystery on production ven-1 was never an
  HTTP call at all.** Root cause: `main.rs`'s graceful-shutdown handler only listened for
  `tokio::signal::ctrl_c()` (SIGINT). `docker stop` / `docker compose up -d` (container
  recreate) send SIGTERM, which that handler never caught — so a routine redeploy never ran
  the final `simulator::persist::save()`, leaving `state.json` up to `persist_every_s` (15s
  for ven-1) stale relative to the continuously-decaying `PvSmoothingState.irradiance_offset`.
  Reloading that stale, larger-magnitude offset on the next start produced an instant step in
  `pv.power_kw` indistinguishable from a fresh external inject — same signature (single-tick
  step, ~40min decay per `pv_alpha=0.1`) as a real `/sim/inject` call.
  Confirmed by directly correlating a `/history/ticks` jump timestamp with the operator's own
  `docker compose up -d` timestamp for an unrelated deploy — the two matched to the second.
  Fix: also listen for `tokio::signal::unix::signal(SignalKind::terminate())` via
  `tokio::select!` alongside `ctrl_c()`.
- **A targeted "who called this endpoint" logging fix (source IP + payload on `/sim/inject`,
  `c65b6f9`) correctly showed *zero* calls during the incident window — and that absence was
  the actual diagnostic signal, not a monitoring gap.** When an endpoint-level trace shows
  nothing, the next place to look isn't "maybe the logging missed it" — it's every other code
  path that can produce the same observable state without going through that endpoint
  (here: process restart + stale persisted state). Don't discard a clean negative signal from
  a tracing fix just because the anomaly still occurred.
- **`docker stop`/`compose up -d` sending SIGTERM (not SIGINT) is an easy blind spot for any
  Rust service using `tokio::signal::ctrl_c()` alone for graceful shutdown** — it works
  perfectly under `Ctrl+C` in a dev terminal, which is exactly the scenario least likely to
  ever run in production, masking the gap until a docker-orchestrated restart exposes it.
- **Round 3 (2026-08-07, same day): a genuine `/sim/inject`-shaped PV step recurred on a
  long-uptime container (up since 12:27Z, no restart), from the operator's own dev-laptop
  IP but explicitly not a manual action — root cause still unresolved.** Mitigated with
  defense-in-depth rather than a fix: a `simulator.sim_inject_enabled` profile flag
  hard-disables the endpoint on production ven-1, and every caller (VEN UI, E2E `ven_post()`)
  now self-tags a `source` field logged with the request, so the next occurrence (if the
  endpoint is ever re-enabled) is traceable to a call site immediately.
- **Redeploying a container to ship a fix mid-incident destroys that container's own log
  evidence, with no way to recover it.** A second PV step happened during this same
  investigation, before the fix was deployed — but redeploying (`docker compose up -d`
  recreates the container) deleted the old container along with its `json-file` driver log,
  and Node1 runs no log aggregator (only `telegraf` for metrics). The persisted
  `/history/ticks` data survived and proved the step happened, but the HTTP-level
  `peer`/`source` trace for that specific event is gone forever. **Always capture
  `docker compose logs <service> > file` before any redeploy while actively investigating a
  live incident**, even if the redeploy itself is the fix.
- **Round 4 — actual root cause: a "skip if unreachable" integration test
  (`pv_irradiance_one_shot.test.ts`, deleted 2026-10-12, R-62) had a fallback default that pointed straight at
  production hardware.** The intent ("skip cleanly in CI, run for real when a dev points
  it at a live VEN") was sound; the mistake was making the *unset* case default to
  Node1's real `ven-1` instead of failing safe (skip). On a LAN where every dev/AI
  session's laptop can reach Node1, "opt-in via env var" quietly became "opt-out via env
  var" — every plain `npm test` from every parallel branch (across three-plus rounds of
  this mystery, from the original 2026-08-05 reports onward) silently exercised
  production. **Any test with a live-server fallback must fail toward "skip," never
  toward "target whatever's reachable."** Found by correlating logged attempt timestamps
  against Node1's git history (`scripts/correlate_ven1_inject.sh`) — every attempt landed
  2-25 minutes before a commit, the "test then commit" cadence of ordinary dev work, not
  a mystery process. The disable-gate and source-tagging from round 3 didn't fix this,
  but they're why nothing broke while it was being found: the gate blocked every write,
  and the archived/live logs are what made the correlation possible at all.
- **A shared checkout can have its branch switched by a concurrent session mid-task.**
  While fixing this, a commit landed on `fix/plan-power-stack-grid-export` instead of
  `main` because another session working in the *same* directory (not a separate
  worktree) had checked out that branch — discovered only by noticing `git push origin
  main` reported "Everything up-to-date" after a real commit. Recovered via a temporary
  `git worktree add` + `cherry-pick` + push, without touching the shared checkout's
  branch or working tree at all, so as not to disturb the other session's in-progress
  work. Always confirm the current branch before assuming a commit went where intended
  in a shared directory.

## Chart Cursor/Tooltip Correctness (openspec/changes/unified-chart-primitives/, 2026-08-08)

- **Recharts resolves a hovered tooltip's value by array index, not by re-matching
  timestamps across series.** Any chart plotting two series from two separately-indexed
  `data` arrays (e.g. a 1-minute actual line and its own 5-minute forecast overlay) risks
  showing one series' real value next to another series' value from an unrelated timestamp.
  This bug class was fixed twice, independently, in two different files
  (`AssetTimelineChart` in `9f90b70`, `StackedAreaChart` earlier in `04af9d3`) before being
  recognized as one root cause and fixed structurally: fold every series into ONE
  timestamp-keyed row array before rendering, and give every `<Line>`/`<Area>` a `dataKey`
  accessor into that single array — never its own independent `data` prop. The fix is a
  contract enforced by the composition component's own shape (no prop path exists for a
  per-series array), not a convention documented and hoped for.
- **A regression test that only checks a derived property (e.g. "is the axis span narrow
  enough?") can pass even when the underlying computation is still wrong.** The first fix
  for `TariffChart`'s squeezed axis (splitting tariff onto its own `<YAxis>`) was tested with
  `expect(tMax - tMin).toBeLessThan(1)` — which passed even though the axis still used
  `minSpanDomain` (0-anchored), silently reintroducing a milder version of the exact squeeze
  the split was meant to fix (an always-positive ~0.04-wide series got a `[0, 0.32]` domain
  instead of `[0.28, 0.32]`). A code-review pass caught it days later. Prefer asserting the
  actual bounds a fix is supposed to produce over a bound that merely happens to be satisfied
  by both the correct and incorrect implementation.
- **A domain-flooring helper's "anchor at 0" behavior is only correct for quantities with a
  genuine zero baseline (a rate that can swing through "no cost"), not for a strictly-positive
  price.** `minSpanDomain` (seeds `dataMin`/`dataMax` at 0, widens outward) is right for
  cost-rate/CO2-rate axes; a second function, `tightSpanDomain` (fits tightly to real data,
  widens symmetrically around the data's own center only when necessary, never touches 0),
  was needed for tariff and CO2-intensity axes. Two helpers with different anchor semantics,
  not one helper with a flag — the doc comment on each explains which quantities it's for and
  why, so a future caller doesn't have to guess.

## OpenSpec `validate --strict`: hard-wrapped requirement text hides SHALL/MUST (2026-08-12)

- **The `openspec` CLI's requirement parser only reads the first physical line after `###
  Requirement:` as the requirement's text** — it does not join a hard-wrapped paragraph before
  checking for SHALL/MUST. A requirement written as prose spanning several lines (each ending in
  a real `\n`, common when a proposal is authored with manual line wrapping around ~100 cols)
  fails `validate --strict` with `must contain SHALL or MUST` whenever the SHALL/MUST verb happens
  to land on the second or later physical line, even though the full paragraph clearly states the
  requirement.
- **Fix**: reflow the requirement's opening sentence so it leads with the SHALL/MUST clause
  (e.g. "The system SHALL emit ... when X transitions...") and keep that clause on the first
  physical line — a pure rewording, no semantic change. Don't rely on the paragraph "reading
  fine" as prose; the validator is line-1-only regardless of how the rendered markdown looks.
- **Practical habit**: run `openspec validate <change> --strict` (and `--json --deltas-only` to
  see exactly what text the parser extracted) right after authoring a spec delta, before treating
  the proposal as ready — this class of failure is invisible on a plain read-through.
- **A third recurrence of the same root cause, one layer up the stack**
  (`openspec/changes/unify-plan-power-stack-grid/`, 2026-08-09): where the above bullets are
  about a chart component plotting two independently-indexed *arrays*, this was two
  independently-*computed* single values — `PlanPowerStack.tsx` re-derived grid power from
  `usePlan()`'s raw `Plan` object (`slot.net_import_kw` alone, dropping `net_export_kw`)
  instead of reusing the already-correct `net_import_kw - net_export_kw` the backend computes
  once (`controller/timeline.rs`) and that `GridAccumulatedCell.tsx` already consumed
  correctly via `useAllTimelines()`. Same underlying failure mode as the tooltip-index bug:
  two call sites independently reimplementing "raw data → the value actually shown," one of
  them silently wrong, with nothing structural preventing a third. The fix wasn't patching the
  one-line bug in place — it was deleting the second implementation and pointing both
  consumers at the one that was already correct. When two components need the same derived
  value from the same upstream source, that is a signal to share the derivation, not a
  coincidence to leave alone.
- **Building "one universal chart component" was explicitly rejected in favor of a shared
  primitives kit plus three named compositions** (`TimeSeriesChart`, `StackedTimeSeriesChart`,
  `CurveChart`) — forcing genuinely different shapes (stacked areas with net-value tooltip
  re-aggregation; a non-temporal X-axis) through one component's prop API would have relocated
  duplication into branchy config instead of removing it. Migrating the raw-diagnostics charts
  surfaced a 4th, real shape mismatch (`SimProfileChart`'s categorical X-axis) — left as its
  own small component rather than forced into either composition. Not every chart belongs in
  the same abstraction just because it's a chart.
- **A recharts component mock can render its own `content`/`children` prop instead of
  returning `null`, making a genuinely interactive test possible in jsdom without a full
  recharts render.** `chart-legend-toggle`'s tests mock `recharts`' `<Legend>` as
  `(props) => props.content ?? null` — since `content` is already a real React element
  (`<ChartLegend .../>`) built by the composition, rendering it directly puts real,
  clickable checkboxes in the DOM. This let tests click a checkbox and assert the resulting
  `hide` prop on the mocked `<Line>`/`<Area>`, verifying the actual interaction rather than
  just inspecting static props — same class of technique as the existing `ReferenceArea`/
  `XAxis` prop-capturing mocks, extended to be interactive where the component under test
  needs it to be.

## Reactive-Correction Notifications & RingBuffer<T> (BL-37 + R-46, 2026-08-11)

- **A `len() >= capacity` eviction guard is silently wrong at `capacity == 0`, and only a
  dedicated zero-capacity test catches it.** `RingBuffer<T>::push`'s first draft evicted when
  `self.items.len() >= self.capacity` before pushing — correct for capacity ≥ 1, but at
  capacity 0 that's `0 >= 0` (true), so `pop_front()` on an already-empty deque is a no-op and
  the following `push_back` still lands, leaving the buffer holding 1 item instead of 0.
  Nothing about the three real call sites (all capacity ≥ 100) would ever have exercised this,
  since a generic reusable type invites capacities its current callers don't use. The
  capacity-0 test (part of the task list's required test set, written before the
  implementation per test-first) failed immediately and unambiguously
  (`left: 1, right: 0`) — general-purpose infrastructure code needs its edge cases tested
  even when no current caller hits them, because the whole point of extracting it is that a
  *future* caller will.
- **Edge-triggered notification producers should key on the boolean shape of a transition
  (`is_some()`), not on full value equality, when the underlying condition can hand off
  between values without ever going false.** The deviation arbiter can hand a sustained
  correction from one lever to another (e.g. battery hits its SoC bound, `heater_pause` takes
  over) without the correction itself ever clearing — `Some("battery") -> Some("heater_pause")`
  is a lever handoff, not an edge, and a notification producer keyed on `Option<String>`
  equality would wrongly treat it as clear-then-reactivate (two notifications, one spurious).
  `notify_correction_edge` compares `prev.is_some()` vs `current.is_some()` instead. The
  corollary: once a producer is keyed this coarsely, its message text must not embed the
  specific value that can change without an edge (no `active_lever` in the notification body) —
  otherwise a handoff leaves an already-emitted notification's text stale. Detail that *does*
  vary per-tick stays on a separate, already-existing richer surface (`GET
  /arbiter-diagnostics`) rather than being force-fit into the edge-triggered message.
- **A step definition can sit unused in a steps file for a long time and still be exactly the
  right one to reuse later.** `I inject base_load_kw {kw} with alpha {alpha} via sim inject`
  and `within {N} seconds the VEN sim battery power_kw is less than {threshold}`
  (`dispatcher_steps.py`, "Layer 1 — reactive battery correction" section) were written for a
  since-twice-removed deviation-absorber feature and referenced by zero `.feature` files for
  weeks — but the HTTP mechanics they wrap (`/sim/inject`, `/sim`) are feature-agnostic, so the
  first step was still exactly right for exercising the current arbiter. Grep the steps
  directory for existing step text before writing a new one with the same intent, even (or
  especially) if no `.feature` file currently references it — an orphaned step can mean "not
  yet reused," not "dead and safe to duplicate."

- **The same OpenADR payload-type string can be correct in one direction and wrong in the
  other** (GB-21, `report-obligation-lifecycle`, 2026-08-11/12): `IMPORT_CAPACITY_RESERVATION`/
  `EXPORT_CAPACITY_RESERVATION` are the real, spec-correct *event* payload-type names (VTN→VEN,
  "capacity granted") per OpenADR 3.1's payload-type enumeration — `controller/
  openadr_interface.rs::parse_capacity_state` uses them correctly, and `ven_capacity_reservation
  .feature` correctly creates events with those literal strings. `IMPORT_RESERVATION_CAPACITY`/
  `EXPORT_RESERVATION_CAPACITY` (word order swapped) are the distinct *report* payload-type
  names (VEN→VTN, "capacity requested") — `controller/reporter.rs` had the wrong one (GB-21's
  actual bug). The two enums share nearly every word, which made design.md's own drafted task
  list assume `openadr_interface.rs` needed the same string swap "if it pattern-matches these
  strings" — it doesn't (only `parse_capacity_state` matches them, and that's the *other*,
  correctly-named enum). Lesson: when a wire-string fix spans a repo, don't grep-and-replace by
  string identity — trace each occurrence back to which direction (inbound event vs. outbound
  report) and which spec enum it actually belongs to, especially when OpenADR 3 reuses near-
  identical names for genuinely different payload-type enums.
- **One structured fact out of an `anyhow` chain: downcast to a `DomainError` variant** (GB-23,
  reworked by R-131): to let `services/obligation.rs` tell "VTN returned 404" from other failures
  without retyping the whole `VtnPort` trait to `Result<_, DomainError>`, `vtn.rs`'s `http_error()`
  builds `anyhow::Error::new(DomainError::VtnRejected { status, message })`; the caller matches
  `err.downcast_ref::<DomainError>()`. GB-23 first used a client-owned `VtnHttpError` newtype,
  which made the service import an infrastructure type (R-131); carrying a domain variant keeps
  the translation at the boundary and the caller in the domain's vocabulary. `Display` is the old
  message byte for byte, so callers that only log keep working. Risk: it only works if every
  non-2xx path builds its error via `http_error()` — a direct `anyhow::bail!` falls through to the
  default retry silently, so keep a regression test per call site that depends on the downcast.
- **`cargo clippy --all-targets` doesn't compile `#[cfg(test)]`-gated modules for every
  target** (same change, verification pass): `services/test_support` (including `mock_vtn.rs`)
  is gated `#[cfg(test)] pub mod test_support;` in `services/mod.rs`, so it's absent from the
  plain `ven-app` bin-target compilation clippy also runs under `--all-targets`. A `pub(crate)`
  associated fn in non-test code (the former `VtnHttpError::new` in `vtn.rs`) whose *only* caller lives
  inside that gated module reads as dead code in that bin-target pass, even though it's clearly
  used from the crate's own test-support code and from real tests. Fix: gate the fn itself
  `#[cfg(test)]` to match its only caller's gate, not `#[allow(dead_code)]` (which would hide a
  genuine future regression if a real caller ever needed it). General rule: when adding a
  production-code fn whose only intended callers are `#[cfg(test)]`-gated helpers, gate the fn
  the same way — otherwise it silently fails clippy on every future PR touching that file, with
  a confusing "dead code" message that doesn't mention the test-support wiring.
- **`ci/audits/audit_file_sizes.py` was clean earlier in a branch's life but failed at final
  merge-verification time** (`report-obligation-lifecycle`, 2026-08-12): an early implementation
  pass (`d439d0c`) threaded `HistoryPort` through `main.rs`, tripped the 500-line cap there, and
  fixed it by extracting `domain_params.rs` — but a later small fix (`R-43`'s history-port
  threading through `tasks/sim_tick/tick.rs`, +3 lines) pushed a *different* file
  (`tick.rs`, tasks/ cap 200) 3 lines over, and the audit wasn't rerun after that commit before
  the branch was merged. **Always rerun `python ci/audits/audit_file_sizes.py` as the very last
  step before merging** (not just after the commit that seemed most likely to trip it) — any
  commit that touches a file already near its cap can be the one that tips it over, and the
  audit is cheap enough to run every time. Fixed post-merge by extracting the PHASE 6+7
  counter-wrapper calls in `tick.rs` into one combined helper,
  `post_lock::run_periodic_reports_and_persist` — a pure refactor, no behavior change.
- **EV MAX_COST budget shortfall is driven by `target_soc`, not `target_energy_kwh`**
  (fleet-run-2-tooling, 2026-08-14): `POST /user-requests` accepts both
  `target_soc` and `target_energy_kwh` as ways to express the EV's goal, but
  for the EV asset the MILP planner's core-energy computation
  (`VEN/src/assets/ev_milp.rs`: `core_kwh = (session.target_soc − current_soc)
  * battery_kwh`) reads only `session.target_soc` (defaults to 0.9 if
  omitted) — `target_energy_kwh` in the request body is stored on the
  `UserRequest` record but never reaches this computation for EV. Also,
  `budget_eur` only reaches the MILP's budget constraint (and therefore the
  `BudgetShortfall` warning in `milp_planner/inputs.rs`'s `budget_warning`)
  when the request's `mode` is `"MAX_COST"` — every other mode ignores
  `session.budget_eur` entirely even if it's set. When constructing a
  user-request body intended to trigger a specific MILP-visible outcome for
  an EV, always set `target_soc` and `mode` explicitly — don't assume
  `target_energy_kwh` alone has an effect.
- **Archived OpenADR report durations aren't the VEN's own compact ISO 8601
  form** (fleet-run-2, 2026-08-14): the VEN's own reporter emits compact
  durations (`format_iso8601_duration` in `VEN/src/controller/reporter.rs`,
  e.g. `"PT5M"`), but once a report round-trips through the VTN and lands in
  `lab_recorder.reports_received` (and from there into any experiment
  snapshot), its `intervalPeriod.duration` shows up as the fully-qualified
  ISO 8601 form instead (e.g. `"P0Y0M0DT0H5M0S"`). A duration parser that
  only recognizes a leading `"PT"` silently treats every such interval as
  zero-length — `experiments/kpi.py`'s `_parse_iso8601_duration_hours` did
  exactly this, making `event_impact_kwh` compute exactly `0.0` kWh for
  every VEN in every scenario of the fleet-run-2 S-1..S-8 run (looked like a
  plausible "no impact" result until the *uniformity* across wildly
  different scenarios gave it away). Anything parsing an OpenADR duration
  string from data that's passed through the VTN (not straight from the VEN)
  must handle the full `P[n]Y[n]M[n]DT[n]H[n]M[n]S` form, not just `PT...`.
- **OpenADR interval-timing parsers need the event-level `intervalPeriod`
  fallback, not just the per-interval one — check if a sibling parser in the
  same file already has it** (GB-33, 2026-08-16): a single-window OpenADR
  event (every non-price scenario action `experiments/run_experiment.py`
  sends — capacity limits, alerts, dispatch — and, per spec, any real
  one-window DR event) is allowed to set `intervalPeriod` only at the event
  level, on a bare interval with none of its own. `VEN/src/controller/
  rate_schedule.rs`'s `collect_interval_groups` (shared by
  `parse_capacity_schedule`/`parse_rate_snapshots`) required `interval.
  intervalPeriod` unconditionally and silently skipped anything without
  it — meaning `grid_samples.import_limit_kw`/`export_limit_kw` had never
  been populated on any VEN, ever, despite the planner correctly enforcing
  every capacity event it saw (a *different* parser, `parse_capacity_state`,
  handles real enforcement and never needed per-interval timing, so the
  functional behavior masked the history-column gap completely). The fix
  pattern already existed a few functions away in the same file —
  `parse_alert_windows` already did `interval.intervalPeriod.as_ref()
  .or(event.intervalPeriod.as_ref())` — it just hadn't been applied to the
  capacity/rate schedule path. When adding or reviewing any OpenADR
  interval-timing parser, check whether a sibling parser in the same module
  already solved the event-level-fallback problem before assuming the
  per-interval field will always be present; test fixtures that always set
  `intervalPeriod` on every interval (as this file's own pre-existing tests
  did) won't catch this — the fixture needs to match the single-interval,
  event-level-only shape real single-window events actually send.
- **`docker compose run --rm test-runner ...` without `--build` silently
  re-tests a stale image** (GB-22, 2026-08-16): `tests/docker-compose.test.yml`'s
  `test-runner` service bakes `tests/` into the image via `COPY` at build
  time — it is not bind-mounted. `run_all_tests.sh --e2e` always passes
  `--build`, so it always tests current code, but any ad-hoc single-file
  invocation used to iterate faster (`docker compose -f tests/docker-compose.test.yml
  run --rm test-runner features/some.feature`) reuses whatever image was
  last built, silently ignoring every step-file/feature-file change made
  since. Cost several debugging cycles chasing a fix that had actually
  worked on the first attempt — each "still failing" re-run was re-testing
  the pre-fix code. Always pass `--build` on the first ad-hoc run after any
  edit to `tests/features/` or `tests/steps/`, or push and pull to Node2
  and let `run_all_tests.sh` rebuild for you.
- **jsdom-based vitest tests cannot catch real-CSS-transition visibility
  bugs Playwright can** (GB-22, 2026-08-16): BL-38 nested Planner page
  content inside an MUI Accordion collapsed by default; its own
  `PlannerPage.test.tsx` (vitest + jsdom) correctly asserted the collapsed/
  expanded states by clicking the accordion's text and checking
  `toBeVisible()` — but jsdom doesn't run real CSS transitions, so a click
  synchronously flips React state and the DOM in one tick. In a real
  (Playwright) browser, MUI's `Collapse` component measures content height
  and animates to it *asynchronously* — the `Mui-expanded` class flips
  immediately with the click, but content stays visually clipped to 0px for
  a beat after. The corresponding E2E BDD scenarios were never updated
  alongside BL-38's own vitest fixtures and broke outright (not flaky — 100%
  reproducible) as a result, uncaught until GB-22's own E2E run. When an MUI
  Accordion/Collapse (or any animated show/hide) gates content a Playwright
  scenario asserts on, wait for the actual rendered geometry (e.g. the
  `Collapse` wrapper's `getBoundingClientRect().height`), not just the
  state-driven CSS class — and update the E2E suite in the same change that
  adds a new collapsed-by-default UI section, not as an afterthought.
- **WSL cargo builds can exhaust host RAM even at `-j 2`, on this 8 GB laptop, once
  multiple background compiles/watchers accumulate in one session** (2026-08-19): during a
  History-tab pagination fix, free RAM dropped to 0.3 GB mid-`cargo test` compile despite
  following the documented `-j 2` rule — likely several detached compiles (clippy, cargo
  test retries) and a concurrent `npm ci`/vitest run stacking up in the same session. Killed
  the in-flight build (`pkill -f 'cargo test'`), waited for RAM to recover, and retried at
  `-j 1`, which completed without incident. When free RAM is checked mid-build (not just
  before starting) and found below ~1 GB, kill and retry at `-j 1` rather than letting it run
  and hoping — `-j 2` is a starting point, not a guarantee, once other memory-hungry
  processes (npm, vitest, another cargo invocation) are running concurrently in the same
  session.
- **Detached WSL background compiles (`&` + `disown`) launched via a non-login `bash -c`
  fail silently with `cargo: not found`** (2026-08-19): the Bash tool's `run_in_background`
  has a ~10-minute internal timeout that repeatedly killed a long `cargo clippy`/`cargo test`
  compile before it finished. Working around it by launching the command detached inside WSL
  (`setsid ... &`) only works if the shell that runs it sources `~/.cargo/env` — `wsl bash -c
  '...'` (non-login) does not, so `cargo` resolves to nothing and the detached job exits
  immediately with an unhelpful one-line log. Use `wsl bash -lc '...'` (login shell) for any
  detached/background WSL command that needs `cargo`, `rustc`, or other `~/.cargo/bin` tools
  on PATH.

- **It is not only background commands: bare `wsl cargo ...` never works, foreground
  included** (2026-10-01). `CLAUDE.md`'s `local-rust` rule is written as `wsl cargo check`,
  which resolves `cargo` against WSL's default (non-login) PATH and fails with
  `/bin/bash: line 1: cargo: command not found`. Always `wsl bash -lc "cd <path> && cargo ..."`.
  The reason this is worth its own entry rather than a footnote on the one above: the failure
  is one line on stderr, so it hides perfectly behind the habit of filtering compiler output.
  `wsl cargo check --tests 2>&1 | grep -E "^error|-->" ; echo "EXIT=$?"` prints `EXIT=0` and no
  errors for a command that never ran — `$?` is **grep's** status, and grep is happy to find
  nothing. A bench was declared "compiles clean" on that basis. Capture the output to a file or
  variable first, check the real exit code, and only then filter.
- **Generalised again (2026-10-03): the rule is "never let an absent output mean success".**
  Two more variants in one session, after the entry below was already written: `grep -c DONE
  build.log` matched BuildKit's own `#20 DONE 13.7s` lines, so a build-finished poll fired
  instantly and twice reported a still-running build as complete; and `grep -c X f || echo 0`
  prints `0` *and* exits non-zero for a no-match, so the `||` appends a second `0` and the
  variable is `"0
0"` — which compares unequal to `"0"` and reads as success. Both are the
  same shape as the cargo and lock-script cases: a filter that finds nothing is
  indistinguishable from a filter that found what you wanted. Assert on a positive signal
  (`awk 'END{print c}'` with an explicit counter, a sentinel that cannot collide with the
  tool's own vocabulary), and check the real exit code separately.
- **Generalised (2026-10-02): this is a pipe problem, not a cargo problem.** The same failure
  recurred on an unrelated command — `bash ci/locks/wsl_lock.sh acquire ... | tail -5` reported
  success while the script had correctly exited 2 with "Still held after 540s", because a
  pipeline's exit status is the *last* command's. The consequence was nearly material: two
  sessions one command away from concurrent cargo builds on a 12 GB laptop, which is exactly what
  that lock exists to prevent. The rule is not "don't pipe compiler output", it is **never read
  the exit status of anything through a pipe**. `cmd > log 2>&1; echo EXIT=$?` then inspect the
  log.
- **A cold worktree does not need a cold dependency build** (2026-10-02). The first `cargo check`
  in a fresh `git worktree` was killed by the OOM killer partway through the dependency graph
  (2.7 GB free of 12 GB). Dependencies are identical to the main checkout's whenever `Cargo.lock`
  is, so `CARGO_TARGET_DIR=<main checkout>/VEN/target cargo check` reused 5344 warm artefacts and
  compiled one crate instead of the graph. Hold the WSL lock while doing it: cargo's own file lock
  on the target dir makes sharing safe between sessions, but only serialised.

## An aligned `now` is not wall-clock `now` (2026-10-03)

- **GB-54 aligns a replan's `now` to the slot grid, so it can sit *before* real time —
  and every "is X inside this instant" test is then wrong for the slot in progress.**
  Three separate bugs in one change, all this root:
  1. `EvSessionQueue::current(now)` returned `None` for a session created at 15:25 when
     the plan's `now` was 15:00, so the planner saw no session and dropped its whole
     flexibility envelope. Fixed by giving the planner `upcoming(now)` — "the next
     commitment", whether its window has opened or not — and documenting why the two
     differ.
  2. Slot availability asked whether a window contained the slot's *start*, which
     excluded the slot a mid-slot session begins inside. That cost up to a full slot of
     charging per planned session, and slot 0 is the one dispatch acts on, so the EV sat
     idle while the plan said "charge later". Fixed to an overlap test:
     `window_start < slot_end && slot_start < departure_time`.
  3. `slot_at` used `<=`, so a deadline landing exactly on a boundary returned the slot
     that *starts* there — one slot after the car has gone.
  The symptom is never "wrong time": it is a missing envelope, an absent ledger entry, a
  plan that charges one slot late. **When a time-keyed value looks absent, check whether
  the instant you compared against is the aligned one or the wall clock.** And prefer
  interval-vs-interval comparisons to instant-in-interval ones wherever a slot grid is
  involved.
- **Corollary on diagnosis:** two of the three were invisible to 1548 passing unit tests
  because the fixtures pass `now` and the session's own timestamps from the same clock.
  Only a live VEN — plugged, 7 kW available, SoC 0.05, `setpoint_kw` 0.0 — showed it. A
  test whose fixture builds every timestamp from one `now` cannot catch a bug about two
  clocks disagreeing.

## Editing by pattern (2026-10-03)

- **A pattern-based edit needs a check for where it landed, not just that it applied.**
  Adding a struct field across ~25 construction sites by regex put it in the wrong struct
  twice in one session: tests inserted inside `BaselineOverride` (the insertion anchored on
  "the file's last closing brace", but `device_session.rs` does not end with its test module),
  and `window_start` added to four `EvCharger` literals (which also have a `departure_time`
  field, so a `departure_time:`-anchored regex matched them too). The second was caught
  *before* compiling by writing a loop that re-reads each insertion point and names the
  nearest enclosing `struct {`, and reverting the ones that did not say `EvSession`. The
  compiler would have caught both eventually — the point is that the check costs seconds and
  the misplaced edit cost a confusing cascade of unrelated errors (a lost `Serialize` derive
  surfacing as two axum `IntoResponse` failures in routes with nothing to do with EVs).
  Prefer anchoring on something unique to the target (a distinctive sibling field, the
  struct name itself) over a field name shared across types.

## Sustained-Commitment Capacity Forecast (flexibility-capacity-forecast, 2026-08-21)

- **A shared helper's contract can be wrong for a new caller even when it's correct for
  every existing one — check the actual control logic, not just the helper's doc comment.**
  `AssetConfig::available_storage_kwh` computes EV charge headroom to SoC 1.0. Every existing
  caller only uses it for something where that's fine (e.g. instantaneous envelope maths that
  gets clamped downstream). A new duration/energy computation that used it directly would have
  silently overstated EV import capacity, because `ev.rs::step_inner`'s actual control logic
  stops charging at `soc_target`, not 1.0 — a fact the helper simply doesn't encode. Caught by
  reading the asset's real `step_inner`/`capability_inner` logic before trusting an existing
  "energy headroom" helper, not by trusting its name or doc comment. When reusing a shared
  helper for a new purpose, verify its contract against the asset's actual physics, not against
  what its existing callers happen to need.
- **A component correctly scoped as "contributes no flexibility" can still be wrong to
  exclude from a net-quantity computation.** Base load and a heater's current draw were both
  initially scoped out of the capacity-curve merge as "non-flexible" — true for flexibility
  bookkeeping, but the curve was meant to represent net grid power, not flexible-asset
  dispatch, and both terms affect that regardless of being uncontrollable. "Doesn't provide
  flexibility" and "doesn't affect the quantity being computed" are different claims; conflating
  them silently drops real, non-optional terms from a result that's supposed to be exhaustive.
  Caught by working through the actual physical accounting (`net_grid_power = baseline + PV +
  battery + EV + heater`) rather than only asking "which assets are flexible."
- **File-size-cap fixes via import consolidation ("import golfing") are fragile — `cargo fmt`
  owns import formatting and will re-expand anything that doesn't fit its line-width rules,
  silently undoing the size win.** Tried combining several multi-line grouped imports into
  single lines to claw back a few lines under `ci/audits/audit_file_sizes.py`'s cap; `cargo fmt`
  reformatted several of them straight back to multi-line. The durable fix is always a real
  structural extraction (a genuinely reusable function moved to its own file, or two near-
  duplicate call sites merged into one shared one) — verify by running `cargo fmt` FIRST, then
  re-run the size audit on the post-format result, not on manually-formatted source that hasn't
  been through the formatter yet.
- **A shared helper that returns `undefined` for the common case is not enforcement**
  (2026-08-21): `zeroAnchoredTicks` looked like the chart kit's Y-axis rounding rule, but it
  bailed out (`return undefined`) unless the domain straddled zero, and every chart had to
  opt in by hand. The result: single-sign axes were never rounded anywhere in the app, two
  charts never opted in at all, and the defect surfaced much later as unreadable PV axis
  labels. When a rule is meant to hold everywhere, make the primitive total, apply it inside
  the shared component, and delete the prop that let a caller skip it - the absence of an
  opt-out is the guarantee, not the helper's existence. Same lesson shape as the chart kit's
  data-presence filtering (`seriesHasData`) and the `generic-over-bespoke` rule.

## Git identity and history rewriting

- **Verify `git log -1 --format='%ae'` after the first commit in any new clone** (2026-08-27).
  A `user.email` of `TinkerPhu` — not an address, just a bare string — went unnoticed for
  **1481 commits**. Git never validates the value. Consequences compound quietly: DCO sign-off
  can't validate, and GitHub can't attribute the commits to any account, so none of them
  counted. The eventual fix was a full-history rewrite affecting every SHA in the repo, all
  because nobody looked once at the start. A one-second check prevents a two-hour operation.
- **`--replace-text` and `--replace-message` are different options in `git filter-repo`, and
  confusing them fails silently.** `--replace-text` rewrites **blob contents only**;
  `--replace-message` rewrites commit and tag *messages*. A plan to scrub addresses out of
  `Signed-off-by:` trailers using `--replace-text` completes with a success message and changes
  nothing. When a tool has two near-synonymous options, confirm which one touches the thing you
  care about against its source or manual — not against what the name suggests.
- **Rehearse destructive, outward-facing operations against a throwaway target first.** For the
  history rewrite, the entire sequence (rewrite → gates → branch deletion → tag force-push →
  SHA remap → rollback) was run end-to-end against a locally-cloned fake origin. Cost: ~10
  minutes. It found three defects that three careful *reading* passes had missed — including a
  verification gate that was itself mis-specified and failed on a good backup. Reading a plan
  checks it for what you thought of; running it checks it for everything else.
- **A backup is a hypothesis until you restore from it.** Two specific traps met here:
  `git bundle create … --all <bare-sha>` is invalid (bundles require ref *names*, so stashes
  need real refs created first), and `--all` does **not** reach the `refs/stash` reflog — it
  captures only `stash@{0}`, silently dropping the rest. Restoring a bundle also gives back
  commits and refs, never poppable `stash@{N}` entries. Test the restore path, and gate it
  against the right baseline: a bundle taken from a local clone holds the *local* tip, which is
  routinely behind `origin`.
- **A rewritten repo's SHA references need a remap pass, and the remap must refuse to guess.**
  Regex-matching 7–40 char hex tokens across docs produces real false positives — in this repo
  `999999999999998` (a float in prose) and two 17-char IDs. Resolve each token as a *unique
  prefix of a known old SHA* and leave everything else alone, reporting it. A stale reference is
  recoverable; a silently rewritten wrong one is not.
- **Force-pushing a rewrite does not remove commits from GitHub.** `refs/pull/*` refs for past
  PRs are GitHub-managed, survive the rewrite and the deletion of every branch, cannot be
  removed by pushing, and keep their original commits fully reachable — HTTP 200 at
  `/commit/<sha>`, address visible in the `.patch`, and still **attributed to whatever account
  that address is registered to**. Because those commits are *referenced* rather than
  unreachable, a garbage-collection request does not remove them either. A PR can be closed,
  never deleted.
  **The fix that actually works for a low-profile repo is delete-and-recreate**: check
  stars/forks/watchers/releases/issues first (here: all zero apart from the 2 PRs themselves),
  export anything that would be lost, re-clone the clean history *excluding* `refs/pull`, delete,
  recreate, push back. Took minutes, removed everything, and CI workflows re-activated on their
  own. Verify with a fresh mirror clone plus a 404 check on the specific old SHAs — not by
  looking at the branch.
- **Check identity exposure at the account level, not just the string level.** The real finding
  was not "an email appears in metadata" but "GitHub links these commits to a second, employer-
  associated account". `gh api repos/O/R/commits/<sha> --jq .author.login` answers this and
  `git log` cannot. Also remove the address from that account's email list, or the same linkage
  reappears anywhere else it was ever used to commit.
- **Resampling onto a uniform grid and then zipping by index is a silent corruption when the
  real grid is non-uniform.** The site-headroom forecast fed PV through
  `capability_trajectory(duration, resolution)`, which emits points every `resolution`, then
  paired `traj[i]` with `future_slots[i]`. The planning horizon is multi-zone
  (`plan_zones`: 96×300s + 96×600s + 96×900s), so index and wall-clock time diverge the moment
  the second zone starts: a night slot 33h out was handed the PV ceiling belonging to 2:30pm the
  previous day, advertising ~12 kW of export capability in the dark. Nothing crashed and no test
  caught it, because the first zone — where every unit test's uniform fixture lives — is exactly
  the region where the bug is invisible. **When an API takes a single `resolution`, check whether
  the consumer's grid actually has one**; if slot widths vary, the only safe key is each slot's
  own timestamp plus its cumulative elapsed offset, never `index × nominal_step`.
- **Duplicate copies of a formula drift in ways a shared one cannot.** The same sin-model PV
  curve existed four times (planner input, `PvInverter::capability_trajectory`,
  `PvInverter::build_milp_context`, plus a mirrored `natural_irradiance` helper). Only the
  planner's copy had been taught about weather and cumulative slot offsets; the others silently
  stayed on the old model, so the plan and the headroom chart drawn against it disagreed on
  every cloudy hour *in addition* to the alignment bug. Collapsing them into one domain function
  (`entities::solar::pv_ceiling_kw`) made both defects structurally impossible and deleted three
  dead APIs that only the stale copies were keeping alive.
- **Diagnose against live data before proposing a mechanism.** The night-time export headroom was
  first attributed to EV V2G, and a `v2g_capable` profile flag was designed, implemented, and
  deployed on that theory. One `curl /sim` would have shown the EV already at
  `max_discharge_kw: 0.0` and `cap_max_export_kw: -0.0` — it could not have been the cause. The
  flag is defensible hardening on its own merits, but it fixed nothing, and the real defect
  survived a full implement/test/deploy cycle. **Confirm the suspected component is actually
  non-zero in production before building anything on the hypothesis.**

## Measuring the right column, and locks that quietly stop locking (043, 2026-08-29)

**Verify that a benchmark measures the quantity in dispute.** A MIP-gap sweep produced real,
repeatable numbers that were used to justify deleting a feature — but it reported *phase 2's*
objective, and when both phases of a two-phase solve time out, that number tracks wall-clock
work rather than plan quality. The question was "what does a looser gap cost in plan quality?",
and the answer lives in phase 1's `c_star`. Re-measured properly: +3.9% mean for an 86% cut in
phase-1 solve time. Before citing a benchmark as evidence, name the quantity the decision turns
on and confirm the harness reports *that* column.

**A loose MIP gap costs far less than the tolerance suggests.** The gap bounds the worst-case
distance to the true optimum; it is not a prediction of loss. Branch-and-bound typically reaches
a near-optimal incumbent early and then spends nearly all remaining time *proving* optimality, so
raising the tolerance buys out the proof rather than the answer. A 20% gap cost ~4% in practice.
Corollary: when a solve is time-limited rather than gap-limited, the incumbent is usually much
better than the status alone implies.

**File-size caps can silently delete features.** A working, tested feature was reverted in August
partly because `profile/schema.rs` had 10 lines of headroom and the field needed 11. Nothing was
wrong with the feature. When a cap starts driving design decisions, split the file — that is the
signal the cap exists to send. Confirmation it was not over-engineering: within hours a parallel
session added another profile field that would also have breached the cap.

**A stray detached-HEAD checkout will silently accept commits nothing points at.** Working in the
bare repo root (distinct from this project's normal `.claude/worktrees/*` checkouts) turned out
to be in detached HEAD on a stale `main` tip, unnoticed until a commit made there produced a
byte-identical duplicate of a fix another concurrent session had already merged to `main`
minutes earlier. `git status`'s "detached from `<sha>`" line and `gitStatus`'s "Current branch:
HEAD" are the tells — check for them before committing anything in an unfamiliar checkout, not
after. Recovering safely meant extracting the real work as a patch (`git diff HEAD -- <paths>`)
rather than trying to `reset`/`rebase` the stale tree onto the current tip: a plain
`git reset --mixed` onto a divergent tip surfaces every commit `main` gained in the meantime as a
phantom "modification" (including files the newer history had deleted), because the reset moves
the diff baseline without touching the working tree. `git apply --3way --index` of a clean patch
onto a fresh branch off the confirmed-current tip, then a full fmt/clippy/test pass before
committing, avoided silently reintroducing already-refactored-away code.

**A lease lock stored inside the WSL VM is not a lock.** `ci/locks/wsl_lock.sh` keeps its state at
`/tmp/openadr_wsl.lock`; WSL2 idle-shutdown wipes `/tmp`. A later `acquire` from another worktree
then sees *no* lock rather than an expired one and succeeds immediately — mutual exclusion stops
holding while both sessions report owning the lease (R-67). The general rule: lock state must
outlive the process it guards *and* the environment it lives in. Diagnostic: an unexpected
`FREE`/`NOT LOCKED`, or a detached build whose log freezes with no error and no `Finished` line,
should prompt `wsl bash -lc uptime` — "up 1 min" means the VM restarted and took the job with it.

## "Guarded by an equivalence test" is only as strong as the test's parameter coverage (R-70, 2026-09-03)

`SimState::peek_pv_kw` and `PvInverter::step_inner` were two hand-maintained
implementations of the same PV calculation, explicitly documented as "must stay in
lockstep" and guarded by `peek_pv_kw_matches_tick_output_for_same_now`. They had
nonetheless already drifted: `step_inner` clipped DC potential to `inverter_max_kw`,
the preview did not. With the production shape (14.4 kW panels, 12.5 kW inverter) the
preview over-reported PV export by up to 1.9 kW every clear-sky midday, feeding a
phantom surplus into `apply_surplus_ev_overlay`.

The guard test never caught it because **every fixture in the test file pinned
`inverter_max_kw == rated_kw`** — the single branch where the two implementations
actually differed was structurally invisible to the test meant to protect it. The test
wasn't weak on the happy path; it simply never varied the one parameter that
distinguished the two code paths.

Rules that follow:
- When two implementations must agree, **share the code** rather than testing the
  agreement. An equivalence test is a fallback, not a design.
- When a duplicate genuinely can't be avoided (here: the live tick mutates smoothing
  state, the preview must stay read-only), factor the shared arithmetic into a **pure**
  function both call, and let only the write-back differ. `PvSmoothingState::next_offset`
  (pure) + `update` (mutating wrapper) is the shape that worked.
- When a shared function can't take `self` because one caller holds the values as
  not-yet-written parameters, pass an explicit inputs struct (`PvPowerInputs`) instead
  of duplicating the logic around the field access.
- Where an equivalence test is the only option, deliberately vary the parameters that
  *distinguish* the implementations — not just the ones that exercise the common path.
  Ask: "which input would make these two diverge?" and pin a fixture on it.

## A closed enum's dispatch macro hides real behavioral surface area until you classify every method (Spec A, 2026-09-04)

Converting `AssetConfig` (a closed 5-variant enum dispatched through
`delegate_asset!`/`delegate_asset_state!` macros) to `Box<dyn Asset>` trait objects
required auditing all 18 of its methods one by one to decide which trait each
belonged on. That audit — not looking at the type name in isolation — is what
surfaced a real naming/design smell: `AssetConfig` wasn't just holding static
per-asset configuration, it was the thing doing all of an asset's live dispatch
(`step`, `forecast`, MILP context construction). The fix wasn't a rename; it was
splitting the 18 methods into 9 universal `Asset` trait methods plus three optional
capability traits (`MilpParticipant`, `RequestResolvable`, `Thermostat`) that only the
asset kinds actually supporting them implement. A dispatch macro over a closed enum is
convenient precisely because it hides this kind of surface-area question — every
variant gets every method whether or not it's a good fit, and nothing forces you to
ask "does this asset kind actually need this capability?" until something (a rename
question, a new variant, a trait-object migration) forces the full method list into
view.

Trait-object conversions from a closed enum surface several genuine Rust limitations
that are easy to design around but easy to miss up front — resolve them pragmatically,
not by reaching for an extra crate:
- **`Box<dyn Trait>` can't derive `Serialize`/`Deserialize`** (no variant tag without
  something like `typetag`). Before adding a workaround, check whether the field is
  actually round-tripped end-to-end — here, the code that reloaded it was *already*
  unconditionally discarding the deserialized value and rebuilding from current params,
  so `#[serde(skip, default)]` was not just a workaround, it made the field's real
  contract explicit for the first time.
- **`Clone` isn't object-safe** (`fn clone(&self) -> Self` can't be called through
  `dyn Trait`). Standard fix: a `clone_box(&self) -> Box<dyn Trait>` method with no
  default body, plus a manual `impl Clone for Box<dyn Trait>` that calls it.
- **A trait method that defaults to touching `Self` by value forces `Self: Sized`**,
  which makes that method uncallable through `dyn Trait` — so `as_any`/`as_any_mut`/
  `clone_box` (and anything else that would coerce `self` to `Self` or a concrete
  reference in a default body) must have *no* default body at all; every implementor
  writes its own one-liner instead. A borrowed-reference wrapper type that can't
  produce a real `'static` object for these methods (like this codebase's
  `AssetHandle<'a>`) can legitimately implement them as `unimplemented!()` if the real
  construction path never goes through it that way — but confirm that with a grep, not
  an assumption.
- **Recovering a concrete type from a trait object** (a handful of call sites needed
  the literal `PvInverter`/`BaseLoad`/etc., not just trait behavior) is a legitimate use
  for `Any`-based downcasting (`as_any().downcast_ref::<T>()`) — a narrow, explicit
  escape hatch, not a sign the trait-object conversion was the wrong call. Surface this
  choice to the user rather than deciding unilaterally if it wasn't anticipated in the
  original design.
- **A real inherent-vs-trait method name collision is worth confirming with an actual
  compile error**, not just reasoning about Rust's method-resolution rules from memory.
  Dot-syntax on a concrete type always picks the inherent method over a same-named trait
  method of different arity; only fully-qualified syntax (`Trait::method(&mut x, ...)`)
  reaches the trait impl. This stops mattering once callers only ever hold `&mut dyn
  Trait` (which exposes only the trait's own methods) — but verify that's actually true
  for every call site before assuming the ambiguity is moot.

## A "generic" dispatch mechanism can still carry unstated singleton assumptions (shiftable-load-as-asset, 2026-09-05)

Adding a second, structurally different instance of an existing capability
(shiftable loads joining Battery/EV/Heater as MILP-participating assets)
surfaced several places where code that *looked* generic — a `Vec`-shaped
pool field, a `for ctx in asset_contexts { ctx.some_trait_method(...) }` loop
— actually carried an unstated assumption the original three instances never
violated:
- A `debug_assert!` explicitly checked "at most one context per kind" — true
  for three singleton assets, silently wrong the moment a kind can have
  multiple simultaneous instances (a site can have several shiftable loads).
  The assert existed specifically to catch pool-slot collisions, so it was
  *doing its job* — it just needed a per-kind exemption, not deletion.
- A shared trait method's parameter list (`MilpParticipant::build_milp_context`)
  had survived three implementors without needing the instance's own id,
  because all three had compile-time-fixed ids. A fourth, dynamically-created
  instance broke that silently-relied-upon property.
- A hand-derived "this needs a decision" question (an objective term's
  tie-break, assumed to need a per-instance-vs-aggregate design choice)
  dissolved on closer reading — it was already per-instance, just called once
  over a whole `Vec` rather than once per trait-object. Not every apparent
  gap in a generic mechanism is real; re-read the actual code before deciding
  a design question needs solving, not just the comment describing it.
- The *test* harness's own "generic-looking" context-building helper was
  actually keyed off a different, narrower data source (`profile.assets`,
  static config) than production's real generic pass (`SimSnapshot.iter_assets()`,
  live state) — invisible until a test assertion on real scheduled behavior
  (not just "does it compile") caught the silent gap.

**How to apply:** before assuming a new instance of an existing kind can slot
into a "generic" mechanism unchanged, look specifically for (a) any
`debug_assert!`/invariant check near that mechanism, (b) whether every
current instance happens to share a property (fixed id, singleton-per-site)
the new one won't, and (c) whether test harnesses reach production code via
the same generic path production itself uses, or a narrower parallel one that
happens to produce the same result only by coincidence for today's cases.

## Two bespoke reimplementations converged on the same wrong answer because neither asked the asset itself (asset-max-power-primitive, 2026-09-05)

`capacity_forecast.rs`'s `pv_events` and `heater_events` each independently
computed "this asset's own physical extreme for the opposite commitment
direction" — PV's Import extreme and Heater's Export extreme — by hand,
outside the asset's own physics module. Both landed on the same class of
wrong answer: PV's Import extreme double-credited curtailment instead of
reporting zero, and Heater's Export extreme credited its current draw instead
of "turn off." Neither bug needed asset-specific insight to fix — `capability()`
already returned the correct `0.0` ceiling in both directions, for both asset
kinds, the whole time. The bespoke code simply never asked.

This is a concrete instance of the `generic-over-bespoke` rule, but with a
sharper edge than "write a shared helper": the fix here isn't a new helper at
all, just a trait *default method* (`max_effort_setpoint`) whose default body
is `capability(state).max_import_kw`/`max_export_kw`. Every existing type
needed zero code changes to be correct under it — the two bugs were never
about missing per-type physics, they were about two call sites re-deriving an
answer the asset already exposed through its existing interface.

**How to apply:** when a call site computes "this asset's extreme/limit/
ceiling" by reading raw fields or re-deriving a formula instead of calling an
existing capability method, treat that as a signal to check whether the
capability method already has the right answer before writing new
asset-specific logic — a second bespoke computation of the same fact is a
likely source of the two computations quietly diverging, even when both were
written by people who believed they were being appropriately kind-specific.

## A `windows(2)`-style trajectory's trailing point can silently drop the last real action (planstate-t1-resolver, 2026-09-06)

`Asset::simulate_forward`'s default body (`assets/asset_trait.rs`) steps
across `setpoints.windows(2)` pairs, then appends one final point via a
zero-duration re-evaluation of whatever state the loop left behind. That
final point was never meant to represent a new action — it exists so
`points.len() == setpoints.len()`, giving every setpoint a matching
timestamped point. But a caller that reads `points.last()` expecting "the
state after everything in this schedule happened" gets exactly the state
*before* the last setpoint's own action, silently, for any schedule length
(a 1-setpoint schedule especially — its only point is the untouched initial
state). This wasn't a defect in `simulate_forward` itself (it does exactly
what its own callers, `build_forecast_frames` included, actually needed —
"pair a slot's start with the setpoint driving it"); it only became a defect
once a new caller (`resolve_plan_state_at`, `planstate-t1-resolver`) needed a
different question answered ("what's the state after the plan finishes") from
the same primitive. Found by a fresh reviewer, not by the four test suites —
the change's own R-69 tripwire test happened to still assert something true
(`0.0 != 0.45`) for a completely wrong reason, so it passed without ever
exercising the intended computation.

**How to apply:** before reusing a `windows(2)`-shaped trajectory/stepping
utility for a *new* question the original callers never asked, check what
its trailing element actually represents — "one point per input" and "the
state after every input has taken effect" are different guarantees, and a
utility built for the first can silently fail the second. When adding a test
that compares two computed values for inequality (`assert!(a != b)` or
`.abs() > threshold`) as a placeholder for "this exercises a known gap," also
verify *why* they're unequal — two values that differ for a reason unrelated
to what the test claims to check will still pass, and can mask the real
defect indefinitely (worked example: this session's R-69 test kept passing
whether the intended computation ran or not, since "0.0" and "the untouched
initial state" are unequal from *any* nonzero target for unrelated reasons).

## Two producers that quietly disagree on sign convention: sum true signed values, don't perpetuate an ad hoc floor (unified-capacity-envelope-engine, 2026-09-06)

Unifying `capacity_forecast.rs`'s sustained-commitment curve onto Spec C's
`Asset::max_effort_setpoint` surfaced a mismatch: the trait method returns
signed power (positive = import, negative = export, this codebase's
dominant convention everywhere else), but the curve's own merge/clamp
pipeline (`CapacityCurveStep`, inherited unchanged from the original
hand-written module) expected an unsigned achievable-power *magnitude*. The
first fix was a per-call-site `.abs()` — three independent places each
deciding ad hoc how to reconcile the two conventions, which had already
caused one real bug (a negative running total silently zeroed by a
`[0, cap_kw]` clamp) before anyone asked whether that architecture was
right.

Asked to assess it critically, the better fix turned out to be: make the
internal type genuinely signed (matching the dominant convention), and
convert to the external unsigned convention only at the one place that's a
real external boundary (here, the OpenADR report builder — confirmed the
other apparent consumer, a UI chart, needed no conversion at all by reading
its formatters directly rather than assuming). Once every contributor
reported its own true signed value instead of a locally-massaged magnitude,
a second effect fell out for free: an old floor at exactly `0.0` (a
magnitude can't go negative, by definition) turned out to be discarding real
information — a sustained-Export commitment whose net signed total goes
positive (a non-interruptible load's forced draw exceeding what's
exportable) is a genuine "still net-importing despite the commitment"
answer, not "zero export capacity." The floor was an artifact of the
representation, not a physical constraint, and only became visible once the
representation stopped hiding it.

**How to apply:** when two producers/consumers of "the same value" disagree
on sign or unit convention, look for whether the mismatch is being
reconciled ad hoc at every call site (a smell even if each site is
individually correct today) versus at one disciplined boundary. Prefer
pushing the boundary to wherever the *external* consumer's needs actually
originate (a wire format, a UI's own rendering choice — verified by reading
its code, not assumed) rather than wherever the mismatch happens to have
first been noticed. And when fixing a convention mismatch changes a clamp or
floor's meaning, ask what physical case that boundary was actually
protecting against — it may have been silently discarding a real answer
rather than preventing an invalid one.

## A live E2E test asserting on an exact floating-point state boundary is a race, not a flaky test (unified-capacity-envelope-engine, 2026-09-06)

A BDD scenario reset a battery's SoC to `1.0` via one HTTP call, then read a
derived forecast via a second, separate HTTP call, expecting the forecast to
reflect "battery is full." `Battery::capability_inner`'s ceiling check is an
exact `soc >= 1.0` comparison, and the live dispatcher keeps ticking
continuously (real cost-optimized dispatch can legitimately discharge the
battery every tick) — confirmed via debug output that a single tick's drift
(`soc: 0.9999607830680841`, a change of `0.00004`) was enough to flip the
reported capability from `0.0` back to the full rated charge rate. Two
sequential HTTP calls against a live, continuously-mutating system have no
guaranteed atomicity between them; asserting on an exact boundary that a
single tick can cross is a race whether or not it happens to pass on a given
run, not an occasionally-flaky-but-basically-sound test.

**How to apply:** before writing an E2E assertion that depends on a system
being in an *exact* boundary state (a value at precisely its ceiling/floor,
a counter at precisely zero) captured via multiple sequential calls against
a live, ticking system, ask whether the invariant can instead be expressed
as a relationship that holds regardless of the exact live value — e.g.,
"this aggregate never exceeds the sum of what every contributor's own
current state independently reports," read close together, rather than "this
specific contributor is at exactly its extreme." The latter is inherently a
race against whatever process keeps the system live; the former is robust to
it by construction.

## An E2E bound built from a hardcoded asset-name list silently misses dynamically-named assets (unified-capacity-envelope-engine, 2026-09-06)

The same two BDD scenarios above computed their bound by summing
`/capability/{battery,ev,heater,base_load}` — a fixed list matching this
codebase's boot-fixed asset roster. A full-suite run failed by a
reproducible, non-random amount (the same gap on repeated runs, ruling out
timing noise): a `ShiftableLoadAsset` (`shiftable-load-as-asset`, Spec B's
one *dynamic*-roster asset kind, added/removed at runtime with an
id like `wm-2`, not a fixed name) left over from a preceding `@isolated`
scenario in the same VEN instance was a real asset with real import
capability that the hardcoded list — and the fixed-name-only
`/capability/{name}` endpoint it queries — has no way to see at all.

**How to apply:** an E2E bound meant to cover "every asset the site has"
must be derived from a source that actually enumerates every asset present
(here, `/sim`'s full asset map, which lists dynamic instances alongside
fixed ones) rather than a list of names hardcoded from the *fixed* roster —
even a list that's accurate for every fixed-roster kind can silently
undercount once any asset kind is added that admits a dynamic, unbounded
number of runtime instances. This is the same category of assumption
Spec B's own `KEY_LEARNINGS.md` entry ("a 'generic' dispatch mechanism can
still carry unstated singleton assumptions") already warned about in
production code — this is the same trap surfacing in test code instead.

## Unifying N call sites is only complete when you've found all N, not just the ones named in the plan (site-headroom follow-up, 2026-09-07)

`unified-capacity-envelope-engine`'s own module doc claimed its rewrite covered
both UI consumers of the site-headroom/capacity concept ("Diagnostics Capacity
Forecast, Controller/History Site Headroom"). It only covered the *forecast*
half of Site Headroom (`compute_site_headroom_forecast`); the chart's other
half — `GET /flexibility/history`, produced every tick by a third, separate
function (then named `compute_envelope`, in `envelope.rs`) — was never touched,
left on the pre-unification relative-delta-from-current-dispatch model the rest
of the engine had just replaced with absolute achievable-power quantities.
`SiteHeadroomChart.tsx`'s band renders both series with the same absolute-value
math, so the untouched half rendered as if it were absolute — a visually
"upside-down"/grid-power-hugging band a user caught by eye, not by any test
(all four suites were green; each individual function was internally correct,
only their combination on one chart was wrong — the same shape of gap as this
same spec's two composition bugs found by review, described above).

**Root cause behind the miss:** the leftover function shared the word
"envelope" with genuine OpenADR-spec/reporting-boundary concepts (Dynamic
Operating Envelope, `*_RESERVATION_CAPACITY` payloads) that legitimately keep
different (relative/reservation-request) semantics — a name that didn't read
as "the same Site Headroom concept, one more source" the way `compute_envelope`
should have. Renamed to `compute_site_headroom` (matching the UI's own label
and its sibling `compute_site_headroom_forecast`) as part of the fix; the
underlying reserved-word rule is recorded in `docs/reference/GLOSSARY.md`
("envelope" naming rule).

**How to apply:** when a "unify X" change's own scope doc lists the specific
call sites it covers, treat that list as a claim to verify, not a given —
grep for every producer/consumer of the *concept*, not just the files the plan
named, especially when a sibling function serving the same UI element has a
different name. A consistent naming family (all siblings of one concept using
the same root word) makes the next reader's grep actually find every instance;
a stray synonym is exactly the kind of thing that lets a real gap hide in
plain sight through a full green test suite.

## A phased plan's own Problem statement is a hypothesis, not ground truth — every phase needs its own re-read (asset-competence-assurance, 2026-09-10/11)

A five-phase master plan (PV, base load, battery, heater, EV) audited this codebase for one
recurring shape: a module other than an asset's own reimplementing that asset's forecast/state
interpretation independently, risking silent divergence (the pattern R-69, battery's
asymmetric-vs-symmetric efficiency split, already exemplified). Each phase's Problem statement
was written once, during the Phase 0 audit, then treated as a starting hypothesis to re-verify
at implementation time — not skipped as already-settled. It found a real, load-bearing
correction in every single phase that did this:

- Phase 1 (PV): the design pass's own "section 5a has no remaining blocker" claim was wrong —
  `asset_max_power_series` (5a's own primitive) called `Asset::simulate_forward` directly, so
  5a needed the same new override 5b did, not a separate, smaller fix.
- Phase 2 (base load): the named violation `tasks/sim_tick/context.rs::base_load_heuristic_kw_now`
  turned out to already be the correct mechanism (flows into the live tick via the asset's own
  precedence) — not a violation at all; the real gap was narrower (just `build_milp_inputs`'s
  direct HashMap read and the asset's own flat `forecast()`).
- Phase 4 (heater): found three live call sites duplicating the temp↔energy conversion, not the
  two named in the Problem statement — a third, documented "Mirrors X()" reimplementation
  existed specifically to satisfy an unrelated architecture rule (`controller::milp_planner`
  must not import `assets::`).
- Phase 5 (EV): "`Asset::step()`... no departure-awareness at all" was accurate as a statement
  about the code, but not about the actual live-dispatch risk — a separate mechanism
  (`resolve_overlay_enabled`) already cleared an expired session before the live tick path ever
  saw it, so `step()` itself needed no change; only `simulate_forward` (the forecast/trajectory
  path) had the real gap.

None of these corrections were large, and none required abandoning a phase's scope — each
phase still landed fully, on schedule, in one session. But every one of them would have produced
a worse implementation (over-scoped, under-scoped, or subtly wrong) if the plan's own wording
had been trusted without a fresh read of the actual code.

**How to apply:** when picking up a phase/task from a plan written earlier (by you or someone
else), re-derive the claim from the code before writing the fix, even when the plan sounds
confident and specific. Budget time for this "confirm, don't assume" pass as part of the work,
not as a nice-to-have — in this master plan it was cheap (minutes of reading) and caught real
scope errors every time it was actually done. A plan is a snapshot of understanding at write
time; code moves, and even code that hasn't moved is sometimes misread on a first pass under
time pressure during the original audit.

## A "these are the same domain, evaluated at different points" doc comment is a claim to verify, not a design guarantee (`site-capacity-seam-unification`, 2026-09-11)

`unified-capacity-envelope-engine`'s own module doc stated, confidently and specifically, that
`compute_site_headroom`, `compute_site_headroom_forecast`, and `compute_site_capacity_curve` were
three fixed-axis slices of one `(t1, t2, direction, tier)` domain. They were not — they were three
independently-written implementations that mostly agreed, only caught because a user asked a
simple visual question ("do these two things touch at `t = now`?") rather than because any test
failed. All four suites had been green the whole time; each function was individually correct,
the composition wasn't. This is the same failure shape `asset-max-power-primitive` (Spec C) and
Spec E's own PV-Import/Heater-Export bugs already demonstrated at the per-asset layer — it just
took this long to show up one layer higher, at site-level aggregation, because nobody had asked
the seam-equality question directly until a user's eye caught it.

Re-analysis before continuing (prompted by "the code changed, re-analyze first") found the
picture had shifted further than expected in a good direction: a separate, same-day master plan
(`asset-competence-assurance`) had already closed two of the three suspected divergences (PV,
EV departure) as a side effect of unrelated per-asset work. Assuming the original investigation's
findings were still current — rather than re-reading the actual code first — would have meant
redoing already-correct work, or worse, reintroducing a special-case the other master plan had
just removed for good reason.

**How to apply:** when a module doc (or any comment) asserts "these N things are really the same
computation, just evaluated differently," treat that as a testable claim — write the test that
directly asserts the values agree at the point where they should coincide, not just tests of each
piece in isolation. If the codebase is under active parallel development, re-verify that claim
against current code before trusting a summary from earlier in the same session, even your own.

## A floor clamp can hide a sign bug from every single-asset test (PV import leak, 2026-09-11)

PV's `simulate_forward` ignored the setpoint it was handed and always returned its generation, so
the Import capacity curve, and with it the live Site Headroom `down_kw` recorded as history, got
PV generation *subtracted* ("PV can't be curtailed") on every sunny tick. The PV-only unit tests
and the matching BDD scenario all stayed green: `merge_events` floors Import at `0.0`, so PV's
`-5 kW` next to nothing else clamped to exactly the `0.0` the tests expected, and the BDD
scenario only bounded the value from above ("never inflates"), the direction the *previous* bug
had lived in. The leak only showed up in live data, as `down_kw − up_kw` being exactly the
battery's `±5 kW` span across all 3600 history samples, meaning every other asset was entering
both directions identically.

**How to apply:** when an aggregation clamps (floor/ceiling), a test with one contributor can't
see that contributor's sign errors, so test it next to a contributor that keeps the total off
the clamp (e.g. battery + PV). Assert equality, or bound from both sides, rather than a
one-sided bound shaped after the last bug. And an asset method that ignores one of its inputs
("setpoint unused") is a contract gap for every generic caller that relies on that input.

## A per-tick lag inside `step()` becomes a per-window lag in every projection (EV response delay, 2026-09-11)

`EvCharger::step_inner` delays each command by one step, which is right for the 1 s live tick.
`simulate_forward` walks the same `step()` over 60 s to 15 min windows, so the same code delayed
every EV command by a whole projection window, and nothing flagged it: each window's energy was
still plausible, just shifted. The duplicated-timestamp t2=0 schedule even hid it at "now".

**How to apply:** when a projection reuses a live per-tick `step()` with a coarser `dt`, check any
state carried *between* steps (lags, hysteresis, integrators) for tick-count semantics. Either
express it in seconds or neutralize it in the projection (here: stage the window's command first).

## Judge a fleet scenario from measured meter data, never from plan warnings or fleet sums (fleet run, 2026-09-12)

The first pass over the 2026-08-31/09-08 fleet campaign got three of ten scenario verdicts wrong,
all from the same two shortcuts. `CAPACITY_VIOLATION` is a *planner-predicted* plan warning: S-3's
2 warnings had 0 measured over-limit minutes, and S-7 flagged VENs importing 0 kW. And a fleet
"peak" of 4.3 kW over a 1.5 kW cap read as a fleet-wide failure when it was one VEN out of 20, whose
cause turned out to be a thermostat latch (GB-44) that was invisible in every KPI and warning. The
per-minute data showed things the aggregates couldn't: the scenario price never became the applied
tariff in S-1/S-2 (GB-45), and S-9's caps never came within 2.5 kW of binding, so its "0
violations" proved nothing.

**How to apply:** for each VEN, compare `grid_samples` import/export against the limit the VEN
*itself* recorded as in force, and check that the scenario's signal actually reached that column
(recorded tariff = scenario price). Before calling a pass, check the limit bound at all. Before
calling a fail, check it against what that VEN could physically achieve (base load with no
storage can't reach a 0-kW alert). Only then aggregate.

## Classify fleet VENs from their parsed asset list, never from a text grep of the profile (fleet run, 2026-09-12)

`grep -l heater VEN/profiles/*.yaml` returned 18 "heater VENs" when the fleet has 10. It also
matched the word in profile comments ("PV + Battery, no EV/heater"). The eight false positives
were exactly the 0%-`TIME_LIMIT` VENs, so a well-established 63%-vs-3% split (GB-40) got reported as
"doesn't reproduce, 0-98%". A related trap: `plan-diagnostics.jsonl` writes one row per minute
re-reporting the current plan, so counting its rows counts minutes, not solves.

**How to apply:** load the profile YAML and select on `assets[].type`. Count solves from
`plan_history` (one row per persisted plan). When a result contradicts a previously solid finding,
first re-check how the groups were formed and what is being counted.

## Killing the process behind `docker compose run` does not stop the run container (E2E, 2026-09-12)

The laptop ran out of memory and the harness killed the local `run_all_tests.sh` whose SSH
session was driving `docker compose ... run test-runner` on Node2. The behave run kept going
inside its container, detached from any log. Relaunching the suite then put a second runner on
the same compose project. The first one's resilience scenarios stopped `test-vtn` under the
second, which reported 43 failures that were entirely self-inflicted (`Failed to resolve
'test-vtn'`). The killed script's EXIT trap had also released the Node2 lock while the orphan
was still running.

**How to apply:** after any interrupted remote test run, list `docker ps -a | grep
openadr-test` and `docker rm -f` leftover `*-run-*` containers before relaunching. Run long
remote suites detached *on the host* (`nohup bash script &`, log file on the host) so a laptop
hiccup can't orphan them. A result that fails whole families at once (health, integration,
isolation, resilience) points to the environment; read one error before debugging code.

## Worktrees must not share a cargo target dir (2026-09-12)

To save a full rebuild, a second worktree's `cargo test` was pointed at the first worktree's
`CARGO_TARGET_DIR`. Cargo reported the test binary fresh and ran the *other* worktree's
binary. The new tests of the second branch never ran, and a supposed red run "passed". Detected
only because a modified existing test also passed, which it couldn't have.

**How to apply:** each worktree builds in its own `target/`, even though that costs a full
dependency build. When a red run comes back green, check that the new test names appear in the
output before believing it.

## Enforce a signal from its time-resolved schedule, not from a collapsed "current" value (GB-47, 2026-09-15)

`OadrCapacityState.import_limit_kw` looks like "the import limit now", but
`parse_capacity_state` folds every interval of every event the VTN returns for
`?active=true` into the strictest value — and `active=true` keeps events that have not
started yet. Wiring that scalar into the arbiter's real-time limit pass would have curtailed
households ahead of a limit announced for later. The planner already uses it for every slot
(GB-48). The priority-resolved per-interval schedule (`planned_capacity_limits`) was right there.

**How to apply:** before acting on a state value in real time, read how it is built: a
summary that collapses a schedule is fine for display, never for enforcement at `now`.

## `pkill -f <pattern>` over SSH kills the SSH command that contains the pattern (2026-09-15)

`ssh Node2 "pkill -f unit_node2.sh; nohup bash ~/unit_node2.sh …"` killed its own remote shell
— the pattern matches that shell's command line — so the relaunch never ran (twice).

**How to apply:** stop remote runs by container (`docker rm -f <run container>`) or by PID from
`pgrep`, and launch in a separate `ssh` call.

## A projection that assumes it starts "now" breaks the first time a caller starts it later (movable-capacity-curve-start, 2026-09-15)

PV's projections measured `elapsed_s` (which decides "live measurement or forecast" and how far
the manual-inject offset has decayed) from the first point of whatever schedule they were handed.
That was only correct while every schedule started at now. The first caller to start one at a
future plan slot silently got today's live meter reading for that slot. Nothing failed; the value
was just plausible. It only surfaced because the test written first asserted that two slices of
the same domain (band at slot k, curve starting at slot k) agree exactly. The same test caught a
second hidden assumption: `ShiftableLoadAsset` had a special branch for zero-length windows that
returned 0 kW, diverging from what its own longer schedules report at the same instant.

**How to apply:** when a function takes a time series or schedule, check what it uses as its
time origin, and whether that origin is a fact about the world (when the inputs were captured) or
about the call (where the schedule happens to begin). Store the former on the owner, not in the
caller's arguments. And a degenerate-input branch (empty window, zero length) must return the
limit of the general case, not a separately invented value. Assert that directly.

## `run_all_tests.sh` started on the docker host itself: never set `DOCKER_HOST` (2026-09-15)

The script's host variable is named `DOCKER_HOST`, which is also the Docker CLI's own variable.
Started on Node2 itself, `DOCKER_HOST=` (empty) is treated as unset, so the script falls back to
Node1 and tries to take Node1's lock over SSH. `DOCKER_HOST=localhost` is exported to every
`docker` call, which then dials `tcp://localhost:2375` and fails. **How to apply:** on the host
itself, run `env -u DOCKER_HOST OPENADR_LAB_HOST=localhost setsid nohup bash run_all_tests.sh … &`.
The script then sees a local host and runs docker directly, without its own lock, so hold the
host's lock yourself for the whole run.

## Before calling a spec case "ambiguous", read the spec's examples (GB-48, 2026-09-15)

GB-33 made the capacity-schedule parser skip multi-interval events without per-interval
periods, with a comment calling them "spec-ambiguous — nothing here needs to guess". The
OpenADR 3.1 User Guide defines them (§7.3: contiguous from the event-level start, each lasting
the event-level duration) and its own Dynamic Operating Envelope example (8.10.1-1) uses exactly
that shape, so a spec-form DOE parsed to an empty schedule. The same rule was meanwhile written
four other ways in six other parsers.

**How to apply:** when code declines to handle an input shape as "ambiguous", check the spec
text *and* its worked examples first; the examples are also the best test fixtures. And one
concept, one function — a spec rule implemented once can't disagree with itself.

## A recharts `position: "top"` label is drawn outside the chart and clipped away (2026-09-16)

The Site Headroom commitment-start marker looked to the user like a "nearly invisible blue
gadget" at the chart's upper edge. Measured on the live page with Playwright: the label's box sat
at y≈825 while the chart's own SVG started at y≈834, so the text was outside the surface and only
a sliver of its colour showed. `position: "insideTop"` puts it in the plot. The same bug had been
sitting in the shared NOW line unnoticed since it was written — a marker line is obvious enough
without its label that nobody missed the text.

**How to apply:** a chart label anchored to the edge of the plot area (`top`, `left`, `right`) is
outside the drawable surface unless the chart reserves margin for it; prefer the `inside*`
positions. Verify chart rendering by measuring boxes in a real browser, not by reading the JSX:
this class of bug is invisible in unit tests that mock the chart library away. And where two
markers can coincide in time (a commitment starting in the first plan slot sits on top of NOW),
stack the labels in rows instead of letting them overprint.

## A double-click interaction on a chart selects the text under the cursor (2026-09-16)

The same "blue square" report had a second cause behind the clipped label: double-click is also
the browser's select-word gesture, so it highlighted the very marker label the click had just
placed — a solid blue box exactly where the user was clicking. **How to apply:** any element
whose UX defines a double-click (or drag) needs `user-select: none`, or the browser's own
selection competes with the interaction. Apply it where the handler is registered, not globally.

## A deployed UI change can be invisible: index.html was cacheable (2026-09-16)

"NOW still visible — is it deployed?" It was: the host's checkout, the container and the served
bundle all had the change, and the bundle contained no "NOW" at all. The browser was still running
the previous build, because nginx served `index.html` with no `Cache-Control`, leaving it to
heuristic caching — and index.html is what names the fingerprinted `/assets/*.js` bundle. **How to
apply:** for any SPA served from nginx, cache fingerprinted assets hard
(`max-age=31536000, immutable`) and mark `index.html` `no-cache`. When a user reports a deployed
change as missing, check what the server sends (`curl -sI`, grep the served bundle) before
suspecting the code — and check the cache headers, not just the file contents.

## An instant is a zero-length span — defining it that way deletes the special case (2026-09-16)

Consolidating the VEN's 16 copies of "does this window cover t" (R-83) surfaced why the copies
had diverged rather than simply multiplied. Two genuinely different questions were being asked of
the same `[start, end)` data: "which window is in force *right now*" (`start <= t && t < end`) and
"which windows touch *this planner slot*" (`start < slot_end && slot_t < end`). Because they look
different, each grew its own call sites — and `tightest_capacity_limit` eventually had to carry an
explicit `if from == to` branch to serve both. Defining a zero-length span to *be* an instant
collapses them: `overlaps(t, t) == covers(t)` by construction, the branch disappears, and a caller
can no longer pick the wrong form.

**How to apply:** when two predicates over the same data differ only in whether an endpoint is
open, look for the degenerate case that unifies them before writing the second one. The general
form here — a trait with the accessors as the only required methods and the rules as provided
methods — is worth preferring over a free function taking `(start, end, t)`: the type declares its
span once and the rules arrive with it, so a *new* window kind cannot answer the question in a new
way. That is the structural difference between fixing the copies that exist and preventing the
next one.

## A/B test runs that share a docker-compose project silently destroy each other (2026-09-17)

Chasing a single failing E2E scenario (BL-37, see the 2026-09-17 journal entry), three
consecutive "results" were artifacts: each `docker compose -f tests/docker-compose.test.yml run
--build --rm test-runner <feature>` starts with a `down -v`, and every run uses the same compose
project name, so launching a second run while the first is still going tears the first one's
stack down underneath it. The first run then fails for reasons that have nothing to do with the
code under test. It was easy to miss because `run <feature>` looks like it runs only that
feature: `tests/entrypoint.sh` still executes the whole `@isolated` pass afterwards, so a
"single feature" invocation occupies the host for ~15 minutes, far longer than it appears to.

**How to apply:** before launching any test run on Node1/Node2, check `docker ps --filter
name=openadr-test` — orphaned `*-test-runner-run-*` containers mean a previous run is still
live. Sequence comparison runs in a single shell loop (`for ref in A B A B; do ... done`) rather
than launching them separately, so overlap is structurally impossible. To time-box one feature,
bypass the entrypoint with `--entrypoint python test-runner -m behave <feature>`: that skips
both the 8-minute load-settle gate and the isolated pass, turning a 15-minute run into ~2
minutes. And when a scenario is suspected of flakiness, the comparison must include the
*baseline* branch under the same load — a failure that reproduces on `main` is not a regression,
and without that arm it is easy to convict the change under test.

## A client authorized *after* it first authenticates can stay blind for the token's whole TTL (2026-09-18)

The VTN filters every collection by the caller's roles. A VEN whose cached token carries no VEN
role therefore gets `[]` for programs and events — with HTTP 200. Nothing in the VEN reads as
broken: the poll tasks log `poll success count=0`, `/health` shows `vtn_connection: ok`, and the
token is valid for 30 days, so the condition never self-heals. Four E2E scenarios failed this way
and every symptom pointed at the wrong layer (the program, the enrollment, the poll cadence);
what settled it in one step was minting a *fresh* token for the same client and comparing:
3 programs vs. the container's 0.

Two lessons. First, when provisioning a client in several steps, add the credentials **last** —
the moment a client_id authenticates it may be used, and any window where it authenticates but
carries no authorization is a window a retrying client will find (`tests/provision_ven.py`).
Second, "the call succeeded and returned nothing" and "I am not allowed to see anything" are
indistinguishable to a poller; a component that can be authorized-to-nothing needs to check what
its token actually grants and surface that, or it will report itself healthy while seeing
nothing (filed as GB-49).

## Playwright's "visible" can never match a zero-width SVG line (2026-09-18)

`wait_for_selector` waits for the *visible* state by default, which requires a non-empty bounding
box. A vertical `<line>` has zero width, so a recharts `<ReferenceLine>` with no label resolves
as hidden forever — the call log says `15 × locator resolved to hidden`, not "not found", which
is the tell. The NOW-marker scenario had been passing only because the label that was later
dropped (deliberately — markers are text-free now) gave the `<g>` a box. Assert what identifies
such a marker instead: attached, the right stroke colour, `x1 == x2`, and a real height across
the plot. That is a stronger assertion than the one it replaces, which only needed the element
to exist.

## Deleting while paging skips rows: re-read page 0 instead of advancing `skip` (2026-09-18)

A cleanup loop that deletes the 50 rows of page 0 and then asks for `skip=50` steps straight over
the rows that shifted down into offsets 0..49: with 54 programs it deleted 50 and left 4, and the
log's "deleted 50" looked like a complete sweep. Paging is only stable while the collection is
not being mutated; a delete-everything loop should re-read the first page until it comes back
empty, and count only the deletes the server actually accepted so the printed total is the truth.

## Two of your own patches can prop up the same upstream default; a rebase removes both (2026-09-18)

`internal-oauth` gates `POST /auth/token` and the whole `/users` tree in openleadr-vtn, and it is
not in upstream's `default` features. It worked in the lab for two independent reasons at once:
our fork carried the feature in `default`, *and* our fork's Dockerfile replaced upstream's, which
passes the flag explicitly. Either alone was sufficient, so neither looked load-bearing. Rebasing
onto upstream removes the first and keeps the second — our Dockerfile wins — and the VTN builds
clean, starts clean, and 404s every token request. The lesson is not "check feature flags": it is
that a redundantly-satisfied invariant reads as robust right up to the moment a merge takes the
redundancy away. When auditing a fork before a rebase, ask of each patch *what it is currently
compensating for upstream*, not just what it adds.

## Count what is in a database before agreeing to wipe it (2026-09-18)

The 3.1 migration plan said "wipe the database and re-seed — no meaningful row-level mapping from
the old schema", which was true of every OpenADR table and false of the database. `vtn-db-1` is
1.4 GB, and 1,337,302 of its rows are in `lab_recorder`, a schema this project owns, that no
OpenADR migration touches, and that holds months of unrepeatable telemetry. A migration plan
scopes its destruction by *what the migration actually changes*, not by the convenience of
dropping a volume; here that meant dropping the `public` schema and leaving the neighbour alone.
Also: a backup is not a backup until it has been restored. The dumps were verified by restoring
into a throwaway database and matching row counts, which is also what caught that `pg_restore -t`
silently skips `CREATE SCHEMA`.

## A protocol alias can resolve to a different actor's permission (2026-09-18)

OpenADR 3.1 splits three scopes by actor — `write_vens_bl` / `write_vens_ven`, and the same for
reports and subscriptions — and accepts the bare `write_vens` as an alias. The alias resolves to
the **VEN** variant. The two are not more-and-less privileged versions of one permission; they
select different code paths: the `_bl` variant takes `clientID` from the request body, the `_ven`
variant overwrites it with the caller's own token subject. A business client granted the alias
therefore creates VEN objects owned by itself and collides on the unique index at the second one
— a failure that surfaces as a duplicate-key error three layers away from the misspelled scope.
Never configure an aliased permission name when the vocabulary distinguishes actors; write the
one you mean.

## A reset script's blast radius should be scoped to what it is resetting (2026-09-19)

`scripts/db_reset.sh` existed to give the VTN a clean schema, and did that by dropping `public`
— correct — and `lab_recorder` alongside it, which is the BFF recorder's history: over a million
`reports_received` rows accumulated across months of fleet runs, regenerated by nothing. It was
reachable from `fleet.sh` and `setup_all.sh --fresh`, whose help text reads "reset the VTN
database" and says nothing about measurement history. Both schemas live in one database, so
"reset the database" quietly meant both, and the two have entirely different recoverability.
The tell was in the script's own comment — `lab_recorder` was described as "re-created on BFF
restart", which is true of the *schema* and false of the *data*. Scope a destructive default to
the thing being reset, make the wider blast radius an explicit flag, and print what is about to
be lost; an operation that cannot be undone should not be reachable by a flag named `--fresh`.

## In OpenADR 3.1, targeting a program does not target its events (2026-09-19)

3.0 gated event visibility through program enrollment: the `ven_program` table meant a VEN saw an
event only if it was enrolled in the event's program, so an event with no targets of its own was
still private — it inherited the program's audience. 3.1 drops that table and filters **every
object by its own targets, with no program join**. An untargeted event is therefore *public*: any
VEN can read it, including one the parent program does not name. The lab found this because BDD
scenarios asserting "targeted to VEN-1 only" started failing with "unexpectedly found on VEN-2",
and they were correct — the objects really had become visible fleet-wide. Anything that should be
private must now say so on itself. The related trap is that a VEN with an empty `targets` list
matches nothing but untargeted objects, however precisely a program names its clientID: the
clientID only resolves *which* VEN object the caller is, and visibility is the intersection of the
object's targets with the union of that VEN's targets and its resources' (spec 3.1.1
Definition.md, "VEN created object privacy", quoted in upstream's `get_ven_targets`).

## A credential name in Gherkin is a call site your code sweep will miss (2026-09-19)

Migrating the test suite to a new VTN credential looked done after the step definitions, helpers
and shell scripts were updated — a grep across `.py` and `.sh` came back clean. The suite then
failed 34 scenarios with 401s, because the credential is *parameter text in the feature files*:
`Given I have a VTN token as "any-business"` appeared 49 times across 33 `.feature` files, and
the step simply passes what the scenario says. Declarative test text is executable configuration:
when renaming anything a step takes as a parameter — a credential, a hostname, a payload type —
the `.feature` files are call sites too.

## A wrong writer and a wrong reader cancel out, and hide each other (2026-09-20)

This lab expressed its persistent tariffs as `event.intervalPeriod.duration = "P9999Y"`. OpenADR
3.1 defines that field as the default duration of *one interval* (User Guide 572); the control
that repeats an interval sequence is `event.duration` (647). So the seeder was writing the wrong
field — and it worked, because `rate_schedule` was reading the same wrong field to decide when to
loop.

Neither half is visible on its own. The tariffs repeated, the UI looked right, the tests passed.
Fixing only the reader would have stopped the import, export and GHG tariffs repeating across the
live fleet; fixing only the writer would have done the same. They had to move in one commit.

The general shape: when a producer and a consumer in the same codebase share a misreading of a
spec, the system is self-consistent and the bug is invisible to every test that exercises both.
Only reading the spec catches it — and then the fix is necessarily atomic across both sides.

## A field that is mandatory on the wire is not mandatory in your own cache (2026-09-20)

`interval.id` is required by the 3.1 schema, so making the VEN's DTO field mandatory looked like
straightforward conformance. It broke the first restart after deploy:

    failed to load persisted state: missing field `id` at line 34 column 9

The same struct reads the VEN's own persisted state, written before the field existed. A rule
about *what a peer may send* had been applied to something we wrote ourselves, and the VEN
silently restarted from an empty cache.

Before making any serde field mandatory, ask what else deserializes that type. If the answer
includes your own persistence, the constraint is also a constraint on every state file already on
disk. Conformance belongs in the wire types, which are used only for wire traffic.

## A warning that fires every time is a design error, not an alert (2026-09-20)

The VEN was changed to omit a `USAGE` payload rather than state energy it could not derive, with a
warning when it did. On the first deploy that warning fired 24 times in a few minutes: the
timer-driven report path holds a single point-in-time sample per asset, so the "span of the
samples" it derived its window from never existed, and the VEN had quietly stopped reporting usage
altogether.

The fail-visible branch was right; what it revealed was that the window for a *periodic* report is
its cadence, not anything measurable from the samples. An always-firing warning is not a warning —
it is the code telling you the normal path is wrong.

## Docker Compose v5 `run --build` drops transitive dependencies (2026-09-20)

`docker compose run --build --rm <svc>` on Compose v5.3.1 aborts with

    <svc> is missing dependency <dep>

for a dependency that is defined, healthy, and starts fine under `up -d`. Splitting the command —
`docker compose build <svc>` then `docker compose run --rm <svc>` — resolves it.

Worth recognising quickly because the message names a real service and reads like a compose-file
error, so the instinct is to go looking for the missing definition. It cost two full suite runs
before the pattern (it only happens with `--build`, and only on a cold stack) was visible.

## A stale stub can satisfy a dependency and fail forty minutes later (2026-09-22)

The VEN's Dockerfile compiles an empty stub of its path-dependency crate in the layer that
caches the slow HiGHS C++ build, then deletes the stub's artefacts so the real source compiles
in the cheap layer below. The deletion used a glob:

    rm -rf target/release/deps/lab_core*

which misses `liblab_core-<hash>.rlib` — the name cargo actually gives a *library*'s rlib. The
`lib` prefix applies to libraries and not to binaries, so the same pattern that worked for the
app's own stub silently failed for the crate's.

The stale stub then satisfied the dependency. Cargo saw a fresh-enough artefact, did not rebuild,
and the build failed on `could not find time_window in lab_core` — **after** every expensive
step had completed.

`cargo clean --release -p <package>` asks cargo which artefacts belong to a package instead of
guessing their filenames, and cannot miss one. The general form: when you delete build output by
pattern, you are re-implementing the build system's own bookkeeping, and only its copy is right.

## A moved test that does not compile is a test that does not run (2026-09-22)

Extracting three modules into a shared crate moved 66 tests with them. The VEN's suite went from
1443 to 1377 and stayed green, which looked like a clean extraction. It was not: the moved tests
did not compile in their new home — their fixture helper was still `#[cfg(test)]` in the crate
they had left — so they were not running at all, and the VEN's green suite said nothing about it.

`cargo test` in the crate you just created is not optional after a move, and the arithmetic is
the check: 1377 + 66 = 1443, the number before. A test count that merely *drops* after an
extraction tells you nothing about whether the difference landed somewhere or vanished.

Related: a `#[cfg(test)]` helper is invisible to every other crate's tests, because `cfg(test)`
is set for the crate being compiled as a test target, not for its dependencies. A fixture builder
shared across crates has to be ordinary code.

## A transform after the contract invalidates the contract (2026-09-22)

The VEN builds a report's `payloadDescriptors` from the intervals it just built. Adding interval
accumulation (D-3) changed the interval set *after* that, so a payload type present only in a
carried-forward interval travelled undeclared — GB-50 reintroduced, one branch after the
migration that fixed it.

The general rule: when a declaration describes a payload, anything that changes the payload
afterwards has to re-derive the declaration. Look for this shape whenever a pipeline gains a
step between "describe" and "send" — accumulation, filtering, merging, resampling, redaction.
The structural defence is to derive the contract at the boundary that sends, not at the point
that builds.

Related: the test for it was confirmed by disabling the fix and watching it fail. A test written
after the fix, never seen red, proves only that it compiles.

## `one-concept-one-function` includes BDD step definitions (2026-09-22)

A new `@when("I GET BFF health")` duplicated one already defined in another step file. behave
refuses the whole suite on an ambiguous step, so the cost was a full build-and-deploy cycle for
a ten-second grep. Before adding a step, grep `tests/features/steps/` for its text — and prefer
reusing the existing step over rewording the feature to avoid it.


## A green test that never had a chance to fail (2026-09-23)

`scripts/test_fleet_acl.sh` was run against the live broker to prove the new per-VEN ACL worked.
It reported one failure and two passes. Both passes were worthless, and the failure was the only
honest line in the output — it said `python3: command not found`, so the derived password was
empty, every connection failed authentication, and the two checks that *expected* a denial got
one for the wrong reason entirely.

With the interpreter fixed, the same two checks flipped to failing — and they were still wrong,
now in the other direction:

- **A denied publish is still PUBACKed.** MQTT 3.1.1 has no way to say "not allowed", so the
  broker accepts the message, drops it, and `mosquitto_pub` exits 0. A check on that exit code
  can never fail.
- **A wildcard subscription is never refused.** Mosquitto accepts `openadr-lab/fleet/#` from a
  client that may read only its own row, then filters per message at delivery. `mosquitto_sub`
  exiting 0 says nothing about authorisation.
- **And retained state answers `-C 1` first.** With the subscription repointed, the probe still
  passed — because the broker delivered the client's *own* retained status before the message
  under test ever arrived.

Three different mechanisms, one shape: the observable being measured was not the property being
claimed. The rewrite asks the only question that cannot be faked — subscribe as one client,
publish as another, and check whether it *landed* — and opens with a delivery that is expected
to succeed. Without that control, every "blocked" below it is equally consistent with a broken
password, a wrong container name, or an unreachable broker.

**A negative test needs a positive control.** A suite of assertions that something does not
happen will pass perfectly against a system that is not running at all.

## `env_file:` is not a source for `${...}` (2026-09-23)

Twenty VENs were deployed with an empty broker password by config that reads as obviously right:

    env_file:
      - path: .env.fleet          # holds MQTT_FLEET_PW_VEN_1=...
    environment:
      FLEET_MQTT_PASSWORD: "${MQTT_FLEET_PW_VEN_1}"

Compose interpolates `${...}` from the shell and the project's `.env`, and from nowhere else.
`env_file` supplies the *container's* environment — which happens after interpolation has
already resolved. The variable the file defines and the variable four lines below it are not the
same variable, and the second one becomes `""`.

What made it expensive is that the symptom was indistinguishable from success. The VENs started,
connected, and were refused with `disconnected: not authorised` — in a broker log already full
of that exact line, because the shared account they used to share had just been deleted on
purpose. The rollout looked like it was working.

The fix removes the interpolation rather than correcting it: each VEN gets its own file holding
the generic name the program actually reads, so there is no name to resolve. `scripts/
audit_compose_env.py` makes it structural — in our own compose files a `${VAR}` must carry a
`:-default`, because a value with no sensible default does not belong in a construct that
silently empties. (`$${VAR}` is exempt: the doubled dollar hands the name to a shell inside the
container, where `env_file` *is* the right source.)

Tightening authorisation breaks whatever was quietly relying on the old permissiveness, and the
broker's own healthcheck was the next casualty: it subscribed to `$SYS/broker/version`, which
the new ACL does not grant to `openadr-vtn`. Not refused — accepted, served nothing, timed out,
and marked a perfectly healthy broker unhealthy, which then blocked every service behind
`depends_on`. After narrowing any permission, the things to re-check are the ones nobody thinks
of as clients: healthchecks, probes, admin tooling.

## Editing a shell script while it is running corrupts the run, not the file (2026-09-23)

A two-hour suite ended with `run_all_tests.sh: line 346: syntax error near unexpected token
'else'`. The file parses cleanly; `bash -n` passes on the exact commit that produced the error.

Bash reads a script incrementally, by byte offset, as it executes. Inserting fourteen lines into
the middle of `run_all_tests.sh` while it was running shifted every byte after the insertion
point, so when bash next read from its saved offset it resumed in the middle of a different
statement. The script was never wrong; the running interpreter's place in it was.

The results already printed stay valid — this happens after the work, at the next read. But the
final summary is lost, so the run has to be repeated to get a verdict.

Do not edit a shell script that is currently executing. Copy it, edit the copy, and swap after
the run — or just wait. The same applies to anything else an interpreter streams rather than
loads whole.

## A scenario that passes in the suite may be passing on its position (2026-09-23)

One rewritten BDD scenario failed four times for four unrelated reasons, and only the first
looked like a test problem:

1. **An impossible budget.** It waited 60 s for a report, with a 30 s event poll and a 60 s
   report cadence ahead of it. Most of the wait was spent before the VEN had seen the event.
2. **A sign the payload does not guarantee.** It asserted `USAGE` non-negative. `USAGE` is signed
   energy; the site was net-exporting by 6.8e-06 kWh because PV was generating. The assertion
   pinned the weather at run time, and would have passed every morning and failed every sunny
   afternoon.
3. **A dependency on suite position.** Run alone against a fresh stack it timed out entirely — no
   report at all. In the full suite it reported in 11 s. The reporter builds intervals by
   resampling the VEN's own samples, and a VEN that started a minute ago has none. It had been
   passing because ~270 earlier scenarios had left VEN-1 running for an hour.
4. **A fixed object name.** The shared step hardcoded `eventName: "resample-event"`, which is the
   VTN's uniqueness constraint, so re-running the feature against a live stack 409'd on creation
   and pointed the traceback at the step rather than at the leftover object.

The third is the one worth keeping. **Running a scenario in isolation tests something the suite
cannot: that the scenario means what it says regardless of what ran before it.** A green suite
proves the scenarios pass *in that order*; it says nothing about which of them are quietly
relying on state an earlier scenario happened to leave behind. When a scenario has a
precondition — accumulated history, a warm cache, a learned heuristic — declare it as a step,
even when the suite would have satisfied it anyway.

And the fourth is the trap in checking the third: verifying a fix by re-running one feature
against a persistent stack introduces residue the full suite's teardown would have removed. The
environment difference that made the isolated run fail was the finding; the environment
difference that made the *next* isolated run fail was noise. Telling those apart is the work.

## Presence is a fact about a connection, not about a process (2026-09-23)

The fleet view showed ven-1, ven-2 and ven-3 as `offline` while each was publishing telemetry
every five seconds with a last-message age of four seconds and counting. The view was reading
the retained status correctly; the status really did say offline.

A VEN announces itself with a retained `{"state":"online"}` and registers a last will of
`{"state":"offline"}`, so the broker can speak for it when it dies without saying goodbye. That
pairing is right. What was wrong is that the announce ran once, from the constructor, while the
last will fires on *every* disconnect. Restart the broker and the sequence is: connection drops,
the broker publishes the will (correctly — at that instant the VEN is gone), the client
reconnects on its own, telemetry resumes, and nothing ever overwrites the retained `offline`.

So one broker restart marks an entire fleet permanently dead while every site keeps reporting,
and it does it to the single signal an operator would trust to call a site down. The split is
what made it findable: the three VENs that had been running across the restart were offline, the
seventeen recreated after it were online.

The rule: **anything a peer asserts about itself must be re-asserted on every reconnect, not
once at start-up.** A retained "I am here" and a last-will "he is gone" are two halves of one
protocol, and only one half was tied to the connection lifecycle. If a fact is published to
survive disconnection, its refresh has to be driven by the same event that can invalidate it —
here, `ConnAck`.

A second defect fell out of the same fix: announcing from the constructor also ran before the
socket was up, and worked only because rumqttc queues publishes. Binding it to `ConnAck` removed
a race nobody had noticed, because the correct trigger and the correct moment were the same one.

## A start-up command that only works on a fresh filesystem (2026-09-23)

`docker restart` on the lab broker produced an endless restart loop:

    Error: Unable to open file /mosquitto/config/pwfile for writing. File exists.

The container builds its password file at start-up with `mosquitto_passwd -c`, which refuses to
overwrite. A fresh container has no such file, so `docker compose up --force-recreate` — the only
way the container had ever been started — worked every time. `docker restart` reuses the existing
filesystem, finds the file the previous start wrote, and fails.

The danger is not the command that was being typed by hand. It is `restart: unless-stopped`: a
host reboot or a docker daemon restart replays exactly the failing path, so the lab's only
authenticated broker would not have come back from a power cut. Nobody would have connected the
outage to a compose line written weeks earlier.

**A container's start-up script runs on a filesystem that may already have run it.** Anything it
creates, it must be willing to find already there — `rm -f` first, or `-f`/`--force`, or a
existence check. The test is not "does it start" but "does it start twice", and
`up --force-recreate` cannot answer that question because it hands over a clean slate every time.

Found by accident, while restarting the broker to verify something unrelated. That is the second
time in one day that the *verification* of one fix exposed a defect bigger than the fix (see the
scenario-isolation entry above): exercising a system in a way nobody routinely does is where
these live.

## A binary is a claim that the physics is discontinuous (2026-09-29)

GB-41 — four fleet VENs charging nothing for 24 h with valid sessions, solving OPTIMAL — was
one binary variable. The EV's requested energy was modelled as a block that either happened or
did not (`ev_energy == e_core_kwh * z_ev_core`), so when the user's bid did not cover the
*whole* block at the prevailing cost, zero was the optimum. Every hypothesis that looked at
prices, weights, caps and PV availability failed to explain the pattern, because the pattern was
not about price levels at all: it was about whether cheap energy covered the whole block.

The lesson is about when a binary is honest. A wash cycle really is all-or-nothing — half a
cycle leaves wet laundry. Charging is not: energy bought short of a target stays in the battery
for the next trip. The binary asserted a discontinuity that does not exist in the physics, and
the MILP then faithfully optimised the model we gave it. Before declaring a binary, ask what
happens at 60 % of the thing. If the answer is "60 % of the benefit", it is continuous, and a
binary will eventually produce an all-or-nothing decision nobody wanted.

Corollary for genuine thresholds: "I need 60 % to reach the destination" is a real
discontinuity, but it belongs in a **constraint** that cannot decline, not in a rewarded binary
that can. A rewarded binary that strands you is worse than no model of the threshold at all.

## Shrinking a requirement to fit hides the shortfall (2026-09-29)

The EV's guaranteed energy used to be clamped upstream to what the charging window could
physically reach (`clamp_core_to_reachable_energy`), because the energy balance is an equality
with no slack and an unreachable requirement made the whole site solve infeasible. The clamp
worked, and it made the shortfall invisible: once the requirement had been lowered to the
reachable amount, the plan met it exactly, so nothing downstream could tell that anything was
missing. The warning string the clamp carried alongside was, by the time this was noticed, read
by nobody — it had been quietly orphaned by a refactor and no test caught it, because no test
asserted that an unreachable guarantee produces a warning.

The fix is a shape, not a patch: keep the requirement at what was asked for, and apply the cap
**where the constraint is imposed** (`min(required, reachable)` at the floor). Then one number
means "what the user asked for", one derived value means "what is feasible", and the gap between
them is the diagnostic — computed, not carried. A value that has been pre-adjusted for
feasibility cannot also serve as the reference the adjustment is measured against.

## A flat test fixture can make a working component look dead (2026-09-30)

Phase 2 of the MILP planner was measured as completely inert: across all ten benchmark heater
instances it returned phase 1's schedule byte-for-byte, 0 of 288 slots changed, with friction
identical whether it was given 1 second or 60. The conclusion drawn was that it burned half the
planner's per-cycle budget for nothing.

Every one of those runs used a **flat** tariff. Phase 2's job is to remove switching chatter, and
chatter is created by phase 1 chasing price differences — with a constant price there is nothing to
chase, so phase 1 produced a schedule that was already smooth and phase 2 correctly did nothing.
Re-measured with a diurnal tariff at the fleet's own settings, phase 2 moves 68 of 288 heater slots
and halves switching over the horizon. The component was working the whole time; the fixture had
removed the phenomenon it exists to handle.

Two things to take from it. First, when a component measures as having no effect, check that the
fixture actually exercises the condition it responds to before concluding the component is broken —
"no effect" and "no input" are indistinguishable from the outside. Second, the flat fixture was
chosen *because* it was simple and deterministic, which is normally a virtue in a benchmark; here
that simplicity silently removed the independent variable. A benchmark for a price-driven mechanism
needs prices that vary, even at the cost of a messier fixture.

The right answer survived anyway, for a different reason than the one given: the short phase-2
budget is sound because its value saturates in the window that executes, not because phase 2 is
useless. A correct conclusion reached through a wrong mechanism is still worth re-deriving — the
next decision built on that mechanism would not have survived.

## Measuring solve time on a live fleet (R-97, 2026-10-01)

- **A shared host makes wall-clock solve time a measurement of contention, not of the model.**
  Comparing per-VEN solve times from production logs on Node2 (4 cores, 17 VENs, each solving
  every 300 s) produced a clean-looking table in which phase-1 time rose with the number of
  storage assets. Re-measuring the same VENs 40 minutes later at the same commit moved ven-14
  from 4.2 s to 21-28 s and ven-5 from 18.8 s to 36-49 s — a bigger swing on one unchanged VEN
  than any difference the table was built on. **Compare models on the bench (one solve at a time,
  quiet machine); use production logs for status, success and throughput, and for within-VEN
  before/after at the same hour.** The gap-0.30 canary was measured that way and stands.
- **Check for average saturation and then don't trust it.** Fleet solver wall-time was ~17 % of
  the host's core-seconds, which says "plenty of headroom" and is useless here: the solves arrive
  in bursts. Six landed in one 90 s window. The instrument that matters for a periodic workload is
  **peak concurrency**, not mean utilisation.
- **A periodic task scheduled from completion rather than from a clock grid has a period that
  depends on its own duration**, so a fleet of them drifts at per-member rates, and members that
  collide are slowed together and therefore stay collided. Restarting several at once puts them in
  phase permanently. Filed as GB-54.
- **Doing housekeeping in a tight loop can be the cause of the next measurement.** Recreating
  eight containers back-to-back (a cosmetic container-name cleanup) synchronised eight VENs and
  produced the slow numbers above. Benign-looking maintenance on a live system is an intervention;
  if a measurement follows it, say so.

## Where measurements live (R-97, 2026-10-02)

- **A durable record must not live inside a folder that is cleaned for disk space.** The planner
  solve-cost log was created at `experiments/results/planner/` — under a path that exists for
  `run_experiment.py`'s bulk, regenerable, periodically-deleted snapshots. It inherited that
  parent's `.gitignore` entry too, so ~150 rows of *non-reproducible* measurement (time-limited
  solves, live fleet observations) sat on one laptop, untracked, inside a directory whose whole
  purpose is being deleted. Both halves of the mistake came from filing by **topic** ("it's an
  experiment result") instead of by **lifetime** ("it can never be regenerated"). Lifetime
  decides: irrecoverable things go outside every cleanup path, and into git. Now at
  `experiments/planner_benchmarks/`.
- **Measurements must not live in the same folder as the conclusions drawn from them.** Raw rows
  and their condensed reading have different lifetimes and different failure modes — a cleanup,
  rewrite or reorganisation of one should not be able to take the other with it. Keeping them
  apart also keeps the distinction honest: the prose is an interpretation, and in this
  investigation interpretations were retracted twice while the rows stayed valid. When the two
  disagree, the rows win.

## A rule enforced by prose is not enforced (2026-10-03)

`.claude/CLAUDE.md` lists the VEN's hexagonal dependency rules, and
`ci/audits/audit_ven_architecture.py` scripts them. The script checked
`use crate::assets::` inside `controller/milp_planner/` and inside `entities/` — two
rooms of the domain ring — and never mentioned `crate::simulator` at all. Both
`controller/capacity_headroom.rs` and `controller/site_headroom.rs` had been taking
`&SimState` and downcasting to concrete `BaseLoad`/`PvInverter` for months. The audit
reported PASSED every time, because the rule it ran was narrower than the rule it
claimed.

The same document described the file-size allowlist as "currently just assets/mod.rs".
`ALLOWLIST` is an empty set, and that file is 192 of its 500 allowed production lines —
the refactor the exception was waiting for had landed and nobody updated the prose.

**How to apply:** when a rule is worth writing down, write the check that covers *all*
of it, and prefer one broad check to several narrow ones (the fifth rule added here is
"no `crate::assets` or `crate::simulator` anywhere in `controller/`", which subsumes
the two narrow ones rather than joining them). A prose restatement of a scripted rule
drifts silently and reads as compliance; if the prose and the script disagree, the
script is the rule. Checks whose trigger is "time passed" rather than "this commit"
belong in `jobs.json`.

## A file-size cap can be satisfied the wrong way (2026-10-03)

`tasks/` carries a 200-production-line cap, and its purpose is to stop logic
accumulating in the adapter ring. Four files sat at 190-197 lines, and their own module
docs said how they got there: "split out of `tick.rs` to keep it under the tasks/
file-size cap", "split out of `mod.rs` to keep the tasks/ file-size cap".
`tasks/sim_tick/` had reached 13 files named for *when* they run — `helpers`, `context`,
`post_lock`, `arbiter_glue`, `finalize` — and `spawn_sim_tick` took 21 parameters, one
of them a tuple bundled "purely to keep the main.rs call site's line count down".

Every one of those splits made the audit pass. None of them reduced what `tasks/` knew.
The functions actually over the line were not scheduling at all: writing an asset's
state into a `SimState`, composing two capacity values, deciding a PV ceiling during
comms loss, downsampling snapshots into history rows. Moved to `simulator/`,
`entities/`, `controller/` and `services/` respectively, the biggest file dropped from
196 lines to 105.

**How to apply:** when a file is near its cap, the question is not "where do I cut it"
but "what is in here that this ring does not own". A split named for a line budget
(`helpers`, `glue`, `context`, `post_lock`) is a signal the answer was "cut". A cap met
by slicing orchestration thinner has been complied with and not obeyed. The
counter-case matters too: `tasks/planning/cycle.rs` is at 195/200 and really is
orchestration in the right ring — its length comes from threading a 29-parameter
`build_solve_request`, so its fix is that signature, and splitting it again would be
the mistake above.

## `cargo check --tests` does not check the build (2026-10-03)

Nine production names were moved behind `#[cfg(test)]`. `cargo check --tests` passed
cleanly, because it compiles the `cfg(test)` arm where those names exist. `cargo check`
without `--tests` failed on all nine — the binary does not have that arm.

**How to apply:** run both, and treat `--tests` alone as saying nothing about the
binary. The failure is silent in the direction that matters: a green `--tests` run
looks like more coverage than a plain `check`, not less.

## An `#[allow]` is a claim, and it can be checked (2026-10-03)

`controller/milp_planner/mod.rs` held ten `#[allow(unused_imports)]` imports under a
comment asserting the test submodules consumed them via `use super::*`. Moving them
into a `#[cfg(test)] mod test_prelude` made rustc evaluate that claim — and most of it
was false: 11 asset-port context types, 5 milp-interaction types, 8 of 9 plan types and
several other names were used by nothing. The allow had been suppressing a correct
warning about dead code for as long as it existed.

Two other `#[allow(dead_code)]` items turned out to be genuinely dead
(`assets::asset_max_power`, `services::hems::HvacService`), and two more were a
half-built feature the allow was holding open: `UserRequestService::create_shiftable`
carried "not yet wired to a route — shiftable loads are created inline in
routes/hems.rs", i.e. two implementations of one concept, and they had already drifted
(the route validated that a run fits its placement window; the service did not).

**How to apply:** prefer a construction that makes the claim checkable to an `#[allow]`
that asserts it — `#[cfg(test)]` for a test-only item, so losing its last caller becomes
a warning again. When an allow says "not yet called", the fix is to call it or delete
it; left alone it becomes a second implementation nobody runs, which is where the
divergence hides.

## Lint noise about placement is a report about placement (2026-10-03)

`VEN/ui` had six `react-refresh/only-export-components` warnings — "this file exports
something that is not a component" — which reads as a dev-mode HMR nicety. Acting on
them found: `dayRangeIso` defined byte-identically in two pages with byte-identical
duplicated tests, its sibling `last24hRangeIso` drifted between those pages so that one
of them read the browser's clock where the other deliberately read the server's (a real
bug: a client with OS-clock skew queried a 24 h window containing no data), and
`PlanPowerStack` importing its data builders out of `GridAccumulatedCell.tsx`.

**How to apply:** a lint that can only fire on misplaced code is worth reading as a
placement report, not triaged as cosmetic. The warning does not know what it found.

## Deleting the dead part of a file (2026-10-03)

`services/hems.rs` was 75 lines: a dead `HvacService` whose two methods only forwarded
to `AppState`, and the project's only `DomainError` to HTTP status mapping. The module
name mentioned neither. Deleting "the dead service" deleted the live mapping with it;
the compiler caught it one commit later.

**How to apply:** before deleting a file whose *contents* are dead, read what else is in
it. A module named after a feature rather than a responsibility is where unrelated live
code goes to hide. The mapping now lives in `routes/error.rs`, where choosing a status
code belongs.

## Cleaning up a worktree can leak the lock a run still holds (2026-10-03)

Workflow rule 5 says to remove a merged worktree as soon as the merge is confirmed. A
detached `run_all_tests.sh` launched *from* that worktree releases the host lock at the
end by calling `ci/locks/docker_host_lock.sh` — resolved relative to the directory it was
started in. Remove the worktree before that release runs and it fails with

    bash: .../worktrees/<gone>/ci/locks/docker_host_lock.sh: No such file or directory

The suite itself had already passed; only the release was lost. The lock then sat on Node2
for the rest of its 180-minute lease, with an owner string naming a path that no longer
existed — so `release` could not match it either, because owner identity is
`user@host:<worktree path>`. The next run simply queued behind a dead holder.

Two things follow:

- **Finish the run before removing its worktree.** A completed suite is not a finished
  process; its cleanup still needs the directory it was launched from.
- **An unexpected "HELD" is worth reading, not just waiting on.** The holder string names a
  path. If that path does not exist, the lock is garbage regardless of its lease, and the
  honest fix is to verify nothing is running on the host (`docker ps` for the test runner)
  and remove the lock directory (`/tmp/openadr_<host>.lock`) rather than wait out the lease.

A lease is a guess about how long work takes, not a record of whether it is still running.
The lock survived its owner because nothing ties it to a live process — which is the price of
making it a plain directory on the remote host, and worth it, but it means a stale lock is a
normal outcome to be diagnosed rather than an anomaly.

## WSL cargo and a remote test run do not fit in this host together (2026-10-04)

`memory-budget` says to check free RAM before a WSL cargo build. I did — 1.7 GB free,
above the ~1 GB floor — and started a `cargo check` while `run_all_tests.sh --e2e` was
already running. The harness then killed three background tasks for low memory.

The floor is not the whole rule. What matters is free RAM *minus what the new work will
take*: a `cargo check -j 2` of this workspace grows `vmmem` by well over a gigabyte, so
1.7 GB free is not 1.7 GB of headroom, it is roughly zero. And `run_all_tests.sh --e2e`
looks remote but is not free locally — it keeps a driver, an ssh session and a log tail
on this machine for the whole ~50 minutes.

What survived is the useful part of the diagnosis: the E2E run itself was untouched,
because the work happens on Node2. Only the local waiter died, and the suite kept writing
its log. So the recovery is to re-arm the waiter, not to restart the suite — check whether
the log is still growing before assuming a kill lost the run.

Two habits from this:

- **Serialise local heavy work.** One WSL cargo invocation at a time, and none while an
  E2E/resilience run is in flight. There is no second core of memory to spend.
- **`wsl --shutdown` is the cheapest gigabyte available.** It released 1.4 GB instantly
  here. WSL restarts on the next invocation, paying only a cold-start, so there is no
  reason to leave an idle VM resident while something else needs the RAM.

## A refusal nobody renders is indistinguishable from success (2026-10-04)

049 added a `409` for an EV charging session that overlaps one already queued — a deliberate,
designed refusal whose whole purpose is to tell the user something. It shipped with no UI.

`EvCard.handleConfirm` called `postRequest({...})` without `await` or `.catch` and then closed
the dialog unconditionally. `usePostRequest` declared no `onError`. The `Alert` on the Devices
page reports `useRequests()` — the *fetch* — not the mutation. So the refusal was an unhandled
promise rejection, the dialog closed exactly as it does on success, and the user's plan was
silently not created. Heater and shiftable loads had the identical shape.

Why nothing caught it:

- The backend tests asserted the 409. Correct, and no help: they end at the status code.
- The UI tests mocked `postRequest` as `vi.fn()`, which resolves. Every test exercised the
  happy path, so "what happens when it rejects" was never a case.
- `no-half-built-features` is usually read as "don't add an endpoint with no caller". This was
  the subtler form: the caller existed, but one of the endpoint's two *outcomes* had no
  surface. An error path is part of the interface.

The fix that generalises: closing the dialog is what **success** does, not what clicking does.
Expressed once, in a shared `useSubmitRequest`, instead of three cards each remembering to
await. A rule that lives in one place cannot be forgotten in the second and third copy.

Two habits worth keeping:

- When adding an error response, name what renders it in the same change — and if the answer
  is "the existing error display", open it and check that it is wired to the call you mean.
  "There is an Alert on that page" was true here and still wrong.
- Mock a rejection at least once per submit path. A test suite where the mock always resolves
  cannot tell a handled failure from an ignored one.

## When a plan exceeds a stated target, ask what bounds the quantity (2026-10-04)

Twice now a user has reported an EV plan charging past its configured target: VEN-1 to 100 %
against 0.80, then ven-2 to 99.8 % against 0.85. The first time I found a real defect — the
whole-horizon band equality let above-target energy escape the deadline — fixed it with
`band_accounting_last_step`, verified the symptom was gone on VEN-1, and recorded it as resolved.

It was not resolved. That fix bounded *when* the energy could be bought. Nothing bounded *how
much*: `ev_comfort::ev_energy_segments` opened its band range with `vec![start, 1.0]` and priced
everything above the target at `v_ev_extra_eur_kwh`. With PV surplus the marginal cost is about
zero, so that tier was always worth buying to a full pack. The same bug came back on a different
VEN with a different-looking symptom.

The useful question, asked in order:

1. **What bounds the quantity?** A target that is exceeded means some upper bound is missing or
   wrong. Find the bound before looking at scheduling, pricing or timing.
2. **Does anything else enforce the same bound?** If a second place already enforces it, the two
   will disagree. Here `EvCharger::capability_inner` enforced the limit absolutely while the
   planner did not know it existed.
3. **Can the model even represent the violation?** If it can, something eventually will. Bounding
   `soc_ev` by the limit makes above-limit charge unrepresentable rather than merely unrewarded —
   which is a stronger guarantee than any penalty.

And a check that would have caught both reports in a minute: **compare the plan against measured
history, not against the code.** ven-2's own `/history/ticks` had 10,078 EV samples with a maximum
of 85.00 % and 43 % of them pinned exactly at the limit. A plan projecting 99.8 % against that
record is provably unexecutable, and no amount of reading the planner would have been as quick or
as conclusive. When a plan and a measurement disagree, the measurement is the specification.

Corollary for "fixed" claims: verifying that a *symptom* disappeared on the VEN that reported it is
not verification that the cause is gone. The second report is the cost of that shortcut.

## Write replacement anchors against the formatted file (2026-10-04)

Three times in one session a programmatic edit silently did nothing because its anchor was written
against the pre-`cargo fmt` shape of the code:

- `EvSessionsConflict { conflicts: Vec<ClashingSession> },` had already been split across lines, so
  adding a variant after it matched nothing — while the `Display` arm for that variant went in
  fine. A match arm for a variant that does not exist at least fails loudly.
- Two test helpers calling `ev_energy_segments(a, b, c, d, …)` on one line had become a multi-line
  call, so a grouped-argument rewrite skipped them and they kept passing the old arity.

The failure mode is the worst kind: the edit reports success, the file looks plausible, and only
the compiler disagrees — 15 minutes later on the one host that can build this workspace.

Two habits:

- **Run `cargo fmt` first, then read the file, then write the anchor.** The formatter is what
  decides where the line breaks are; writing anchors from memory of how the code "looks" is writing
  them against a shape that may not exist.
- **Assert the replacement count.** A `replace(old, new, 1)` that matches nothing is indistinguishable
  from success unless the script checks. `assert old in s` before replacing costs one line and turns
  a silent miss into an immediate, local failure.
## Verify a bulk edit's placement before compiling, not after (2026-10-04)

Adding one field to every literal of a struct looks mechanical and is not. Two mechanisms put
the field in the wrong place during 051, and a third nearly did:

- **`TypeName {` also matches a function signature.** `-> CreateUserRequestParams {` is
  indistinguishable from a literal opening by text, so brace-matching from the match lands on the
  *function's* closing brace and the field is inserted after the literal has already closed. 3 of
  10 insertions were wrong.
- **A field name shared by two structs anchors into both.** `expected_trip_distance_km` exists on
  `EvSession` *and* `CreateUserRequestParams`, so "insert after that line" put an EV-session field
  into 10 request-param literals. The same shape as the earlier `window_start`-into-`EvCharger`
  slip: the anchor was not unique to the target.
- **An attribute is part of the field.** A removal pass that strips preceding `///` lines but not
  `#[serde(default = "...")]` leaves the attribute behind, where it silently attaches to the
  *next* field. Here that produced a duplicate-attribute error; with a plain `#[serde(default)]`
  it would have compiled and changed behaviour.

What works is a verification pass written *before* the compile: for each inserted line, walk
backwards tracking brace depth and report the enclosing type. It takes a minute, is reusable, and
is the only check that distinguishes "inside the literal I meant" from "inside the file I meant".
A naive "nearest preceding `Type {`" is not enough — it reports a *closed* nested literal
(`RequestDeadlineParams` inside `CreateUserRequestParams`) and produces false alarms, which are as
bad as misses because they train you to ignore the check. Track the depth.

The compiler finds all of this eventually. The point is the cost of "eventually": on a project
whose only full Rust build is a 15-minute ARM64 docker run, each round trip is expensive enough
that a 60-second local check pays for itself the first time it fires. Prefer anchors that cannot
be ambiguous — a field unique to the target struct — and when none exists, verify rather than hope.

## A predicate over slots is self-limiting; an index is not (2026-10-04)

051 replaced several "ask each slot a question" formulations with "compute the slot index"
ones, and produced three distinct edge-case defects from that one move:

| the old question | the index that replaced it | what broke |
| --- | --- | --- |
| "has a trip ended at or before this slot's start?" | `return_slot(return_at)` | a return *past the horizon* was clamped into the last slot by `.min(n-1)`, so a mid-trip replan subtracted two trips' charge while modelling one |
| "is the vehicle away at this slot's start?" | window-overlap test | a window clipping a slot's end marked it chargeable, so the plan drew full power through a slot the car is away for most of |
| both of the above | one shared `slot_at` | deadlines and returns need *opposite* boundary rules, so every boundary-aligned drop landed a slot early |

The pattern: a predicate evaluated per slot cannot place anything outside the horizon, cannot
disagree with itself at a boundary, and cannot be reused for two different questions by
accident — the slot loop supplies the bounds for free. An index computation has none of those
properties, so each one needs its range guard and its boundary convention stated explicitly,
and two different questions need two differently-named functions.

Indexing is still the right choice here: it is O(uses) instead of O(slots x uses) and it is
what let one derivation serve both producers. But the conversion is not mechanical. When
replacing a per-slot predicate with an index, write down what happens at each end of the
range and at an exact boundary *before* trusting it — those were three separate failing tests,
one of which (two trips' drop counted as one) would have silently corrupted every mid-trip
replan on the fleet.

## A mutex whose metadata is written non-atomically is not a mutex (2026-10-04)

Two sessions both logged `ACQUIRED (lease 180min)` for Node2 within the same second, then
one of them reset the host's checkout to its own branch while the other was still building
against the previous one. The suite that was interrupted was testing `main`; the other was
testing a feature branch.

`mkdir` really is an atomic mutex, and that part was right. The hole was everything after it:

```sh
write_owner() { printf '%s\n%s\n%s\n' "$owner" "$expiry" "$desc" > "$lock/owner"; }   # truncates in place
...
if [ -z "$cur_expiry" ] || [ "$now" -ge "$cur_expiry" ]; then write_owner   # steals
```

A `>` redirect truncates before it writes, so a reader arriving mid-write sees an empty
file. The acquirer then read "no expiry" as "the holder crashed" and stole a lock that had
been held for microseconds. The mutex was sound; the *claim* it protected was not, and the
recovery path turned an unreadable claim into a free one.

Three things generalise:

- **"I could not read it" is not "it expired".** Any recovery path keyed on absent data will
  eventually fire on data that is merely in flight. Validate before deciding: parse the
  expiry, and treat an unparsable one as *held by someone unknown*.
- **Publish metadata atomically.** Write to `owner.$$` and `mv` it into place; rename(2)
  gives a reader the old record or the new one, never a torn one.
- **A liveness escape hatch still needs a bound, not a guess.** An owner file that never
  appears would deadlock forever under the stricter rule, so the lock directory's own mtime
  decides: younger than the grace period is a claim in flight, older is a dead acquirer.

And the part no lock can fix: the hosts have one working tree each and `run_all_tests.sh`
resets it to the caller's branch, so *holding the lock is the only thing* that makes a suite
run meaningful. Checking `status` before starting is not politeness, it is correctness -
recorded as `one-checkout-per-host` in `.claude/CLAUDE.md`.

---

## A unit migration can plant a bug while correctly fixing one (R-76, 2026-10-04)

`site-capacity-seam-unification` made `SiteFlexibilityEnvelope`'s `up_kw`/`down_kw` signed, which
was right. At each reporting boundary it then added `.abs()` to convert back to a magnitude, with
a comment explaining the conversion — which was wrong in one of those places, because `up_kw`
legitimately goes **positive** when a site is net-importing even under a sustained Export
commitment. The magnitude of that is a net *import*, and it went out on the wire labelled export
capacity.

The migration reasoned correctly from "this field is now signed" to "a consumer wanting a
magnitude must convert" and skipped the question in between: *is a magnitude what this consumer
wants, and is this field's sign ever informative?* It was — a sign flip here means "cannot export
at all", which is exactly the case `.abs()` erases.

Two things generalise:

- **`.abs()` on a signed domain quantity deserves the same scrutiny as a cast.** It is not a unit
  conversion, it is a claim that the sign carries no information. Where a sign can flip for a
  physical reason, write the floor that means what you want (`(-x).max(0.0)` for "capability in
  the export direction") rather than the magnitude that merely has the right type.
- **A test fixture that is self-consistent proves nothing about direction.** The two tests guarding
  these arms used `up_kw: 5.0, down_kw: 3.0` and asserted 5.0 and 3.0 — they pinned the wiring to
  itself. The defect was caught the moment a fixture used values distinguishable *per direction*
  (`up_kw: -8.0, down_kw: 3.0`, negative because that is what an exporting site looks like). When
  a function's job is to route N values to N named destinations, every fixture value must be
  distinct, and distinct in a way that encodes the direction's own convention.

---

## A type error in a test fixture can block every branch's E2E (2026-10-04)

`npm run build` in `VEN/ui` runs `tsc` before `vite build`, and `tsconfig` covers
`src/__tests__/`. So five test fixtures missing a newly-required `EvSession` field made the
production build exit 2 → the `test-ven-ui` docker target fail → **the whole E2E suite fail before
behave started**, on `main` and every branch off it. It surfaced as `0 passed 1 failed` with a
docker build log, not as a type error, and cost a full queued run to discover.

Two rules fall out:

- **Anything the production build typechecks is production-blocking, whatever directory it is in.**
  A `tsc` complaint under `__tests__/` ranks *above* a failing assertion, not below it: the
  assertion costs one test, this costs the only gate that can verify VTN-facing wire behaviour.
- **Before queuing a remote suite, run the build the remote will run.** `npx tsc --noEmit` and
  `npm run build` are ~20 s locally; the E2E round trip is 30-65 minutes plus waiting on a host
  lock. Running the cheap gate first is not belt-and-braces, it is the difference between one
  attempt and two.

Adding a required field to a widely-fixtured type is the shape to watch for — the compiler finds
every site, but only if someone runs it over the test tree before pushing.

---

## behave's dry-run is a local gate, and it is free (2026-10-04)

`tests/entrypoint.sh` runs `behave --dry-run` and **aborts the whole E2E suite** if any step
is undefined or ambiguous. So a single sentence/pattern mismatch costs a full remote round trip —
build included, ~20 minutes — to discover something a local command finds in a second:

```bash
cd tests && PYTHONIOENCODING=utf-8 python -m behave --dry-run --format null --no-summary
```

(`PYTHONIOENCODING` matters on Windows: without it the run dies on a `≈` in a step name with
`UnicodeEncodeError`, which looks like a failure of the suite rather than of the console.)

The mismatch that cost the round trip: a step declared `{pct:f}` while its feature wrote
`at most 2 percent`. In the `parse` library `f` is *fixed-point* and requires a decimal point,
so `2` does not match and the step reports as **undefined even though it is defined four lines
away**. Verified directly rather than guessed:

```python
parse.parse('… at most {pct:f} percent …', '… at most 2 percent …')  -> None
parse.parse('… at most {pct:g} percent …', '… at most 2 percent …')  -> {'pct': 2.0}
```

Rules:

- **Prefer `{x:g}` over `{x:f}`** for any numeric step argument. `g` accepts `2` and `2.0` and
  still yields a float, so the feature author cannot phrase the number wrongly. `f` makes the
  decimal point load-bearing in prose, which is a trap with no upside.
- **Run the dry-run before pushing anything that touches `tests/features/`.** It is the only
  check that proves every sentence still resolves, and it also catches a *new* step pattern that
  is ambiguous against an existing one.
- A hand-rolled approximation of it is not good enough: a parse-based scan written here reported
  ~14 unresolved sentences where behave reported one, because it cannot see `use_step_matcher`
  or wrapped feature prose. Use the real thing.

## Recharts `ReferenceArea` halves its fill; a design ages faster than its review (052-ev-plugged-band)

- **`ReferenceArea` defaults `fillOpacity` to 0.5.** A fill of `rgba(…, 0.15)` is drawn at
  0.075. Any code that *computes* an alpha (proportional shading, a day/night wash) must set
  `fillOpacity={1}` or every value is silently halved. `lab-ui/src/StateShading.tsx` and
  `DayNightShading.tsx` both pin it; moving existing colours onto such a helper means
  restating them at their real, halved value so nothing changes on screen.
- **Shade the exception, not the normal state.** A band for "EV plugged in" tints the region
  where the curve is read and makes one asset look different in its ordinary state. A band
  for "unplugged" keeps "no band = available" true for every asset. The price is that
  missing data reads as the normal state — decide that consciously.
- **Re-read the code a design names before the first edit.** The proposal's review found,
  correctly, that the planner's EV mask was a charging window and not a presence forecast.
  By apply time 049/051 had made it exactly a presence forecast. The planned second mask
  would have been a duplicate that contradicted the plan's own SoC curve. A reviewed design
  is a statement about the code on the day of the review.

## Shared constraints over separately declared variables are still a duplicate (R-98)

- A model is its constraints *and* its variables with their bounds. The marginal-cost pass
  shared every `constraints()`/`objective()` with the plan yet declared the variables itself,
  and the copies drifted until the LP was infeasible on every VEN. When two solves must see
  the same model, the declaration is the thing to share — vary only what differs (here, how
  the mode decisions are declared) as a parameter of the one function.
- A silent fallback hides a broken path: the pass fell back to the tariff with a `warn!`, so the
  output stayed plausible and the failure ran unnoticed. A fallback should be rare enough that
  its log line is news; if it fires every cycle, treat it as a defect.

## A corrector that integrates from its own output needs an explicit release (R-88)

- The deviation arbiter carries its last command forward so a quiet tick does not undo the
  correction. That turns a correction into held state, and held state needs a stated end. Without
  one, removing the disturbance made the battery deviate the other way and the arbiter corrected
  its own correction; any other plan-vs-reality gap kept it engaged indefinitely, and "cleared"
  fired on any quiet tick, even while still held. The end is a counterfactual: would there be a
  deviation with the levers back at plan?
- Ask a steady-state question with a steady-state model. The counterfactual first used the
  next-tick projection, which includes a charger's response lag: an EV commanded back to plan
  still draws for seconds, so the release was refused forever. `power_when_command_lands_kw`
  is the asset's own answer for "once the command has landed".
- Find every channel a correction is held through before writing its release. Battery and EV
  carry the arbiter's command in a setpoint; PV curtailment carries it in the inverter's
  generation limit, which the next tick's PV preview already includes. A release check that
  missed it released whenever its own curtailment hid the deviation, then re-engaged a second
  later — found only by logging "deviation if released" every 2 s during a full E2E run.
- Summing per-tick kW deltas into a field named `_kwh` made the replan backstop deaf to exactly
  the case it exists for: a correction that is held, not moving, adds zero. A backstop has to
  measure the state it guards (displacement × time), not its rate of change.

## Fragmentation from a MILP can be a tie, not a cost signal (ven-1 EV, 2026-10-06)

- When a plan looks erratic, check first whether the scattered decision is *priced* at all. ven-1's
  EV ran in single slots because battery-to-EV charging cost exactly the same in every night slot;
  HiGHS breaks ties arbitrarily, and a smoothing pass with a wall-clock budget cannot be relied on
  to undo it. A tie-breaker that's tiny against every real price difference (here the existing
  lateness term at 1e-4 EUR/kWh/h) decides it in phase 1.
- Measure on the real instance before judging a penalty. Capturing the live plan as a bench
  (forecast, tariffs, SoCs, real profile) reproduced it exactly, and adding grid import/export to
  the report turned "the malus wastes money" into "the malus buys self-consumption, as designed".
  A cost-only comparison would have shipped a fix that removed the policy instead of the bug.
- A fleet result that changes by the same amount for a 10x smaller perturbation is solver
  tolerance, not the perturbation. Size the gap in EUR: an objective dominated by a penalty term
  makes a small relative gap a large absolute one.

## A carried command must say which part of it is transient (R-104)

- A fast lever bridging a slow one's lag, plus a controller that carries each lever's last
  command forward as its baseline, oscillates with period two: the bridge is carried as if it were
  a correction, and once the slow lever lands, the carried bridge reads as a deviation the
  controller removes by moving the slow lever again. Keep the transient part explicit and take it
  out of the carried state; a carry-forward cannot tell the two apart on its own.
- A fixture that sets an actuator's actual power to its command cannot show lag dynamics. The test
  that finds them steps the real asset between ticks and feeds every piece of state back the way
  production does.

## A failed result must not be comparable on the success metric (2026-10-06)

- A failed MILP solve reported objective 0 EUR, and the adoption gate compared plans on cost only,
  so the failure looked like the cheapest plan: it replaced a working plan and blocked every later
  one. Wherever outcomes are ranked, a failure has to be excluded by its status first, not by
  hoping its numbers happen to lose.
- A stability preference (the heater anchor) pinned as a hard constraint will eventually contradict
  the physics: anchored off drained the tank below its floor, anchored on overflowed its ceiling.
  Pin a preference only as far as the model can still hold it, and release it beyond.
- Daytime and night-time E2E runs exercise different states (a predicted trip in progress, PV
  surplus). A suite that passes at night has not passed by day.

## Restructuring the solver: pin the model, not just the answer (2026-10-07)

- `good_lp` keeps coefficients in an `FnvHashMap` (a deterministic hasher), so the model HiGHS
  receives is a pure function of the order operations were applied in. A refactor of model-building
  code can therefore be proven model-identical by recording variable definitions, the objective, the
  warm start and each constraint, both sorted (what it means) and in iteration order (what is sent).
  A solution-level check alone is weaker: it can pass on a scenario that happens not to exercise the
  difference.
- Capture the golden from the unmodified code before touching it, show it reproduces across thread
  counts, and show it fails on a deliberate change before relying on it. Changing which variable
  sits at which index or dropping a term is a change the solver can see; reordering terms on
  different variables is not.
- An expression that must equal another (phase 1's cost, phase 2's cost cap, the dual pass's
  objective) belongs in one function. "Mirror it exactly" in a comment is the copy that drifts.

## Consolidating shared UI code: measure first, and compare effective configuration (2026-10-08)

- "These two apps duplicate large parts of each other" was a feeling, not a measurement. Counting
  matching significant lines per same-path file gave about 1,000 lines out of about 16,000, mostly
  configuration, with pages that look alike but do different jobs. Share the code that is the same
  *concept* (a parser, a formatter, a control) and leave alike-looking pages alone.
- Search for a concept by every spelling it has: the same "value or dash" formatter was `fmt`,
  `fmtNum`, `fmtKw` and `formatKw`, in nine places, three more than a first look found.
- A shared `tsconfig` or ESLint base is verified by diffing what the tools *resolve*
  (`eslint --print-config <file>`, `tsc --showConfig`) before and after, not by watching the build
  stay green: a green build cannot tell "the same settings" from "settings that happen to pass".
  `include` in a `tsconfig` is resolved relative to the file that declares it, so it stays per app.

## Two types that must mirror each other: guard the drift, do not just document it (2026-10-08)

- A YAML config struct and its domain twin are two types by design (`no profile in entities/`).
  The failure to prevent is a field added to one and silently absent from the other. A conversion
  that destructures the source with every field named and no `..`, and builds the target without
  `..`, turns both directions into compile errors (`profile/planner.rs`, `From<&PlannerConfig>`).
- Defaults declared in several places (serde attributes, `Default` impls) are pinned by tests that
  compare them (`PlannerParams::from(&PlannerConfig::default()) == PlannerParams::default()`; an
  empty YAML document equals `Default`), not by comments.

## Make state the asset owns an explicit parameter of the shared function (2026-10-08)

- The forecast function had `PvSnowState::default()` baked in, so four callers shared one silent
  guess. Making the starting state a required parameter (not an optional one) forced each caller to
  name where it comes from, and the asset that can actually observe it became the only source.
- A conclusion drawn from a live signal needs its own decay path: a "covered" state concluded in the
  cold must melt when the air warms even if the measurement that raised it is gone, or it outlives
  its evidence.

## Mechanical renames and rewrites: let a tool do it, then check what the tool cannot see (R-115, R-110, 2026-10-09)

- Renaming fields across ~70 files (R-115, `soc` -> `soc_frac`) is safe with a lexer, not a regex:
  rename identifier tokens, leave comments and string literals alone, but do rewrite format-string
  captures (`{soc}`), which name the variable. Then list every renamed field *declaration* against
  its container's derives: a field of a `Serialize`/`Deserialize` type needs `#[serde(rename =
  "<old>")]` (honouring `rename_all` / `rename_all_fields`), or the JSON, the stored state and the
  profile YAML change silently. Compiling proves the Rust side only; the wire side needs that list.
- Rewriting handlers from `ctx.field` to one extractor per field (R-110) creates new local names.
  A local that already uses the name hides the extractor: `vtn_status` bound the VTN connection
  status to `vtn` and then called `vtn.token_expires_at` on it. Have the rewrite flag every handler
  with a `let`/pattern binding of an extractor's name and read each one; the compiler catches it only
  when the types happen to differ.
- One E2E run on the tip of a stack of branches covers all of them when they are merged together as
  that same tip (R-113..R-110: one ~55 min run instead of four). It does not cover merging them one at
  a time on top of something else.

## A BDD scenario must post what the UI posts (2026-10-09)

- The heater's "Set Target" was refused for as long as it existed while unit tests and two heater
  scenarios passed: both scenarios added an explicit `target_energy_kwh` the UI never sends. When a
  scenario stands for a UI flow, copy the form's body field for field (nulls included), or the test
  proves a request nobody makes.

## Registers drift unless rows are edited, never rewritten (2026-10-09)

- A commit that writes a register file from a copy read earlier brings back every row deleted in
  between: `01ba552c` resurrected four fixed rows. Edit the rows a change concerns and leave the
  rest of the file as `origin/main` has it; after a rebase, diff the register against `main`.
- A register row is a claim about the code and goes stale like a comment: counts, line numbers and
  "in progress" need the date they were measured, and a periodic pass that re-measures them with
  the audit scripts, not by reading the row.
- The primary checkout is shared. Before any commit there, read `git branch --show-current` and
  `git status`; `git commit -a` in a tree that is not yours commits someone else's work.

## A scenario that leaves an asset latched leaks into every later scenario (2026-10-09)

- Cleanup hooks reset requests, sessions and overrides, but not physics: a temperature the
  simulator carries on from. A scenario that set the test heater to 19 C and let a request run it
  at full power latched its thermostat on (below `temp_min + thermostat_delta`, a heater that runs
  stays on until it leaves the band). That outlived the scenario by an hour and failed three
  `@isolated` scenarios 20 minutes later, whose plan-vs-site checks met a heater no plan had asked
  for (the MILP did not model the latch then; since R-94 it pins a latch the heater already has,
  but a later scenario's own expectations still assume a free heater).
- When a scenario injects asset state, choose values outside the asset's latch bands, or restore a
  state that leaves the latch released. Read the failure's timeline against earlier scenarios'
  injects before suspecting the code under test: here the branch's code change was bit-identical.

## A contract stated in three places needs a test per place, pinned to the published one (2026-10-09)

- The wire profile lives as a markdown table, a Rust table and a Python table. Agreeing "they change
  together" did not keep them equal: the first run of a test that parses the document found a payload
  type (`DEMAND`) that two of the three knew and the published one did not. Pin each machine copy to
  the human-readable document with a test that parses the document.
- When a rule is needed by a second service, move it to the shared crate at that moment. The lenient
  program-descriptor reader existed in the VEN for an hour before the BFF needed the same answer.

## Splitting a long builder: record its whole output first, for every branch (2026-10-10)

- A model-level golden does not cover an input builder. `model_fingerprint.rs` pinned the MILP
  model, yet none of its scenarios took the builder's schedule, alert, SIMPLE, stale-rate, override
  or budget branches. Before a behaviour-preserving split, record the function's complete output
  (`Debug` text is enough) for scenarios that take every branch, on the untouched code, and assert
  that each scenario really takes its branch.
- Prove the net by mutation before trusting it: change one value by 1e-9 and watch it fail.
- Order between stages is behaviour. SIMPLE level 2 caps import at the base load *before* the
  baseline override; a split that moved the override into the forecast stage would have changed
  plans silently. Make such an edge a parameter with a comment, not an accident of statement order.
- Check a debt row's premise before planning its fix: R-120 named eight files hand-building a
  struct; three did. The measure (duplicated windows per directory) found what actually repeated.
- **ts-rs: what it does with serde attributes, learned generating the VEN UI's types** (R-133).
  (1) `skip_serializing_if` alone does not make a field optional in TypeScript; add
  `#[ts(optional)]` beside it, or the UI is told a value is always present (`T | null`) that the wire
  leaves out. A request body wants `#[ts(optional_fields = nullable)]` (`field?: T | null`), which is
  what serde accepts for an `Option`. (2) `#[ts(type = "...")]` cannot be combined with
  `#[serde(flatten)]`; a flattened struct is inlined into its parent (no file of its own), and a
  flattened `HashMap` becomes an index signature that intersects with the typed fields — next to
  `asset_type: string` it makes that field unusable, so the map was `#[ts(skip)]` and read through
  one helper. (3) A foreign type (`serde_json::Value`) is written to a subfolder; a guard that lists
  only the top level never writes or checks it. (4) A hand-written serializer (`PlannerObjective`)
  has no serde attributes to read: derive the TS spelling from the variants
  (`#[ts(rename_all = "snake_case")]`) and pin it with a test against the serde output.
- **A hand-written copy of a wire type is wrong in ways tests do not notice** (R-133). Generating the
  VEN UI's types found, in one pass: a field the wire never had (`interval_duration_s`; the wire says
  `interval_width_s`), a UI feature listening for events the backend never sends (the Planner's
  correction banner), a variant the UI could not label (`custom`), always-sent fields marked optional,
  test fixtures using spellings the wire never uses (`"Periodic"` for `PERIODIC`), and the same word
  naming two different shapes (`TariffSnapshot`). Every one compiled and passed its tests.
- **The duplication ratchet stops reading a Rust file at its first inline `#[cfg(test)]`** (R-131,
  R-132). A `#[cfg(test)]` method near the top of `vtn.rs` hid the rest of the file, so deleting it
  "added" duplication that had been there all along; adding `#[cfg(test)]` to a method in
  `history_store/mod.rs` hid the rest of that file and made three clusters elsewhere look new. Put
  test-only items in a `#[cfg(test)] impl` block at the end of the file.

## A test's "pin" must hold for the whole scenario, and its window must admit one start (2026-10-11)

- A `pv_irradiance` inject forces PV for one tick and then decays back toward the live model with
  `pv_tau_s` (~47 min). Used as "PV = 0" it held at night and drifted 0.3-1.5 kW in the morning, while
  the plan stayed pinned to 0 kW. To hold a value, use an override that lasts while set (here
  `pv_generation_limit_kw: 0`), and read the inject's behaviour class in `SimInjectState` first.
- A shiftable load whose window admits two start slots starts where it is cheaper, which depends on
  the time of day and on what else runs. A test that waits for "has started" must make the current
  slot the only valid one: derive the window from the plan's own slot grid.
- Make a failing precondition name its cause per asset (live vs plan) on the spot: the containers
  are gone by the time anyone reads the log. The site total said "1.54 kW off"; the per-asset line
  said "PV".
- A cleanup that prints instead of passing silently pays off at once: its first run found that
  finished user requests are never pruned (R-137). Read the printed lines before trusting them;
  most of the first ones were the cleanup misreading a finished request as a running one.

## An audit rule that has never failed has not been tested (2026-10-11)

- `ci/audits/audit_ven_architecture.py` carried a backspace byte (0x08) in two regexes where the
  two characters `\b` were meant. A raw string does not help: the byte was in the file. The
  patterns matched nothing, so rule 13 and half of rule 12 reported OK from the day they were
  added, whatever the code did.
- When adding a rule, prove it fires: put one violating line in a scratch file under the scanned
  directory, see FAIL, delete the file. "OK" on the first run is the result a broken rule gives too.
- The byte came from writing a regex through a shell or a script that interprets `\b`. After
  editing a regex by script, `grep -c $'\x08' <file>` must print 0.

## A list is unbounded when nothing ends its entries, not only when nothing prunes them (2026-10-11)

- R-137 was filed as "finished requests are never pruned". Pruning alone would not have bounded
  the list: EV and heater requests never reached a finished status. Before writing a prune, list
  every way an entry is supposed to end and check that each one exists.
- When two objects are paired (a request and its session), every place that removes one must say
  what happens to the other, in the same critical section. Three places removed a session; one
  updated the request.
- Read, modify a copy, write the whole collection back is a lost update as soon as another task
  can write between the two awaits. Give the state a method that changes it in place under one
  lock, and delete the whole-collection setter so the pattern cannot return.
- "Keep the newest N" must rank, not compare timestamps: entries finished in the same instant all
  pass a timestamp threshold.
- A request helper written per HTTP method drifts per HTTP method: of the VEN's three, two retried
  after a 401 and one did not. Write one `send(method, path, body)` and let the methods be
  one-liners over it, so a rule about every request has one place to live.
- An optional cargo feature around a module also makes its tests optional: plain `cargo test`
  skips them without a word. Gate a module only when a consumer really cannot afford its
  dependencies.
- An empty list is an answer ("there are none"). A route that also returns it for "I could not
  look" or "I have nowhere to look" makes three states indistinguishable to the UI. Give each its
  own wire shape (`[]`, an error status, `null`) before building the surface that shows them.
- A test fixture should be built in the direction production builds it. The planner derives its
  inputs from the asset contexts; its tests derived contexts from the inputs, which forced the
  inputs to carry every asset parameter and needed mock contexts to receive them. Reversing the
  fixture deleted both.
- To find which fields of a struct are test-only, delete the `#[allow(dead_code)]` and compile
  without tests. The compiler's list is exact; the hand-made one was off by one.
- A mock that wraps a real type and re-implements its trait is a second implementation. Before
  writing one, check whether the real type can be constructed directly with test values.

## A unit that differs in one place is paid for at every reader (2026-10-12)

The simulated site meter stored watts while every other power in the lab was kW. The cost
was not the one multiplication at the write site but a division at each of about a dozen readers,
in four languages, plus helpers, an audit pattern and comments explaining the exception.
- Convert at the edge where a foreign unit enters, never store it. A stored exception makes every
  reader a place that can forget.
- Rename and rescale together. A field renamed `_kw` that still holds watts is worse than the old
  name; one whose name changed cannot be read by an old reader at all, which turns "off by 1000"
  into "absent", and absent is visible.
- The compiler follows a renamed field only through typed code. List the untyped readers (a JSON
  key lookup, a `json!` body, SQL text, test steps in another language) before starting, and pin
  them with one end-to-end assertion that a wrong unit fails by orders of magnitude: here, the
  meter equals the sum of the asset powers.
- A column rename is a usable migration guard where no schema version exists: once renamed, the
  old column is gone and the rescale cannot run twice.

## A deleted route's last reader can be a BDD step (2026-10-13)

- Before deleting a route, grep its path in `tests/features/` (feature files and steps), not only
  in the Rust and UI code. Removing `/trace/history` (R-133) cleared clippy, the Rust tests and
  `tsc`, and still cost a full E2E run: one scenario polled it.
- Before giving a route a UI surface, check whether the UI already shows the same data. Both
  per-asset series routes (R-139) turned out to be a second answer: the history one duplicated the
  Controller timeline, and the forecast one was a plan-unaware extrapolation nothing else read.

## A lock is only as good as its two names: the resource's and the holder's (2026-10-13)

- Name a lock after the resource as the resource knows itself, never after the caller's handle
  for it. `docker_host_lock.sh` named the lock file after the SSH alias, so two aliases of one
  machine were two locks: a status check through the second alias read FREE while an E2E run
  held the first, and a full suite was minutes from `compose down -v` on the running one.
- Name the holder after the thing that can hold it twice. Owner identity was the checkout path,
  and several AI sessions share one checkout, so a second session's acquire was "re-entrant" and
  its release would have deleted the first session's lock. The owner now carries
  `CLAUDE_CODE_SESSION_ID`.
- Two scripts implementing one lock had already drifted (the WSL copy lacked the atomic owner
  write and the unreadable-owner grace period). One core (`ci/locks/lib/lease_lock_core.sh`),
  one test that drives both entry points (`ci/locks/test_lease_lock.sh`).

## A behaviour-preserving refactor is proven by goldens at two levels, recorded first (2026-10-14)

- Record the whole *output* (here the translated `Plan` JSON, sorted keys, `{:?}`-exact floats)
  on the untouched code before the first production edit, for scenarios that take every branch.
  A model-level golden alone would not have shown a plan assembled differently from the same
  solution.
- A model golden needs two digests per expression: one independent of term order (what the model
  *means*) and one as sent (what HiGHS *sees*). Regrouping a sum changes only the second; the gate
  is "no sorted or solution digest moved", and every changed line can be classified by script.
- Keep each floating-point expression's operation order when moving it (`g × g_imp × 1000 × dt`,
  not a precomputed `g_imp × 1000`), and let a single leg pass through unsummed: `0.0 + x` is exact,
  but a different association is not.
- Edit scripts: never `open(p, "w").write(open(p).read())`, which truncates before reading. Watch a
  count that should not move (here ignored tests): it caught a file emptied twice. Do not name a
  scratch script after a stdlib module (`types.py`), and run scripts with `python -I`.

## A warm build is only as warm as the step that never caches (2026-10-14)

- Layer caching keyed on `Cargo.lock` is all-or-nothing: one dependency bump rebuilt HiGHS and
  every crate (~50 min on a Pi). BuildKit cache mounts on the registry and `target/` let cargo
  decide what is stale instead.
- Cache mounts barely helped the common case, a source edit (265 s -> 245 s): cargo never builds
  the `release` profile incrementally, so the large `ven-app` crate recompiled from scratch every
  time. A `ci` profile (own crates opt-level 1 + incremental, dependencies at opt-level 3) took it
  to 24 s, and the E2E main pass did not get slower — the CPU time is in HiGHS, which keeps its
  optimisation.
- A gate that reads `/proc/loadavg` waits for an average, not for the load: the 1-minute average
  took ~4 min to decay after the build had already finished. Sample busy % over a few seconds.
- Measure where a slow test waits before tuning its polling. The 45-76 s "plan reflects the event"
  waits were not polling and not the solver (median cycle 3.4 s): they were GB-55's deliberate
  rate-change hold, applied to capacity events it was never meant for.

## Count a field's readers before redesigning it (2026-10-14)

- The W2 estimate (3–5 days) assumed the plan's battery fields had readers that would need a
  per-asset replacement. A grep across the VEN, the UI, the BFF, `experiments/` and the BDD steps
  found none, only tests and fixtures: a field nobody reads is deleted, not renamed to a
  kind-neutral total that would be a third copy with no reader either.
- When two readers answer the same question by guessing from a structure (here: which assets a
  plan covers, from allocations and slot-map keys), the producer usually knows the answer and is
  dropping it. Put the answer on the output once, and give readers one function that also covers
  data stored before the field existed (`Plan::planned_assets`).
- "Absent" and "zero" were one case on the wire: an idle asset has no allocation, and the
  dispatcher reads that as "no say" (default setpoint, thermostat). Naming the planned assets
  separately makes the difference expressible without changing what dispatch does.

## A slack bounded by what is unreachable is a constant in the objective (2026-10-14)

- The EV obligation was stated against the raw target while the SoC was capped at the charge
  limit, so any target above the limit forced the shortfall slack to the gap in every solve. The
  solution did not move, but the warning blamed the window and `objective_eur` carried a constant
  1e4 EUR/SoC penalty, which matters wherever objectives are compared. State a constraint against
  what the model can reach, and report what it cannot reach as its own fact.
- Check a register row's "why it needs a decision" against the code before presenting options:
  two of three were wrong (a default equal to the hard-coded value; a persisted struct that is
  rebuilt from the profile at load).
- Edit scripts passed through a bash heredoc lose backslashes and escaped quotes: a Rust `\`
  line continuation became a run of spaces in nine user-visible strings. Write such scripts with
  the editor to a file and run them with `python -I`; a grep for 6+ spaces inside a literal finds
  the damage.

## Byte-identical after a model refactor means keeping the order, not just the meaning (2026-10-14)

*(Since 2026-10-16 the planner goldens no longer pin term order or the last digits, because they
must hold on aarch64 as well: see "A golden that must hold on two CPUs..." below. The advice stays
right for keeping an x86 plan identical to the last bit; it is no longer needed to pass the tests.)*

- good_lp keeps expression terms in a hash map, and HiGHS's answer depends on column and row order:
  moving one variable family (PV's used generation) from the grid block to the asset list changed
  `objective_eur` in the 13th digit. Declaring it where it was, adding its rows beside the same
  balance row and its objective terms at the same point restored the exact plans. Plan the order
  as part of the design when a golden must stay byte-identical.
- When a refactor removes a variable family that was fixed at 0 in some scenarios, those
  scenarios cannot stay byte-identical; classify them separately (structure: exactly the removed
  columns and rows; plans: numeric noise only) instead of loosening the whole comparison.
- A test fixture that derives the same fact twice (the PV pin in the inputs and in the context)
  will disagree as soon as one path changes; derive both from one function.

## A lock acquire guards only what `&&` chains to it (2026-10-15)

- `bash ci/locks/wsl_lock.sh acquire ...; wsl cargo ...` runs the build whether or not the acquire
  succeeded: `acquire` gives up after ~9 minutes with exit 2, and `;` ignores it. Chain every
  locked command with `&&`, and re-check `status` before assuming a lock someone just released is
  still free (another session took it within the same minute).
- When a value becomes per-key with a fallback (`map.get(id).unwrap_or_default()`), check that
  `Default` is the same value every other "initial" path produces: here the derived `Default` had
  the opportunistic overlay off while serde's default and the app's start state had it on.

## A stable sort's input order is behaviour (2026-10-15)

- When a ranking sorts by cost with a stable sort, the order the candidates are collected in is the
  tie-break. Re-collecting them (here: by roster instead of by lever kind) silently changes which of
  two equal-cost options wins. Keep the old order as the first key and add the new one after it,
  and pin the tie in a test.

## Counting fixed ids undercounts single-instance code (2026-10-15)

- `ids::ASSET_*` lookups are only the visible half of "one asset of each kind". The other half
  names no id: `asset_configs.iter().find_map(downcast_ref::<Kind>)`, a single state field that
  belongs to one asset (a smoothing state, an anchor timestamp), a site-level profile section that
  describes one device, a broadcast tick input. Before estimating a multi-instance change, grep for
  `find_map(|cfg| cfg.as_any().downcast_ref` and for per-kind singular fields, not only for ids.
- A test-fixture `as` cast to a library result type hides drift in the data it carries; a typed
  helper (`fn result(data: WireType)`) keeps the fixture checked against the generated type.

- **A required trait method finds the implementors that are not what the trait says** (asset-kind,
  2026-10-16). Making `Asset::kind()` required, with no default, exposed `Grid`: it implemented
  `Asset` only by inheriting panicking defaults, and no code used it through the trait. Prefer a
  required method over an `unimplemented!()` default: the compiler lists every type that has to
  answer, and a type with no answer is a type that should not implement the trait.

## A golden that must hold on two CPUs cannot pin float bits or hash order (2026-10-16)

- The planner goldens passed on x86 and failed on Node3's aarch64, on `main` too. Three things
  depended on the CPU: the order `good_lp` hands terms to HiGHS (hashbrown iterates in another order
  with another SIMD width), the last digits of solved floats (relative 1.7e-12 on the same vertex),
  and any digest of those floats. Model coefficients are computed identically and stay bit-exact.
- Fix by kind, not by loosening: drop what only describes the CPU (the order digest), hash a
  solver's outputs rounded to 6 significant digits, compare printed floats to 1e-9 relative
  (`tests/golden_compare.rs`). Measure first: diff the goldens a second architecture regenerates and
  classify every difference before choosing a tolerance.
- Rounding before hashing flips when a value sits next to a rounding boundary: about 1e-5 per value
  at 6 digits with 1e-12 noise. Verify the regenerated golden on both architectures, once.

## Detached in WSL is not detached from Windows (2026-10-16)

- `setsid nohup` inside WSL does not outlive the VM: with no `wsl.exe` client attached WSL shuts
  its VM down and `/tmp` (logs, the WSL lock file) goes with it. Three cargo runs were lost to this
  on 2026-10-15 before a hidden `Start-Process wsl.exe` (outside Claude Code's process tree, which a
  low-memory reaper kills) kept them alive. Put the cargo target on WSL's ext4 (`/mnt/c` fails with
  `failed to remove temporary directory: Permission denied` as Windows briefly holds fresh files) and
  logs on the Windows side.

## One merge queue beats re-testing after every move of main (2026-10-16)

- One branch needed five full suite runs in 10 hours; only one failure was real. The other four
  were `main` moving under a tested branch. A runner that rebases first, tests that commit and is
  the only thing moving `main` makes the number of runs per branch one, at the price of queueing.

## A check that runs inside a runner is tested inside the runner's environment (2026-10-17)

- `ci/test_handoff` passed in two interactive shells and failed on its first run under the runner, which
  exports `BOARD_NO_MAIN=1`. A script that drives another script must not depend on the caller's
  environment: unset what the runner sets, and reproduce a new CI step with the runner's exports
  (`BOARD_NO_MAIN=1 bash scripts/ci/<test>.sh`) before installing it.

## A fixture that sets a value the code no longer reads tests nothing (2026-10-17)

- The `import_and_export_slack` plan and model goldens were meant to exercise the solver's slack
  variables with a 1 kW import / 0.5 kW export squeeze. Since GB-48 the planner reads limits from the
  schedule, but the fixture still set them on the folded `OadrCapacityState`, so for weeks the scenario
  squeezed nothing and the goldens recorded an ordinary plan. Moving the fixture onto the schedule
  changed that one scenario (and only it) in both goldens, as it should. When a read moves, move every
  fixture that feeds it in the same change, and make a test fail if one is missed: here the planner
  now has no such field, so a stale fixture no longer compiles.
- "In force now" stored at the last poll is a second copy of an answer the schedule already gives.
  Each reader now asks the schedule at its own time, so a boundary is crossed on the next tick, not
  the next poll; deleting the stored copy was what exposed the third stand-in implementation (the
  grid asset recorded no injected limit while the arbiter enforced it).

## Before fixing what a model may choose, check every hard row that reads it (R-94, 2026-10-13)

- Pinning the heater off for a thermostat latch is physics, but the MILP also held a hard
  deadline row on the same tank: a target above the coast turned a correct pin into an infeasible
  site solve. Fixing variables is only safe once every hard constraint reading them has a way to
  give: here a priced shortfall slack, the shape R-93 gave the EV.
- A new slack is a new column in every solve that warm-starts: seed it, or phase 2 starts from an
  infeasible point (the R-97 `u_bat` lesson).
- Replaying a live rule for a forecast runs it through states the live tests never combined. The
  thermostat forecast found that Absorb armed the comfort-ceiling latch and so could never heat
  past `temp_max_c` from below; its unit test only ever started above it.

## An input relative to "now" belongs at the boundary, and the stored form stays absolute (2026-10-17)

- A comfort curve is stored in absolute state of charge, but "I will pay EUR 2 to reach 60 %" is relative to
  the charge now. The conversion therefore lives at the route (`comfort_spend.rs`), the store and the
  planner never see a relative value, and the card re-derives the totals from the stored curve each time it
  reads, so the view cannot disagree with what the planner prices. The cost is that the same totals mean
  something else once the charge moves, and the card says what it counted from.
- A piecewise-linear store cannot hold a step. Writing a constant interval as two points a hair apart
  costs cents; checking it over the real asset's bands (not a restated walk) is what made that a
  measured number. Test a round trip through the owner of the integral, and bound the band count, since
  every band is a solver variable (R-97).
- Two things that look alike were not: `budget_eur` is a hard per-session ceiling in the MILP, a curve's
  maximum cost is the area under it. Naming the field after the UI label (`cumulative_max_cost_eur`) kept
  the two apart.

  (`BOARD_NO_MAIN=1 bash ci/<test>.sh`) before installing it.

## A CI that moves its own scripts needs a manual cutover (2026-10-17)

The runner installed on the CI host tests a branch with the previous version of itself. A change that moves what
that version calls (here `scripts/audit_*.py` to `ci/audits/`) is red under it, and once merged it turns every
later ticket red until the new runner is installed. Do the cutover by hand with an empty queue and the timer
stopped: merge, install, start the timer; keep the previous installed tree (`ci.old`) for rollback.

## A skip rule must name what a path cannot affect (2026-10-17)

Suite selection fails safe only if every rule is "this path cannot reach that suite" and the last rule runs
everything. The first draft of the goal ("UI-only skips E2E") was a rule about what a path *usually* affects,
and the code said otherwise: E2E builds both UIs and drives them. Read the compose files and Dockerfiles
(what each suite copies and builds) before writing a rule, and keep a scheduled full run of `main` to catch the
rule that was wrong anyway.

## A limit that every case reaches is not a warning (tariff editor, 2026-10-18)

A cap that is always hit tells the reader nothing, and warning on it trains them to ignore the one case
where it matters. The receivers' 2000-interval expansion cap is reached by every `P9999Y` series (2000
hourly intervals is 83 days), so "the expansion hit the cap" fired for the seeded tariff. The condition
that is a fault is "the cap stopped the expansion *inside the window the reader asked about*". Write the
warning against what the reader would miss, and let the first test of the happy path try it.

## Find out what the instrument can see before designing the view on it (fleet plan feed, 2026-10-18)

A "before/after" panel was designed on the assumption that the VTN could read the fleet's plans. It could
read actual power and per-event reactions; the plan topic had been reserved in an early design and
published by nobody. The first task of the change was a search for where the data lives, and it turned a
UI task into a VEN + BFF + UI feature, with the decision (build the feed or settle for telemetry) put to
the user before any code. When a view needs data, trace it to its producer first; a spec that says "read
the plan" is not evidence that anyone sends it.

## A drawing layer's component type must not change between renders (tariff editor, 2026-10-18)

A recharts `<Customized component={(props) => <Layer .../>}>` builds a new function every render, which
React treats as a new component type: the layer unmounts and remounts on every update and loses its
state, here the drag in progress. Pass a module-level component and give it its data as props. The same
holds for any overlay that keeps local state while its parent re-renders at pointer speed.

## Make the shared function public before writing a second one (tariff editor, 2026-10-18)

An editor needs "when does interval i run" for events it did not write (intervals may omit a start or a
duration). The easy path is a TypeScript port; the GB-48 path is making the Rust function the editor
needs `pub` and asking the server. The same applies to a table: `event_quantity_of` was a `match`, so
nothing could list the types without a second list; turning it into a public table that the function reads
meant the registry endpoint cost no new data. Look at what the shared function hides before copying it.

## A pass that starts from the base every tick must allocate open-loop (2026-10-16)

- The arbiter's lever loop corrects closed-loop: a lever is credited with what its asset draws
  **this tick**. That is right for deviation correction, which carries its last command forward,
  and wrong for a pass that rebuilds every command from the asset's default each tick: a charger
  whose command lands one tick late is credited 0, its share goes to the next lever, and on the
  next balanced tick its command is reset, so it toggles. Such a pass commands each asset what it
  should draw once the command lands, from this tick's balance (as `apply_ev_lever_opportunistic`
  always did); the same balance then gives the same commands every tick, and a test pins that.

## A golden over floating sums of a HashMap compares decisions, not bits (2026-10-16)

- A bit-exact tick golden failed against itself on the next run: `projected_net_kw` sums over a
  `HashMap`, whose iteration order changes per process, so the last bit of a sum moves. Compare at
  a stated tolerance (1e-9 kW here) and say why in the golden's header; run it in three separate
  processes before trusting it.

## A limit judged on this tick releases a lagging actuator it has just cut (2026-10-17)

- The limit pass projected import with each asset's power **this tick**. For the EV charger,
  which applies a command a tick late, that is the previous command: once the pass had cut it, the
  next tick read "within the limit" and let the full command through, which landed a tick later
  above the limit. Import alternated 7.5 / 2.9 kW against 3 kW. A pass that enforces a limit
  must also check where its commands **land** (`limit::hold_where_commands_land`); this tick's
  part is the bridge's.
- It hides at 1 s ticks (one tick in two over the limit looks like noise) and shows at once in a
  forecast with 30-minute slots that runs the same decision. Stepping the live decision at a
  coarse step is a cheap test for any controller with a lagging actuator.

## An MQTT client's packet limit is part of the channel's contract (2026-10-17)

- rumqttc caps packets at 10 KiB in both directions by default. Telemetry fitted, so the limit
  was invisible until a leaf carried a whole plan (hundreds of kB): the sender fails such a
  publish inside its event loop and drops the connection, re-sends on reconnect and fails again,
  and a receiver at the default drops the connection that carries every publisher. Nothing
  reports it as "too big" anywhere a fleet view would show.
- Size the limit to the largest leaf, set it on every client of the channel from one constant
  (`lab_core::fleet_channel::MAX_PACKET_BYTES`), and pin it with a test that a realistic body
  exceeds the library default.

## A cached image layer plus a shared cargo target volume compiles the wrong source (2026-10-17)

- Cargo decides whether a path crate is fresh by file times. Docker's layer cache matches COPY by
  content, not times, so a cached layer brings back the times of the build that first made it.
  Once another branch has compiled a different version into the shared `target` volume, those
  sources look older than its artifacts and cargo reuses them: the CI runner checked 051 against
  main's `lab-core` and reported modules missing that the tested commit contains.
- Stamp the sources where the compiler runs: in the harness images' `ENTRYPOINT`
  (`tests/Dockerfile.ven-unit-test`, `tests/Dockerfile.ven-coverage`), and inside the `RUN` that
  builds with a `target` cache mount (`VEN/Dockerfile`, `VTN/bff/Dockerfile`). A separate
  `RUN touch` layer does not help: the cache replays it with the old times. The tell is a log with
  no `Checking <crate>` / `Compiling <crate>` line for a crate whose source changed.

## A scenario that waits for an asset to move must make it move (2026-10-18)

- The test VEN's PV follows the real sun, so "wait until the battery shows in `/ledger`" passed
  by day (PV moved it at once) and failed before sunrise (after a restart, the plan left it idle
  for the rest of the suite). If a scenario needs an asset to move, a step of the scenario must
  cause it: an inject, a load step, an objective that dispatches it. Whatever the plan or the
  weather happens to do at that hour is not a cause.
- A released `pv_irradiance` inject leaves a decaying `irradiance_offset` that the PV asset adds
  to whichever source wins, a published measurement included (`assets/pv.rs`, `step_inner`), and
  with a time constant of about 47 minutes it outlives the scenario that released it. A scenario
  that reads PV from a measurement starts with "the VEN-1 pv irradiance offset is flushed to
  zero": not injecting irradiance itself is not enough, since an earlier feature's midday "no PV"
  turned a published 5 kW into 0.3 kW. A failure that comes and goes with the hour of the run is
  the tell.

## Two branches can build one concept twice; the rebase is where it is caught (2026-10-18)

- 051 and 053 both put the adopted plan on the fleet channel's `plan` leaf and both summed a fleet
  forecast, from different sources, in branches that never saw each other. Git reported it as a few
  text conflicts; the real conflict was two implementations of "what the fleet intends".
- When a rebase conflicts in a shared surface (a topic leaf, a port method, a route family), read
  what the other side built before resolving lines: two methods of one name on one trait, or two
  publishers of one topic, is a design question, not a merge. Keep the merged, tested one and
  widen it for the second caller; delete the copy.
- Before building a cross-cutting producer (a topic, a store, a BFF sum), look at the open
  `openspec/changes/` and the branches in CI for the same noun.

## An upserted object is newer by its modification time, not by a new id (2026-10-18)

- The ad hoc `USAGE_FORECAST` scenario waited for a report id it had not seen before. The VEN
  upserts one report per obligation (`upsert_report` reuses the id it learned), so a newer forecast
  is the same id with a later `modificationDateTime`: the step could never pass, on any run.
- A scenario that waits for "a newer X" first asks how X is written. For anything the VEN upserts
  (reports, its VEN object), compare the VTN's `modificationDateTime` per id.
- Scenarios in one feature share a VEN. A step that asserts "the objective changed" must anchor
  on the instant of its own command, or the release an earlier scenario's cleanup sent a moment
  before passes for it.

## A fixture for another tool's output must be a copy of that output (2026-10-19)

- `tests/test_retry_failed.sh` fed the retry a hand-written rerun file; behave's real one starts
  with a comment header, which the retry ran as a scenario, so no flaky run was ever cleared and the
  test stayed green throughout. Write such a fixture from what the tool actually produced (here, a
  rerun file copied from a CI log), and run the test somewhere: nothing ran this one.

## A setting is in force when its effect is, not when it is accepted (2026-10-19)

- `PUT /plan/objective` answers 204 at once; the tick changes dispatch only after a replan under
  the new objective is adopted, which can take a minute on a loaded host. A scenario that sets
  something as a precondition waits for the state that applies it (here the adopted plan's
  objective), not for the request to be accepted.
- When a poll times out, read what it last saw before raising the timeout: UC-11c's last result
  showed a battery that had not moved at all, not one that moved late.

## A script that SSHes inside a `bash -s` session eats its own script; background jobs outlive `kill` of their parent (CI lanes, 2026-10-18)

Run as `ssh host "bash -s" < script`, every `ssh` in the script that has no `-n` reads the rest of the script as its
stdin, so the script silently stops after the first remote call. Three more traps from the same piece of work:
`kill -0 $pid` is true for a finished job that was not `wait`ed for, so use a done-file; killing the subshell of a
`( while sleep N; do ...; done ) &` heartbeat leaves its `sleep` running and holding the caller's pipe (a test piped
through `tail` hung for the full N seconds); and a lane that tidies the shared checkout while another lane still runs a
script from it can corrupt that script, since bash reads scripts incrementally. Tidy containers per lane, the tree
once at the end.

## Match a test runner's verdict lines through its colour codes (CI lanes, 2026-10-19)

`run_all_tests.sh` prints `ESC[0;32mPASS ESC[0m  <suite>`, so a `grep 'PASS  '` never matches and every passing suite looked like an
infrastructure failure. The stubs wrote plain `PASS  ` lines, which is why the unit tests were green: a stub must emit
the real tool's bytes. `LANE_PASS_RE` in `ci/lanes.sh` allows the colour code, and `ci/test_lanes.sh` writes coloured lines.
A first cold build of the Rust suite on a host takes tens of minutes against about two warm: judge a lane's speed on a
second run.

A recharts `YAxis` `unit` is appended to every tick text, after the `tickFormatter`: an axis that formats its own
ticks with a unit ("150 kW") and also declares `unit` prints it twice. `TimeSeriesChart` drops `unit` when a
`tickFormatter` is declared. A value read back from the VTN is its stored form, not what was sent: compare an
ISO duration by its parsed parts (`P9999Y` comes back as `P9999Y0M0DT0H0M0S`).
To see what a change did to the fleet, read the plans as accumulated energy, not as power: each VEN's plan shows
its effect the moment that VEN has replanned, and the running totals separate long before the hours they
cover have happened. Compare the same fleet under two conditions in turn, over the window both plans cover;
two groups of VENs confound the condition with each VEN's assets.

## A baseline must serve the same demand as what it is compared with (opportunistic fleet run, 2026-10-21)

The opportunistic fleet showed 36 % less planned import than the planners, and it was true: its EVs were never
charged, because the rule gave them surplus only and they are plugged in at night. Energy compared without the service it
bought rewards the controller that serves less. Put a service level (state of charge at departure, unserved energy)
beside any energy or cost figure, and check that a baseline's requests are honoured as stated (ASAP now, BY_DEADLINE by
its deadline) before reading its saving. A latest-start rule keeps itself started when its margin is additive, because
the time to target falls with the clock while the asset runs; a proportional margin grows the slack and stops it.

## Judge an objective by what was delivered and what it left in the stores (fleet-service-level, 2026-10-23)

Energy and cost say what an objective spent, not what it bought. Two quantities, both declared by the asset that
owns the need, make a comparison fair: the energy its owner is missing (a level, summed over its *increases*, so a
departure, a comfort breach and a missed deadline are one rule and a dropped sample cannot hide a step) and the
change in what its stores hold (a difference, so each asset's reference point cancels). An asset that cannot
know when something is due (a deadline needs the clock) latches it from the tick, not from a bare state.

A number that means "none" (`f64::MAX` for "no limit") is a quantity to every reader that forgets to ignore it: a
recorder cannot store it as a float, a sum treats it as kW, and the one reader that did not know answered 502. The
asset that has no value leaves the field out (`Asset::publishes_setpoint`), and a test walks the whole snapshot for any
number beyond 1e300 so the next sentinel fails there instead of in a consumer. A value nobody reads is the likeliest
place for one to hide: the grid snapshot's two limits were a duplicate of the capacity picture.

## A tariff drawn next to a result must be the one the actors acted on (fleet-tariff-groups, 2026-10-30)

The Fleet page drew the tariff beside the fleet power curve. With five targeted tariffs it drew the largest group's
bands plus the event those bands overrode, because the feed listed every event that targeted a VEN and the UI folded
VENs to "the majority's tariff". The result looked unexplained and the displayed cause was wrong. Rank overlapping
events with the one function the VEN uses (`lab_core::event_priority::resolve`), show every distinct tariff with its
VENs, and say what the page cannot know (the tariff as it was at a past time, GB-66). A derived display that
re-implements the actor's rule, or hides the cases that do not fit its single-answer assumption, is wrong at the
moment the experiment gets interesting.

## Edit scripts in a shell heredoc: escapes and encodings (2026-10-30)

A Python edit passed through a shell heredoc turned `\b` in a regex into a backspace byte (the audit rule then
matched nothing, silently), and `open(path, "w")` with the default Windows encoding raised after truncating the file
to zero bytes. Write both ways with explicit `encoding="utf-8"` and `newline=""`, build special characters from
`chr`/`bytes` values, and prove a new audit rule by planting a violation and watching it fail.

## A Mermaid parse error points at the node after the broken one; check with the real parser (module graph, 2026-10-21)

The preview reported "Parse error on line 65 ... got 'STR'" at a harmless `RPTWIN` / `BLOG` node. The cause was the
node before it: a label cut off mid-line with no closing `"]` (twice, `C_MILP` and `APPCTX`, committed that way for
months), so the parser only noticed at the next node after the `end`. Separate traps in the same file: `&lt;` and `&gt;`
in a label are read as a statement-ending `;` by Mermaid and, once replaced by `#lt;`, parsed but made the preview
render both diagrams and then blank them; write such a label in plain words ("BoundedLog of T"). A link label that
holds parentheses needs the `-.->|"text"|` form. Do not guess from the reported line: install `mermaid` plus `jsdom` in a scratch
directory and call `mermaid.parse(text)` on the diagram block; it reproduced the preview's error exactly and showed each
fix in seconds. To confirm a preview picks up edits at all, add a deliberate error line first.

## An edit in place keeps the id and the count: identify an object by its version (event poll, 2026-11-01)

The VEN decided "this event is new" by its id and "the tariff changed" by the number of intervals. A `PUT` that
rewrote every price kept both, so the VEN did not replan and the operator watched a tariff the plan was not following.
The VTN stamps `modificationDateTime` on every update precisely so that a reader can tell versions apart. Key the known
objects on `(id, version)`, trace the new version as an arrival, and let one definition of "new" feed the trace, the
history and the replan; compare derived values (as capacity already was) only where no version is sent.

## `serde_json` rounds floats on parse unless `float_roundtrip` is on (lab-forecaster, 2026-11-05)

A forecast series serialised and parsed again differed in the last digit of some values. By default `serde_json` parses
floats with a fast, not always exact algorithm. A payload two programs must agree on to the bit (the forecaster's series and
the VEN's own computation) needs `serde_json = { features = ["float_roundtrip"] }` in the crate that parses it.

## A background job in a low-memory session can be reaped; check free RAM before it starts (lab-forecaster, 2026-11-04)

The system stopped a background cargo job because the laptop was critically low on memory. The tool said not to restart it on
its own. Check free memory (`Get-CimInstance Win32_OperatingSystem`), start the build only above about 1 GB, and keep the
shell command to a few minutes so a reap loses little.

## Run one BDD feature on a host with a small harness, not the whole stack (lab-forecaster, 2026-11-05)

`features/environment.py` waits for the VTN and every VEN, so a focused run of one feature starts the whole stack. For a
feature that needs only the broker and one container, bring those two services up in their own compose project, copy the
feature, its steps, the helper steps it reuses and `helpers/` into a temp `features/` tree beside an empty `environment.py`,
and run behave in a throwaway `python` container on that project's network. The full suite stays the runner's job.

## A new top-level directory needs a sparse-checkout add on every host and on Node3 before the first hand-off (lab-forecaster, 2026-11-05)

The first hand-off of the `lab-forecast` crate failed at the unit-test image build: `COPY lab-forecast/` found nothing, because
Node3's checkout is sparse and did not list it. All audits had passed, so the failure looked like a code problem for a
minute. When a change adds a top-level directory a Dockerfile copies, run `git sparse-checkout add <dir>` on Node1, Node2 and
Node3 first (Node3's list is also in `ci/install.sh`).

## A retained message makes "nothing was published" scenarios order-dependent (lab-forecaster, 2026-11-06)

A forecast the producer published earlier stays on the broker and stays valid for its whole `valid_until`. A consumer switched on
in a shared E2E VEN then sees it in scenarios that assume the fallback ("no forecast", "stale forecast"). Give the consumer its
own test VEN, or clear the retained topic first, instead of adding the consumer to the shared one.

## When a refactor moves a duplicated block out of a cluster, the audit sees the cluster under a new name (2026-11-06)

`audit_duplication.py` keys a cluster by the set of files that share a window. Taking one file out of a four-file cluster makes the
same windows a three-file cluster, which the baseline counts as growth. If the totals went down, re-record with `--update` and say
so in the commit message; if not, the change added a copy.

## Read the end of a huge docker log with `tail -c` on its LogPath, never `docker logs --since` (2026-11-07)

`docker logs --since/--until` scans the whole json-file log; on a 123 GB log that loads the Pi. `docker inspect --format
'{{.LogPath}}' <c>` then `sudo tail -c 3500 <path>` reads only the end. And give every service log rotation in compose: a
json-file driver without options keeps one file for the container's life.


The rust-vtn lane (openleadr-rs build and tests) on Node2 coincided with two Node2 reboots (2026-11-07, 06:36 and 10:38 CET), each
mid-compile. Probable cause, not proven (no persistent journal): a 4-job cargo build next to the Lab fleet starves the Pi past
systemd's 1-minute hardware watchdog. The test image now builds with `CARGO_BUILD_JOBS=2` and runs niced. A dead ssh session also
left the runner waiting ~2 h; an ssh keepalive and per-suite timeout in the lane call are still open (shared runner, ask first).

## behave binds a step by its keyword; a consumer that keeps the last valid message is not reset by clearing the topic (lab-forecaster close-out, 2026-11-17)

An `And` line takes the keyword of the line before it, and behave only matches a step registered for that keyword: `Given ...`
followed by `And <a @then step>` is an undefined step. Write the scenario with the keyword the step is registered under (Given /
Then / When / Then is fine), or register a step meant for any position with `@step`.

A consumer that keeps its last valid message when a new one is refused (the VEN's forecast feed) is not reset by an empty retained
publish: the empty message is refused too, and the old payload stays. An E2E scenario on such a consumer sets up the state it asserts
on (publish a valid message first) instead of relying on cleanup.

## Events a scenario compares must share one start time, not each take `now` cut to seconds (GB-64 flake, 2026-12-10)

`fleet_tariff_groups.feature` failed about one run in three since October: each PRICE event took `now - 5 min`, formatted to whole
seconds. Two POSTs either side of a second boundary gave starts one second apart. For that second the outranked event was the only
one for the target VEN, and the BFF rightly showed its band. When a test asserts which of several events wins an overlap, compute
the instant once per scenario and give it to every event. A flake that passes on the runner's retry is still a bug: compare its
status across `/srv/ci/archive/*/full.log` on Node3 to see how often it fails.

## A supplier's value: instant or mean, and over which interval (T-OL-03 fix, 2026-12-12)

- **Check the meaning of a forecast value against the supplier's own data before modelling it.** The doc said SRF's
  three-hour irradiance was "the value at the timestamp". The raw answer showed it equals the hourly value at the same stamp,
  which is the mean over the hour before. The model used the period-end instant instead, and its dusk ratios blew up.
  Two minutes of comparing `hours` against `three_hours` in the example JSON would have shown it.
- **Divide a mean by the mean of the reference over the same interval.** A clear-sky index from an hour-mean GHI over an
  instant clear sky is fine at midday and wrong by multiples near sunrise and sunset. Those hours are exactly where a
  three-hour series puts much of its weight.
- **Pin a derived model to the model it extends on real data.** `far_pv_series_matches_the_hourly_model_on_a_real_day`
  runs both PV models on the same real day and compares their energy. Synthetic clear-sky fixtures passed for both the
  wrong and the right reading of the data.

## The audits need the same one-concept rule as the code (smell sweep, 2026-12-16)

Three audits each decided "is this test code" in their own way, and each copy was wrong somewhere. One cut the file at the
first `#[cfg(test)]` and so never saw a 157-line function placed after a test helper. Another, given a bodiless
`#[cfg(test)] mod tests;`, skipped ahead to the next `{` and dropped a production item. A third missed `tests.rs` and
measured a test module as production. A ratchet built on such a rule protects only what it can see, and its numbers look
authoritative. Shared rules of the audits live in `ci/audits/rust_source.py`, with tests, and a new audit reads code
through it.

## rumqttc's `publish().await` waits while the broker is away; a caller that must not stall uses `try_publish` (R-147, 2026-12-19)

The event loop drains the client's request queue only while it is connected. With the broker down the queue
(capacity 32 here) fills, and from then on every `AsyncClient::publish(...).await` waits for a slot, i.e. until the
broker returns. The VEN's sim tick awaited the telemetry publish and would have stopped about 32 samples (2.7 min)
into a broker outage. `try_publish` returns an error instead; a sample replaced seconds later can be dropped. Await
`publish` only on a task of its own whose pause harms nothing (the trace and plan bridges). Test:
`fleet_telemetry::tests::telemetry_publish_does_not_wait_while_the_broker_is_unreachable`.

## A test that waits for an edge reads its baseline before the action that raises it (2026-12-20)

`wait_for_new_notification` took its "what is new" baseline when the first wait step ran. An action that raises its
edge quickly (an inject that starts and clears a correction within seconds) then raised it into the baseline, and
the wait timed out on a feed that held the very notification it waited for: a false failure that passes on retry,
so it looks like load. The baseline belongs before the scenario's first step (`before_scenario`), not at the wait.

## A cleanup's `down -v` deletes the named volumes, caches included (R-160, 2026-12-20)

`docker compose down -v` removes every named volume of the project, not only the data a test must not reuse. The CI
lane cleanup (`lane_tidy_script` in `ci/lanes.sh`) ran it on the openleadr cargo-test stack after every ticket,
deleting its `cargo-registry`, `cargo-git` and `cargo-target` volumes, so each `rust-vtn` run on a lane host compiled
291 crates cold (about 55 min instead of about 2). The build log showed it plainly: the images all `CACHED`, then
`Volume openadr-cargo-test_cargo-target Created`. Tear a stack down with `-v` only when its volumes hold state; a
stack whose volumes are caches is torn down without it. Test: `ci/test_lanes.sh`, section `lane_tidy_script`.

## rustc can panic while reporting a missing serde bound; read the first error with `--no-run` (061, 2026-12-24)

A struct deriving `Deserialize` held a field whose type derived only `Serialize`. rustc 1.95 crashed in the
type check of the generated `visit_map` ("the compiler unexpectedly panicked") instead of printing the E0277,
and the tail of the log showed only the panic. `cargo test --no-run` with the output searched for the first
`error[` gave the real errors. When a derive panics the compiler, look first for a field type missing the
same derive.

## Postgres refuses a bound parameter the statement does not use (061, 2026-12-24)

One `sqlx` call shared between two SQL texts bound three parameters to an `INSERT` that read only `$1`
and `$2`. Postgres answers "bind message supplies 3 parameters, but prepared statement requires 2". Bind a
parameter only on the branch whose SQL reads it (`steering_target::save`). No unit test catches this
without a database. `steering_sql_tests.rs` runs the steering queries against a throwaway Postgres for
exactly this.

## "Replanned since the change" needs the VEN's own "seen", not the plan's time (061, 2026-12-24)

A VEN replans on its own schedule, so a plan adopted after a publish may still predate the VEN's poll of
the event: it cannot have priced it. Counting by plan time alone called a comparison settled too early. A
VEN counts once the plan it works to was adopted after its first `OpenAdrArrived` trace of the event since
the change. A version edited in place is traced again, so this also holds for the advisor's in-place updates
(`replan_progress.rs`).


## A time limit measures one thing (GB-77, 2026-12-26)

The suites' hang guard counted the image build and the tests under one clock. It was set from a run
with a cold build, so it looked generous, until a lockfile update made the build alone longer than the
limit and the suite went red with no test run, twice. A limit meant to catch a hung test must start
when the tests start; the build gets a limit of its own (`ci/lanes.sh`: `suite_build_timeout_s`, then
`suite_timeout_s`).

## A feed can change under a fitted model; test the system without the feed first (PV fit, 2026-12-27)

The fitted PV model over-forecast 2026 by about 230 W on average, which looked like panel ageing or
soiling. It was the weather feed: for hours with the same sunshine minutes, SRF's irradiance rose
about 26 % from around 2026-01, while the measured PV in those hours rose about 10 %. The test that
settled it used no SRF at all: the clear-sky envelope (95th percentile of measured PV over the
clear-sky plane-of-array irradiance, per month) stayed flat from 2025 to 2026. A model fitted to a
feed is fitted to that feed's current product, so it trains on a rolling window (12 months beat all
history and 6 months), not on everything ever stored.

## An InfluxDB filter must name every tag of the series, or `keep()` merges two series (PV fit, 2026-12-27)

The outside-temperature query filtered on node, quantity and signal; a second, sparse series with the
same three tags but another source came along. After `keep(columns: ["_time", "_value"])` both tables
land in one CSV with the same columns and the reader took the first value per hour, sometimes the
wrong one. Filter on every identifying tag (here also `x_source` and `z_api`), and read the annotated
CSV block by block: each table has its own header, and the column sets can differ.

## A missing reading is an outage unless the source is known to stay silent (PV fit, 2026-12-27)

The inverter reports nothing at night, so a missing hour was read as 0 W. On two bright days it
stopped reporting at midday, and those hours counted as the model's worst errors. A bright hour
(forecast GHI > 50 W/m2) with no reading at all is now an outage and is dropped; only dim hours count
as 0.

## Never round the values a numerical fit evaluates (pv-weather-2, 2026-12-27)

The first fit through the Rust model left three constants exactly at their start values. The function
that built the profile block for the model rounded each constant to 3-4 digits, so the fit's
finite-difference steps (relative 1e-3, i.e. 0.0003 on a transmittance of 0.3) were rounded away and
those constants had a zero gradient; the fit still "converged", 1.7 % worse. Round only what is printed
or committed; a parameter that ends exactly where it started is the sign.

## ts-rs `#[ts(type = "...")]` hides the dependency; `#[ts(as = "...")]` keeps it (pv-weather-2, 2026-12-27)

A 72-element array needs a custom serializer (serde stops at 32) and a TS override. `#[ts(type =
"HorizonBand[]")]` emitted the right type text but no import and no `HorizonBand.ts`, so the
generated UI type referred to a type that did not exist; the Rust-side "generated types are current"
test passes either way, only `tsc` notices. `#[ts(as = "Vec<HorizonBand>")]` exports and imports it.

## A flaky test's fix must prove the hypothesis, not only pass once (fleet cockpit, 2026-12-28)

"A capped target keeps the plan's energy below the cap" failed once in CI and passed on its retry.
I guessed a replan race between the step's plan read and the BFF's, made the step retry until the plan
read the same before and after, and the next CI run failed the same way with the plan held still. The
real cause was the test's own premise: a cap below the plan's mean cannot keep the energy (the use case
already said so), and ven-1's plan sometimes sits near its peak for most hours. Before fixing a flaky
check, print the numbers it compares and the quantities they come from (here the energy above the cap
and the room below it), so the failure itself confirms or refutes the cause.

## An empty chart that is "correct" can still answer the wrong question (fleet cockpit, 2026-12-29)

The cockpit said "No tariff is announced to the fleet for the next 48 hours", which was true: the VTN
held only September events. But the operator's question was "what prices is the fleet planning
with?", and every VEN was answering it in each plan slot (its stale-rate fill-in). When a surface
shows only what was sent, check whether the receiver's own interpretation is published somewhere
(here the plan slots) and draw it beside, labelled as assumed. The same review found a workbench
draft seeded from a September daily event: a repetition expands from its first interval, so an old
start uses up the receivers' 2000-interval cap before the window the operator is looking at.

On this laptop Python's default file encoding is cp1252. An edit script that writes non-ASCII text
must pass `encoding="utf-8"` (or run as `python -X utf8`), or rustc refuses the file.

## Before adding a lab-side store, look for the protocol field that already is one (070-steering-groups, 2026-12-29)

VEN groups looked like they needed a table and a membership API. OpenADR 3.1 already has them: the
business logic grants a VEN object targets, and the VTN matches events against them. A tag is
therefore one more target, with no store of the lab's own, and a VEN tagged later is reached without
republishing. The cost was elsewhere: every place that had read "target" as "VEN name" was wrong once
tags existed:
- three BFF readers;
- the UI helper;
- and the seed script, which reset every VEN's targets on each run.

Grep the concept's readers, not only its writers, before giving an existing field a wider meaning.

## A recorder that keeps every version needs retention and an index on its lookup from day one

`reports_received` stored a row per report version with no retention. A VEN re-PUTs a growing report,
so one report collected 115,100 versions, and the table grew to 8.7 GB. The per-poll "newest version"
lookup ordered by a cast (`modification_date_time::timestamptz`), which no index serves. Each lookup
sorted every version: 6–19 s, and the whole database slowed with it, so pages that never read the
table were slow too. When a table gains a row per poll, give it a retention rule and an index that
matches its lookup, and check that the lookup's `ORDER BY` is on an indexed column, not an expression
over one. Measure with the real data (`\timing` in psql) before guessing which query is slow:
`pg_stat_user_tables` said 115,000 rows when there were 3.5 million. A bound the planner cannot see does not use
an index either: a time cut computed in a CTE and joined in scanned the whole raw table (16 s), while
the same cut read first and bound as a parameter used the index (39 ms). Check new queries with
`EXPLAIN ANALYZE` on the real data.

## "Empty means all" needs a guard wherever the list is computed, not typed

The VEN scope helpers read an empty list as the whole fleet, which is right for a scope the operator
chose. Fed a list the code computed ("the VENs not yet covered"), an empty result silently meant every
VEN again, and "Load current…" offered the fleet twice. Where a list is derived, test the empty case
before passing it to a helper with the empty-means-all rule, or give the helper an explicit "all".

## A per-hour feedback loop cannot steer a fleet of 48-hour planners

The steering advisor nudged each hour's price by its own gap and measured again. Every VEN plans all
48 hours at once and the VENs react alike, so a price raised in one hour moved load into its
neighbours and the next round chased it: two live runs made every plan worse. Steering a fleet of
optimisers needs an optimiser that sees the whole horizon (or a person reading the before and after),
not an hour-by-hour controller.

## A recharts `<Customized>` layer is rebuilt when anything is added in front of it

recharts 2 renders a `<Customized>` child with the key `recharts-customized-<index>`, its position among
the chart's flattened children, and overrides any key the caller gives it. A series, a reference band
or a selection shading added before it changes the index, so React mounts a new layer and its state
is gone. Keep interaction state (a drag) in the component that owns the chart, and follow the pointer
on the window rather than on an element the rebuild replaces.

## A background line on a chart's axis must not set that axis's scale

A faint reference (a fleet limit, a cap) shares the axis of the series the chart is about, and recharts
widens a numeric domain to every value drawn on it unless the axis has `allowDataOverflow`. A limit
six times the plan flattened the plan to a few pixels. Fit the domain to the main series and clip the
references (`TimeSeriesAxisSpec.clip`).

## A cap on an unbounded expansion counts from where the reader looks, not from the declaration (GB-79, 2027-01-01)

A persistent tariff is declared once (`P9999Y`) and read forever. Capping its expansion at 2000
intervals from the first one made the cap a fixed date: 83 days after publication every VEN dropped
the tariff, silently, while the VTN still held it as valid. A cap that keeps an infinite series
finite must be anchored to the reader's window (skip whole repetitions before `from`, then count), so
it bounds the work per read and never the lifetime of the thing read. A test for such a cap needs a
declaration older than the cap; tests that start the series at "now" cannot see the bug.

## A query's error flag does not mean its data is gone (2027-01-01)

react-query keeps the last good `data` when a refetch fails and sets `isError` beside it. A component
that tests `isError` first replaces a perfectly good view with its "unavailable" text for as long as
one poll fails, which on a busy Pi is "sometimes" (the Steering page's progress bar and chart
vanished that way). Show the error state only when there is no data; a stale-but-present answer
stays on screen. The same `placeholderData: (previous) => previous` keeps a view while its key moves
(a new publish), and `isPlaceholderData` tells the component which parts of it to reset.

## An hour of a plan is every slot that overlaps it, weighted by the overlap (2027-01-01)

A VEN's plan starts at the minute it was made and uses 5-, 10- and 15-minute slots, so most slots
beyond the first tier cross an hour's edges. A per-hour reading that keeps only slots lying inside
the hour silently drops those hours; weight each slot by its overlap and require full coverage.

## Catch-up work that grows with the time since the last visit runs in the background, not in the request (2027-01-02)

The Steering page's published tiles caught up "every plan since the last visit" inside the page
request: 57 s after a quiet night on Node1, while two page loads did the same work side by side. A
periodic background pass behind one mutex bounds what a request can have to read; give every window
query on a timestamp an index on that column alone.
