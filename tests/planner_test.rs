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
static MIGRATED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

async fn setup(today: &str) -> Option<Ctx> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set: skipping planner integration tests");
        return None;
    };
    MIGRATED
        .get_or_init(|| async {
            PlannerRepository::new(&url).await.expect("migrate");
        })
        .await;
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
