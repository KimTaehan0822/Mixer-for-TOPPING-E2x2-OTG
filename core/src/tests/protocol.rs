use super::*;
use crate::protocol::*;

#[test]
fn encode_lays_out_the_17_bytes() {
	assert_eq!(hex(&encode(Report { group: 0x61, item: 5, value: 0x01c851f8 })), "00223320010161050".to_owned() + "1c851f80000667700");
}

#[test]
fn a_negative_value_encodes_as_twos_complement() {
	assert_eq!(hex(&encode(Report { group: 0x61, item: 5, value: -0x02000000 })), "0022332001016105fe0000000000667700");
}

#[test]
fn js_round_matches_javascript() {
	for (x, want) in [(-0.5, 0.0), (0.5, 1.0), (-1.5, -1.0), (2.5, 3.0), (0.49999999999999994, 0.0), (-0.6, -1.0)] {
		assert_eq!(js_round(x), want, "{x}");
	}
}

#[test]
fn db_golden() {
	let rows = golden("db.json");
	assert_eq!(rows.as_array().unwrap().len(), 801);
	for r in rows.as_array().unwrap() {
		let (db, raw) = (r["db"].as_f64().unwrap(), r["raw"].as_f64().unwrap());
		assert_eq!(db_to_raw(db), raw, "{db}");
		assert!((raw_to_db(raw) - r["back"].as_f64().unwrap()).abs() < 1e-12, "{db}");
	}
}

#[test]
fn db_to_raw_matches_observed_values() {
	assert_eq!(db_to_raw(0.0), 0x02000000 as f64);
	assert!((db_to_raw(-1.0) - 0x01c851f8 as f64).abs() <= 32.0);
	assert!((db_to_raw(-3.0) - 0x016a77cc as f64).abs() <= 32.0);
	assert_eq!(db_to_raw(f64::NEG_INFINITY), 0.0);
	assert_eq!(raw_to_db(0.0), f64::NEG_INFINITY);
}

#[test]
fn decode_rejects_a_wrong_header_or_tail() {
	let ok = encode(Report { group: 1, item: 2, value: 3 });
	assert_eq!(decode(&ok), Some(Report { group: 1, item: 2, value: 3 }));
	for at in [1, 15] {
		let mut bad = ok;
		bad[at] = 0;
		assert_eq!(decode(&bad), None);
	}
	assert_eq!(decode(&ok[..10]), None);
}

#[test]
fn the_reports_of_the_app_round_trip() {
	let all = startup_reports();
	assert_eq!(all.len(), 138);
	for h in all {
		assert_eq!(hex(&encode(decode(&unhex(&h)).unwrap())), h);
	}
}

#[test]
fn model_constants() {
	assert_eq!(MIX_GROUPS[3], [0x67, 0x68]);
	assert_eq!(GAIN_OUT12, (0x35, 2));
	assert_eq!(STORE, Report { group: 0x11, item: 5, value: 1 });
}

// --- meters ---

type Row = (u32, Option<Meter>, u8);
fn meters(file: &str) -> Vec<Row> {
	let mut p = MeterParser::default();
	fixture(file)
		.lines()
		.filter(|l| !l.trim().is_empty())
		.map(|l| {
			let f: Vec<_> = l.trim().split('\t').collect();
			let b = unhex(f[2]);
			(f[1].parse().unwrap(), p.parse(&b), b[5])
		})
		.collect()
}
fn ch(name: &str) -> MeterChannel {
	MeterChannel::from_name(name).unwrap()
}
fn median(rows: &[Row], from: u32, to: u32, name: &str) -> f64 {
	let mut v: Vec<f64> = rows.iter().filter(|r| r.0 >= from && r.0 <= to).filter_map(|r| r.1).filter(|m| m.channel == ch(name)).map(|m| m.db).collect();
	v.sort_by(f64::total_cmp);
	v[v.len() / 2]
}
fn one(h: &str) -> Option<Meter> {
	MeterParser::default().parse(&unhex(h))
}

#[test]
fn a_single_meter_report() {
	let m = one("22332001013101FFFFFF391AFA667700").unwrap();
	assert_eq!(m.channel, ch("out1L_A"));
	assert!((m.db + 19.89).abs() < 0.01);
	assert!(MeterParser::default().parse(&[0; 16]).is_none());
	assert!(MeterParser::default().parse(&[0x22]).is_none());
}

#[test]
fn a_burst_maps_to_channels_and_the_second_33_01_is_mobile_r() {
	let rows = meters("meter-calibration.tsv");
	let first = rows.iter().position(|r| r.2 == 0x5a).unwrap();
	let got: Vec<_> = rows[first..first + 12].iter().map(|r| r.1.unwrap().channel).collect();
	let want = ["spdifL_B", "spdifR_B", "out1L_A", "out2R_A", "mobileL_A", "mobileR_A", "out1L_B", "out2R_B", "mobileL_B", "mobileR_B", "pb12L_A", "pb12R_A"];
	assert_eq!(got, want.map(ch));
}

#[test]
fn tones_and_silence() {
	let rows = meters("meter-calibration.tsv");
	assert!(rows.iter().filter(|r| (10000..=18000).contains(&r.0)).filter_map(|r| r.1).all(|m| m.db <= -60.0));
	for c in ["out1L_A", "out2R_A", "mobileL_A", "mobileR_A", "spdifL_B", "pb12L_A", "pb12R_A"] {
		assert!((median(&rows, 20500, 27500, c) + 20.0).abs() < 0.3, "{c}");
	}
	for c in ["out1L_A", "mobileL_A", "spdifL_B"] {
		assert!(median(&rows, 39500, 43500, c).abs() < 0.3, "{c}");
	}
	for c in ["out2R_A", "mobileR_A", "spdifR_B"] {
		assert!(median(&rows, 39500, 43500, c) <= -60.0, "{c}");
	}
}

#[test]
fn a_tone_on_playback_3_4_shows_there_and_on_loopback_1_2() {
	let rows = meters("meter-pb34.tsv");
	let t0 = rows.iter().find(|r| r.1.is_some_and(|m| m.channel == ch("pb34L_A") && m.db > -30.0)).unwrap().0;
	for c in ["pb34L_A", "pb34R_A", "lp12L_A", "lp12R_A"] {
		assert!((median(&rows, t0 + 500, t0 + 5000, c) + 20.0).abs() < 0.5, "{c}");
	}
	assert!(rows.iter().all(|r| r.1.is_some_and(|m| m.channel != ch("pb12L_A") && m.channel != ch("pb12R_A"))));
}

#[test]
fn input_and_otg_meters_send_item_04() {
	let m = one("22332001012104FFFFFD7ED875667700").unwrap();
	assert_eq!(m.channel, ch("in1L_A"));
	assert!((m.db + 64.1).abs() < 0.1);
	assert_eq!(one("22332001012304FFFFFC796834667700").unwrap().channel, ch("in2R_A"));
	assert_eq!(one("22332001012204FFFFFF196135667700").unwrap().channel, ch("otgL_A"));
	assert_eq!(one("22332001012404FFFFFF196135667700").unwrap().channel, ch("otgR_A"));
	// item 04 elsewhere is unseen: ignored
	assert!(one("22332001014104FFFFFD7ED875667700").is_none());
}
