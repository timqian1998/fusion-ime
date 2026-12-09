use super::*;
use crate::settings::{Config, tests::Scratch};
use fusion_core::ranking::MemoryErrorCode;

fn simulate(nav: &mut Navigation, menu: &Menu, keys: &[Key]) -> Effect {
    keys.iter().fold(Effect::None, |_, key| nav.key(*key, menu))
}

#[test]
fn layout_matches_rows_and_updates_header_and_status() {
    let scratch = Scratch::new();
    scratch.external_save(r#"{"scheme":"xiaohe","japanese":false}"#, 1);
    let mut store = scratch.store();
    store.refresh().unwrap();
    let menu = Menu::new(store.current().0, Some(MemoryErrorCode::LockTimeout), false);
    let root = Panel::new(&menu, None);
    assert!(matches!(&root.elements[0].content,
        Content::Header { subtitle } if subtitle == "小鹤双拼 · 中文 · 英文"));
    assert!(matches!(&root.elements[1].content, Content::Status(text) if text.contains("锁超时")));
    let retry = root.hit(255.0, 76.0).unwrap();
    assert_eq!(retry.target, Target::Command(Action::RetryMemory));
    let mut nav = Navigation {
        focus: Some(retry),
        ..Navigation::default()
    };
    nav.refresh(&Menu::new(store.current().0, None, false));
    assert_eq!(nav.focus, None);
    let anchor = root.anchor(Group::Scheme).unwrap();
    assert!(root.elements.iter().any(|element| matches!(
        element.content,
        Content::Group(Group::Scheme, "拼音方案", "小鹤双拼")
    )));
    assert_eq!(anchor.h, 36.0);
    assert_eq!(root.bounds.w, 300.0);
    assert_eq!(
        root.hit(45.0, anchor.y).unwrap().target,
        Target::Group(Group::Scheme)
    );
    assert_eq!(root.hit(45.0, anchor.y - 1.0), None);

    let child = Panel::new(&menu, Some(Group::Scheme));
    assert_eq!(child.bounds.w, 220.0);
    assert!(matches!(&child.elements[1].content,
        Content::Command { entry, style: Style::Row, .. } if entry.text == "小鹤双拼" && entry.radio));
}

#[test]
fn keyboard_starts_without_focus_and_supports_controls_and_escape_order() {
    let menu = Menu::new(&Config::default(), None, false);
    let mut nav = Navigation::default();
    assert_eq!(nav.focus, None);
    assert_eq!(nav.key(Key::Accept, &menu), Effect::None);
    nav.key(Key::Previous, &menu);
    assert_eq!(nav.focus.unwrap().target, Target::Command(Action::About));
    let effect = simulate(&mut nav, &menu, &[Key::Next, Key::Next, Key::Accept]);
    assert_eq!(
        effect,
        Effect::Dispatch {
            action: Action::InputMode(true),
            keep_open: true
        }
    );
    nav.key(Key::Next, &menu);
    assert_eq!(
        nav.focus.unwrap().target,
        Target::Command(Action::Edit(Edit::ToggleJapanese))
    );
    simulate(&mut nav, &menu, &[Key::Next, Key::Next, Key::Right]);
    assert_eq!(nav.open, Some(Group::Scheme));
    assert_eq!(
        nav.focus.unwrap().target,
        Target::Command(Action::Edit(Edit::Scheme("quanpin")))
    );
    let effect = simulate(&mut nav, &menu, &[Key::Next, Key::Accept]);
    assert_eq!(
        effect,
        Effect::Dispatch {
            action: Action::Edit(Edit::Scheme("xiaohe")),
            keep_open: false
        }
    );
    assert_eq!(nav.key(Key::Left, &menu), Effect::None);
    assert_eq!(nav.focus.unwrap().target, Target::Group(Group::Scheme));
    assert_eq!(nav.key(Key::Accept, &menu), Effect::None);
    assert_eq!(nav.key(Key::Escape, &menu), Effect::None);
    assert_eq!(nav.key(Key::Escape, &menu), Effect::Close);
}

#[test]
fn hit_testing_rejects_locked_and_disabled_actions_and_requires_matching_release() {
    let scratch = Scratch::new();
    scratch.external_save(r#"{"incognito":true}"#, 1);
    let mut store = scratch.store();
    store.refresh().unwrap();
    let menu = Menu::new(store.current().0, None, false);
    let root = Panel::new(&menu, None);
    let chinese = root.hit(64.0, 111.0).unwrap();
    let japanese = root.hit(130.0, 111.0).unwrap();
    let mut nav = Navigation::default();
    assert_eq!(chinese.target, Target::Chinese);
    for (down, up) in [(chinese, chinese), (japanese, chinese)] {
        nav.mouse_down(Some(down));
        assert_eq!(nav.mouse_up(Some(up)), Effect::None);
    }
    nav.mouse_down(Some(japanese));
    assert_eq!(
        nav.mouse_up(Some(japanese)),
        Effect::Dispatch {
            action: Action::Edit(Edit::ToggleJapanese),
            keep_open: true,
        }
    );
    let anchor = root.anchor(Group::Dictionary).unwrap();
    let group = root.hit(anchor.x, anchor.y);
    nav.mouse_move(group, true);
    assert_eq!(nav.open, Some(Group::Dictionary));
    nav.mouse_move(None, false); // Gap between panels.
    let sub = Panel::new(&menu, nav.open);
    let export = sub.hit(8.0, 8.0).unwrap();
    assert!(export.disabled);
    nav.mouse_move(Some(export), false);
    nav.mouse_down(Some(export));
    assert_eq!(nav.mouse_up(Some(export)), Effect::None);
    assert_eq!(nav.key(Key::Next, &menu), Effect::None);
    assert_eq!(nav.focus, None);
    assert_eq!(nav.key(Key::Escape, &menu), Effect::None);
    assert_eq!(nav.focus, group);
}

#[test]
fn positions_stay_on_the_clicked_monitor_at_each_taskbar_edge() {
    let menu = Menu::new(&Config::default(), None, false);
    let root = Panel::new(&menu, None);
    let work = Rect::new(-1920.0, 40.0, 1880.0, 1000.0);
    for point in [
        (-75.0, 1060.0),
        (-1200.0, 20.0),
        (-1940.0, 500.0),
        (-15.0, 500.0),
    ] {
        let placed = root.bounds.root_at(point, work).unwrap();
        assert!(placed.x >= work.x && placed.right() <= work.right());
        assert!(placed.y >= work.y && placed.bottom() <= work.bottom());
    }
    let right = root.bounds.root_at((-75.0, 1060.0), work).unwrap();
    assert_eq!(right.bottom(), work.bottom() - 8.0);
    let top = root.bounds.root_at((-100.0, 20.0), work).unwrap();
    assert_eq!(top.y, work.y + 8.0);
    let left = root.bounds.root_at((-1940.0, 500.0), work).unwrap();
    assert_eq!(left.x, work.x + 8.0);
    let child = Panel::new(&menu, Some(Group::Scheme));
    let anchor = root.anchor(Group::Scheme).unwrap();
    assert_eq!(
        child
            .bounds
            .child_at(right, anchor, Group::Scheme, work)
            .unwrap()
            .right(),
        right.x - 4.0
    );
    assert_eq!(
        child
            .bounds
            .child_at(left, anchor, Group::Scheme, work)
            .unwrap()
            .x,
        left.right() + 4.0
    );
    let narrow = Rect::new(0.0, 0.0, 600.0, 650.0);
    let centered = root.bounds.root_at((400.0, 640.0), narrow).unwrap();
    assert!(
        child
            .bounds
            .child_at(centered, anchor, Group::Scheme, narrow)
            .is_some()
    );
}
