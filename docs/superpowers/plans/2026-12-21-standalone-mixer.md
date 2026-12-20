# 독립 믹서 프로그램 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 스트림덱 없이 혼자 실행되는 TOPPING E2x2 OTG 믹서 프로그램(윈도우)을 만든다.

**Architecture:** 창과 상관없는 일은 모두 `core` 라이브러리에 둔다. `core` 안에서는 엔진 스레드 하나가 믹서 값, 파일, 플러그인 감시를 맡고, USB 쓰기는 장치 스레드가, 주소는 axum이 맡는다. `app`은 창, 트레이, 한 번만 실행만 하는 얇은 Tauri 프로그램이다. 화면은 플러그인의 화면 파일을 옮겨 쓴다.

**Tech Stack:** Rust 1.100.1 (edition 2024), Tauri 2.13.1, hidapi 2.6.7, axum 0.8.9, tokio 1.54.2, serde_json 1.0.157, encoding_rs 0.8.44, windows-sys 0.61.2, winreg 0.56.0, WebView2, NSIS. 시험용: tempfile 3.27.0, Node 24.

**Spec:** [docs/superpowers/specs/2026-12-20-standalone-mixer-design.md](../specs/2026-12-20-standalone-mixer-design.md) (2026-12-21 사용자 승인)

아래에서 **원본**은 `~\streamdeck-topping-e2x2`의 태그 `v2.0.0`이다. "원본 `src/…`를 옮긴다"는 그 파일의 동작을 그대로 Rust로 쓴다는 뜻이고, 다르게 할 것만 따로 적는다.

## 설계에서 바꾸는 점

계획을 쓰며 코드를 다시 보고 세 가지를 바꿨다. 사용자가 이 계획을 승인하면 설계 문서도 함께 고친다(작업 1).

1. **플러그인에게서 넘겨받을 때는 날짜와 상관없이 플러그인의 값이 우리 자동 저장보다 먼저다.** 설계는 "가장 최근 파일"이었다. 그런데 플러그인은 켜질 때 예전 값을 장치에 보내고도 파일은 새로 쓰지 않는다. 그러면 우리 파일이 더 최근으로 보여서, 플러그인이 꺼질 때 소리가 튈 수 있다. 토핑 작업 공간 파일이 플러그인 파일보다 새것이면 그때는 작업 공간을 쓴다.
   - **남는 한계:** 이 프로그램이 꺼져 있는 동안 플러그인이 켜졌다가 아무 값도 안 바꾸고 꺼졌다면 알 수 없다. 이때는 가장 최근 파일을 쓴다.
2. **창은 항상 자기만의 번호로 열고, 8757은 OBS 독 전용으로 둔다.** 8757이 막혀 있거나 번호를 바꿔도 창은 끊기지 않는다. 화면과 보안 검사는 양쪽이 같다.
3. **자동 시작과 파일 감시는 외부 부품 없이 한다.** 자동 시작은 토핑 앱 막기에 쓰는 레지스트리 코드를 같이 쓰고, 작업 공간 파일은 0.25초마다 시각과 크기를 본다.

## Global Constraints

- 사용자에게 보이는 글은 한국어, English, 日本語 세 언어를 모두 쓴다. 사용자에게 하는 말은 한국어로만 한다.
- 원본 저장소는 **읽기만** 한다. 복사본은 임시 폴더에서만 다룬다.
- **시험에서 48V를 절대 보내지 않는다.** USB 드라이버를 건드리지 않는다.
- 자동 시험은 진짜 장치, 레지스트리, 프로세스, `C:\Program Files\TOPPING Pro`, `%APPDATA%`, `%LOCALAPPDATA%`를 쓰지 않는다. 폴더는 `tempfile`, 나머지는 `FakeWorld`(작업 9)를 쓴다.
- 다음은 하기 전에 매번 사용자에게 묻는다: 실제 장치 시험, 플러그인이나 스트림덱 끄기, 토핑 앱 켜고 끄기, 전원 껐다 켜기, 데스크톱 창을 띄우는 프로그램 실행. Claude의 셸에서 스트림덱을 켜지 않는다.
- Claude의 셸은 `AppData`와 `HKCU`의 사본을 본다. 진짜 상태는 앱의 터미널(`run_in_terminal`)로 확인한다.
- 올리기(push), 깃허브 저장소, 배포, 버전 번호는 사용자가 말할 때만 한다. 그때까지 버전은 `0.1.0`이다.
- git 설정을 바꾸지 않는다. 커밋할 때마다 원본 저장소 마지막 커밋의 작성자를 `git -c user.name=… -c user.email=…`로 넘기고, 끝에 `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`를 쓴다.
- 이름: `Mixer for TOPPING E2x2 OTG`, 내부 이름 `com.haeunga0822.e2x2-mixer`, 실행 파일 `e2x2-mixer.exe`, OBS 독 기본 포트 `8757`, 라이선스 MIT.
- 부품 버전은 위 Tech Stack의 값을 `=`로 고정하고 `Cargo.lock`을 커밋한다.

## Review Focus

설계가 말하지 않았지만 쓰는 사람이 겪기 쉬운 다섯 가지. 시험은 괄호 안의 작업에 넣었다.

1. 플러그인이 값을 안 바꾸고 꺼짐: 우리 파일이 더 새것이어도 플러그인의 값을 이어받는다 (작업 12, `after_the_plugin_its_values_win_even_when_ours_are_newer`).
2. 이 프로그램의 `settings.json`이 깨짐: 켜지지 않는 대신 기본값으로 켜진다 (작업 5, `broken_settings_mean_defaults`).
3. 모니터를 떼어 창 위치가 화면 밖이 됨: 보이는 화면 가운데에 열린다 (작업 15, `a_window_outside_every_screen_is_centred`).
4. 플러그인 폴더 이름의 대소문자가 다름: 그래도 켜져 있다고 알아본다 (작업 9, `plugin_is_found_in_any_letter_case`).
5. 윈도우 절전에서 깨어남: 장치가 끊겼다 다시 붙은 것으로 처리해 값 전체를 한 번만 보낸다 (작업 8, `a_second_attach_sends_everything_once`, 실제 확인은 작업 17).

## 파일 지도

```
Cargo.toml                workspace, 버전 고정
core/Cargo.toml           e2x2-core (창 없음, Tauri 없음)
core/src/protocol/        report.rs(신호) meter.rs(미터) model.rs(번호표)
core/src/state/           mixer.rs(값) crosspoints.rs(값→신호) labels.rs(이름표)
core/src/actions.rs       볼륨, 게인, Pan 계산
core/src/files.rs         두 곳에 저장, 바꿔치기
core/src/autosave.rs settings.rs log.rs
core/src/workspace/       tpwork.rs applog.rs watch.rs names_file.rs names.rs save.rs
core/src/connection.rs    값 한 벌과 보낼 것 정하기
core/src/device.rs        USB 스레드
core/src/world.rs         바깥 세상 trait, FakeWorld
core/src/win.rs           진짜 프로세스, 레지스트리 (World 구현)
core/src/app_block.rs     토핑 앱 막기
core/src/web/             commands.rs view.rs hub.rs server.rs
core/src/engine.rs        엔진 스레드, 넘겨주고 넘겨받기
core/examples/demo.rs     가짜 장치로 화면만 보는 개발용 실행 (배포 안 함)
app/                      src/main.rs window.rs, tauri.conf.json, icons/, installer.nsh
ui/                       index.html mixer.css mixer.js i18n.js
tools/golden.mjs          정답지 만들기
core/tests/fixtures/      원본 예제와 golden/
ui-tests/page.test.mjs    화면 시험
```

`core`와 `app`을 나눈 까닭: `core` 시험이 Tauri를 컴파일하지 않아 빠르고, 창 없는 부분에 창 코드가 섞이지 않는다.

---

### Task 1: 저장소 뼈대와 정답지

