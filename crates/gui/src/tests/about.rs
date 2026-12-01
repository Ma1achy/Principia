//! The About window's text carries the commit the build was stamped with, and says which kind of build it is. The
//! check also runs on text it must reject (through `rejects`).

use super::support::rejects;
use crate::about::{commit_url, lines, COMMIT, TAG};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
const TAGGED: &str = "indev-20261201-0123456";

/// The text for `tag` and `commit` carries the commit in full, and says "Indev build" with the tag only when tagged.
fn check(tag: &str, commit: &str) {
    let text = lines(tag, commit).join("\n");
    assert!(text.contains(commit), "the commit is not in {text:?}");
    assert!(text.contains(tag), "the tag is not in {text:?}");
    assert_eq!(text.contains("Indev build"), !tag.is_empty(), "{text:?}");
    assert_eq!(
        text.contains("development build"),
        tag.is_empty(),
        "{text:?}"
    );
}

#[test]
fn about_text_carries_the_stamped_commit() {
    check(TAGGED, SHA);
    check("", SHA);
    // This very build, as build.rs stamped it.
    check(TAG, COMMIT);
    assert_eq!(
        commit_url(SHA).as_deref(),
        Some(format!("https://github.com/Ma1achy/Principia/commit/{SHA}").as_str())
    );
    assert_eq!(commit_url("unknown"), None);
}

#[test]
fn about_text_check_rejects_a_missing_commit_and_a_wrong_kind() {
    rejects("text without the commit", || {
        let text = lines("", SHA).join("\n");
        assert!(text.contains("fedcba9876543210fedcba9876543210fedcba98"));
    });
    rejects("a tagged build called a development build", || {
        let text = lines(TAGGED, SHA).join("\n");
        assert!(text.contains("development build"));
    });
}

/// Help › About opens the window, which shows the build's commit; its Close button closes it again.
#[test]
fn help_about_opens_a_window_showing_the_commit() {
    use super::support::{click, frame_texts, headless, mock_app};
    let mut app = mock_app();
    let mut h = headless();
    assert!(!app.about_open);
    click(&mut h, &mut app, "Help");
    click(&mut h, &mut app, crate::explore::top_bar::ABOUT.1);
    assert!(app.about_open);
    let texts = frame_texts(&mut h, &mut app);
    let wanted = format!("Commit: {COMMIT}");
    assert!(texts.contains(&wanted), "{texts:?}");
    click(&mut h, &mut app, "Close");
    assert!(!app.about_open);
    rejects("a closed window", || assert!(app.about_open));
}
