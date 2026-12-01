# planner

Life OS service for **important dates** (`/dates`) and, in later phases, tasks and calendar
events. Org = workspace (ADR-0001): every member of the selected org sees its dates; members edit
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

## Lunar calendar

`planner_lunar_months` (1900-01-31 … 2199-12) is generated and checked offline — see
[`tools/lunar/README.md`](tools/lunar/README.md). The service loads it into memory at start-up
and only looks dates up.