**Files:**
- Create: `.gitignore`, `.gitattributes`, `LICENSE`, `Cargo.toml`, `core/Cargo.toml`, `core/src/lib.rs`, `tools/golden.mjs`, `core/tests/fixtures/**`
- Modify: 설계 문서 (위 "설계에서 바꾸는 점" 반영, 상태를 "2026-12-21 승인"으로)

**Interfaces:**
- Produces: `core/tests/fixtures/`에 원본 예제 네 개(`workspace.TPwork`, `app-startup-reports.tsv`, `meter-calibration.tsv`, `meter-pb34.tsv`)와 `golden/` 다섯 개:
  - `startup.json`: `{ "reports": ["<34자리 hex>", …] }`, 예제 작업 공간의 전체 신호 138개
  - `db.json`: `[{ "db", "raw", "back" }]`, -60.0 ~ +20.0을 0.1씩
  - `states.json`: `[{ "state": MixerState, "reports": [hex], "view": {…} }]`, 무작위 상태 200개
  - `commands.json`: `{ "start": MixerState, "steps": [{ "body", "result", "reports": [hex], "state": MixerState }] }`, 손으로 적은 조작 전부와 무작위 조작 2,000개를 이어서 실행
  - `tpwork.json`: `[{ "state", "names", "text" }]`, 쓰기 결과 20개
- `core` 부품: `hidapi`, `axum`, `tokio`(`rt-multi-thread`,`net`,`sync`,`time`,`macros`), `serde`(`derive`), `serde_json`(`preserve_order`,`float_roundtrip`), `encoding_rs`, `windows-sys`, `winreg`. `float_roundtrip`이 없으면 소수의 마지막 자리가 자바스크립트와 달라진다.

- [ ] **Step 1:** `.gitignore`에 `target/`, `node_modules/`를, `.gitattributes`에 `* text=auto eol=lf`와 `core/tests/fixtures/** -text`를 적는다. 정답지는 줄바꿈까지 같아야 한다.
- [ ] **Step 2:** `tools/golden.mjs <원본 경로>`를 쓴다. 순서: ① `git -C <원본> archive v2.0.0`을 `mkdtemp` 폴더에 푼다 ② 원본의 `node_modules`를 그 폴더로 복사한다(내려받기 없음) ③ 그 폴더에서 `node node_modules/typescript/bin/tsc` ④ `dist/`를 불러와 정답지를 만든다 ⑤ 임시 폴더를 지운다. 무작위 수는 씨앗이 고정된 `mulberry32(1)`을 쓴다. 가짜 장치는 원본 `test/web-commands.test.mjs`의 `setup`과 같은 방법으로 만든다. 무작위 조작에는 범위 밖 값과 잘못된 형식도 10% 섞는다. `confirm: true`인 48V 조작도 들어가지만 가짜 장치에만 쓴다.
- [ ] **Step 3:** 두 번 실행해 결과가 같은지 본다. Run: `node tools/golden.mjs ~/streamdeck-topping-e2x2` 후 `git add -A; git diff --cached --stat`, 다시 실행 후 `git diff --stat`. Expected: 두 번째에는 바뀐 파일 없음.
- [ ] **Step 4:** 원본이 그대로인지 본다. Run: `git -C ~/streamdeck-topping-e2x2 status --short`. Expected: `?? release/` 한 줄뿐 (작업 전부터 있던 것).
- [ ] **Step 5:** Run: `cargo test -p e2x2-core`. Expected: 컴파일되고 시험 0개. Commit: `chore: skeleton and golden files from the plugin v2.0.0`

### Task 2: 신호와 미터 (`protocol`)

**Files:** Create `core/src/protocol/{mod,report,meter,model}.rs`. 원본 `src/protocol/*.ts`, `src/model/e2x2.ts`.

**Interfaces — Produces:**
```rust
pub struct Report { pub group: u8, pub item: u8, pub value: i32 }      // Copy, PartialEq, Debug
pub fn encode(r: Report) -> [u8; 17];
pub fn decode(buf: &[u8]) -> Option<Report>;                            // 17바이트, 앞에 report ID
pub fn js_round(x: f64) -> f64;                                         // Math.round와 같다
pub fn db_to_raw(db: f64) -> f64;
pub fn raw_to_db(raw: f64) -> f64;                                      // 0 → -inf
pub enum MeterChannel { … }                                             // 원본 BASE의 채널 × A/B
pub struct Meter { pub channel: MeterChannel, pub db: f64 }
#[derive(Default)] pub struct MeterParser { … }
impl MeterParser { pub fn parse(&mut self, bytes: &[u8]) -> Option<Meter>; }   // 16바이트, 34 01 바로잡기 포함
pub const STORE: Report;                                                // 11 05 = 1
```
`model.rs`는 원본의 번호표를 같은 이름의 `const`로 둔다. `level`과 축 계산은 화면이 하므로 옮기지 않는다.

- [ ] **Step 1:** 시험을 쓴다.
```rust
#[test] fn js_round_matches_javascript() {
    for (x, want) in [(-0.5, 0.0), (0.5, 1.0), (-1.5, -1.0), (2.5, 3.0), (0.49999999999999994, 0.0), (-0.6, -1.0)] { assert_eq!(js_round(x), want, "{x}"); }
}
#[test] fn db_golden() { /* db.json의 모든 줄: db_to_raw(db) == raw, (raw_to_db(raw) - back).abs() < 1e-12 */ }
#[test] fn encode_lays_out_the_17_bytes() {
    assert_eq!(hex(&encode(Report { group: 0x61, item: 5, value: -0x02000000 })), "0022332001016105fe0000000000667700");
}
```
마지막 시험의 기대값은 원본 `encodeReport`의 자리(1~5 머리, 6 group, 7 item, 8~11 값, 14 `66`, 15 `77`)를 손으로 적은 것이다. 길이가 34자리인지 먼저 확인한다. 원본 `test/report.test.mjs`(`model constants` 포함)와 `test/meter.test.mjs`에서 `level`을 뺀 나머지도 같은 이름으로 옮긴다.
- [ ] **Step 2:** Run: `cargo test -p e2x2-core protocol`. Expected: 컴파일 실패(없는 함수).
- [ ] **Step 3:** 위 시그니처대로 구현한다. `js_round`: `let f = x.floor(); if x - f >= 0.5 { f + 1.0 } else { f }`.
- [ ] **Step 4:** 같은 명령. Expected: 모두 통과. Commit: `feat: reports and meters`

### Task 3: 믹서 값과 값→신호 (`state`)

**Files:** Create `core/src/state/{mod,mixer,crosspoints,labels}.rs`. 원본 `src/state/{mixer-state,crosspoints,labels}.ts`.

**Interfaces — Produces:**
```rust
// 모두 Clone, PartialEq, Debug, Serialize, Deserialize, #[serde(rename_all = "camelCase")]
pub struct MixChannel { pub vol_l: f64, vol_r, pan_l, pan_r: f64, mute_l, mute_r, solo_l, solo_r, phase_l, phase_r, link: bool }
pub struct Input { pub gain: f64, pub mute, solo, phase, p48v, inst, mon: bool }
pub struct Route { pub vol_l: f64, pub vol_r: f64, pub mute_l: bool, pub mute_r: bool, pub link: bool, pub source: u8,
                   #[serde(skip_serializing_if = "Option::is_none")] pub gain_btn: Option<bool> }
pub struct MixerState { pub mixes: [Mix; 4], pub inputs: Inputs, pub outputs: Outputs, pub phones: Phones, pub loopbacks: Loopbacks }
pub enum ChannelId { In12, Otg, Pb12, Pb34, Pb56, Pb78 }  pub enum InputId { In1, Mobile, In2, In4 }
pub enum RouteId { Out12, Mobile, Spdif, Lp12, Lp34, Lp56 }  pub enum SourceId { … 12개 }
// 각 enum: const ALL: 원본과 같은 순서, fn name(self) -> &'static str, fn from_name(&str) -> Option<Self>
impl Default for MixerState                              // 원본 emptyState()
impl MixerState { pub fn channel(&self, mix: usize, id: ChannelId) -> &MixChannel; pub fn route(&self, id: RouteId) -> &Route; /* 각각 _mut도 */ }
pub fn mix_reports(s: &MixerState, mix: usize) -> Vec<Report>;
pub fn state_reports(s: &MixerState) -> Vec<Report>;     // 138개
pub fn diff_reports(prev: &MixerState, next: &MixerState) -> Vec<Report>;

pub struct ItemId(&'static str);                         // "mix.0" … 원본 ITEMS 19개
impl ItemId { pub const ALL: …; pub fn from_name(&str) -> Option<ItemId> }
pub struct Labels { pub names: BTreeMap<ItemId, String>, pub hidden: Vec<ItemId> }
impl Labels { pub fn source_label(&self, id: SourceId) -> Option<&str>; pub fn hidden_sources(&self) -> Vec<SourceId> }
```
원본의 전역 `labels()`는 만들지 않고 `Labels` 값을 넘겨준다.

