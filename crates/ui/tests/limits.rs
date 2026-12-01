//! A text field takes what can be stored (one process of its own: the limit is the application's).
use pn_ui::text::edit::{Edit, set_text_limits};

#[test]
fn what_is_typed_or_pasted_beyond_the_limit_is_left_out() {
    set_text_limits(10, 20);
    let mut e = Edit::new("");
    assert!(e.insert("123456789", None) && e.insert("abc", None));
    assert_eq!(e.text, "123456789a");
    assert!(!e.insert("x", None));
    // a character is never cut in two, and what is replaced makes room
    let mut e = Edit::new("12345678");
    assert!(!e.insert("标题", None) && e.text == "12345678");
    assert!(e.insert("标题", Some(0..4)));
    assert_eq!(e.text, "标题5678");
    // several lines
    let mut e = Edit::new("");
    e.multiline = true;
    e.insert(&"y".repeat(50), None);
    assert_eq!(e.text.len(), 20);
    // a text that was longer before stays, and can become shorter
    let mut e = Edit::new("a text that is too long");
    assert!(e.insert("", Some(0..7)) && e.text == "that is too long" && !e.insert("x", None));
}
