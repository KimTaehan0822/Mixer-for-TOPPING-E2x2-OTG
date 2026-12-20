# 플러그인 연동 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 플러그인이 켜져 있으면 믹서 창과 OBS 독이 플러그인의 리모컨이 되어, 양쪽 조작이 서로 보이게 한다.

**Architecture:** 엔진은 지금처럼 장치를 닫은 채 기다린다. 플러그인 확인 때 플러그인 프로세스가 연 포트를 함께 얻어 `Shared.relay`에 둔다. tokio 작업 `run_relay`가 그 포트의 `/events`를 듣고 엔진에 `Msg::Relay`로 넘기며, 엔진은 `program`을 붙여 화면에 보낸다. 서버의 `/command`는 설정이 아니면 플러그인에 넘긴다.

**Tech Stack:** 기존 그대로. 직접 의존성으로 이미 Cargo.lock에 있는 `hyper =1.13.1`(client, http1), `hyper-util =0.1.22`(tokio), `http-body-util =0.1.5`를 더한다. `windows-sys`에 `Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock` 기능을 더한다.

**Spec:** [설계 11장](../specs/2026-12-20-standalone-mixer-design.md)

## Global Constraints
- 이전 계획([2026-12-21-standalone-mixer.md](2026-12-21-standalone-mixer.md))의 Global Constraints 그대로. 플러그인 저장소는 읽기만 한다.
- 사용자는 이 작업 동안 시험과 진행에 필요한 일을 묻지 않고 하도록 허락했다(2026-12-21). 시험용 빌드는 `no-48v`로만 한다.

## Review Focus
1. 플러그인이 아닌 프로그램이 연 포트로는 아무것도 보내지 않는다.
2. 연동 중 플러그인이 꺼지면 연결이 끊겨도 창이 멈추지 않고, 5초 뒤 넘겨받는다.
3. 연동 중에도 이 프로그램의 설정(언어, 독 포트, 자동 시작)은 직접 바뀐다.
4. 플러그인이 답하지 않으면 3초 안에 "바꾸지 못했습니다".
5. 오래된 플러그인(`/events` 없음)에서는 안내만 하고 다시 시도하지 않고 기다린다.

### 작업 1: 플러그인 포트 찾기
- `world.rs`: `Seen.plugin_port: Option<u16>`, `pub fn listener_of(rows: &[(u32, [u8; 4], u16)], pid: u32) -> Option<u16>` (127.0.0.1에 연 가장 작은 포트). `Fake.plugin_port`.
- `win.rs`: 플러그인으로 확인된 node의 pid로 `GetExtendedTcpTable(AF_INET, TCP_TABLE_OWNER_PID_LISTENER)`. Unsure이면 None.
- 시험 `tests/world.rs::listener_of_takes_only_the_plugins_loopback_port`. 이 PC에서 `look` 예제가 8756을 찾는지.

### 작업 2: 통신 부품 `core/src/web/relay.rs`
- `pub fn parse_sse(buf: &mut String) -> Vec<(String, String)>`: 다 받은 사건만 꺼낸다.
- `pub async fn forward(port: u16, body: Bytes) -> (u16, String)`: 플러그인의 Host/Origin을 붙여 POST, 3초 넘으면 `(500, {"ok":false,"error":"failed"})`.
- `pub async fn run_relay(shared: watch::Receiver<Shared>, engine: Sender<Msg>)`: `Shared.relay` 포트가 있으면 `/events`에 붙어 `Msg::Relay(Relayed::Event(name, data))`, 붙으면 `Relayed::On(port)`, 404면 `Relayed::Old(port)`, 끊기면 `Relayed::Lost(port)` 후 1초 뒤 다시.
- 시험 `tests/relay.rs`: 가짜 플러그인 서버로 사건 받기, 명령 넘기기(헤더 확인), 답 없음, 404.

### 작업 3: 엔진과 서버
- `Shared.relay: Option<u16>`; 엔진은 `plugin == Running`이고 포트가 있을 때 둔다.
- `Relayed` 처리: 연동 중엔 엔진 자신의 state/meters/workspaces를 보내지 않고, 플러그인의 `state`에 `program`과 이 프로그램의 `language`를 붙여 보낸다.
- `program.relay`: `"on"`, `"old"`, `"port-busy"`(플러그인은 확인됐는데 포트가 없음), 그 밖엔 null.
- 서버 `command`: `op != "settings"`이고 연동 중이면 `forward`.
- 시험: 엔진(포트 결정, state 합치기, 연동 끝나면 원래대로), 서버(넘기기와 설정 직접 처리).

### 작업 4: 화면
- `situation`: `program.plugin && program.relay !== 'on'`일 때만 `pluginRunning`/`pluginPortBusy`/`pluginOld`. 연동 중엔 막지 않고 "스트림덱 플러그인과 연동 중" 한 줄.
- 세 언어 문구, 화면 시험.

### 작업 5: 연결과 확인
- `app/src/main.rs`에서 `run_relay`를 띄운다. 전체 시험, `no-48v` 빌드, 실행해 실제 플러그인과 양쪽 연동 확인.
