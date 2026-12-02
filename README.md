# planner

Life OS service for **important dates** (`/dates`), **tasks** (`/tasks`) and the **calendar**
(`/calendar`). Org = workspace (ADR-0001): every member of the selected org sees its dates; members edit
what they created or are in charge of, owners/admins edit everything. The org must have the
`planner` module switched on (identity `IsModuleEnabled`, ADR-0002).

| | |
|---|---|
| HTTP | 9110 (`/health`) |
| gRPC | 50110 (`service.planner.PlannerService`, `protobuf/planner/planner.proto`) |
| Gateway | `/api/planner/...` |
| Tables | `planner_*` in the shared MySQL |

## Run

```bash
cp .env.example .env   # DATABASE_URL, IDENTITY_GRPC_URL
cargo run
cargo test             # unit tests; integration tests run when DATABASE_URL is set
cargo clippy --all-targets -- -D warnings
```

Needs the sibling checkouts `../protobuf` and `../libs`, like the other services.

| Env | Default | |
|---|---|---|
| `DATABASE_URL` | — | shared MySQL |
| `IDENTITY_GRPC_URL` | `http://127.0.0.1:50101` | org role + module switch |
| `GRPC_HOST` / `GRPC_PORT` | `127.0.0.1` / `50110` | |
| `HTTP_HOST` / `HTTP_PORT` | `127.0.0.1` / `9110` | |
| `NOTIFY_PUBLISH_ENABLED` | `false` | reminders + outbox drainer |
| `NOTIFICATION_GRPC_URL`, `INTERNAL_SERVICE_TOKEN` | — | required when publishing |
| `PLANNER_REMINDER_HOUR` | `7` | daily sweep, Asia/Ho_Chi_Minh |

## Dates

- **Solar** (`calendar: "solar"`): the original day; yearly ones keep the day and month, 29/02 →
  28/02 in common years. `years` counts from the original year (age, wedding years).
- **Lunar** (`calendar: "lunar"`): lunar day/month, year optional (0 = unknown, e.g. a giỗ).
  Day 30 in a 29-day month → day 29. Leap months (ADR-0004 §5): a regular-month date falls in
  the regular month; `leap_policy: "include_leap"` adds the leap month of the same number.
  A date born in a leap month uses that leap month when the year has one, the regular month
  otherwise.
- **Reminders**: `remind_days_before` (up to 5 values, 0–365). The sweep runs 30 s after start-up
  and daily; a reminder can go out up to 3 days late while the occurrence is still ahead.
  `planner_reminder_sent` makes each one go out once. They go to the person in charge, else the
  creator, if still a member.

## Tasks

- Views: **Inbox** (no project, no due date), **Today** (due today or overdue), **Upcoming**,
  a **project**, **Done** (last 100). Subtasks are one level deep and follow the parent's project.
- Due date with optional time (`HH:MM`, zone in `tz`, default Asia/Ho_Chi_Minh).
- **Repeat** `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n`, counted from the first due date
  (31/01 monthly → 28/02 → 31/03). Ticking a repeating task opens the next one — after both its
  due date and today — with its subtasks copied open; `next_task_id` makes that happen once even
  if it is reopened and ticked again.
- Any member may tick a task done or open (`completed_by` records who); editing and deleting
  follow ADR-0001 (own or in charge; owner/admin all). Deleting a project sends its tasks to the
  Inbox; deleting a task deletes its subtasks.
- Reminders on the due date (`remind_days_before`) go through the same daily sweep as dates.

## Calendar

- **Calendars** colour events; every org gets "Lịch chung" (default, not deletable) on first use.
  Deleting another calendar moves its events to the default one.
- **Events**: all-day (dates, end inclusive) or timed (`HH:MM` in `tz`), up to 90 days long;
  repeat with the task rule plus `repeat_until`. Editing a repeating event takes a scope:
  `all` (the series; moving its dates drops edited occurrences), `this` (stored in
  `planner_event_exceptions`, also used for cancelled ones) or `following` (the series is split:
  the old one ends the day before, a new one starts).
- **Agenda** (`GetAgenda`, ≤ 400 days): event occurrences, tasks with a due date, important-date
  occurrences. Money items (recurring transactions, loan payments) are added by the web from
  the budget services, read-only.
- **ICS feed**: `GET /api/planner/ics/{token}.ics`, no login. Tokens are 64 hex chars, stored as
  SHA-256, at most 10 per user and org, revocable; the feed answers 404 for a revoked token or
  when its owner left the org. Window: 30 days back, 365 ahead; done tasks are left out.

## Lunar calendar

`planner_lunar_months` (1900-01-31 … 2199-12) is generated and checked offline — see
[`tools/lunar/README.md`](tools/lunar/README.md). The service loads it into memory at start-up
and only looks dates up.