- [ ] **Step 1:** 정답지 시험 두 개와 원본 `test/mixer-state.test.mjs` 9개를 쓴다.
```rust
#[test] fn states_golden() {
    for (i, c) in golden("states.json").iter().enumerate() {
        let s: MixerState = serde_json::from_value(c["state"].clone()).unwrap();
        assert_eq!(hexes(&state_reports(&s)), c["reports"], "state {i}");
    }
}
#[test] fn source_label_takes_the_first_item_with_a_name() { /* mobile: input.mobile 이름이 먼저, 없으면 sound.otg */ }
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core state`. Expected: 컴파일 실패.
- [ ] **Step 3:** 구현한다. 신호 값은 원본의 `| 0`처럼 소수점 아래를 버리고 `i32`로 바꾼다(`as i32`). 반올림은 `js_round`만 쓴다.
- [ ] **Step 4:** 같은 명령. Expected: 통과. Commit: `feat: mixer state and its reports`

### Task 4: 볼륨, 게인, Pan 계산 (`actions`)

**Files:** Create `core/src/actions.rs`. 원본 `src/web/commands.ts`의 `moveTo`, `src/actions/fader-spec.ts`의 `setRaw`·`panSpec`·`panPercent`·`meterOf`, `src/actions/target.ts`의 `effectiveSide`, `src/state/mixer-state.ts`의 `setLink`.

**Interfaces — Produces:**
```rust
pub enum Side { Pair, L, R }
pub fn move_pair(vol_l: &mut f64, vol_r: &mut f64, db: Option<f64>);   // None = 무음
pub fn gain_raw(db: f64) -> f64;                                       // 0..=20으로 제한
pub fn set_pan(c: &mut MixChannel, side: Side, percent: f64);          // -100..=100
pub fn set_link(c: &mut MixChannel, on: bool);
pub fn effective_side(link: bool, side: Side) -> Side;
pub fn pan_percent(v: f64) -> f64;
pub const METERS: [MeterChannel; 24];                                  // 화면이 받는 순서: 원본 view.ts METERS
```
- [ ] **Step 1:** 시험: `vol_keeps_the_difference_between_l_and_r`, `vol_keeps_a_silent_side_silent`, `vol_sets_both_sides_when_equal_and_silence`(원본 `web-commands.test.mjs`의 같은 시험 값), `linked_pan_moves_only_one_side`:
```rust
let mut c = linked(); set_pan(&mut c, Side::Pair, 50.0); assert_eq!((c.pan_l, c.pan_r), (0.5, 1.0));
set_pan(&mut c, Side::Pair, -50.0); assert_eq!((c.pan_l, c.pan_r), (0.0, 0.5));
set_pan(&mut c, Side::Pair, 0.0); assert_eq!((c.pan_l, c.pan_r), (0.0, 1.0));
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core actions`. Expected: 실패.
- [ ] **Step 3:** 구현한다. 식의 순서까지 원본과 같게 쓴다. 순서가 다르면 소수 끝자리가 달라져 작업 11의 정답지 시험이 실패한다.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: volume, gain and pan`

### Task 5: 저장 파일, 자동 저장, 설정, 로그

**Files:** Create `core/src/{files,autosave,settings,log}.rs`. 원본 `src/state/{copies,autosave}.ts`.

**Interfaces — Produces:**
```rust
pub struct Folders { pub own: [PathBuf; 2], pub plugin: [PathBuf; 2], pub topping: PathBuf }   // own: APPDATA, LOCALAPPDATA 순서
impl Folders { pub fn real() -> Folders }                                      // 시험에서는 부르지 않는다
pub fn read_copies(folders: &[PathBuf; 2], name: &str) -> Vec<(String, f64)>;  // (내용, 수정 시각 ms), 최신 먼저
pub fn write_copies(folders: &[PathBuf; 2], name: &str, text: &str, force: bool) -> bool;

pub struct Saved { pub state: MixerState, pub saved_at: f64, pub space: Option<String> }
pub fn parse_saved(json: &str) -> Option<MixerState>;
pub fn load_saved(folders: &[PathBuf; 2]) -> Option<Saved>;   // mixer-state.json + names.json의 current
pub struct Autosave { … }
impl Autosave { pub fn new(rev: u64) -> Self; pub fn tick(&mut self, rev: u64, loaded: bool, s: &MixerState, folders, now: u64);
                pub fn flush(&mut self, loaded: bool, s: &MixerState, folders, force: bool); pub fn discard(&mut self); }

