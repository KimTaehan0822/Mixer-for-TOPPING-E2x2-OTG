// Writes the answer files the Rust tests are compared with, from a copy of the Stream Deck plugin v2.0.0.
// Usage: node tools/golden.mjs <plugin repository>. The repository is only read; nothing reaches a real device.
import { execFileSync } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const source = resolve(process.argv[2] ?? '')
const fixtures = fileURLToPath(new URL('../core/tests/fixtures/', import.meta.url))
const temp = mkdtempSync(join(tmpdir(), 'e2x2-golden-'))
try {
	const copy = join(temp, 'plugin')
	mkdirSync(copy)
	const archive = join(temp, 'plugin.tar')
	execFileSync('git', ['-C', source, '-c', 'core.autocrlf=false', 'archive', '--format=tar', '-o', archive, 'v2.0.0', 'src', 'test/fixtures', 'package.json', 'tsconfig.json'])
	execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-xf', archive, '-C', copy])
	cpSync(join(source, 'node_modules'), join(copy, 'node_modules'), { recursive: true })
	execFileSync(process.execPath, ['node_modules/typescript/bin/tsc'], { cwd: copy, stdio: 'inherit' })
	mkdirSync(join(fixtures, 'golden'), { recursive: true })
	for (const f of ['workspace.TPwork', 'app-startup-reports.tsv', 'meter-calibration.tsv', 'meter-pb34.tsv']) cpSync(join(copy, 'test/fixtures', f), join(fixtures, f))
	await make((file) => import(pathToFileURL(join(copy, 'dist', file)).href))
} finally {
	rmSync(temp, { recursive: true, force: true })
}

