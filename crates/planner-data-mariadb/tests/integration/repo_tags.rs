//! `TagRepository` on the real storage (task #45; DA3, T2, LA16, LA19).

#![allow(
    clippy::too_many_lines,
    reason = "each test is one storage scenario, read top to bottom"
)]

use crate::support_repo;

use planner_data::capabilities::{
    ICreateRepository, IDeleteRepository, IReadRepository, IUpdateRepository,
};
use planner_data::page::{LockMode, Order, PageRequest};
use planner_data::query::NameSearch;
use planner_data::repositories::{ITagRepository, TagCounts, TagFilter};
use planner_data_mariadb::repositories::project::TagRepository;
use planner_data_mariadb::validation::RULE_LIMIT;
use planner_domain::entities::{NewTag, Tag};
use planner_domain::enums::TagType;
use planner_domain::ids::TagId;
use planner_domain::values::{Color, LongText, TagName, TagValue};
use support_repo::{Env, assert_invalid, assert_other, assert_unique};

fn name(s: &str) -> TagName {
    TagName::new(s).expect("valid tag name")
}

fn value(s: &str) -> TagValue {
    TagValue::new(s).expect("valid tag value")
}

fn ids(tags: &[Tag]) -> Vec<TagId> {
    tags.iter().map(|t| t.id).collect()
}

fn page(offset: u64, limit: u16, order: Order) -> PageRequest {
    PageRequest {
        offset,
        limit,
        order,
    }
}