pub enum Language { Auto, Ko, En, Ja }
pub struct Settings { pub language: Language, pub port: u16, pub window: Option<WindowPlace>, pub tray_told: bool }
pub struct WindowPlace { pub x: i32, pub y: i32, pub width: u32, pub height: u32, pub maximized: bool }
impl Settings { pub fn load(folders) -> Settings; pub fn save(&self, folders) -> bool; pub fn shown(&self, windows_locale: &str) -> &'static str }  // "ko"|"en"|"ja"
pub fn log(message: &str);  pub fn log_to(path: PathBuf);     // %LOCALAPPDATA%\…\e2x2-mixer.log, 512KB 넘으면 .old로 바꾸고 새로
```
`folders`는 모두 `&[PathBuf; 2]`(우리 폴더)이다. `load_saved`는 우리 폴더와 플러그인 폴더에 똑같이 쓴다.

- [ ] **Step 1:** 원본 `test/autosave.test.mjs` 9개 중 `a meter does not cause a save`는 `rev`가 안 바뀌면 저장 안 함으로 옮기고 나머지는 그대로 옮긴다. 더할 시험:
```rust
#[test] fn discard_drops_what_is_pending() { /* 값 바꿈 → discard → 5초 뒤 tick: 파일 없음 */ }
#[test] fn parse_saved_ignores_fields_it_does_not_know() { /* 최상위와 채널에 "new": 1 추가 → Some, 값 같음 */ }
#[test] fn parse_saved_needs_the_gain_button_of_out12_and_mobile() { /* outputs.out12.gainBtn 삭제 → None */ }
#[test] fn broken_settings_mean_defaults() { for t in ["", "{", "[]", r#"{"port":"x"}"#, r#"{"port":80}"#] { assert_eq!(load(t).port, 8757); } }
#[test] fn one_bad_setting_keeps_the_others() { assert_eq!(load(r#"{"port":80,"language":"ja"}"#).language, Language::Ja); }
#[test] fn auto_language_follows_windows() { /* "ko-KR"→ko, "ja-JP"→ja, "de-DE"→en */ }
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core autosave settings`를 각각. Expected: 실패.
- [ ] **Step 3:** 구현한다. 포트는 1024..=65535만 받는다. 바꿔치기는 같은 폴더의 `<이름>.tmp`에 쓰고 `std::fs::rename`.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: files, autosave, settings and log`

### Task 6: 작업 공간 파일 읽고 쓰기

**Files:** Create `core/src/workspace/{mod,tpwork,names_file,save}.rs`. 원본 `src/workspace/{tpwork,names-file}.ts`, `src/actions/workspace-spec.ts`의 `validName`·`saveProblem`·`saveWorkspace`.

**Interfaces — Produces:**
```rust
pub fn parse_workspace(json: &str) -> Result<MixerState, String>;
pub fn write_workspace(s: &MixerState, template: &str) -> Result<String, String>;
pub fn path_of(topping: &Path, name: &str) -> PathBuf;
pub fn name_of(path: &Path) -> Option<String>;
pub fn list_workspaces(topping: &Path) -> Vec<String>;
pub type ItemNames = BTreeMap<ItemId, String>;
pub fn clean_name(id: ItemId, text: &str) -> String;   pub fn in_file(id: ItemId) -> bool;
pub fn parse_names(json: &str) -> Result<ItemNames, String>;
pub fn write_names(json: &str, names: &ItemNames) -> Result<String, String>;
pub fn write_names_file(path: &Path, names: &ItemNames) -> io::Result<Option<String>>;   // 쓴 내용, 같으면 None. 파일 시각 유지
pub fn valid_name(name: &str) -> bool;
pub enum SaveError { InUse, NoTemplate, Failed(String) }
pub fn save_workspace(s: &MixerState, names: &ItemNames, topping: &Path, open: Option<&Path>, name: &str, app_closed: bool) -> Result<(), SaveError>;
```
- [ ] **Step 1:** 시험을 쓴다: `tpwork_golden`(`tpwork.json`의 `write_names(write_workspace(state, 예제), names)`가 `text`와 글자까지 같음), `startup_golden`(`state_reports(parse_workspace(예제)) == startup.json`). 원본 `workspace.test.mjs`의 round trip, unknown fields, display ints, Mixer section, linked strip 시험과 `actions-workspace.test.mjs`의 저장 시험 6개(`save writes…`, `save refuses the file the app currently uses`, `bad names…`, `saving over another…`, `save refuses without a loaded workspace`는 작업 11로, `with the app restart on…`는 `app_closed: true`로), `names.test.mjs`의 앞 두 개와 `names are cleaned`를 옮긴다. `valid_name`의 길이와 `clean_name`의 40자는 원본처럼 각각 UTF-16 길이, 글자 수로 센다:
```rust
assert!(valid_name(&"가".repeat(60))); assert!(!valid_name(&"가".repeat(61))); assert!(!valid_name(&"😀".repeat(31)));
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core workspace`. Expected: 실패.
- [ ] **Step 3:** 구현한다. `serde_json::Value`(순서 유지)를 고치고 `PrettyFormatter::with_indent(b"    ")`로 쓴다. 우리가 넣는 숫자는 정수면 `i64`로 넣는다. `f64`로 넣으면 `5.0`으로 적혀 정답지와 달라진다.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: read and write TOPPING workspaces`

### Task 7: 토핑 실행 기록과 파일 감시, 이름

**Files:** Create `core/src/workspace/{applog,watch,names}.rs`. 원본 `src/workspace/{applog,watch,names}.ts`, `tpwork.ts`의 `currentWorkspacePath`.

**Interfaces — Produces:**
```rust
pub struct OpenWorkspace { … }                                   // 원본 applog의 "마지막으로 본 이름" 기억을 담는다
impl OpenWorkspace { pub fn new(topping: PathBuf) -> Self; pub fn path(&mut self) -> Option<PathBuf>; pub fn name(&mut self) -> Option<String>; }
pub struct Watch { … }
impl Watch { pub fn new(open: &mut OpenWorkspace) -> Self;
             pub fn own_write(&mut self, text: String);          // 이름만 쓴 내용: 2초 안에 한 번 무시
             pub fn poll(&mut self, open: &mut OpenWorkspace, now: u64) -> Option<(MixerState, Option<String>)>; }
pub struct Names { … }
impl Names { pub fn load(folders: &Folders, now: u64) -> Self;
             pub fn current(&self) -> Option<&str>;  pub fn failed(&self) -> bool;  pub fn labels(&self) -> &Labels;
             pub fn sync(&mut self, space: Option<&str>, space_rev: u64, saved: bool, now: u64);
             pub fn rename(&mut self, id: ItemId, text: &str, now: u64) -> bool;  pub fn hide(&mut self, id: ItemId, on: bool, now: u64) -> bool;
             pub fn tick(&mut self, app_running: bool, now: u64) -> Vec<String>;   // 파일에 쓴 내용 → Watch::own_write
             pub fn flush(&self); }
```
`Watch::poll`은 250ms마다 `(경로, 수정 시각, 크기)`를 비교하고, 달라진 뒤 300ms 동안 그대로면 읽는다. `Run.log`는 1초마다 본다. `Run.log`가 이름을 한 번이라도 알려 주면 `TPconfig`는 보지 않는다.

- [ ] **Step 1:** 원본 `workspace.test.mjs`의 나머지(`currentWorkspacePath…`, `watchWorkspace reports the state after a 300 ms settle`, `keeps previous state when the file is broken`, `a save to another workspace file…`, `lastOpenedInLog…`부터 끝까지)와 `names.test.mjs`의 나머지(`commands: …` 제외)를 옮긴다. `a watcher error…` 시험은 감시 방식이 달라 옮기지 않는다. 더할 시험:
```rust
#[test] fn a_file_still_being_written_is_read_once_it_rests() { /* 100ms 간격으로 세 번 쓰기 → 마지막 쓰기 300ms 뒤에 한 번만 Some */ }
#[test] fn the_first_look_is_not_a_change() { /* Watch::new 뒤 파일이 그대로면 10초 동안 None */ }
#[test] fn cp949_only_names_are_found_by_shape() { /* 원본의 '똠', '햏' 예 */ }
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core workspace`. Expected: 새 시험 실패.
- [ ] **Step 3:** 구현한다. 원본은 TextDecoder `euc-kr`을 쓴다. `encoding_rs::EUC_KR`은 같은 WHATWG 표다. 읽기 실패는 로그만 남기고 이전 이름을 쓴다. `Run.log`는 `share_mode(7)`로 연다.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: follow the TOPPING app's workspace and keep names`

### Task 8: 값 한 벌과 USB

**Files:** Create `core/src/{connection,device}.rs`. 원본 `src/connection.ts`, `src/usb/hid-device.ts`.

**Interfaces — Produces:**
```rust
pub trait Port: Send { fn send(&mut self, reports: &[Report]); }      // Drop = 남은 것을 버리고 닫는다
pub struct Connection { pub state: MixerState, pub loaded: bool, pub rev: u64,
                        pub space: Option<String>, pub space_rev: u64, pub space_saved: bool, … }
impl Connection {
  pub fn new() -> Self;  pub fn online(&self) -> bool;
  pub fn attach(&mut self, port: Box<dyn Port>, resend: bool, now: u64);  pub fn detach(&mut self);
  pub fn take(&mut self, s: MixerState, space: Option<String>);           // 보내지 않음
  pub fn load_state(&mut self, s: MixerState, space: Option<String>);     // 전체 보냄
  pub fn follow(&mut self, s: MixerState, space: Option<String>);         // 달라진 것만 보냄
  pub fn update(&mut self, f: impl FnOnce(&mut MixerState));              // 끊겼거나 안 불러왔으면 아무것도 안 함
  pub fn resend(&mut self);  pub fn store_on_device(&mut self) -> bool;  pub fn saved_as(&mut self, space: &str);
  pub fn on_data(&mut self, bytes: &[u8], now: u64);  pub fn check_meters(&mut self, now: u64);
  pub fn levels(&self) -> Vec<Option<f64>>;                               // METERS 순서, 소수 한 자리, 무음 None
}
pub enum DeviceEvent { Data(u32, [u8; 16]), Gone(u32) }                   // u32 = 몇 번째로 연 포트인지
pub trait Hid: Send { fn write(&mut self, b: &[u8; 17]) -> Result<(), String>; fn read(&mut self, timeout_ms: i32) -> Result<Option<[u8; 16]>, String>; }
pub fn run_port(hid: Box<dyn Hid>, id: u32, events: impl Fn(DeviceEvent) + Send + 'static) -> Box<dyn Port>;
pub fn open_e2x2() -> Option<Box<dyn Hid>>;                               // 152a:8756, interface 4
pub fn sendable(r: Report, no_48v: bool) -> bool;
```
cargo 기능 `no-48v`: 켜져 있거나 debug 빌드면 장치 스레드가 `sendable(r, true)`를 통과한 것만 쓴다. group 21·22·23·24의 item 2를 **값과 상관없이** 거른다.

- [ ] **Step 1:** 원본 `connection.test.mjs`의 시험을 옮긴다. 시작 순서 시험 다섯 개(`start with…`, `a newer workspace file…`, `no autosave and no workspace…`)와 5초 다시 읽기, `workspace changes are ignored while followApp is false`는 작업 12로 넘긴다. 더할 시험:
```rust
#[test] fn a_second_attach_sends_everything_once() { /* detach → attach(resend) : 정확히 138개 */ }
#[test] fn writes_keep_order_and_at_least_2_ms_apart() { /* FakeHid가 기록한 시각, 신호 50개 */ }
#[test] fn dropping_the_port_discards_the_rest() { /* 쓰기마다 2ms 걸리는 FakeHid, 138개 보낸 직후 drop: join 뒤 기록 < 138, 그 뒤 늘지 않음 */ }
#[test] fn a_write_or_read_error_reports_gone_once() {}
#[test] fn the_48v_filter() { for g in [0x21, 0x22, 0x23, 0x24] { for v in [0, 1] { assert!(!sendable(Report { group: g, item: 2, value: v }, true)); assert!(sendable(Report { group: g, item: 2, value: v }, false)); } }
    assert!(sendable(Report { group: 0x35, item: 2, value: 1 }, true)); }   // 헤드폰 게인은 거르지 않는다
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core connection device`를 각각. Expected: 실패.
- [ ] **Step 3:** 구현한다. 장치 스레드: 보낼 것이 있고 앞 쓰기에서 2ms가 지났으면 하나 쓰고, `read(2)`; 없으면 `read(10)`. `Drop`은 멈춤 표시를 세우고 스레드가 끝날 때까지 기다린다. 그래야 플러그인이 켜졌을 때 닫힌 뒤에는 한 바이트도 더 나가지 않는다.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: connection and USB`

### Task 9: 바깥 세상: 프로세스와 레지스트리

**Files:** Create `core/src/{world,win}.rs`. 원본 `src/workspace/{app,run-entry}.ts`.

**Interfaces — Produces:**
```rust
pub struct Seen { pub topping: Option<bool>, pub plugin: bool }              // None = 알 수 없음
pub enum RunKey { Topping, Own }                                             // "ToppingPro", "Mixer for TOPPING E2x2 OTG"
#[serde] pub struct RunEntry { pub kind: RunKind /* "String"|"ExpandString" */, pub value: String }
pub trait World: Send {
  fn look(&mut self) -> Seen;
  fn kill_app(&mut self) -> bool;                                            // 2초 안에 사라지면 true, 거절되면 바로 false
  fn read_run(&mut self, k: RunKey) -> Result<Option<RunEntry>, String>;
  fn write_run(&mut self, k: RunKey, e: &RunEntry) -> Result<(), String>;
  fn remove_run(&mut self, k: RunKey) -> Result<(), String>;
  fn open_device(&mut self) -> Option<Box<dyn Port>>;
}
pub struct FakeWorld { … }                                                   // #[cfg(any(test, feature = "fake"))]
pub fn is_plugin(image_path: Option<&str>, command_line: Option<&str>) -> bool;
pub struct RealWorld { … }
impl RealWorld { pub fn new(device_events: impl Fn(DeviceEvent) + Send + Sync + 'static) -> Self }   // open_device가 작업 8의 run_port에 넘긴다
```
- [ ] **Step 1:** 순수 함수의 시험을 쓴다.
```rust
const CMD: &str = r#""C:\…\node.exe" "C:\Users\x\AppData\Roaming\Elgato\StreamDeck\Plugins\com.haeunga0822.topping-e2x2.sdPlugin\bin\plugin.js" -port 28196 -pluginUUID ABC"#;
#[test] fn plugin_is_found() { assert!(is_plugin(None, Some(CMD))); }
#[test] fn plugin_is_found_in_any_letter_case() { assert!(is_plugin(None, Some(&CMD.to_uppercase()))); }
#[test] fn another_plugin_or_a_test_run_is_not() { /* 다른 sdPlugin; "-pluginUUID" 없음; "node --test" → false */ }
#[test] fn unreadable_node_of_stream_deck_counts_as_running() {
    assert!(is_plugin(Some(r"C:\Users\x\AppData\Roaming\Elgato\StreamDeck\NodeJS\24.1.0\node.exe"), None));
    assert!(!is_plugin(Some(r"C:\Program Files\nodejs\node.exe"), None)); assert!(is_plugin(None, None));
}
```
마지막 줄: 경로도 명령도 못 읽는 `node.exe`는 안전하게 켜진 것으로 본다.
- [ ] **Step 2:** Run: `cargo test -p e2x2-core world win`을 각각. Expected: 실패.
- [ ] **Step 3:** 구현한다. 목록은 `CreateToolhelp32Snapshot`, 명령은 `NtQueryInformationProcess` 60번, 경로는 `QueryFullProcessImageNameW`. 목록을 못 만들면 `Seen { topping: None, plugin: true }`. 레지스트리는 `winreg`의 원시 값으로 종류를 지킨다. `kill_app`은 `TerminateProcess` 뒤 `WaitForSingleObject`.
- [ ] **Step 4:** Expected: 통과. `RealWorld`는 자동 시험이 없다.
- [ ] **Step 5:** **읽기만** 하는 실제 확인: `cargo run -p e2x2-core --example look`(`look()`을 한 번 부르고 출력만 하는 작은 예제). Expected: 플러그인이 켜져 있으면 `plugin: true`. 설계 때의 PowerShell 확인과 같은 답인지 본다. Commit: `feat: see the plugin and the TOPPING app`

### Task 10: 토핑 앱 막기

**Files:** Create `core/src/app_block.rs`. 원본 `src/workspace/app-block.ts`.

**Interfaces — Consumes:** `World`, `FakeWorld`, `write_copies`. **Produces:**
```rust
pub enum Block { Off, Ask, Blocking, Allowed }   pub enum BlockError { KillFailed, RunEntry }   // "kill-failed", "run-entry"
pub struct AppGuard { … }
impl AppGuard {
  pub fn load(folders) -> Self;  pub fn start(&mut self, running: bool, w: &mut dyn World);
  pub fn tick(&mut self, running: bool, w: &mut dyn World) -> bool;          // true = 방금 앱을 닫았다: 부른 쪽이 resend + 자동 저장 flush(true)
  pub fn enable(&mut self, w) -> Result<(), String>;  pub fn disable(&mut self, w);  pub fn allow(&mut self);  pub fn resume(&mut self);
  pub fn close_app(&mut self, w) -> bool;                                    // 위와 같은 뜻
  pub fn blocking(&self) -> bool;  pub fn status(&self) -> AppStatus;        // running, block, closed_at(ms), error
}
```
`running`은 엔진이 `Seen.topping.unwrap_or(true)`로 넘긴다. 엔진 스레드 하나에서 차례로 부르므로 원본의 작업 줄(`queue`, `busy`)은 옮기지 않는다.

- [ ] **Step 1:** 원본 `app-block.test.mjs`를 옮긴다. 빼는 것: `allowing while a check is under way stops its kill`, `checks never overlap…`(한 스레드라 생길 수 없음), `listeners hear only real changes`(듣는 쪽이 없음), 키 시험 두 개.
- [ ] **Step 2:** Run: `cargo test -p e2x2-core app_block`. Expected: 실패.
- [ ] **Step 3:** 구현한다. 자동 시작 값은 **저장에 성공한 다음에만** 지운다.
- [ ] **Step 4:** Expected: 통과. Commit: `feat: block the TOPPING app`

### Task 11: 조작 검사와 화면 값

**Files:** Create `core/src/web/{mod,commands,view}.rs`. 원본 `src/web/{commands,view}.ts`.

**Interfaces — Produces:**
```rust
pub struct Refusal { pub status: u16, pub code: &'static str }   // 원본 CommandError + "plugin-running"
pub struct Mixer { pub conn: Connection, pub names: Names, pub guard: AppGuard, pub open: OpenWorkspace, pub watch: Watch,
                   pub settings: Settings, pub folders: Folders, pub world: Box<dyn World>, pub autosave: Autosave,
                   pub plugin_running: bool, pub dock: Dock }
pub enum Dock { Starting(u16), On(u16), Busy(u16) }
pub fn run_command(m: &mut Mixer, body: &Value, now: u64) -> Result<(), Refusal>;
pub fn state_view(m: &mut Mixer, windows_locale: &str) -> Value;
```
`state_view`는 원본 `stateView`와 같은 항목에 `namesFailed`와 아래를 더한다:
`"program": { "plugin": bool, "version": "0.1.0", "language": "auto|ko|en|ja", "autostart": bool, "dock": { "port": 8757, "state": "starting|on|port-busy" } }`.

새 조작 (설정 창용, 한 번에 하나): `{"op":"settings","language":"ko"}`, `{"op":"settings","port":8757}`, `{"op":"settings","autostart":true}`. 자동 시작 값은 `"<실행 파일 경로>" --tray`.
플러그인이 켜져 있으면 `settings` 말고는 모두 409 `plugin-running`.

- [ ] **Step 1:** 시험을 쓴다. 원본 `web-commands.test.mjs` 전부, `names.test.mjs`의 `commands: …`, 그리고:
```rust
#[test] fn commands_golden() { /* commands.json을 처음부터 차례로: result, 보낸 hex, 조작 뒤 state가 모두 같음 */ }
#[test] fn views_golden() { /* states.json의 view == state_view에서 program, namesFailed를 뺀 것 */ }
#[test] fn while_the_plugin_runs_only_settings_work() { /* vol, app close, name, workspace → 409 "plugin-running", World에 아무 호출 없음 */ }
#[test] fn settings_are_checked() { for b in [json!({"op":"settings"}), json!({"op":"settings","port":80}), json!({"op":"settings","port":8757.5}), json!({"op":"settings","language":"de"}), json!({"op":"settings","port":9000,"language":"ko"})] { assert_eq!(run(b).unwrap_err().code, "bad-command"); } }
#[test] fn autostart_writes_only_our_own_entry() {}
#[test] fn save_order() { /* 저장: 파일이 먼저, 그다음 STORE 신호 하나, space_saved = true */ }
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core web`. Expected: 실패.
- [ ] **Step 3:** 구현한다. 화면 값의 숫자는 정수면 정수로 적는다(`-6`, `-6.0` 아님). 자바스크립트의 JSON과 같게 하기 위해서다.
- [ ] **Step 4:** Expected: 통과. 정답지가 다르면 정답지를 고치지 말고 Rust 쪽 원인을 찾는다. Commit: `feat: mixer commands and view`

### Task 12: 엔진: 시작 값, 넘겨주고 넘겨받기

**Files:** Create `core/src/engine.rs`, `core/src/web/hub.rs`. 원본 `src/plugin.ts`, `connection.ts`의 `start`, `server.ts`의 `push`·`join`·`follow`.

**Interfaces — Produces:**
```rust
pub enum Start { Send(Saved), Take(MixerState, Option<String>), Nothing }
pub struct OpenFile { pub state: Option<(MixerState, Option<String>)>, pub saved_at: Option<f64> }
pub fn choose_start(app_running: bool, own: Option<Saved>, plugin: Option<Saved>, after_plugin: bool, file: OpenFile) -> Start;
pub enum Msg { Command(Value, oneshot::Sender<Result<(), Refusal>>), Join(mpsc::Sender<Arc<str>>), Device(DeviceEvent), Dock(Dock), Window(WindowPlace), TrayTold, Quit(std::sync::mpsc::Sender<()>) }
pub struct Shared { pub port: u16, pub language: &'static str, pub window: Option<WindowPlace>, pub tray_told: bool }   // 엔진이 알리고 창과 독이 읽는다
pub struct Engine { pub mixer: Mixer, pub hub: Hub, … }
impl Engine { pub fn new(folders: Folders, world: Box<dyn World>, windows_locale: String) -> (Self, watch::Receiver<Shared>); pub fn handle(&mut self, m: Msg, now: u64); pub fn tick(&mut self, now: u64); pub fn quit(&mut self, now: u64); }
pub fn spawn(engine: Engine, rx: std::sync::mpsc::Receiver<Msg>) -> JoinHandle<()>;
pub struct Hub { … }  impl Hub { pub fn push(&mut self, event: &'static str, v: &Value); pub fn join(&mut self, s: mpsc::Sender<Arc<str>>); pub fn screens(&self) -> usize }
```

시작 값 규칙 (`choose_start`):
1. 토핑 앱이 켜져 있으면 `file.state`를 `Take`. 없으면 `Nothing`.
2. 후보: `after_plugin`이면 플러그인 것, 없으면 우리 것. 아니면 둘 중 `saved_at`이 큰 것.
3. `file.saved_at`이 후보보다 크고 `file.state`가 있으면 파일을 `Send`. 아니면 후보를 `Send`.
4. 후보가 없으면 파일을 `Send`. 파일도 없으면 `Nothing`.

`tick`이 하는 일 (괄호는 간격): `world.look()`(1초) · 플러그인이 보이면 **다른 일보다 먼저** 포트 drop, `autosave.discard()` · 플러그인이 5초 연속 안 보이면 이름표와 막기 설정을 다시 읽고 처음부터 시작(`after_plugin = true`) · 막기(1초) · 파일 감시(250ms, 막는 중이면 버림) · 장치 다시 열기와 작업 공간 다시 읽기(5초) · 이름 쓰기 · 자동 저장 · 미터 멈춤(100ms) · 화면에 상태(바뀌면 30ms 뒤), 미터(68ms), 작업 공간 목록(5초). 화면 일은 열린 화면이 있을 때만 한다. 프로그램을 켰을 때 플러그인이 이미 안 보이면 5초를 기다리지 않는다. `spawn`은 화면이 있으면 20ms, 없으면 100ms마다 `tick`을 부른다.

Hub: 화면마다 64칸짜리 줄. 32칸 넘게 밀리면 미터를 건너뛰고, 꽉 차면 그 화면을 끊는다(화면이 스스로 다시 연결한다).

- [ ] **Step 1:** 시험을 쓴다. 작업 8에서 넘긴 원본 시험 7개와:
```rust
#[test] fn newest_of_ours_the_plugins_and_the_workspace_is_sent() { /* 세 시각의 순서 6가지 */ }
#[test] fn after_the_plugin_its_values_win_even_when_ours_are_newer() { /* after_plugin, own.saved_at > plugin.saved_at → plugin */ }
#[test] fn a_broken_plugin_file_is_skipped() {}
#[test] fn topping_running_or_unknown_sends_nothing() {}
#[test] fn plugin_at_launch_opens_no_device_and_writes_nothing() { /* 10초 tick: open_device 0번, 파일 0개, kill 0번 */ }
#[test] fn plugin_appearing_stops_everything_at_once() { /* 값 바꾼 직후 plugin=true: 포트 닫힘, 자동 저장 파일 시각 그대로, 이름 안 씀 */ }
#[test] fn a_short_gap_does_not_take_over() { /* 4초 사라졌다 나타남 → open_device 0번 */ }
#[test] fn plugin_gone_for_5_s_takes_over_with_its_values() { /* 보낸 138개 == 플러그인 상태의 신호 */ }
#[test] fn quit_saves_unless_the_plugin_runs() {}
#[test] fn plugin_folder_is_never_written() { /* 넘겨받기 시나리오 전체 뒤 플러그인 폴더의 내용과 시각이 그대로 */ }
#[test] fn five_quick_changes_reach_the_screen_once_with_the_last_value() {}
#[test] fn a_stuck_screen_gets_no_meters_and_is_dropped_when_full() {}
#[test] fn a_new_screen_gets_state_meters_and_workspaces_at_once() {}
```
- [ ] **Step 2:** Run: `cargo test -p e2x2-core engine hub`를 각각. Expected: 실패.
- [ ] **Step 3:** 구현한다. 시각은 `handle`과 `tick`에 넘긴 `now`만 쓴다. 시험이 기다리지 않게 하기 위해서다.
- [ ] **Step 4:** Run: `cargo test -p e2x2-core`. Expected: 전부 통과. Commit: `feat: engine with plugin hand-over`

### Task 13: 주소 서버

**Files:** Create `core/src/web/server.rs`, `core/examples/demo.rs`, `ui/*`(원본 `mixer/` 네 파일을 바꾸지 않고 복사). 원본 `src/web/server.ts`.

**Interfaces — Produces:**
```rust
pub async fn serve(listener: tokio::net::TcpListener, engine: std::sync::mpsc::Sender<Msg>);    // 자기 포트는 listener에서 읽는다
pub async fn open_window_port() -> std::io::Result<tokio::net::TcpListener>;                    // 127.0.0.1:0
pub async fn run_dock(shared: tokio::sync::watch::Receiver<Shared>, engine: Sender<Msg>, retry: Duration);   // 사용 중이면 3초마다 다시
```
화면 파일은 `include_bytes!`로 실행 파일에 넣는다. 머리글, 거절 번호(403/404/405/413/415), 4096바이트, `Host`·`Origin`·`Sec-Fetch-Site` 규칙은 원본과 같다.

- [ ] **Step 1:** 원본 `web-server.test.mjs`를 `core/tests/web_server.rs`로 옮긴다. 시험도 `127.0.0.1:0`만 쓴다. 요청은 `tokio::net::TcpStream`에 HTTP/1.1 글자를 직접 쓴다(가짜 `Host`를 보내야 하고, 부품을 늘리지 않는다). `portOf` 시험은 작업 5에 있으므로 뺀다.
- [ ] **Step 2:** Run: `cargo test -p e2x2-core --test web_server`. Expected: 실패.
- [ ] **Step 3:** 구현한다. 포트가 바뀌면 옛 연결도 모두 끊는다.
- [ ] **Step 4:** Expected: 통과.
- [ ] **Step 5:** `examples/demo.rs`: `FakeWorld`와 임시 폴더, 움직이는 가짜 미터로 엔진을 띄우고 주소를 출력한다. `--plugin`(플러그인이 켜진 모습), `--empty`(작업 공간 없음), `--busy`(포트 사용 중) 선택지를 둔다. Run: `cargo run -p e2x2-core --features fake --example demo`, 앱 안의 브라우저로 연다. Expected: 믹서 화면이 뜨고 페이더가 움직인다. 진짜 장치는 쓰지 않는다. Commit: `feat: serve the mixer screen`

### Task 14: 화면 고치기

**REQUIRED SUB-SKILL:** frontend-design. 지금 화면의 색과 버튼 모양을 그대로 쓰고, 새 모양을 만들지 않는다.

**Files:** Modify `ui/{i18n.js,mixer.js,mixer.css}`. Create `ui-tests/page.test.mjs`(원본 `test/mixer-page.test.mjs`).

고칠 문구 (한국어 기준, 세 언어 모두 쓴다):

| 이름 | 새 문구 |
|---|---|
| `connecting` | 프로그램에 연결하는 중입니다. 계속 이 문구가 보이면 믹서 프로그램이 켜져 있는지 확인하세요. |
| `editNote` | 이름을 적으면 바로 바뀝니다. 비우면 원래 이름으로 돌아갑니다. 숨겨도 소리는 그대로입니다. |
| `blockRemove` | 이 프로그램을 지우기 전에 이 옵션을 먼저 끄세요. 그래야 자동 시작이 되돌아옵니다. |
| `error-failed` | 실패했습니다. 자세한 내용은 프로그램 로그에 있습니다. |
| `error-unreachable` | 프로그램이 응답하지 않아 바꾸지 못했습니다. |

새 문구:

| 이름 | 문구 |
|---|---|
| `pluginRunning` | 스트림덱 플러그인이 E2x2를 조작하고 있습니다. 이 프로그램은 플러그인이 꺼지면 이어서 동작합니다. |
| `error-plugin-running` | 스트림덱 플러그인이 켜져 있어 바꾸지 않았습니다. |
| `noWorkspaces` | 저장된 작업 공간이 없습니다. 토핑 앱을 한 번 실행해 작업 공간을 저장한 뒤 앱을 끄세요. |
| `dockBusy` | OBS 독 주소를 다른 프로그램이 쓰고 있습니다. 설정에서 포트 번호를 바꿀 수 있습니다. |
| `settings`, `settingsLanguage`, `languageAuto` | 설정, 언어, 자동(윈도우 언어) |
| `settingsStart`, `settingsStartNote` | 윈도우를 켤 때 함께 실행, 창 없이 트레이에서 시작합니다. |
| `settingsDock`, `settingsPort`, `copy`, `copied` | OBS 독 주소, 포트 번호, 복사, 복사했습니다. |
| `settingsPortNote` | 번호를 바꾸면 OBS에 넣은 주소도 바꿔야 합니다. 1024~65535 |
| `about`, `unofficial`, `licenses` | 정보, TOPPING의 공식 프로그램이 아닙니다., MIT 라이선스. 사용한 오픈소스 고지는 설치 폴더의 THIRD-PARTY-NOTICES.txt에 있습니다. |

동작:
- `notices()`: `program.plugin`이면 `pluginRunning` 하나만 보인다. 작업 공간 목록이 비었고 아직 불러온 것이 없으면 `notLoaded` 대신 `noWorkspaces`. `dock.state`가 `port-busy`면 `dockBusy`.
- 플러그인이 켜져 있으면 `main`은 이미 `online: false`로 흐려진다. 위쪽의 불러오기, 저장, 이름, 막기 버튼도 `disabled`로 만든다. 설정 버튼은 그대로 쓴다.
- 설정 창은 기존 `openDialog`를 쓴다. 포트는 Enter나 칸을 벗어날 때 보낸다. 복사는 `navigator.clipboard.writeText`, 안 되면 주소 칸을 선택해 준다.
- `noticed` 비교 열쇠에 `program.plugin`, `dock.state`, `workspaces.length === 0`을 더한다. 빠뜨리면 안내가 바뀌지 않는다.

- [ ] **Step 1:** 원본 화면 시험을 옮긴다. `every refusal of the plugin has its text`는 `core/src/web/commands.rs`의 `Refusal` 코드들을 읽게 바꾼다. 더할 시험: `i18n.js`에 `Stream Deck|스트림덱`이 나오는 문구는 `pluginRunning`, `error-plugin-running` 둘뿐이다.
- [ ] **Step 2:** Run: `node --test ui-tests/`. Expected: 새 시험 실패.
- [ ] **Step 3:** 고친다. `innerHTML`, 인라인 스타일과 스크립트는 쓰지 않는다.
- [ ] **Step 4:** Run: `node --test ui-tests/`와 `cargo test -p e2x2-core`. Expected: 통과.
- [ ] **Step 5:** `demo`의 네 모습(보통, `--plugin`, `--empty`, `--busy`)을 앱 안 브라우저에서 넓은 창과 좁은 창(400px)으로 본다. 세 언어에서 설정 창이 넘치지 않는지, Tab 키만으로 쓸 수 있는지 확인한다. 화면 사진을 사용자에게 보여 준다. Commit: `feat: settings and notices on the mixer screen`

### Task 15: 창, 트레이, 한 번만 실행

**Files:** Create `app/Cargo.toml`, `app/build.rs`, `app/tauri.conf.json`, `app/src/{main,window}.rs`, `app/icons/*`, `app/icons/icon.svg`.

**Interfaces — Consumes:** `Engine`, `spawn`, `RealWorld`, `serve`, `open_window_port`, `run_dock`. **Produces:** `pub fn place(saved: Option<WindowPlace>, screens: &[Rect]) -> Option<WindowPlace>`(None = 기본 크기로 가운데).

부품: `tauri` `=2.13.1`(기능 `tray-icon`), `tauri-build` `=2.8.1`, `tauri-plugin-single-instance` `=2.5.5`. 권한 파일(`capabilities`)을 만들지 않는다.

- [ ] **Step 1:** 시험: `a_window_outside_every_screen_is_centred`(제목 줄이 어느 화면에도 100×30만큼 안 걸치면 `None`), `a_window_on_the_second_screen_stays`, `a_tiny_saved_size_is_raised_to_the_minimum`(최소 360×480). Run: `cargo test -p e2x2-mixer`. Expected: 실패.
- [ ] **Step 2:** `place`를 구현한다. Expected: 통과.
- [ ] **Step 3:** `main.rs`: `#![windows_subsystem = "windows"]`, 두 번째 실행은 첫 창을 앞으로, 로그와 panic 기록, 엔진과 서버 시작, `--tray`면 창 없이 시작. 창은 `WebviewUrl::External("http://127.0.0.1:<창 포트>/")`, 기본 1180×860, `on_navigation`은 그 주소만 허락하고 새 창은 막는다.
- [ ] **Step 4:** 닫기: 위치를 `Msg::Window`로 저장하고 창을 없앤다. `RunEvent::ExitRequested { code: None }`은 `prevent_exit()`. 처음 닫을 때만 `MessageBoxW`를 **다른 스레드에서** 띄운다: "창을 닫아도 트레이에서 계속 켜져 있습니다. 끝내려면 트레이 아이콘을 오른쪽 클릭하세요."
- [ ] **Step 5:** 트레이: 왼쪽 클릭은 창 열기, 오른쪽 클릭은 **믹서 열기**, **끝내기**. 끝내기는 `Msg::Quit`의 답을 최대 3초 기다린 뒤 끝낸다. 메뉴와 알림 글은 설정한 언어를 따른다.
- [ ] **Step 6:** 아이콘: 페이더 세 개를 그린 새 그림. 토핑 로고와 그림은 쓰지 않는다. `npx @tauri-apps/cli@2.13.1 icon app/icons/icon.svg`로 크기별 파일을 만든다.
- [ ] **Step 7:** **사용자에게 물어본 뒤** debug 빌드를 실행한다. 플러그인이 켜져 있으므로 장치는 열지 않는 것이 맞는 동작이다. 확인: 안내가 보임, 플러그인 파일의 시각이 그대로, 창 닫고 열기, 두 번 실행, 트레이, 끝내기 뒤 프로세스 없음, 창을 닫았을 때 줄어든 메모리. Commit: `feat: window, tray and single instance`

### Task 16: 설치 파일과 설명서

**Files:** Modify `app/tauri.conf.json`. Create `app/installer.nsh`, `about.toml`, `about.hbs`, `THIRD-PARTY-NOTICES.txt`, `README.md`(한국어), `README.en.md`, `README.ja.md`.

- [ ] **Step 1:** 설정: `bundle.targets: ["nsis"]`, `windows.nsis.installMode: "currentUser"`, 설치 언어 `Korean`, `English`, `Japanese`, `webviewInstallMode: downloadBootstrapper`. `THIRD-PARTY-NOTICES.txt`와 `LICENSE`를 설치 폴더에 함께 넣는다.
- [ ] **Step 2:** `installer.nsh`의 `NSIS_HOOK_POSTUNINSTALL`: `$UpdateMode`가 1이 아니면 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 `Mixer for TOPPING E2x2 OTG` 값만 지운다. 사용자 값 파일과 토핑 폴더는 건드리지 않는다.
- [ ] **Step 3:** `cargo install cargo-about@0.9.3 --locked` 후 `cargo about generate`로 고지를 만든다. MIT와 맞지 않는 라이선스가 나오면 멈추고 사용자에게 알린다.
- [ ] **Step 4:** 설명서에 적을 것: 필요한 것(토핑 드라이버, 저장한 작업 공간 하나), 설치, "알 수 없는 게시자" 경고, 첫 사용, OBS 독에 넣는 법, 트레이, 플러그인과 같이 쓸 때(설계 4절의 한계를 쉬운 말로), 토핑 앱 막기, 지우는 법(막기를 먼저 끄기), 비공식 프로그램이라는 것.
- [ ] **Step 5:** Run: `npx @tauri-apps/cli@2.13.1 build --features no-48v`(`app`에서). Expected: `target/release/bundle/nsis/`에 설치 파일. 크기를 재서 설계의 어림값(10~20MB)을 실제 값으로 고친다. Commit: `feat: installer and manual`

### Task 17: 실제 E2x2로 확인

방송 중이 아닐 때, **항목마다 사용자에게 먼저 묻고** 한다. 여기까지의 모든 장치 시험은 `no-48v` 빌드를 쓴다. 문제가 나오면 superpowers:systematic-debugging으로 원인을 찾고, 자동 시험을 더한 뒤 고친다.

- [ ] **Step 1:** 시작 전에 사용자 파일을 이 저장소 밖의 새 폴더에 복사해 둔다: 토핑 `E2X2_OTG` 폴더, 플러그인의 두 폴더. 앱의 터미널로 복사한다.
- [ ] **Step 2:** 넘겨받기: 우리 프로그램을 켜 둔 채 사용자가 스트림덱을 끈다. 5초 뒤 이어받는지, 앞뒤 출력 미터의 차이가 0.5dB 안인지 본다.
- [ ] **Step 3:** 볼륨, 음소거, 소스, Pan, 솔로를 하나씩 바꾸며 출력 미터가 따라오는지 본다. 작은 소리에서 시작한다.
- [ ] **Step 4:** 앞면 버튼(INST, 직접 듣기, 헤드폰 게인). 48V 버튼은 누르지 않는다.
- [ ] **Step 5:** 오인페 전원을 껐다 켜기, 윈도우 절전에서 깨우기: 값이 돌아오는지.
- [ ] **Step 6:** 작업 공간을 새 이름으로 저장하고 토핑 앱에서 연다. 값과 이름이 같은지. 시험용 작업 공간은 사용자에게 묻고 지운다.
- [ ] **Step 7:** 토핑 앱 막기: 켜기, 앱 실행하면 닫히는지, 잠깐 허용, 끄면 자동 시작 값이 처음과 같은지(앱의 터미널로 확인).
- [ ] **Step 8:** 사용자가 스트림덱을 켠다: 1초쯤 안에 안내가 뜨고 장치를 놓는지. 스트림덱을 관리자 권한으로 켰을 때도 한 번 본다.
- [ ] **Step 9:** 설치 파일로 설치, OBS 독, 윈도우와 함께 실행, 삭제. 삭제 뒤 자동 시작 항목과 프로세스가 없는지.
- [ ] **Step 10:** 쉬고 있을 때와 화면이 열려 있을 때의 메모리와 CPU를 잰다. 이때 다른 작업은 하지 않는다.
- [ ] **Step 11:** `no-48v` 없이 배포용을 빌드하고 자동 시험을 모두 다시 돌린다. 배포용은 사용자가 저장한 48V 값까지 보내므로, 실제 장치에서 켜는 것은 사용자가 48V가 꺼진 것을 확인하고 직접 한다.
- [ ] **Step 12:** 결과와 확인하지 못한 것을 설계 문서에 적는다. Commit: `docs: checked on the real E2x2`. 버전 번호, 깃허브, 배포는 사용자에게 묻는다.

## 사용자가 할 일

- 이 계획 확인
- 작업 15: 창을 띄워도 되는지 답하기
- 작업 17: 시간을 정하고, 스트림덱 끄고 켜기, 전원 껐다 켜기, 소리 듣기
