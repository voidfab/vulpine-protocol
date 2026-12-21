#![cfg(feature = "reply-paint")]

use vulpine_protocol::ReplyTiming;

#[test]
fn director_reply_window_paint_binds_every_wait_not_just_the_headline() {
    let reply = |end| {
        ReplyTiming::from_spans([
            (0, 120),
            (120, 1240),
            (1240, 1260),
            (1260, 1510),
            (1510, end),
        ])
        .unwrap()
    };
    let card = |end| reply(1650).card(Some(&[reply(1550), reply(end)]));
    let first = card(1860);
    let id = "render-1";
    let key = ReplyTiming::paint_key("reply-1", id, &first).unwrap();
    let mut changed = card(1861);
    assert_eq!(first.summary, changed.summary);
    assert_ne!(
        ReplyTiming::paint_key("reply-1", id, &changed).unwrap(),
        key
    );
    assert_ne!(
        ReplyTiming::paint_key("reply-1", "render-2", &first).unwrap(),
        key
    );
    // A new connection can mint render-1 again. Even two identical
    // measurements must not let an old transcript acknowledge the new one.
    assert_ne!(ReplyTiming::paint_key("reply-2", id, &first).unwrap(), key);
    // When no prior reading exists a patch changes only the summary.
    // Neither an old paint nor an absent second table can satisfy it.
    let opening = ReplyTiming::paint_key("reply-1", id, &reply(1650).card(None)).unwrap();
    let empty = ReplyTiming::paint_key("reply-1", id, &reply(1650).card(Some(&[]))).unwrap();
    assert_ne!(opening, empty);
    assert!(ReplyTiming::paint_key("", id, &first).is_none());
    let echoed = serde_json::from_value(serde_json::to_value(first).unwrap()).unwrap();
    assert_eq!(ReplyTiming::paint_key("reply-1", id, &echoed), Some(key));
    for bad in ["", "x\n", "x y", &"a".repeat(65)] {
        assert_eq!(ReplyTiming::paint_key("reply-1", bad, &echoed), None);
    }
    changed.summary = "Other".into();
    assert_eq!(ReplyTiming::paint_key("reply-1", id, &changed), None);
}
