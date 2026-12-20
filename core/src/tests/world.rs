use crate::win::{from_wide, to_wide};
use crate::world::*;

const CMD: &str = r#""C:\Users\x\AppData\Roaming\Elgato\StreamDeck\NodeJS\24.1.0\node.exe" "C:\Users\x\AppData\Roaming\Elgato\StreamDeck\Plugins\com.haeunga0822.topping-e2x2.sdPlugin\bin\plugin.js" -port 28196 -pluginUUID ABC"#;

#[test]
fn plugin_is_found() {
	assert_eq!(is_plugin(None, Some(CMD)), Plugin::Running);
}

#[test]
fn plugin_is_found_in_any_letter_case() {
	assert_eq!(is_plugin(None, Some(&CMD.to_uppercase())), Plugin::Running);
}

#[test]
fn another_plugin_or_a_test_run_is_not() {
	for cmd in [
		&CMD.replace("com.haeunga0822.topping-e2x2", "com.other.plugin"),
		&CMD.replace("-pluginUUID", "-x"),
		r#"node --test C:\work\com.haeunga0822.topping-e2x2.sdPlugin\test"#,
	] {
		assert_eq!(is_plugin(Some(r"C:\Program Files\nodejs\node.exe"), Some(cmd)), Plugin::No, "{cmd}");
	}
}

#[test]
fn an_unreadable_node_is_unsure_unless_it_is_elsewhere() {
	assert_eq!(is_plugin(Some(r"C:\Users\x\AppData\Roaming\Elgato\StreamDeck\NodeJS\24.1.0\node.exe"), None), Plugin::Unsure);
	assert_eq!(is_plugin(Some(r"C:\Program Files\nodejs\node.exe"), None), Plugin::No);
	assert_eq!(is_plugin(None, None), Plugin::Unsure);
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

#[test]
fn listener_of_takes_only_the_plugins_loopback_port() {
	let rows = [(9, [127, 0, 0, 1], 9000), (7, [0, 0, 0, 0], 5000), (7, [127, 0, 0, 1], 8756), (7, [127, 0, 0, 1], 9100), (8, [127, 0, 0, 1], 8000)];
	assert_eq!(listener_of(&rows, 7), Some(8756));
	assert_eq!(listener_of(&rows, 3), None);
}