#[tokio::test]
async fn read_create_update_delete_and_find() {
    let (env, p) = Env::project().await;
    let repo = TagRepository::new(env.pool.clone());
    let long = "a".repeat(50);

    let bug = repo
        .create(None, &p, &NewTag::new(name("bug"), None, None, None))
        .await
        .expect("create simple tag");
    let prio = repo
        .create(
            None,
            &p,
            &NewTag::new(
                name("prio"),
                Some(value("high")),
                Some(Color::from_rgb(0x00FF_FFFF).expect("max colour")),
                Some(LongText::new("priority").expect("valid")),
            ),
        )
        .await
        .expect("create valued tag");
    // Boundary: 50-character name and value.
    let wide = repo
        .create(
            None,
            &p,
            &NewTag::new(
                name(&long),
                Some(value(&long)),
                Some(Color::from_rgb(0).expect("black")),
                None,
            ),
        )
        .await
        .expect("create 50-character tag");

    assert_eq!(
        repo.get(None, &p, &bug).await.expect("get"),
        Some(Tag {
            id: bug,
            name: name("bug"),
            value: None,
            color: None,
            desc: None
        }),
        "a simple tag is stored as '' and read back as None"
    );
    let got = repo
        .get(None, &p, &prio)
        .await
        .expect("get")
        .expect("exists");
    assert_eq!(got.value, Some(value("high")));
    assert_eq!(got.color.map(Color::rgb), Some(0x00FF_FFFF));
    assert_eq!(got.desc.as_ref().map(LongText::as_str), Some("priority"));
    assert_eq!(
        repo.get(None, &p, &wide).await.expect("get").map(|t| (
            t.name,
            t.value,
            t.color.map(Color::rgb)
        )),
        Some((name(&long), Some(value(&long)), Some(0)))
    );
    assert!(
        repo.get(None, &p, &TagId::new(999))
            .await
            .expect("get")
            .is_none()
    );
    assert!(repo.exists(None, &p, &bug).await.expect("exists"));
    assert!(
        !repo
            .exists(None, &p, &TagId::new(999))
            .await
            .expect("exists")
    );

    // (name, value) is unique; the simple and a valued tag of one name coexist.
    assert_unique(
        repo.create(None, &p, &NewTag::new(name("bug"), None, None, None))
            .await,
        "uq_tags_name_value",
    );
    assert_unique(
        repo.create(
            None,
            &p,
            &NewTag::new(name("prio"), Some(value("high")), None, None),
        )
        .await,
        "uq_tags_name_value",
    );
    let bug_major = repo
        .create(
            None,
            &p,
            &NewTag::new(name("bug"), Some(value("major")), None, None),
        )
        .await
        .expect("valued tag of the same name");

    // find_by_name_value.
    let find = |n: &'static str, v: Option<&'static str>| {
        let repo = repo.clone();
        let p = p.clone();
        async move {
            repo.find_by_name_value(None, &p, &name(n), v.map(value).as_ref())
                .await
                .expect("find")
                .map(|t| t.id)
        }
    };
    assert_eq!(find("bug", None).await, Some(bug));
    assert_eq!(find("bug", Some("major")).await, Some(bug_major));
    assert_eq!(find("prio", Some("high")).await, Some(prio));
    assert_eq!(find("prio", None).await, None);
    assert_eq!(find("prio", Some("low")).await, None);

    // Update every mutable column.
    let mut changed = got.clone();
    changed.value = None;
    changed.color = Some(Color::new("#a0B1c2").expect("valid colour"));
    changed.desc = None;
    assert!(repo.update(None, &p, &changed).await.expect("update"));
    assert!(
        repo.update(None, &p, &changed)
            .await
            .expect("unchanged update")
    );
    assert_eq!(
        repo.get(None, &p, &prio).await.expect("get").as_ref(),
        Some(&changed)
    );
    assert_eq!(find("prio", None).await, Some(prio));
    let ghost = Tag {
        id: TagId::new(999),
        name: name("ghost"),
        value: None,
        color: None,
        desc: None,
    };
    assert!(!repo.update(None, &p, &ghost).await.expect("update missing"));

    // Pages.
    let first = repo
        .list(None, &p, &TagFilter::default(), &page(0, 3, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&first.items), first.total), (vec![bug, prio, wide], 4));
    let rest = repo
        .list(None, &p, &TagFilter::default(), &page(3, 3, Order::Asc))
        .await
        .expect("page");
    assert_eq!((ids(&rest.items), rest.total), (vec![bug_major], 4));
    let desc = repo
        .list(None, &p, &TagFilter::default(), &page(3, 3, Order::Desc))
        .await
        .expect("page");
    assert_eq!(ids(&desc.items), [bug]);
    let closed = TagRepository::new(env.closed_pool().await);
    for r in [&repo, &closed] {
        assert_invalid(
            r.list(None, &p, &TagFilter::default(), &page(0, 0, Order::Asc))
                .await,
            "tags",
            "limit",
            RULE_LIMIT,
        );
    }
    assert_other(closed.get(None, &p, &bug).await);

    // Locking reads and Some(tx).
    let mut tx = env.begin().await;
    assert!(
        repo.get_locked(&mut tx, &p, &bug, LockMode::Exclusive)
            .await
            .expect("get locked")
            .is_some()
    );
    assert_eq!(
        ids(&repo
            .list_locked(&mut tx, &p, &TagFilter::default(), LockMode::Shared)
            .await
            .expect("list locked")),
        [bug, prio, wide, bug_major]
    );
    assert!(
        repo.delete(Some(&mut tx), &p, &bug)
            .await
            .expect("delete in tx")
    );
    assert_eq!(
        repo.find_by_name_value(Some(&mut tx), &p, &name("bug"), None)
            .await
            .expect("find in tx"),
        None
    );
    env.rollback(tx).await;
    assert!(repo.exists(None, &p, &bug).await.expect("rolled back"));

    // Delete.
    assert!(repo.delete(None, &p, &bug).await.expect("delete"));
    assert!(!repo.delete(None, &p, &bug).await.expect("delete again"));
}

/// How long a statement that must wait for a lock is watched before the lock is released.
const WAITING: std::time::Duration = std::time::Duration::from_millis(300);

