import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'

const DIR = '../ui/'
const { TEXT } = await import(DIR + 'i18n.js')
const { SCALE, chooseWorkspace, levelOf, makeConfirm, meterText, makeSender, parseDb, portOf, situation } = await import(DIR + 'mixer.js')
const read = (f) => readFileSync(new URL(DIR + f, import.meta.url), 'utf8')

test('every text has Korean, English and Japanese', () => {
	for (const [key, texts] of Object.entries(TEXT)) {
		assert.equal(texts.length, 3, key)
		assert.ok(texts.every((x) => typeof x === 'string' && x.trim()), key)
		assert.match(texts[0], /[가-힣]/, key)
		assert.doesNotMatch(texts[1], /[가-힣ぁ-んァ-ン一-龯]/, key)
		assert.match(texts[2], /[ぁ-んァ-ン一-龯]/, key)
	}
})

test('the page asks only for texts that exist, and no text is left over', () => {
	const src = read('mixer.js')
	const used = new Set([...src.matchAll(/\bt\('([^']+)'/g)].map((m) => m[1]))
	for (const m of src.matchAll(/\bt\(`([\w-]+)\$\{/g)) for (const k of Object.keys(TEXT)) if (k.startsWith(m[1])) used.add(k)
	for (const k of ['connecting', 'pluginRunning', 'pluginPortBusy', 'pluginOld', 'offline', 'noWorkspaces', 'notLoaded']) used.add(k) // from situation()
	for (const k of used) assert.ok(k in TEXT, k)
	for (const k of Object.keys(TEXT)) assert.ok(used.has(k), `unused: ${k}`)
})

test('every refusal of the program has its text', () => {
	const src = readFileSync('core/src/web/commands.rs', 'utf8')
	const codes = new Set([...src.matchAll(/(?:code: |refuse\(\d+, )"([^"]+)"/g)].map((m) => m[1]))
	assert.equal(codes.size, 11, [...codes].join())
	for (const c of codes) assert.ok(`error-${c}` in TEXT, c)
})

test('only the texts about the plugin speak of Stream Deck', () => {
	const found = Object.keys(TEXT).filter((k) => TEXT[k].some((x) => /Stream ?Deck|스트림덱|plugin|플러그인|プラグイン/i.test(x)))
	assert.deepEqual(found.sort(), ['error-plugin-running', 'pluginLinked', 'pluginOld', 'pluginPortBusy', 'pluginRunning'])
})

test('portOf: only whole numbers that the program takes', () => {
	assert.deepEqual(['1024', ' 8757 ', '65535'].map(portOf), [1024, 8757, 65535])
	for (const text of ['', '80', '1023', '65536', '8757.5', '1e4', 'abc', '-9000']) assert.equal(portOf(text), undefined, text)
})

test('situation: what the first notice is about', () => {
	const state = (more = {}) => ({ online: true, loaded: true, program: { plugin: false }, ...more })
	assert.equal(situation(false, state(), []), 'connecting')
	assert.equal(situation(true, undefined, undefined), 'connecting')
	assert.equal(situation(true, state({ online: false, loaded: false, program: { plugin: true } }), []), 'pluginRunning')
	assert.equal(situation(true, state({ online: false, loaded: false, program: { plugin: true, relay: 'port-busy' } }), []), 'pluginPortBusy')
	assert.equal(situation(true, state({ online: false, loaded: false, program: { plugin: true, relay: 'old' } }), []), 'pluginOld')
	// followed: the plugin's values count like ours
	assert.equal(situation(true, state({ online: false, program: { plugin: true, relay: 'on' } }), []), 'offline')
	assert.equal(situation(true, state({ program: { plugin: true, relay: 'on' } }), []), undefined)
	assert.equal(situation(true, state({ online: false, loaded: false }), []), 'offline')
	assert.equal(situation(true, state({ loaded: false }), []), 'noWorkspaces')
	assert.equal(situation(true, state({ loaded: false }), undefined), 'notLoaded') // the list is still on its way
	assert.equal(situation(true, state({ loaded: false }), ['App']), 'notLoaded')
	assert.equal(situation(true, state(), []), undefined)
})

test('the markup fits the content security policy: no inline style, script or handler', () => {
	const html = read('index.html')
	assert.doesNotMatch(html, /\sstyle=|<style|\son\w+=|<script(?![^>]*\ssrc=)/)
	assert.doesNotMatch(read('mixer.js'), /innerHTML|insertAdjacentHTML|setAttribute\('style'/)
})

test('typed dB: numbers, signs, a decimal comma and silence are read, anything else is not', () => {
	for (const [text, db] of [['-12', -12], ['+3.5', 3.5], [' 0 dB ', 0], ['−6', -6], ['-4,5', -4.5], ['-inf', null], ['-∞', null], ['-∞ dB', null]]) assert.equal(parseDb(text), db, text)
	for (const text of ['abc', '', ' ', '1e3', '--1', '3-', 'Infinity', 'NaN']) assert.equal(parseDb(text), undefined, text)
})

test('chooseWorkspace: the first known name, in any case; never just the first of the list', () => {
	const list = ['New1', 'streaming']
	assert.equal(chooseWorkspace(list, [undefined, '', 'Streaming']), 'streaming')
	assert.equal(chooseWorkspace(list, ['New1', 'streaming']), 'New1')
	assert.equal(chooseWorkspace(list, [undefined, null, 'deleted']), '')
})

test('meterText: the louder side, silence as -∞', () => {
	assert.equal(meterText(-37.2, -38.6), '-37.2 dB')
	assert.equal(meterText(null, -41), '-41.0 dB')
	assert.equal(meterText(-0.04, -3), '0.0 dB')
	assert.equal(meterText(2, 1.5), '+2.0 dB')
	assert.equal(meterText(null, null), '-∞ dB')
	assert.equal(meterText(undefined, undefined), '-∞ dB') // before the first meters came
})

test('the marks beside a meter sit where the bar reaches that level', () => {
	assert.deepEqual(SCALE.map(([db, at]) => [db, at]), [[-24, 0.44], [-12, 0.68], [-6, 0.84], [0, 1]])
})

test('levelOf: the scale of the keys', () => {
	assert.deepEqual([null, -60, -24, -12, -6, 0, 3].map(levelOf), [0, 0, 0.44, 0.68, 0.84, 1, 1])
})

test('48V: a double-click does not confirm; a press 0.5 to 4 s after the first does', () => {
	let now = 1000
	const press = makeConfirm(() => now)
	const at = (ms) => ((now = 1000 + ms), press())
	assert.deepEqual([at(0), at(100), at(499)], ['ask', 'ignore', 'ignore'])
	assert.equal(at(500), 'confirm')
	assert.equal(at(600), 'ask') // used up: the next one asks again
	assert.equal(at(600 + 4000), 'ask') // too late
	assert.equal(at(4600 + 3999), 'confirm')
})

/** Fake clock and program; each send is answered by hand. */
function setup() {
	let now = 0
	const timers = []
	const sent = []
	const free = []
	const sender = makeSender((body) => new Promise((answer) => sent.push({ body, at: now, answer })), {
		now: () => now,
		later: (fn, ms) => timers.push({ fn, at: now + ms }),
		onFree: (key) => free.push(key),
	})
	const flush = () => new Promise((r) => setImmediate(r))
	const advance = async (ms) => {
		for (const end = now + ms; ; ) {
			timers.sort((a, b) => a.at - b.at)
			if (!timers.length || timers[0].at > end) {
				now = end
				return flush()
			}
			now = Math.max(now, timers[0].at)
			timers.shift().fn()
			await flush()
		}
	}
	return { sender, sent, free, advance, flush }
}

test('a drag sends at most one command per 30 ms, one at a time, and always the last value', async () => {
	const { sender, sent, advance, flush } = setup()
	for (let i = 1; i <= 10; i++) {
		sender.change('a', i)
		await advance(3)
		sent.at(-1).answer(true)
		await flush()
	}
	await advance(100)
	sent.at(-1).answer(true)
	assert.deepEqual(sent.map((s) => s.body), [1, 10])
	assert.ok(sent[1].at - sent[0].at >= 30)
	sender.change('a', 11)
	await advance(100) // unanswered: the next one waits
	sender.change('a', 12)
	await advance(100)
	assert.equal(sent.at(-1).body, 11)
	sent.at(-1).answer(true)
	await flush()
	assert.equal(sent.at(-1).body, 12)
})

test('controls do not wait for each other', async () => {
	const { sender, sent } = setup()
	sender.change('a', 1)
	sender.change('b', 2)
	assert.deepEqual(sent.map((s) => s.body), [1, 2])
})

test('a control being dragged ignores values from the program until 300 ms after its last send', async () => {
	const { sender, sent, free, advance, flush } = setup()
	assert.equal(sender.holds('a'), false)
	sender.grab('a')
	await advance(5000)
	assert.equal(sender.holds('a'), true) // held still
	sender.change('a', 1)
	sent[0].answer(true)
	await flush()
	sender.release('a')
	assert.equal(sender.holds('a'), true)
	assert.equal(sender.holds('b'), false)
	await advance(299)
	assert.equal(sender.holds('a'), true)
	await advance(1)
	assert.equal(sender.holds('a'), false)
	assert.deepEqual(free, ['a'])
})

test('a refused command gives the control back at once', async () => {
	const { sender, sent, free, flush } = setup()
	sender.change('a', 1)
	sender.change('a', 2)
	sent[0].answer(false)
	await flush()
	assert.equal(sender.holds('a'), false)
	assert.deepEqual(free, ['a'])
	assert.equal(sent.length, 1)
})

test('itemNames: the user names win, the rest keep the original; every item of the program is known', async () => {
	const { ORIGINAL, SOURCES, nameIn, hiddenHeard } = await import(DIR + 'mixer.js')
	// the same names as the program's, from the state it sends
	const { view } = JSON.parse(readFileSync('core/tests/fixtures/golden/states.json', 'utf8'))[0]
	const items = [...view.mixes.map((_, i) => `mix.${i}`), ...Object.keys(view.mixes[0]).map((k) => `sound.${k}`), ...Object.keys(view.inputs).map((k) => `input.${k}`), ...Object.keys(view.routes).map((k) => `route.${k}`)]
	assert.deepEqual(Object.keys(ORIGINAL).sort(), items.sort())
	const rust = readFileSync('core/src/state/mixer.rs', 'utf8')
	for (const id of Object.keys(SOURCES)) assert.ok(rust.includes(`"${id}"`), id)
	assert.equal(nameIn(undefined, 'mix.1'), 'Mix B')
	assert.equal(nameIn({ names: { 'mix.1': '방송' } }, 'mix.1'), '방송')
	assert.equal(nameIn({ names: { 'mix.1': '방송' } }, 'mix.1', true), 'Mix B')

	const state = (hidden, source = 'mixA') => ({ hidden, routes: { out12: { source }, lp12: { source: 'pb12' } } })
	const quiet = Array(24).fill(null)
	const loud = quiet.with(5, -30) // third sound, right
	assert.equal(hiddenHeard(state([]), loud), false)
	assert.equal(hiddenHeard(state(['sound.pb12']), loud), true)
	assert.equal(hiddenHeard(state(['sound.pb12']), quiet), false)
	assert.equal(hiddenHeard(state(['sound.pb34']), loud), false)
	assert.equal(hiddenHeard(state(['route.out12']), quiet.with(12, -20)), true)
	assert.equal(hiddenHeard(state(['mix.0']), quiet), true) // an output plays this Mix
	assert.equal(hiddenHeard(state(['mix.1']), quiet), false)
})

test('meters do not animate: a transition on every report keeps the window redrawing all the time', () => {
	const css = read('mixer.css')
	assert.doesNotMatch(css, /\.meter[^{]*\{[^}]*transition/)
})
