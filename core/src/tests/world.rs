use crate::win::{from_wide, to_wide};
use crate::world::*;

const CMD: &str = r#""C:\Users\x\AppData\Roaming\Elgato\StreamDeck\NodeJS\24.1.0\node.exe" "C:\Users\x\AppData\Roaming\Elgato\StreamDeck\Plugins\com.haeunga0822.topping-e2x2.sdPlugin\bin\plugin.js" -port 28196 -pluginUUID ABC"#;

#[test]
fn plugin_is_found() {
	assert!(is_plugin(None, Some(CMD)));
}

#[test]
fn plugin_is_found_in_any_letter_case() {
	assert!(is_plugin(None, Some(&CMD.to_uppercase())));
}

#[test]
fn another_plugin_or_a_test_run_is_not() {
	for cmd in [
		&CMD.replace("com.haeunga0822.topping-e2x2", "com.other.plugin"),
		&CMD.replace("-pluginUUID", "-x"),
		r#"node --test C:\work\com.haeunga0822.topping-e2x2.sdPlugin\test"#,
	] {
		assert!(!is_plugin(Some(r"C:\Program Files\nodejs\node.exe"), Some(cmd)), "{cmd}");
	}
}

#[test]
fn unreadable_node_of_stream_deck_counts_as_running() {
	assert!(is_plugin(Some(r"C:\Users\x\AppData\Roaming\Elgato\StreamDeck\NodeJS\24.1.0\node.exe"), None));
	assert!(!is_plugin(Some(r"C:\Program Files\nodejs\node.exe"), None));
	assert!(is_plugin(None, None));
}

#[test]
fn registry_text_round_trips() {
	for t in ["", r#""C:\프로그램\ToppingPro.lnk" --autostart"#] {
		assert_eq!(from_wide(&to_wide(t)), t);
	}
	assert_eq!(to_wide("a"), [b'a', 0, 0, 0]);
	// values without the closing zero exist
	assert_eq!(from_wide(&[b'a', 0]), "a");
}