/// `lock_ids_of_name` (data-integrity-and-concurrency.md, One tag of each name): every tag of the
/// name, simple and scoped, and no other. While it is held, a rename into the name waits, beside
/// its tags and, where it has none, too; a rename that holds a tag of the name X does not make it
/// wait, so the two do not deadlock.
#[tokio::test]
async fn lock_ids_of_name_reads_the_tags_of_a_name_and_keeps_others_out() {
    let (env, p) = Env::project().await;
    let repo = TagRepository::new(env.pool.clone());
    let create = async |n: &str, v: Option<&str>| {
        repo.create(None, &p, &NewTag::new(name(n), v.map(value), None, None))
            .await
            .expect("create")
    };
    let high = create("prio", Some("high")).await;
    let simple = create("prio", None).await;
    create("prio-x", Some("high")).await;
    let bug = create("bug", Some("a")).await;
    let low = create("prio", Some("low")).await;

    let mut tx = env.begin().await;
    assert_eq!(
        repo.lock_ids_of_name(&mut tx, &p, &name("prio"))
            .await
            .expect("lock"),
        [high, simple, low],
        "ascending id"
    );
    env.rollback(tx).await;

    for (into, count) in [("prio", 3), ("free", 0)] {
        // The first value of the name, one in the middle and the last one.
        for new in [None, Some("i"), Some("z")] {
            let mut renamed = repo
                .get(None, &p, &bug)
                .await
                .expect("get")
                .expect("exists");
            renamed.name = name(into);
            renamed.value = new.map(value);
            if into == "prio" && new.is_none() {
                continue; // The simple tag exists: TAG_DUPLICATE.
            }
            let mut reader = env.begin().await;
            assert_eq!(
                repo.lock_ids_of_name(&mut reader, &p, &name(into))
                    .await
                    .expect("lock")
                    .len(),
                count
            );
            let mut writer = env.begin().await;
            repo.get_locked(&mut writer, &p, &bug, LockMode::Exclusive)
                .await
                .expect("X on the tag to rename");
            let mut update = Box::pin(repo.update(Some(&mut writer), &p, &renamed));
            assert!(
                tokio::time::timeout(WAITING, &mut update).await.is_err(),
                "the rename into {into} {new:?} waits"
            );
            env.rollback(reader).await;
            assert!(update.await.expect("the rename goes on"));
            env.rollback(writer).await;
        }
    }

    // X on the row of a tag of the name, as a rename out of it takes before it writes.
    let mut writer = env.begin().await;
    repo.get_locked(&mut writer, &p, &high, LockMode::Exclusive)
        .await
        .expect("X on the tag");
    let mut reader = env.begin().await;
    assert_eq!(
        tokio::time::timeout(
            WAITING,
            repo.lock_ids_of_name(&mut reader, &p, &name("prio"))
        )
        .await
        .expect("no wait for the row")
        .expect("lock"),
        [high, simple, low]
    );
    env.rollback(reader).await;
    env.rollback(writer).await;
}

/// BR-TAG-004: the type and the free text over the written form, alone and together, on every read of
/// the list; letter case is ignored, `%`, `_` and `!` are plain text, and the counts by type follow the
/// same filter.
#[tokio::test]
async fn the_filter_selects_pages_and_counts() {
    let (env, p) = Env::project().await;
    let repo = TagRepository::new(env.pool.clone());
    assert_eq!(
        repo.count_by_type(None, &p, &TagFilter::default())
            .await
            .expect("empty"),
        TagCounts::default()
    );
    let mut all = Vec::new();
    for (text, scope) in [
        ("frontend", None),
        ("prioridade", Some("1-critica")),
        ("prioridade", Some("2_alta")),
        ("prioridade", None),
    ] {
        let new = NewTag::new(name(text), scope.map(value), None, None);
        all.push(repo.create(None, &p, &new).await.expect("create"));
    }
    let [front, one, two, plain] = all[..] else {
        panic!("four rows")
    };
    let of_type = |tag_type| TagFilter {
        tag_type: Some(tag_type),
        ..TagFilter::default()
    };
    let by = |search| TagFilter {
        search: Some(search),
        ..TagFilter::default()
    };
    let written = |text: &str| by(NameSearch::Name(text.to_owned()));
    for (filter, expected, counts) in [
        (TagFilter::default(), all.clone(), (2, 2)),
        (of_type(TagType::Simple), vec![front, plain], (2, 0)),
        (of_type(TagType::Scoped), vec![one, two], (0, 2)),
        (written("PRIORIDADE"), vec![one, two, plain], (1, 2)),
        (written("prioridade::1"), vec![one], (0, 1)),
        (written("E::2_A"), vec![two], (0, 1)),
        (written("::"), vec![one, two], (0, 2)),
        (written("alta"), vec![two], (0, 1)),
        (written("_"), vec![two], (0, 1)),
        (written("%"), vec![], (0, 0)),
        (written("!"), vec![], (0, 0)),
        (written("crítica"), vec![], (0, 0)),
        (by(NameSearch::Id(plain)), vec![plain], (1, 0)),
        (by(NameSearch::Id(TagId::new(999))), vec![], (0, 0)),
        (by(NameSearch::Nothing), vec![], (0, 0)),
        (
            TagFilter {
                tag_type: Some(TagType::Simple),
                ..written("prioridade")
            },
            vec![plain],
            (1, 0),
        ),
    ] {
        assert_eq!(
            ids(&repo.list_all(None, &p, &filter).await.expect("all")),
            expected,
            "{filter:?}"
        );
        let total = u32::try_from(expected.len()).expect("small");
        let first = repo
            .list(None, &p, &filter, &page(0, 1, Order::Asc))
            .await
            .expect("first page");
        assert_eq!(
            (ids(&first.items), first.total),
            (expected.iter().copied().take(1).collect(), total),
            "{filter:?}"
        );
        let newest = repo
            .list(None, &p, &filter, &page(0, 50, Order::Desc))
            .await
            .expect("newest first");
        assert_eq!(
            (ids(&newest.items), newest.total),
            (expected.iter().copied().rev().collect(), total),
            "{filter:?}"
        );
        let mut tx = env.begin().await;
        assert_eq!(
            ids(&repo
                .list_locked(&mut tx, &p, &filter, LockMode::Shared)
                .await
                .expect("locked")),
            expected,
            "{filter:?}"
        );
        let (simple, scoped) = counts;
        assert_eq!(
            repo.count_by_type(Some(&mut tx), &p, &filter)
                .await
                .expect("counts"),
            TagCounts { simple, scoped },
            "{filter:?}"
        );
        env.rollback(tx).await;
    }
}

