//! Planner against MySQL (plan M2 "done when": lunar giỗ for 5 years incl. leap years, one
//! reminder per occurrence across restarts, users outside the org get 404).
//! Needs `DATABASE_URL`; skipped without it. Runs the real migrations, including the lunar seed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{NaiveDate, TimeZone, Utc};
use planner::manager::biz::lunar::LunarCalendar;
use planner::manager::biz::PlannerBiz;
use planner::manager::client::{OrgDirectory, Role};
use planner::manager::repository::PlannerRepository;
use planner::pb::service::planner as pb;
use tonic::{Code, Status};

#[derive(Default)]
struct FakeOrgs {
    roles: Mutex<HashMap<(String, String), Role>>,
    off: Mutex<Vec<String>>,
}

impl FakeOrgs {
    fn set(&self, user: &str, org: &str, role: Role) {
        self.roles
            .lock()
            .unwrap()
            .insert((user.into(), org.into()), role);
    }
}

#[async_trait]
impl OrgDirectory for FakeOrgs {
    async fn role(&self, user_id: &str, org_id: &str) -> Result<Role, Status> {
        Ok(*self
            .roles
            .lock()
            .unwrap()
            .get(&(user_id.to_string(), org_id.to_string()))
            .unwrap_or(&Role::None))
    }
    async fn module_enabled(&self, org_id: &str, _module: &str) -> Result<bool, Status> {
        Ok(!self.off.lock().unwrap().iter().any(|o| o == org_id))
    }
}

struct Ctx {
    biz: PlannerBiz,
    orgs: Arc<FakeOrgs>,
    repo: PlannerRepository,
    org: String,
    owner: String,
    member: String,
    outsider: String,
}

/// Tests run in parallel: migrate (and seed) once before any of them reads the table.
///
/// The lock serialises the migration. `tokio::sync::OnceCell::get_or_init` does not:
/// every `#[tokio::test]` gets its own runtime, so several tests can enter the
/// initialiser at once and run `run_idempotent` concurrently. sqlx locking is off
/// in that helper, so two migrators race, the second one fails its ALTER with
/// "Duplicate column name", and the columns it was adding never land — which
/// left `planner_items.assignee_user_id` missing and failed the inventory tests.
static MIGRATE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static MIGRATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

