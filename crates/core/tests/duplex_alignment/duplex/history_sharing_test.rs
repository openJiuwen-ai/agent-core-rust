use super::*;

#[test]
fn append_shares_rows_across_full_and_partial_blocks_and_isolates_branches() {
    let mut current = Snapshot::default();
    for i in 0..301 {
        let row = Message::user(i.to_string(), "original");
        let next = current
            .with_segment(vec![row], Attributes::new(), Attributes::new())
            .unwrap();
        assert_eq!(current.history.len(), i);
        assert_eq!(next.history.len(), i + 1);
        for (old, new) in current.history.iter().zip(next.history.iter()) {
            assert!(std::ptr::eq(old, new));
        }
        current = next;
    }
    let branch = current
        .with_segment(
            vec![Message::user("id", "branch")],
            Attributes::new(),
            Attributes::new(),
        )
        .unwrap();
    assert_eq!(current.history.last().unwrap().id, "300");
    assert_eq!(branch.history.last().unwrap().id, "id");
    assert_eq!(branch.revision, 302);
    let json = serde_json::to_value(&branch).unwrap();
    assert_eq!(json["history"][301]["content"], "branch");
    let decoded: Snapshot = serde_json::from_value(json).unwrap();
    assert_eq!(branch.history, decoded.history);
    assert_eq!(branch.history.get(302), None);
    assert_eq!(branch.history.iter().rev().count(), 302);
    assert_eq!(branch.history[..128], branch.history[..=127]);
    assert_eq!(branch.history[128..301], branch.history[128..=300]);
    assert_eq!(branch.history[..].len(), 302);
    assert_eq!(branch.history[301..][0].content, "branch");
}

#[test]
fn snapshot_revision_overflow_does_not_publish_changes() {
    let base = Snapshot {
        revision: u64::MAX,
        ..Default::default()
    };
    assert!(base
        .with_segment(
            vec![Message::user("u", "hello")],
            Attributes::new(),
            Attributes::new()
        )
        .is_err());
    assert!(base.history.is_empty());
}