/// FR-TAG-022: the pages of the tags by `name`, then by `value`, each by code point: hyphen, digits,
/// underscore, letters, a text before those that it begins, a simple tag first; not by the written
/// form. The pages of `desc` are the exact reverse.
#[tokio::test]
async fn the_tags_are_paged_by_name_and_value() {
    let (env, p) = Env::project().await;
    let repo = TagRepository::new(env.pool.clone());
    let mut want = [
        ("a", Some("z")),
        ("ab", None),
        ("prioridade", None),
        ("prioridade", Some("1")),
        ("prioridade", Some("2")),
        ("qa", None),
        ("qa", Some("-")),
        ("qa", Some("0")),
        ("qa", Some("_")),
        ("qa", Some("b")),
        ("qa-x", None),
        ("qa1", None),
        ("qa_", None),
        ("qaa", None),
    ];
    // Created in another order than the ids would give.
    for at in [9, 13, 1, 4, 11, 6, 2, 0, 12, 8, 3, 10, 7, 5] {
        let (of, scope) = want[at];
        let new = NewTag::new(name(of), scope.map(value), None, None);
        repo.create(None, &p, &new).await.expect("create");
    }
    let all = TagFilter::default();
    for order in [Order::Asc, Order::Desc] {
        let mut seen = Vec::new();
        for offset in [0, 4, 8, 12] {
            let found = repo
                .list_by_name(None, &p, &all, &page(offset, 4, order))
                .await
                .expect("a page");
            assert_eq!(found.total, 14, "{order:?} {offset}");
            seen.extend(found.items);
        }
        let written: Vec<_> = seen
            .iter()
            .map(|tag| (tag.name.as_str(), tag.value.as_ref().map(TagValue::as_str)))
            .collect();
        assert_eq!(written, want, "{order:?}");
        want.reverse();
    }
    let scoped = TagFilter {
        tag_type: Some(TagType::Scoped),
        search: Some(NameSearch::Name("prioridade".to_owned())),
    };
    let mut tx = env.begin().await;
    let found = repo
        .list_by_name(Some(&mut tx), &p, &scoped, &page(1, 1, Order::Asc))
        .await
        .expect("filtered");
    assert_eq!(found.total, 2);
    assert_eq!(found.items[0].value, Some(value("2")));
    env.rollback(tx).await;
    assert_invalid(
        repo.list_by_name(None, &p, &all, &page(0, 0, Order::Asc))
            .await,
        "tags",
        "limit",
        RULE_LIMIT,
    );
}