async function make(load) {
	const { E2x2Connection } = await load('connection.js')
	const { encodeReport, dbToRaw, rawToDb } = await load('protocol/report.js')
	const { stateReports } = await load('state/crosspoints.js')
	const { emptyState } = await load('state/mixer-state.js')
	const { SOURCES } = await load('model/e2x2.js')
	const { ITEMS } = await load('state/labels.js')
	const { parseWorkspace, writeWorkspace } = await load('workspace/tpwork.js')
	const { cleanName, writeNames } = await load('workspace/names-file.js')
	const { runCommand } = await load('web/commands.js')
	const { stateView } = await load('web/view.js')

	let seed = 1
	const random = () => {
		// mulberry32
		seed = (seed + 0x6d2b79f5) | 0
		let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296
	}
	const pick = (list) => list[Math.floor(random() * list.length)]
	const chance = (p) => random() < p
	const db = (min, max) => Math.round((min + random() * (max - min)) * 10) / 10
	const hex = (r) => encodeReport(r).toString('hex')
	const write = (name, value) => writeFileSync(join(fixtures, 'golden', name), JSON.stringify(value) + '\n')
	const lines = (name, list) => writeFileSync(join(fixtures, 'golden', name), '[\n' + list.map((x) => JSON.stringify(x)).join(',\n') + '\n]\n')

	const example = readFileSync(join(fixtures, 'workspace.TPwork'), 'utf8')
	write('startup.json', { reports: stateReports(parseWorkspace(example)).map(hex) })

	const sweep = []
	for (let i = -600; i <= 200; i++) sweep.push({ db: i / 10, raw: dbToRaw(i / 10), back: rawToDb(dbToRaw(i / 10)) })
	lines('db.json', sweep)

	const raw = (max) => (chance(0.1) ? 0 : dbToRaw(db(-60, max)))
	const randomState = () => {
		const s = emptyState()
		for (const m of s.mixes)
			for (const c of Object.values(m.channels)) {
				Object.assign(c, { volL: raw(12), volR: raw(12), link: chance(0.5) })
				for (const k of ['mute', 'solo', 'phase']) for (const x of 'LR') c[k + x] = chance(0.15)
				if (c.link) {
					const b = Math.round(random() * 200 - 100) / 100
					Object.assign(c, { panL: Math.max(0, b), panR: Math.min(1, 1 + b) })
				} else Object.assign(c, { panL: Math.round(random() * 100) / 100, panR: random() })
			}
		for (const i of Object.values(s.inputs)) Object.assign(i, { gain: dbToRaw(db(0, 20)), ...Object.fromEntries(['mute', 'solo', 'phase', 'p48v', 'inst', 'mon'].map((k) => [k, chance(0.3)])) })
		for (const r of [...Object.values(s.outputs), ...Object.values(s.loopbacks)]) {
			Object.assign(r, { volL: raw(12), volR: raw(12), muteL: chance(0.2), muteR: chance(0.2), link: chance(0.8), source: pick(Object.values(SOURCES)) })
			if ('gainBtn' in r) r.gainBtn = chance(0.5)
		}
		for (const k of Object.keys(s.phones)) s.phones[k] = chance(0.5)
		return s
	}

	const port = { written: [], write: (b) => port.written.push(b), onData() {}, onError() {}, close() {} }
	const connect = (s) => {
		const conn = new E2x2Connection({ open: () => port, read: () => s, watch: () => () => {}, setInterval: () => 0, setTimeout: (fn) => fn() })
		conn.start()
		port.written = []
		return conn
	}
	const guard = { status: () => ({ running: false, block: 'off' }) }

	lines('states.json', Array.from({ length: 200 }, () => {
		const state = randomState()
		return { state, reports: stateReports(state).map(hex), view: stateView(connect(state), guard, 'ko') }
	}))

	lines('tpwork.json', Array.from({ length: 20 }, () => {
		const state = randomState()
		const names = Object.fromEntries(ITEMS.filter(() => chance(0.4)).map((id) => [id, cleanName(id, pick(['마이크', 'Game "1"', 'ゲーム', '', '게임\\음악', '-', ' 공백 ']))]))
		return { state, names, text: writeNames(writeWorkspace(state, example), names) }
	}))

	// --- commands ---
	const CHANNELS = ['in12', 'otg', 'pb12', 'pb34', 'pb56', 'pb78']
	const OUTS = ['out12', 'mobile', 'spdif']
	const LOOPS = ['lp12', 'lp34', 'lp56']
	const on = () => chance(0.5)
	const place = () => pick([() => ({ kind: 'mix', mix: pick([0, 1, 2, 3]), channel: pick(CHANNELS) }), () => ({ kind: 'output', channel: pick(OUTS) }), () => ({ kind: 'loopback', channel: pick(LOOPS) })])()
	const side = () => pick([{}, { side: 'pair' }, { side: 'L' }, { side: 'R' }])
	const strip = () => ({ mix: pick([0, 1, 2, 3]), channel: pick(CHANNELS) })
	const valid = [
		() => ({ op: 'vol', ...place(), db: chance(0.1) ? null : db(-60, 12) }),
		() => ({ op: 'gain', input: pick(['in1', 'in2', 'mobile']), db: db(0, 20) }),
		() => ({ op: 'mute', ...place(), ...side(), on: on() }),
		() => ({ op: 'solo', kind: 'mix', ...strip(), ...side(), on: on() }),
		() => ({ op: 'phase', ...strip(), ...side(), on: on() }),
		() => ({ op: 'link', ...strip(), on: on() }),
		() => ({ op: 'pan', ...strip(), ...side(), value: Math.round(random() * 200 - 100) }),
		() => ({ op: 'input', input: pick(['in1', 'in2', 'mobile']), option: pick(['p48v', 'inst', 'mon', 'phase', 'mute']), on: on(), ...(on() ? { confirm: true } : {}) }),
		() => ({ op: 'source', target: pick([...OUTS, ...LOOPS]), source: pick(Object.keys(SOURCES)) }),
		() => ({ op: 'room', button: pick(['gain', 'hp', 'trs', 'aux']), on: on() }),
	]
	const spoil = (b) => ({ ...b, [pick(Object.keys(b))]: pick([undefined, null, 99, -99, 1.5, '0', '', 'x', '__proto__', true, [], {}]) })
	const bodies = [
		// every command once with each of its choices, then the edges
		...[0, 1, 2, 3].flatMap((mix) => CHANNELS.flatMap((channel) => [-60, -59.9, -6, 0, 12, null, -20].map((d) => ({ op: 'vol', kind: 'mix', mix, channel, db: d })))),
		...OUTS.map((channel) => ({ op: 'vol', kind: 'output', channel, db: -3.3 })),
		...LOOPS.map((channel) => ({ op: 'vol', kind: 'loopback', channel, db: -4.4 })),
		...['in1', 'in2', 'mobile'].flatMap((input) => [0, 7.7, 20].map((d) => ({ op: 'gain', input, db: d }))),
		...CHANNELS.flatMap((channel) => [true, false].flatMap((link) => [{ op: 'link', mix: 0, channel, on: link }, ...['pair', 'L', 'R'].flatMap((s) => [-100, -37, 0, 62, 100].map((value) => ({ op: 'pan', mix: 0, channel, side: s, value })))])),
		...[...OUTS, ...LOOPS].flatMap((target) => Object.keys(SOURCES).map((s) => ({ op: 'source', target, source: s }))),
		...['gain', 'hp', 'trs', 'aux'].flatMap((button) => [true, false].map((v) => ({ op: 'room', button, on: v }))),
		...['in1', 'in2', 'mobile'].flatMap((input) => ['p48v', 'inst', 'mon', 'phase', 'mute'].flatMap((option) => [true, false].flatMap((v) => [{ op: 'input', input, option, on: v }, { op: 'input', input, option, on: v, confirm: true }]))),
		null, [], 1, 'vol', {}, { op: '__proto__' }, { op: 'vol' }, { op: 'vol', kind: 'mix', mix: 0, channel: 'pb12', db: 12.1 }, { op: 'vol', kind: 'mix', mix: 0, channel: 'pb12', db: -60.1 },
		{ op: 'mute', kind: 'mix', mix: 0, channel: 'pb12', on: 1 }, { op: 'solo', kind: 'output', channel: 'out12', on: true },
		...Array.from({ length: 2000 }, () => (chance(0.1) ? spoil(pick(valid)()) : pick(valid)())),
	]
	const start = randomState()
	const conn = connect(structuredClone(start))
	const steps = []
	const log = console.error
	console.error = () => {}
	for (const given of bodies) {
		const body = JSON.parse(JSON.stringify(given)) // as it arrives over HTTP
		port.written = []
		const result = await runCommand(body, { conn, guard, dir: temp, names: {} })
		steps.push({ body, result, reports: port.written.map((b) => b.toString('hex')) })
		// the whole state now and then; the reports show every change that reaches the device
		if (steps.length % 50 === 0 || steps.length === bodies.length) steps.at(-1).state = structuredClone(conn.state)
	}
	console.error = log
	lines('commands.json', [{ start }, ...steps])
	console.log(`${steps.length} commands, ${steps.filter((s) => !s.result.ok).length} refused, ${steps.filter((s) => s.result.status === 500).length} failed`)
}