async fn setup(today: &str) -> Option<Ctx> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping planner integration tests");
        return None;
    };
    // Migrate once, under the lock, so only one migrator touches the schema.
    if !MIGRATED.load(std::sync::atomic::Ordering::Relaxed) {
        let _guard = MIGRATE_LOCK.lock().await;
        if !MIGRATED.load(std::sync::atomic::Ordering::Relaxed) {
            PlannerRepository::new(&url).await.expect("migrate");
            MIGRATED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let repo = PlannerRepository::from_pool(sqlx::MySqlPool::connect(&url).await.unwrap());
    let cal =
        Arc::new(LunarCalendar::from_months(repo.load_lunar_months().await.unwrap()).unwrap());
    let orgs = Arc::new(FakeOrgs::default());
    let id = || uuid::Uuid::new_v4().to_string();
    let (org, owner, member, outsider) = (id(), id(), id(), id());
    orgs.set(&owner, &org, Role::Owner);
    orgs.set(&member, &org, Role::Member);
    let day = NaiveDate::parse_from_str(today, "%Y-%m-%d").unwrap();
    // 03:00 UTC = 10:00 in Vietnam, same day.
    let now = Utc.from_utc_datetime(&day.and_hms_opt(3, 0, 0).unwrap());
    let biz = PlannerBiz::new(repo.clone(), orgs.clone(), cal).with_clock(Arc::new(move || now));
    Some(Ctx {
        biz,
        orgs,
        repo,
        org,
        owner,
        member,
        outsider,
    })
}

fn lunar_date(title: &str, month: i32, day: i32) -> pb::ImportantDateInput {
    pb::ImportantDateInput {
        title: title.into(),
        kind: "death_anniversary".into(),
        calendar: "lunar".into(),
        lunar: Some(pb::LunarDay {
            year: 0,
            month,
            day,
            is_leap: false,
        }),
        repeat: "yearly".into(),
        remind_days_before: vec![7, 0],
        ..Default::default()
    }
}

#[tokio::test]
async fn lunar_table_is_seeded() {
    let Some(c) = setup("2026-12-01").await else {
        return;
    };
    let (first, last) = c.biz.calendar().range();
    assert_eq!(first.to_string(), "1900-01-31");
    assert!(last.to_string().starts_with("2199-12"));
    // Tết 2026 and 1985, the leap 6th month of 2025.
    let tet = c
        .biz
        .convert(pb::ConvertDateRequest {
            lunar: Some(pb::LunarDay {
                year: 2026,
                month: 1,
                day: 1,
                is_leap: false,
            }),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(tet.solar_date, "2026-02-17");
    let l = c
        .biz
        .convert(pb::ConvertDateRequest {
            solar_date: "1985-01-21".into(),
            ..Default::default()
        })
        .unwrap()
        .lunar
        .unwrap();
    assert_eq!((l.year, l.month, l.day), (1985, 1, 1));
    assert_eq!(c.biz.calendar().leap_month(2025), 6);
}

#[tokio::test]
async fn gio_falls_right_for_five_years_including_leap_years() {
    let Some(c) = setup("2026-12-01").await else {
        return;
    };
    // 10/6 âm: 2025 has a leap 6th month; with include_leap it comes twice that year.
    let mut input = lunar_date("Giỗ ông", 6, 10);
    input.leap_policy = "include_leap".into();
    let created = c
        .biz
        .create_date(
            &c.owner,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(input),
            },
        )
        .await
        .unwrap();
    assert_eq!(created.assignee_user_id, c.owner);

    let mut found = Vec::new();
    for year in 2025..=2029 {
        let occ = c
            .biz
            .list_occurrences(
                &c.owner,
                pb::ListOccurrencesRequest {
                    org_id: c.org.clone(),
                    from: format!("{year}-01-01"),
                    to: format!("{year}-12-31"),
                },
            )
            .await
            .unwrap()
            .occurrences;
        for o in occ.into_iter().filter(|o| o.date_id == created.id) {
            let l = o.lunar.unwrap();
            assert_eq!((l.month, l.day), (6, 10), "{year}: {}", o.date);
            found.push((o.date.clone(), l.is_leap, o.in_leap_month));
        }
    }
    // One per year, plus the leap-month one in 2025.
    assert_eq!(found.len(), 6, "{found:?}");
    let leap: Vec<_> = found.iter().filter(|f| f.1).collect();
    assert_eq!(leap.len(), 1);
    assert!(leap[0].0.starts_with("2025-") && leap[0].2);
    // Each conversion agrees with the table.
    for (date, is_leap, _) in &found {
        let back = c
            .biz
            .convert(pb::ConvertDateRequest {
                solar_date: date.clone(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(back.lunar.unwrap().is_leap, *is_leap);
    }
}

#[tokio::test]
async fn outsiders_get_not_found_and_members_only_edit_their_own() {
    let Some(c) = setup("2026-12-01").await else {
        return;
    };
    let created = c
        .biz
        .create_date(
            &c.owner,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(lunar_date("Giỗ bà", 3, 30)),
            },
        )
        .await
        .unwrap();

    for err in [
        c.biz.get_date(&c.outsider, &created.id).await.unwrap_err(),
        c.biz
            .list_dates(
                &c.outsider,
                pb::ListDatesRequest {
                    org_id: c.org.clone(),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err(),
        c.biz
            .delete_date(&c.outsider, &created.id)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(err.code(), Code::NotFound);
    }

    // A member sees it but cannot change the owner's date.
    assert_eq!(
        c.biz.get_date(&c.member, &created.id).await.unwrap().title,
        "Giỗ bà"
    );
    let err = c
        .biz
        .update_date(
            &c.member,
            pb::UpdateDateRequest {
                id: created.id.clone(),
                date: Some(lunar_date("x", 3, 30)),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied);

    // Module off → FailedPrecondition.
    c.orgs.off.lock().unwrap().push(c.org.clone());
    let err = c.biz.get_date(&c.owner, &created.id).await.unwrap_err();
    assert_eq!(err.code(), Code::FailedPrecondition);
    c.orgs.off.lock().unwrap().clear();

    // Owner deletes; gone for everyone.
    assert!(
        c.biz
            .delete_date(&c.owner, &created.id)
            .await
            .unwrap()
            .deleted
    );
    assert_eq!(
        c.biz
            .get_date(&c.member, &created.id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn contacts_link_and_unlink() {
    let Some(c) = setup("2026-12-01").await else {
        return;
    };
    let contact = c
        .biz
        .create_contact(
            &c.member,
            pb::CreateContactRequest {
                org_id: c.org.clone(),
                contact: Some(pb::ContactInput {
                    name: "Bà nội".into(),
                    relation: "Bà".into(),
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();
    let mut input = lunar_date("Sinh nhật bà", 8, 15);
    input.contact_id = contact.id.clone();
    let date = c
        .biz
        .create_date(
            &c.member,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(input.clone()),
            },
        )
        .await
        .unwrap();
    assert_eq!(date.contact_id, contact.id);

    // A contact of another org cannot be linked.
    input.contact_id = uuid::Uuid::new_v4().to_string();
    let err = c
        .biz
        .create_date(
            &c.member,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(input),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::InvalidArgument);

    assert!(
        c.biz
            .delete_contact(&c.member, &contact.id)
            .await
            .unwrap()
            .deleted
    );
    assert_eq!(
        c.biz
            .get_date(&c.member, &date.id)
            .await
            .unwrap()
            .contact_id,
        ""
    );
}

#[tokio::test]
async fn reminders_go_out_once_across_restarts() {
    // Sweep 7 days before the next 10/6 âm.
    let Some(c) = setup("2026-12-01").await else {
        return;
    };
    let created = c
        .biz
        .create_date(
            &c.owner,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(lunar_date("Giỗ cụ", 6, 10)),
            },
        )
        .await
        .unwrap();
    let next = created.next.unwrap();
    let occurrence = NaiveDate::parse_from_str(&next.date, "%Y-%m-%d").unwrap();
    let sweep_day = occurrence - chrono::Duration::days(7);

    let outbox =
        philand_event::MySqlOutbox::new(c.repo.pool().clone(), "planner_notify_outbox").unwrap();
    let biz_at = |c: &Ctx| {
        let now = Utc.from_utc_datetime(&sweep_day.and_hms_opt(3, 0, 0).unwrap());
        PlannerBiz::new(
            c.repo.clone(),
            c.orgs.clone(),
            Arc::new(c.biz.calendar().clone()),
        )
        .with_clock(Arc::new(move || now))
    };
    let first = biz_at(&c)
        .sweep_reminders(&outbox, sweep_day)
        .await
        .unwrap();
    // A "restarted" service sweeps again the same day: nothing new.
    let second = biz_at(&c)
        .sweep_reminders(&outbox, sweep_day)
        .await
        .unwrap();
    assert!(first.enqueued >= 1, "{first:?}");
    assert_eq!(second.enqueued, 0, "{second:?}");

    let key = format!("planner:date:{}:{}:d7", created.id, next.date);
    let id = philand_event::deterministic_event_id(&key);
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM planner_notify_outbox WHERE event_id = ?")
            .bind(&id)
            .fetch_one(c.repo.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

fn task(title: &str) -> pb::TaskInput {
    pb::TaskInput {
        title: title.into(),
        ..Default::default()
    }
}

async fn list(c: &Ctx, user: &str, view: &str, project_id: &str, parent_id: &str) -> Vec<pb::Task> {
    c.biz
        .list_tasks(
            user,
            pb::ListTasksRequest {
                org_id: c.org.clone(),
                view: view.into(),
                project_id: project_id.into(),
                parent_id: parent_id.into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .tasks
}

#[tokio::test]
async fn task_views_projects_and_rights() {
    let Some(c) = setup("2026-12-02").await else {
        return;
    };
    let create = |input: pb::TaskInput, user: String| {
        let org = c.org.clone();
        let biz = &c.biz;
        async move {
            biz.create_task(
                &user,
                pb::CreateTaskRequest {
                    org_id: org,
                    task: Some(input),
                },
            )
            .await
            .unwrap()
        }
    };
    let project = c
        .biz
        .create_project(
            &c.member,
            pb::CreateProjectRequest {
                org_id: c.org.clone(),
                project: Some(pb::ProjectInput {
                    name: "Sửa nhà".into(),
                    color: "#ff8800".into(),
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();
    let inbox = create(task("Gọi thợ"), c.owner.clone()).await;
    let today = create(
        pb::TaskInput {
            due_date: "2026-12-02".into(),
            ..task("Đóng tiền điện")
        },
        c.owner.clone(),
    )
    .await;
    let overdue = create(
        pb::TaskInput {
            due_date: "2026-11-30".into(),
            priority: 3,
            ..task("Nộp thuế")
        },
        c.owner.clone(),
    )
    .await;
    let later = create(
        pb::TaskInput {
            due_date: "2026-12-20".into(),
            ..task("Mua quà")
        },
        c.owner.clone(),
    )
    .await;
    let in_project = create(
        pb::TaskInput {
            project_id: project.id.clone(),
            ..task("Sơn tường")
        },
        c.member.clone(),
    )
    .await;
    let sub = create(
        pb::TaskInput {
            parent_id: in_project.id.clone(),
            ..task("Mua sơn")
        },
        c.member.clone(),
    )
    .await;
    assert_eq!(
        sub.project_id, project.id,
        "subtasks follow the parent's project"
    );

    let ids = |v: Vec<pb::Task>| v.into_iter().map(|t| t.id).collect::<Vec<_>>();
    assert!(ids(list(&c, &c.member, "inbox", "", "").await).contains(&inbox.id));
    assert_eq!(
        ids(list(&c, &c.member, "today", "", "").await),
        vec![overdue.id.clone(), today.id.clone()]
    );
    assert_eq!(
        ids(list(&c, &c.member, "upcoming", "", "").await),
        vec![later.id.clone()]
    );
    let p = list(&c, &c.member, "project", &project.id, "").await;
    assert_eq!(ids(p.clone()), vec![in_project.id.clone()]);
    assert_eq!((p[0].subtask_count, p[0].subtask_done), (1, 0));
    assert_eq!(
        ids(list(&c, &c.member, "", "", &in_project.id).await),
        vec![sub.id.clone()]
    );

    // Outsiders see nothing.
    let err = c.biz.get_task(&c.outsider, &inbox.id).await.unwrap_err();
    assert_eq!(err.code(), Code::NotFound);

    // A member ticks the owner's task but cannot edit or delete it.
    let done = c
        .biz
        .complete_task(
            &c.member,
            pb::CompleteTaskRequest {
                id: today.id.clone(),
                done: true,
            },
        )
        .await
        .unwrap();
    assert_eq!(done.task.unwrap().completed_by, c.member);
    let err = c
        .biz
        .update_task(
            &c.member,
            pb::UpdateTaskRequest {
                id: today.id.clone(),
                task: Some(task("x")),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::PermissionDenied);
    assert_eq!(
        c.biz
            .delete_task(&c.member, &today.id)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    assert!(ids(list(&c, &c.member, "done", "", "").await).contains(&today.id));

    // Reorder the inbox; deleting the project sends its task to the inbox.
    let second = create(task("Dọn kho"), c.owner.clone()).await;
    c.biz
        .reorder_tasks(
            &c.member,
            pb::ReorderTasksRequest {
                org_id: c.org.clone(),
                task_ids: vec![second.id.clone(), inbox.id.clone(), "nope".into()],
            },
        )
        .await
        .unwrap();
    let inbox_ids = ids(list(&c, &c.member, "inbox", "", "").await);
    assert_eq!(&inbox_ids[..2], &[second.id.clone(), inbox.id.clone()]);
    assert!(
        c.biz
            .delete_project(&c.member, &project.id)
            .await
            .unwrap()
            .deleted
    );
    assert!(ids(list(&c, &c.member, "inbox", "", "").await).contains(&in_project.id));
    // Deleting a parent deletes its subtasks.
    assert!(
        c.biz
            .delete_task(&c.member, &in_project.id)
            .await
            .unwrap()
            .deleted
    );
    assert_eq!(
        c.biz.get_task(&c.member, &sub.id).await.unwrap_err().code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn repeating_task_opens_the_next_one_once() {
    let Some(c) = setup("2026-02-28").await else {
        return;
    };
    let t = c
        .biz
        .create_task(
            &c.owner,
            pb::CreateTaskRequest {
                org_id: c.org.clone(),
                task: Some(pb::TaskInput {
                    due_date: "2026-01-31".into(),
                    repeat: "FREQ=MONTHLY".into(),
                    ..task("Đóng học phí")
                }),
            },
        )
        .await
        .unwrap();
    c.biz
        .create_task(
            &c.owner,
            pb::CreateTaskRequest {
                org_id: c.org.clone(),
                task: Some(pb::TaskInput {
                    parent_id: t.id.clone(),
                    ..task("Lấy biên lai")
                }),
            },
        )
        .await
        .unwrap();

    let first = c
        .biz
        .complete_task(
            &c.owner,
            pb::CompleteTaskRequest {
                id: t.id.clone(),
                done: true,
            },
        )
        .await
        .unwrap();
    let next = first.next.expect("next task");
    // Done late on 28/02: the series is anchored on the 31st → 31/03.
    assert_eq!(next.due_date, "2026-03-31");
    assert_eq!(next.repeat, "FREQ=MONTHLY;INTERVAL=1");
    assert_eq!(next.subtask_count, 1, "subtasks copied open");

    // Reopen and tick again: still a single next task.
    c.biz
        .complete_task(
            &c.owner,
            pb::CompleteTaskRequest {
                id: t.id.clone(),
                done: false,
            },
        )
        .await
        .unwrap();
    let again = c
        .biz
        .complete_task(
            &c.owner,
            pb::CompleteTaskRequest {
                id: t.id.clone(),
                done: true,
            },
        )
        .await
        .unwrap();
    assert!(again.next.is_none());
    let open: Vec<_> = list(&c, &c.owner, "upcoming", "", "")
        .await
        .into_iter()
        .filter(|x| x.title == "Đóng học phí")
        .collect();
    assert_eq!(open.len(), 1);
}

#[tokio::test]
async fn task_reminders_go_out_once() {
    let Some(c) = setup("2026-12-02").await else {
        return;
    };
    let t = c
        .biz
        .create_task(
            &c.owner,
            pb::CreateTaskRequest {
                org_id: c.org.clone(),
                task: Some(pb::TaskInput {
                    due_date: "2026-12-03".into(),
                    remind_days_before: vec![1],
                    ..task("Gia hạn bảo hiểm xe")
                }),
            },
        )
        .await
        .unwrap();
    let outbox =
        philand_event::MySqlOutbox::new(c.repo.pool().clone(), "planner_notify_outbox").unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
    let first = c.biz.sweep_reminders(&outbox, today).await.unwrap();
    let second = c.biz.sweep_reminders(&outbox, today).await.unwrap();
    assert!(first.enqueued >= 1);
    assert_eq!(second.enqueued, 0);
    let id = philand_event::deterministic_event_id(&format!("planner:task:{}:2026-12-03:d1", t.id));
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM planner_notify_outbox WHERE event_id = ?")
            .bind(&id)
            .fetch_one(c.repo.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
}

fn weekly(title: &str) -> pb::EventInput {
    pb::EventInput {
        title: title.into(),
        start_date: "2026-12-01".into(),
        start_time: "19:00".into(),
        end_time: "20:00".into(),
        repeat: "FREQ=WEEKLY".into(),
        ..Default::default()
    }
}

async fn agenda(c: &Ctx, user: &str, from: &str, to: &str) -> Vec<pb::AgendaItem> {
    c.biz
        .get_agenda(
            user,
            pb::GetAgendaRequest {
                org_id: c.org.clone(),
                from: from.into(),
                to: to.into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .items
}

#[tokio::test]
async fn calendar_series_edits_and_agenda() {
    let Some(c) = setup("2026-12-02").await else {
        return;
    };
    let cals = c
        .biz
        .list_calendars(&c.member, &c.org)
        .await
        .unwrap()
        .calendars;
    assert_eq!(cals.len(), 1);
    assert!(cals[0].is_default);
    // Listing again does not add a second default.
    assert_eq!(
        c.biz
            .list_calendars(&c.owner, &c.org)
            .await
            .unwrap()
            .calendars
            .len(),
        1
    );

    let ev = c
        .biz
        .create_event(
            &c.member,
            pb::CreateEventRequest {
                org_id: c.org.clone(),
                event: Some(weekly("Họp gia đình")),
            },
        )
        .await
        .unwrap();
    assert_eq!(ev.calendar_id, cals[0].id);

    // Move the 15/12 occurrence to the 16th, 08:00.
    c.biz
        .update_event(
            &c.member,
            pb::UpdateEventRequest {
                id: ev.id.clone(),
                event: Some(pb::EventInput {
                    start_date: "2026-12-16".into(),
                    start_time: "08:00".into(),
                    end_time: "09:00".into(),
                    repeat: String::new(),
                    ..weekly("Họp gia đình (dời)")
                }),
                scope: "this".into(),
                occurrence_date: "2026-12-15".into(),
            },
        )
        .await
        .unwrap();
    // Cancel the 22nd.
    c.biz
        .delete_event(
            &c.member,
            pb::DeleteEventRequest {
                id: ev.id.clone(),
                scope: "this".into(),
                occurrence_date: "2026-12-22".into(),
            },
        )
        .await
        .unwrap();
    // From the 29th on, 20:00.
    let split = c
        .biz
        .update_event(
            &c.member,
            pb::UpdateEventRequest {
                id: ev.id.clone(),
                event: Some(pb::EventInput {
                    start_date: "2026-12-29".into(),
                    start_time: "20:00".into(),
                    end_time: "21:00".into(),
                    ..weekly("Họp gia đình")
                }),
                scope: "following".into(),
                occurrence_date: "2026-12-29".into(),
            },
        )
        .await
        .unwrap();
    assert_ne!(split.id, ev.id);

    let items: Vec<_> = agenda(&c, &c.member, "2026-12-01", "2027-01-06")
        .await
        .into_iter()
        .filter(|i| i.kind == "event")
        .map(|i| (i.start_date, i.start_time, i.is_exception))
        .collect();
    assert_eq!(
        items,
        vec![
            ("2026-12-01".to_string(), "19:00".to_string(), false),
            ("2026-12-08".to_string(), "19:00".to_string(), false),
            ("2026-12-16".to_string(), "08:00".to_string(), true),
            ("2026-12-29".to_string(), "20:00".to_string(), false),
            ("2027-01-05".to_string(), "20:00".to_string(), false),
        ]
    );

    // Not an occurrence → InvalidArgument; outsiders → NotFound; members can't edit others' events.
    let err = c
        .biz
        .delete_event(
            &c.member,
            pb::DeleteEventRequest {
                id: split.id.clone(),
                scope: "this".into(),
                occurrence_date: "2026-12-30".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), Code::InvalidArgument);
    assert_eq!(
        c.biz
            .get_event(&c.outsider, &ev.id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    let err = c
        .biz
        .update_event(
            &c.owner,
            pb::UpdateEventRequest {
                id: ev.id.clone(),
                event: Some(weekly("x")),
                ..Default::default()
            },
        )
        .await;
    assert!(err.is_ok(), "owner edits anything");

    // Tasks and dates join the agenda.
    c.biz
        .create_task(
            &c.owner,
            pb::CreateTaskRequest {
                org_id: c.org.clone(),
                task: Some(pb::TaskInput {
                    due_date: "2026-12-10".into(),
                    ..task("Đóng tiền")
                }),
            },
        )
        .await
        .unwrap();
    c.biz
        .create_date(
            &c.owner,
            pb::CreateDateRequest {
                org_id: c.org.clone(),
                date: Some(lunar_date("Giỗ ông", 11, 1)),
            },
        )
        .await
        .unwrap();
    let kinds: Vec<_> = agenda(&c, &c.owner, "2026-12-01", "2027-01-31")
        .await
        .into_iter()
        .map(|i| i.kind)
        .collect();
    assert!(kinds.contains(&"task".to_string()) && kinds.contains(&"date".to_string()));
}

#[tokio::test]
async fn ics_feed_by_secret_token() {
    let Some(c) = setup("2026-12-02").await else {
        return;
    };
    c.biz
        .create_event(
            &c.owner,
            pb::CreateEventRequest {
                org_id: c.org.clone(),
                event: Some(pb::EventInput {
                    title: "Tất niên".into(),
                    start_date: "2026-12-30".into(),
                    all_day: true,
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();
    let created = c
        .biz
        .create_ics_token(
            &c.member,
            pb::CreateIcsTokenRequest {
                org_id: c.org.clone(),
                label: "Điện thoại".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(created.token.len(), 64);
    let feed = c.biz.ics_feed(&created.token).await.unwrap().ics;
    assert!(feed.contains("SUMMARY:Tất niên"));
    assert!(feed.contains("DTSTART;VALUE=DATE:20261230"));
    assert!(feed.contains("X-WR-CALNAME:Philandz · Điện thoại"));

    // Only the owner of the link sees or revokes it.
    let mine = c
        .biz
        .list_ics_tokens(&c.member, &c.org)
        .await
        .unwrap()
        .tokens;
    assert_eq!(mine.len(), 1);
    assert!(mine[0].last_used_at > 0);
    assert!(c
        .biz
        .list_ics_tokens(&c.owner, &c.org)
        .await
        .unwrap()
        .tokens
        .is_empty());
    let id = created.info.unwrap().id;
    assert_eq!(
        c.biz
            .revoke_ics_token(&c.owner, &id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );

    // The owner of the link leaves the org: the feed is gone.
    c.orgs.set(&c.member, &c.org, Role::None);
    assert_eq!(
        c.biz.ics_feed(&created.token).await.unwrap_err().code(),
        Code::NotFound
    );
    c.orgs.set(&c.member, &c.org, Role::Member);
    c.biz.revoke_ics_token(&c.member, &id).await.unwrap();
    assert_eq!(
        c.biz.ics_feed(&created.token).await.unwrap_err().code(),
        Code::NotFound
    );
    assert_eq!(
        c.biz.ics_feed("not-a-token").await.unwrap_err().code(),
        Code::NotFound
    );
}

#[tokio::test]
async fn inventory_items_keep_their_warranty_date_and_maintenance_task() {
    let Some(c) = setup("2026-12-02").await else {
        return;
    };
    let input = |name: &str, warranty: &str, repeat: &str| pb::ItemInput {
        name: name.into(),
        category: "appliance".into(),
        price: 12_990_000.0,
        warranty_until: warranty.into(),
        maintenance_repeat: repeat.into(),
        maintenance_start: "2027-06-01".into(),
        ..Default::default()
    };
    let it = c
        .biz
        .create_item(
            &c.member,
            pb::CreateItemRequest {
                org_id: c.org.clone(),
                item: Some(input("Máy lạnh", "2028-12-02", "FREQ=MONTHLY;INTERVAL=6")),
            },
        )
        .await
        .unwrap();
    assert!(!it.warranty_date_id.is_empty() && !it.maintenance_task_id.is_empty());
    assert_eq!(it.maintenance_due, "2027-06-01");
    let date = c
        .biz
        .get_date(&c.member, &it.warranty_date_id)
        .await
        .unwrap();
    assert_eq!(
        (
            date.title.as_str(),
            date.kind.as_str(),
            date.solar_date.as_str()
        ),
        ("Hết bảo hành: Máy lạnh", "warranty", "2028-12-02")
    );
    assert_eq!(date.remind_days_before, vec![30, 7]);
    let task = c
        .biz
        .get_task(&c.member, &it.maintenance_task_id)
        .await
        .unwrap();
    assert_eq!(
        (task.title.as_str(), task.repeat.as_str()),
        ("Bảo dưỡng: Máy lạnh", "FREQ=MONTHLY;INTERVAL=6")
    );

    // Renaming follows; the task keeps its schedule.
    let mut renamed = input(
        "Máy lạnh phòng ngủ",
        "2028-12-02",
        "FREQ=MONTHLY;INTERVAL=6",
    );
    renamed.maintenance_start = String::new();
    let it2 = c
        .biz
        .update_item(
            &c.member,
            pb::UpdateItemRequest {
                id: it.id.clone(),
                item: Some(renamed.clone()),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        c.biz
            .get_date(&c.member, &it2.warranty_date_id)
            .await
            .unwrap()
            .title,
        "Hết bảo hành: Máy lạnh phòng ngủ"
    );
    assert_eq!(it2.maintenance_due, "2027-06-01");

    // Done once: the item follows the next occurrence.
    c.biz
        .complete_task(
            &c.member,
            pb::CompleteTaskRequest {
                id: it.maintenance_task_id.clone(),
                done: true,
            },
        )
        .await
        .unwrap();
    let listed = c
        .biz
        .list_items(
            &c.member,
            pb::ListItemsRequest {
                org_id: c.org.clone(),
                q: "phòng ngủ".into(),
                category: String::new(),
            },
        )
        .await
        .unwrap()
        .items;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].maintenance_due, "2027-12-01");
    assert_ne!(listed[0].maintenance_task_id, it.maintenance_task_id);

    // Clearing the warranty removes the date; others can't edit; delete removes the task too.
    let cleared = c
        .biz
        .update_item(
            &c.member,
            pb::UpdateItemRequest {
                id: it.id.clone(),
                item: Some(pb::ItemInput {
                    warranty_until: String::new(),
                    ..renamed.clone()
                }),
            },
        )
        .await
        .unwrap();
    assert!(cleared.warranty_date_id.is_empty());
    assert_eq!(
        c.biz
            .get_date(&c.member, &it.warranty_date_id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    let other = c
        .biz
        .create_item(
            &c.owner,
            pb::CreateItemRequest {
                org_id: c.org.clone(),
                item: Some(input("Xe máy", "", "")),
            },
        )
        .await
        .unwrap();
    let e = c
        .biz
        .update_item(
            &c.member,
            pb::UpdateItemRequest {
                id: other.id.clone(),
                item: Some(input("x", "", "")),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e.code(), Code::PermissionDenied);
    assert_eq!(
        c.biz
            .list_items(
                &c.outsider,
                pb::ListItemsRequest {
                    org_id: c.org.clone(),
                    ..Default::default()
                }
            )
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    let task_id = listed[0].maintenance_task_id.clone();
    assert!(c.biz.delete_item(&c.member, &it.id).await.unwrap().deleted);
    assert_eq!(
        c.biz
            .get_task(&c.member, &task_id)
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
}

/// ADR-0001 §5: what a member who left held becomes ownerless; owners hand it over before the
/// grace period ends, or it is deleted after it.
#[tokio::test]
async fn member_who_leaves_leaves_ownerless_things_behind() {
    let Some(c) = setup("2026-12-03").await else {
        return;
    };
    let mut mine = task("Gọi thợ sửa máy lạnh");
    mine.assignee_user_id = c.member.clone();
    let t = c
        .biz
        .create_task(
            &c.member,
            pb::CreateTaskRequest {
                org_id: c.org.clone(),
                task: Some(mine),
            },
        )
        .await
        .unwrap();
    let item = c
        .biz
        .create_item(
            &c.member,
            pb::CreateItemRequest {
                org_id: c.org.clone(),
                item: Some(pb::ItemInput {
                    name: "Máy lạnh phòng ngủ".into(),
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();

    // Before leaving, the member sees what they would leave behind.
    let h = c.biz.my_holdings(&c.member, &c.org).await.unwrap();
    assert_eq!(
        (h.open_tasks, h.dates, h.items, h.grace_days),
        (1, 0, 1, 30)
    );

    // Only owners and admins see the ownerless list.
    assert_eq!(
        c.biz
            .list_orphans(&c.member, &c.org)
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );

    c.orgs.set(&c.member, &c.org, Role::None);
    let list = c.biz.list_orphans(&c.owner, &c.org).await.unwrap();
    let mut kinds: Vec<_> = list
        .orphans
        .iter()
        .map(|o| (o.kind.as_str(), o.orphaned_from == c.member))
        .collect();
    kinds.sort();
    assert_eq!(kinds, vec![("item", true), ("task", true)]);
    let o = &list.orphans[0];
    assert_eq!(o.expires_at - o.orphaned_at, 30 * 86_400);

    // Handing it to someone outside the org is refused; to a member it works, once.
    let assign = |kind: &str, id: &str, user: &str| pb::AssignOrphanRequest {
        org_id: c.org.clone(),
        kind: kind.into(),
        id: id.into(),
        user_id: user.into(),
    };
    assert_eq!(
        c.biz
            .assign_orphan(&c.owner, assign("task", &t.id, &c.outsider))
            .await
            .unwrap_err()
            .code(),
        Code::InvalidArgument
    );
    c.biz
        .assign_orphan(&c.owner, assign("task", &t.id, &c.owner))
        .await
        .unwrap();
    assert_eq!(
        c.biz
            .assign_orphan(&c.owner, assign("task", &t.id, &c.owner))
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    assert_eq!(
        c.biz
            .my_holdings(&c.owner, &c.org)
            .await
            .unwrap()
            .open_tasks,
        1
    );

    // After the grace period the item nobody took is deleted; the handed-over task stays.
    let later = c.biz.now_ts() + 31 * 86_400;
    let deleted = c
        .repo
        .delete_expired_orphans(later - 30 * 86_400, later)
        .await
        .unwrap();
    assert!(deleted >= 1);
    let left = c.biz.list_orphans(&c.owner, &c.org).await.unwrap();
    assert!(left.orphans.iter().all(|o| o.id != item.id));
    assert!(c.biz.get_task(&c.owner, &t.id).await.is_ok());
}

/// Rows of this org in the item, date and task tables (soft-deleted ones included).
async fn inventory_rows(c: &Ctx) -> (i64, i64, i64) {
    let count = |table: &'static str| {
        let org = c.org.clone();
        let pool = c.repo.pool().clone();
        async move {
            sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {table} WHERE org_id = ?"))
                .bind(org)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    (
        count("planner_items").await,
        count("planner_dates").await,
        count("planner_tasks").await,
    )
}

#[tokio::test]
async fn inventory_item_with_the_longest_name_is_stored_whole_or_not_at_all() {
    let Some(c) = setup("2026-12-04").await else {
        return;
    };
    let name = "Tủ lạnh ".repeat(25); // 200 characters
    assert_eq!(name.chars().count(), 200);
    let req = || pb::CreateItemRequest {
        org_id: c.org.clone(),
        item: Some(pb::ItemInput {
            name: name.clone(),
            category: "appliance".into(),
            warranty_until: "2028-12-04".into(),
            maintenance_repeat: "FREQ=MONTHLY;INTERVAL=6".into(),
            ..Default::default()
        }),
    };

    // The generated titles used to run past 200 characters: 400 after the item was stored.
    let it = c.biz.create_item(&c.owner, req()).await.unwrap();
    assert_eq!(inventory_rows(&c).await, (1, 1, 1));
    let date = c
        .biz
        .get_date(&c.owner, &it.warranty_date_id)
        .await
        .unwrap();
    let task = c
        .biz
        .get_task(&c.owner, &it.maintenance_task_id)
        .await
        .unwrap();
    assert_eq!(date.title.chars().count(), 200);
    assert_eq!(task.title.chars().count(), 200);
    assert!(date.title.starts_with("Hết bảo hành: Tủ lạnh") && date.title.ends_with('…'));

    // A retry is a second item with its own date and task, nothing half-made.
    c.biz.create_item(&c.owner, req()).await.unwrap();
    assert_eq!(inventory_rows(&c).await, (2, 2, 2));

    // Bad input stores nothing.
    let mut bad = req();
    bad.item.as_mut().unwrap().maintenance_repeat = "FREQ=SOMETIMES".into();
    assert!(c.biz.create_item(&c.owner, bad).await.is_err());
    let mut long = req();
    long.item.as_mut().unwrap().name = "x".repeat(201);
    assert!(c.biz.create_item(&c.owner, long).await.is_err());
    assert_eq!(inventory_rows(&c).await, (2, 2, 2));
}

#[tokio::test]
async fn inventory_write_failing_halfway_leaves_no_rows() {
    let Some(c) = setup("2026-12-04").await else {
        return;
    };
    let it = c
        .biz
        .create_item(
            &c.owner,
            pb::CreateItemRequest {
                org_id: c.org.clone(),
                item: Some(pb::ItemInput {
                    name: "Máy giặt".into(),
                    category: "appliance".into(),
                    warranty_until: "2028-12-04".into(),
                    maintenance_repeat: "FREQ=MONTHLY;INTERVAL=3".into(),
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();
    assert_eq!(inventory_rows(&c).await, (1, 1, 1));

    // Same item, date and task, but the task id collides with the stored one: the insert of the
    // task fails after the date went in, and the whole transaction must roll back.
    let item = c.repo.get_item(&it.id).await.unwrap().unwrap();
    let mut date = c
        .repo
        .find_date(&it.warranty_date_id)
        .await
        .unwrap()
        .unwrap();
    let task = c
        .repo
        .find_task(&it.maintenance_task_id)
        .await
        .unwrap()
        .unwrap();
    let mut item2 = item.clone();
    item2.id = uuid::Uuid::new_v4().to_string();
    date.id = uuid::Uuid::new_v4().to_string();
    assert!(c
        .repo
        .insert_item_with_links(&item2, Some(&date), Some(&task))
        .await
        .is_err());
    assert_eq!(inventory_rows(&c).await, (1, 1, 1));
    assert!(c.repo.find_date(&date.id).await.unwrap().is_none());
    assert!(c.repo.get_item(&item2.id).await.unwrap().is_none());
}

#[tokio::test]
async fn inventory_rename_refused_on_a_linked_task_changes_nothing() {
    let Some(c) = setup("2026-12-04").await else {
        return;
    };
    let it = c
        .biz
        .create_item(
            &c.owner,
            pb::CreateItemRequest {
                org_id: c.org.clone(),
                item: Some(pb::ItemInput {
                    name: "Điều hoà".into(),
                    category: "appliance".into(),
                    warranty_until: "2028-12-04".into(),
                    maintenance_repeat: "FREQ=MONTHLY;INTERVAL=6".into(),
                    ..Default::default()
                }),
            },
        )
        .await
        .unwrap();
    // QA: the item and its warranty date go to a new member; the maintenance task stays the owner's.
    for (table, id) in [
        ("planner_items", &it.id),
        ("planner_dates", &it.warranty_date_id),
    ] {
        sqlx::query(&format!(
            "UPDATE {table} SET assignee_user_id = ? WHERE id = ?"
        ))
        .bind(&c.member)
        .bind(id)
        .execute(c.repo.pool())
        .await
        .unwrap();
    }
    let task_before = c
        .biz
        .get_task(&c.owner, &it.maintenance_task_id)
        .await
        .unwrap();
    assert_ne!(task_before.assignee_user_id, c.member);

    let rename = pb::UpdateItemRequest {
        id: it.id.clone(),
        item: Some(pb::ItemInput {
            name: "Điều hoà phòng ngủ".into(),
            category: "appliance".into(),
            warranty_until: "2028-12-04".into(),
            maintenance_repeat: "FREQ=MONTHLY;INTERVAL=6".into(),
            ..Default::default()
        }),
    };
    let err = c
        .biz
        .update_item(&c.member, rename.clone())
        .await
        .unwrap_err();
    assert_eq!(err.code(), tonic::Code::PermissionDenied);

    // Nothing moved: item, date and task keep their names.
    let item = c.repo.get_item(&it.id).await.unwrap().unwrap();
    let date = c
        .biz
        .get_date(&c.owner, &it.warranty_date_id)
        .await
        .unwrap();
    let task = c
        .biz
        .get_task(&c.owner, &it.maintenance_task_id)
        .await
        .unwrap();
    assert_eq!(item.name, "Điều hoà");
    assert_eq!(date.title, "Hết bảo hành: Điều hoà");
    assert_eq!(task.title, task_before.title);

    // Deleting is refused the same way, before the date goes.
    let err = c.biz.delete_item(&c.member, &it.id).await.unwrap_err();
    assert_eq!(err.code(), tonic::Code::PermissionDenied);
    assert!(c
        .repo
        .find_date(&it.warranty_date_id)
        .await
        .unwrap()
        .is_some());

    // The owner (who may edit all three) renames them together.
    c.biz.update_item(&c.owner, rename).await.unwrap();
    let date = c
        .biz
        .get_date(&c.owner, &it.warranty_date_id)
        .await
        .unwrap();
    assert_eq!(date.title, "Hết bảo hành: Điều hoà phòng ngủ");
    assert_eq!(
        c.repo.get_item(&it.id).await.unwrap().unwrap().name,
        "Điều hoà phòng ngủ"
    );
}
