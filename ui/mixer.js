import { TEXT } from './i18n.js'

// The mixer screen. It keeps no values of its own: the program sends them, the screen draws them and sends what the user does.

const MIN = -60
const MAX = 12
const GAIN_MAX = 20

/** A typed dB value: a number, null for silence, undefined when it cannot be read. */
export function parseDb(text) {
	const s = text.trim().replace(/\s*dB$/i, '').replace(/[−–]/g, '-').replace(',', '.')
	if (/^-(inf|∞)$/i.test(s)) return null
	return /^[+-]?\d+(\.\d+)?$/.test(s) ? Number(s) : undefined
}

/** The first of `names` that is in the list (Windows file names ignore case), or '': a name nobody chose would load the wrong values. */
export const chooseWorkspace = (list, names) => names.map((name) => list.find((n) => n.toLowerCase() === name?.toLowerCase())).find(Boolean) ?? ''

/** A port number the program takes, else undefined. */
export function portOf(text) {
	const n = /^\s*\d+\s*$/.test(text) ? Number(text) : 0
	return n >= 1024 && n <= 65535 ? n : undefined
}
/** The plugin runs and is not followed: only the settings work. */
const held = (state) => state.program.plugin && state.program.relay !== 'on'
/** What keeps the mixer from being used: the text to show, undefined when nothing does. `workspaces` is undefined until the list came. */
export function situation(linked, state, workspaces) {
	if (!linked || !state) return 'connecting'
	const p = state.program
	if (p.plugin && p.relay !== 'on') return { 'port-busy': 'pluginPortBusy', old: 'pluginOld' }[p.relay] ?? 'pluginRunning'
	if (!state.online) return 'offline'
	if (!state.loaded) return workspaces?.length === 0 ? 'noWorkspaces' : 'notLoaded'
}

const POINTS = [[0, 1], [-6, 0.84], [-12, 0.68], [-24, 0.44], [-60, 0]]
/** The marks under every meter: dB and where the bar reaches it. */
export const SCALE = [-24, -12, -6, 0].map((db) => [db, levelOf(db)])
/** Bar length 0..1 for a level in dBFS, on the scale the keys use. */
export function levelOf(db) {
	if (db === null || db <= -60) return 0
	if (db >= 0) return 1
	const i = POINTS.findIndex(([at]) => db >= at)
	const [[a, la], [b, lb]] = [POINTS[i - 1], POINTS[i]]
	return lb + ((db - b) / (a - b)) * (la - lb)
}

/** The second press that turns 48V on: 'ask' first, 'confirm' from 0.5 to 4 s later. A double-click is 'ignore'd: it is one gesture, not a second decision. */
export function makeConfirm(now = Date.now) {
	let asked = -Infinity
	return () => {
		const ago = now() - asked
		if (ago < 500) return 'ignore'
		asked = ago < CONFIRM_MS ? -Infinity : now()
		return ago < CONFIRM_MS ? 'confirm' : 'ask'
	}
}
const CONFIRM_MS = 4000

const SEND_MS = 30
const HOLD_MS = 300

/** Sends the changes of each control: one at a time, at most one per 30 ms, always ending with the last value.
 *  While a control is held, and 300 ms after its last send, the program's values must not move it (holds). */
export function makeSender(send, { now = Date.now, later = setTimeout, onFree = () => {} } = {}) {
	const all = new Map()
	const of = (key) => {
		if (!all.has(key)) all.set(key, { held: false, next: undefined, busy: false, waiting: false, sentAt: -Infinity, until: -Infinity, turn: 0 })
		return all.get(key)
	}
	const holds = (key) => {
		const c = all.get(key)
		return !!c && (c.held || c.busy || c.next !== undefined || now() < c.until)
	}
	const settle = (key, c) => {
		c.until = now() + HOLD_MS
		const turn = ++c.turn // only the latest wait counts
		later(() => turn === c.turn && !holds(key) && onFree(key), HOLD_MS)
	}
	const pump = (key, c) => {
		if (c.busy || c.waiting || c.next === undefined) return
		const wait = c.sentAt + SEND_MS - now()
		if (wait > 0) {
			c.waiting = true
			later(() => ((c.waiting = false), pump(key, c)), wait)
			return
		}
		const body = c.next
		c.next = undefined
		c.busy = true
		c.sentAt = now()
		send(body).then((ok) => {
			c.busy = false
			if (!ok) {
				Object.assign(c, { held: false, next: undefined, until: -Infinity })
				return onFree(key)
			}
			if (c.next === undefined) settle(key, c)
			else pump(key, c)
		})
	}
	return {
		holds,
		grab: (key) => void (of(key).held = true),
		release(key) {
			const c = of(key)
			if (!c.held) return
			c.held = false
			settle(key, c)
		},
		change(key, body) {
			const c = of(key)
			c.next = body
			pump(key, c)
		},
	}
}

const MIXES = ['A', 'B', 'C', 'D']
const SOUNDS = { in12: 'IN 1/2', otg: 'OTG', pb12: 'Playback 1/2', pb34: 'Playback 3/4', pb56: 'Playback 5/6', pb78: 'Playback 7/8' }
const INPUTS = { in1: 'IN 1', in2: 'IN 2', mobile: 'OTG' }
const ROUTES = { out12: 'Out 1/2', mobile: 'Mobile Out', spdif: 'S/PDIF', lp12: 'Loop 1/2', lp34: 'Loop 3/4', lp56: 'Loop 5/6' }
export const SOURCES = { mixA: 'Mix A', mixB: 'Mix B', mixC: 'Mix C', mixD: 'Mix D', in1: 'IN 1', in2: 'IN 2', in12: 'IN 1+2', mobile: 'OTG', pb12: 'Playback 1/2', pb34: 'Playback 3/4', pb56: 'Playback 5/6', pb78: 'Playback 7/8' }
/** Every item that can be named and hidden, with its original name. The order is the one of the screen. */
export const ORIGINAL = Object.fromEntries([
	...MIXES.map((m, i) => [`mix.${i}`, `Mix ${m}`]),
	...[['sound', SOUNDS], ['input', INPUTS], ['route', ROUTES]].flatMap(([group, names]) => Object.entries(names).map(([id, name]) => [`${group}.${id}`, name])),
])
/** The user's name of an item, or its original one (always that one with `original`). */
export const nameIn = (state, id, original = false) => (original ? undefined : state?.names?.[id]) ?? ORIGINAL[id]

/** True when something hidden makes sound: a moving meter, or a Mix that an output plays. */
export function hiddenHeard(state, levels) {
	const metered = [...Object.keys(SOUNDS).map((id) => `sound.${id}`), ...Object.keys(ROUTES).map((id) => `route.${id}`)]
	const playing = Object.values(state.routes).map((r) => r.source)
	return state.hidden.some((id) => (id.startsWith('mix.') ? playing.includes(`mix${MIXES[id.slice(4)]}`) : [0, 1].some((side) => (levels[metered.indexOf(id) * 2 + side] ?? null) !== null)))
}

// --- everything below needs the page ---

const isOutput = (id) => !id.startsWith('lp')
const dbText = (db) => (db === null ? '-∞ dB' : `${db > 0 ? '+' : ''}${db.toFixed(1)} dB`)
/** The number beside a meter: the louder side; null and a missing level are silence. */
export function meterText(l, r) {
	const db = Math.max(l ?? -Infinity, r ?? -Infinity)
	return dbText(db === -Infinity ? null : Math.round(db * 10) / 10 || 0) // || 0: no -0.0
}
/** The louder side; null when both are silent. */
const top = ([l, r]) => (l === null ? r : r === null ? l : Math.max(l, r))

function h(tag, props = {}, ...children) {
	const el = document.createElement(tag)
	for (const [k, v] of Object.entries(props)) {
		if (k === 'on') for (const [type, f] of Object.entries(v)) el.addEventListener(type, f)
		else if (k === 'class') el.className = v
		else if (v === true) el.setAttribute(k, '')
		else if (v !== undefined && v !== false) el.setAttribute(k, v)
	}
	el.append(...children)
	return el
}

function start() {
	const LANGUAGES = ['ko', 'en', 'ja']
	let language = LANGUAGES.find((l) => navigator.language.startsWith(l)) ?? 'en'
	const t = (key) => TEXT[key][LANGUAGES.indexOf(language)]

	/** The program's last word; undefined until it first speaks. */
	let state
	let linked = false
	let levels = []
	let workspaces
	/** A name just saved: the list selects it once it has it. */
	let savedName
	let mixTab
	/** Names are fields and hidden items are shown. */
	let editing = false
	/** The original names are shown instead of the user's, on this screen only. */
	let original = false
	/** Redraw functions of what is on the page; `dialogPaint` is the open dialog's. */
	let paints = []
	let meters = []
	let dialog
	let dialogPaint

	/** Sends one command; resolves to undefined when it worked, else to the error code. */
	async function command(body) {
		try {
			const res = await fetch('/command', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
			const r = await res.json()
			return r.ok ? undefined : r.error
		} catch {
			return 'unreachable'
		}
	}
	const explain = (code) => toast(TEXT[`error-${code}`] ? t(`error-${code}`) : t('error-failed'))
	async function act(body) {
		const error = await command(body)
		if (error) explain(error)
		return !error
	}
	const sender = makeSender(act, { onFree: () => paint() })

	const toastBox = h('div', { class: 'toast', role: 'status', hidden: true })
	let toastTimer
	function toast(text) {
		toastBox.textContent = text
		toastBox.hidden = false
		// a modal dialog covers the rest of the page
		;(dialog ?? document.body).append(toastBox)
		clearTimeout(toastTimer)
		toastTimer = setTimeout(() => (toastBox.hidden = true), 5000)
	}

	const nameOf = (id) => nameIn(state, id, original)
	const isHidden = (id) => !!state?.hidden.includes(id)
	/** Runs now and with every redraw. */
	const keep = (add, f) => (f(), add(f))

	/** The name of an item; while editing, a field and the button that hides it. `el` is the cell it stands in. */
	function nameBox(add, id, tag = 'span') {
		const key = `name ${id}`
		const text = h(tag, { class: 'nm' })
		const field = h('input', { class: 'field', maxlength: 40, placeholder: ORIGINAL[id], 'aria-label': ORIGINAL[id], autocomplete: 'off', spellcheck: 'false' })
		field.addEventListener('focus', () => sender.grab(key))
		field.addEventListener('blur', () => sender.release(key))
		field.addEventListener('input', () => sender.change(key, { op: 'name', id, name: field.value }))
		field.addEventListener('keydown', (e) => e.key === 'Enter' && !e.isComposing && field.blur())
		const hide = button('', () => act({ op: 'hide', id, on: !isHidden(id) }))
		const el = h('div', { class: 'names' }, text, field, hide)
		keep(add, () => {
			const name = nameOf(id)
			text.textContent = name
			const other = nameIn(state, id, !original)
			text.title = name === other ? name : `${name} (${other})`
			text.hidden = editing
			field.hidden = hide.hidden = !editing
			if (!sender.holds(key)) field.value = state?.names[id] ?? ''
			hide.textContent = isHidden(id) ? t('show') : t('hide')
			hide.setAttribute('aria-label', `${name}: ${hide.textContent}`)
		})
		return el
	}
	/** Leaves out what belongs to a hidden item; while editing it stays, faded. */
	const hides = (add, el, ...ids) => {
		add(() => {
			const gone = ids.some(isHidden)
			el.hidden = gone && !editing
			el.classList.toggle('gone', gone && editing)
		})
		return el
	}

	const button = (text, click, props = {}) => h('button', { type: 'button', class: 'plain', ...props, on: { click } }, text)

	/** An on/off button: sends the state it wants, never "toggle". */
	function toggle(add, text, label, read, body, cls = '') {
		const el = h('button', { type: 'button', class: `t ${cls}`, on: { click: () => act({ ...body, on: el.getAttribute('aria-pressed') !== 'true' }) } }, text)
		keep(add, () => {
			const now = typeof label === 'function' ? label() : label
			el.title = now
			el.setAttribute('aria-label', now)
		})
		add(() => el.setAttribute('aria-pressed', read()))
		return el
	}

	/** 48V: the first press asks, the second turns it on (see makeConfirm). Off is immediate. */
	function phantom(add, input) {
		const step = makeConfirm()
		const label = () => `${nameOf(`input.${input}`)} 48V`
		let timer
		const rest = () => {
			clearTimeout(timer)
			el.classList.remove('ask')
			el.textContent = '48V'
			el.setAttribute('aria-label', label())
		}
		// a held Enter repeats the click
		const el = h('button', { type: 'button', class: 't v', 'aria-label': label(), on: { click, keydown: (e) => e.repeat && e.preventDefault() } }, '48V')
		function click() {
			const on = el.getAttribute('aria-pressed') === 'true'
			const answer = on ? 'confirm' : step()
			if (answer === 'ignore') return
			if (answer === 'confirm') {
				rest()
				return act({ op: 'input', input, option: 'p48v', on: !on, confirm: !on })
			}
			el.classList.add('ask')
			el.textContent = t('confirm48')
			el.setAttribute('aria-label', `${nameOf(`input.${input}`)}: ${t('confirm48')}`)
			clearTimeout(timer)
			timer = setTimeout(rest, CONFIRM_MS)
		}
		add(() => {
			el.setAttribute('aria-pressed', state.inputs[input].p48v)
			if (!el.classList.contains('ask')) el.setAttribute('aria-label', label())
		})
		return el
	}

	/** A horizontal fader. read() gives its value, show(v) draws the text beside it, body(v) is the command. */
	function fader(add, key, label, { min, max, step, reset, big, read, show, body, text }) {
		const el = h('input', { type: 'range', min, max, step })
		keep(add, () => el.setAttribute('aria-label', typeof label === 'function' ? label() : label))
		const draw = (v) => {
			el.value = v ?? min
			el.style.setProperty('--p', `${((el.value - min) / (max - min)) * 100}%`)
			el.setAttribute('aria-valuetext', text(v))
			show(v)
		}
		const set = (v) => {
			draw(v)
			sender.change(key, body(v))
		}
		const valueOf = (x) => (min === MIN && x <= MIN ? null : x)
		el.addEventListener('pointerdown', () => sender.grab(key))
		for (const type of ['pointerup', 'pointercancel', 'blur', 'change']) el.addEventListener(type, () => sender.release(key))
		el.addEventListener('input', () => set(valueOf(Number(el.value))))
		el.addEventListener('dblclick', () => set(reset))
		el.addEventListener('keydown', (e) => {
			const by = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: big, PageDown: -big }[e.key]
			if (by === undefined) return
			e.preventDefault()
			const from = Number(el.value)
			if (from + by <= min && min === MIN) return set(null)
			set(Math.max(min, Math.min(max, Math.round((from + by) * 10) / 10)))
		})
		add(() => sender.holds(key) || draw(read()))
		return el
	}

	/** A volume or gain with its dB button, which opens `details`; name() gives the name. */
	function volume(add, key, name, { gain = false, read, body, details }) {
		const out = h('button', { type: 'button', class: 'db', on: { click: details } })
		const el = fader(add, key, () => `${name()} ${gain ? t('gain') : t('volume')}`, {
			min: gain ? 0 : MIN, max: gain ? GAIN_MAX : MAX, step: 0.1, reset: 0, big: 6, read, body, text: dbText,
			show: (db) => {
				out.textContent = dbText(db)
				out.setAttribute('aria-label', `${name()} ${dbText(db)}, ${t('details')}`)
			},
		})
		return [el, out]
	}

	function meter(index) {
		const bars = [h('i'), h('i')]
		const reading = h('span', { class: 'lv' })
		meters.push(() => {
			bars.forEach((b, i) => b.style.setProperty('--l', levelOf(levels[index * 2 + i] ?? null)))
			const text = meterText(levels[index * 2], levels[index * 2 + 1])
			if (reading.textContent !== text) reading.textContent = text
		})
		const scale = h('div', { class: 'scale' }, ...SCALE.map(([db, at]) => {
			const mark = h('span', db === -6 ? { class: 'minor' } : {}, String(db))
			mark.style.setProperty('--at', at)
			return mark
		}))
		return h('div', { class: 'meter', 'aria-hidden': 'true' }, ...bars, reading, scale)
	}

	// --- dialogs ---

	function openDialog(title, fill, cls = '') {
		dialog?.close()
		const own = []
		const el = h('dialog', { class: cls, 'aria-label': title })
		el.append(h('h2', {}, title), ...fill((f) => own.push(f), () => el.close()))
		el.addEventListener('close', () => {
			if (dialog === el) {
				dialog = dialogPaint = undefined
				if (!toastBox.hidden) document.body.append(toastBox)
			}
			el.remove()
		})
		document.body.append(el)
		dialog = el
		dialogPaint = () => own.forEach((f) => f())
		dialogPaint()
		el.showModal()
		return el
	}
	const ending = (...buttons) => h('div', { class: 'end' }, ...buttons)

	/** The dB field: Enter sets the value and closes. */
	function dbField(read, body, close, min, max) {
		const field = h('input', { class: 'field', value: dbText(read()).replace(' dB', ''), inputmode: 'text', 'aria-label': 'dB', autocomplete: 'off', autofocus: true })
		field.addEventListener('focus', () => field.select(), { once: true })
		field.addEventListener('input', () => field.removeAttribute('aria-invalid'))
		field.addEventListener('keydown', async (e) => {
			if (e.key !== 'Enter') return
			const db = parseDb(field.value)
			if (db === undefined || (db === null && min === 0) || (db !== null && (db > max || db < min))) return field.setAttribute('aria-invalid', 'true')
			if (await act(body(db))) close()
		})
		return h('div', {}, field, h('p', {}, h('small', {}, `${t('dbHint')} (${min} ~ +${max})`)))
	}

	function stripDetails(mix, channel) {
		const at = { kind: 'mix', mix, channel }
		const read = () => state.mixes[mix][channel]
		const pan = (add, side, label) => {
			const out = h('output')
			const text = (v) => (v === 0 ? 'C' : v < 0 ? `L${-v}` : `R${v}`)
			const el = fader(add, `pan ${mix} ${channel} ${side}`, label, {
				min: -100, max: 100, step: 1, reset: 0, big: 10, read: () => read().pan[side], text,
				show: (v) => (out.textContent = text(v)),
				body: (value) => ({ op: 'pan', ...at, side, value }),
			})
			return h('div', { class: 'line' }, h('span', {}, label), el, out)
		}
		const flags = (add, side) => {
			const on = (name) => () => (side === 'pair' ? read()[name].some(Boolean) : read()[name][side === 'L' ? 0 : 1])
			const label = (text) => (side === 'pair' ? text : `${side} ${text}`)
			return h('div', { class: 'btns' },
				toggle(add, t('mute'), label(t('mute')), on('mute'), { op: 'mute', ...at, side }, 'm'),
				toggle(add, t('solo'), label(t('solo')), on('solo'), { op: 'solo', ...at, side }, 's'),
				toggle(add, t('phase'), label(t('phase')), on('phase'), { op: 'phase', ...at, side }))
		}
		openDialog(`${nameOf(`mix.${mix}`)}, ${nameOf(`sound.${channel}`)}`, (add, close) => {
			const sides = h('p', {})
			add(() => {
				const [l, r] = read().vol
				sides.textContent = `L ${dbText(l)}, R ${dbText(r)}`
				sides.hidden = l === r
			})
			const pair = h('div', {}, pan(add, 'pair', t('pan')), h('div', { class: 'line' }, h('span'), flags(add, 'pair')))
			const split = h('div', {}, ...['L', 'R'].flatMap((x) => [pan(add, x, `${x} Pan`), h('div', { class: 'line' }, h('span', {}, x), flags(add, x))]))
			add(() => ((pair.hidden = !read().link), (split.hidden = read().link)))
			return [
				dbField(() => top(read().vol), (db) => ({ op: 'vol', ...at, db }), close, MIN, MAX), sides,
				h('div', { class: 'line' }, h('span', {}, 'LINK'), h('div', { class: 'btns' }, toggle(add, 'LINK', 'LINK', () => read().link, { op: 'link', mix, channel }))),
				pair, split, ending(button(t('close'), close)),
			]
		}, `live k${mix}`)
	}

	function routeDetails(id) {
		const at = { kind: isOutput(id) ? 'output' : 'loopback', channel: id }
		const read = () => state.routes[id]
		openDialog(nameOf(`route.${id}`), (add, close) => [
			dbField(() => top(read().vol), (db) => ({ op: 'vol', ...at, db }), close, MIN, MAX),
			h('div', { class: 'line' }, h('span', {}, t('mute')), h('div', { class: 'btns' }, ...['L', 'R'].map((x, i) => toggle(add, x, `${x} ${t('mute')}`, () => read().mute[i], { op: 'mute', ...at, side: x }, 'm')))),
			ending(button(t('close'), close)),
		], 'live')
	}

	const gainDetails = (input) =>
		openDialog(`${nameOf(`input.${input}`)} ${t('gain')}`, (_add, close) => [dbField(() => state.inputs[input].gain, (db) => ({ op: 'gain', input, db }), close, 0, GAIN_MAX), ending(button(t('close'), close))], 'live')

	function saveDialog(name) {
		openDialog(t('saveTitle'), (_add, close) => {
			const field = h('input', { class: 'field', value: name, maxlength: 60, 'aria-label': t('name'), autocomplete: 'off', spellcheck: 'false', autofocus: true })
			const note = h('p', { role: 'status' }, t('saveNote'))
			const save = async (overwrite) => {
				const error = await command({ op: 'workspace', action: 'save', name: field.value.trim(), overwrite })
				if (!error) {
					savedName = field.value.trim()
					listWorkspaces()
					close()
					return toast(t('saved'))
				}
				note.textContent = TEXT[`error-${error}`] ? t(`error-${error}`) : t('error-failed')
				replace.hidden = error !== 'exists'
				ok.hidden = error === 'exists'
				if (error === 'exists') replace.focus()
			}
			const ok = button(t('save'), () => save(false), { class: 'plain strong' })
			const replace = button(t('overwrite'), () => save(true), { class: 'plain strong', hidden: true })
			field.addEventListener('input', () => ((replace.hidden = true), (ok.hidden = false), (note.textContent = t('saveNote'))))
			field.addEventListener('keydown', (e) => e.key === 'Enter' && save(false))
			return [note, field, ending(button(t('cancel'), close), replace, ok)]
		})
	}

	const app = (action) => act({ op: 'app', action })

	function blockDialog() {
		openDialog(t('block'), (add, close) => {
			const buttons = ending()
			let drawn
			add(() => {
				const { block } = state.app
				if (block === drawn) return
				drawn = block
				const leave = button(t('close'), close)
				if (block === 'off') buttons.replaceChildren(leave, button(t('blockTurnOn'), () => app('block'), { class: 'plain strong' }))
				else buttons.replaceChildren(leave, button(t('blockTurnOff'), () => app('unblock')), block === 'allowed' ? button(t('appResume'), () => app('resume'), { class: 'plain strong' }) : button(t('appAllow'), () => app('allow'), { class: 'plain strong' }))
			})
			return [h('p', {}, t('blockNote')), h('p', { class: 'warn' }, t('blockFirmware')), h('p', {}, t('blockRemove')), buttons]
		})
	}

	/** It has no class, so it also works without the device and beside the plugin. */
	function settingsDialog() {
		if (!state) return
		openDialog(t('settings'), (add, close) => {
			const send = (body) => act({ op: 'settings', ...body })
			const row = (label, control, note) => h('div', { class: 'set' }, h('span', {}, label), control, ...(note ? [h('small', {}, note)] : []))

			const language = h('select', { class: 'field', 'aria-label': t('settingsLanguage') }, ...[['auto', t('languageAuto')], ['ko', '한국어'], ['en', 'English'], ['ja', '日本語']].map(([value, text]) => h('option', { value }, text)))
			language.addEventListener('change', () => send({ language: language.value }).then((ok) => ok || dialogPaint?.()))
			add(() => (language.value = state.program.language))

			const start = h('button', { type: 'button', class: 't', 'aria-label': t('settingsStart'), on: { click: () => send({ autostart: !state.program.autostart }) } })
			add(() => {
				start.setAttribute('aria-pressed', state.program.autostart)
				start.textContent = state.program.autostart ? t('blockOn') : t('blockOff')
			})

			const address = h('input', { class: 'field', readonly: true, 'aria-label': t('settingsDock') })
			const copy = button(t('copy'), async () => {
				try {
					await navigator.clipboard.writeText(address.value)
					toast(t('copied'))
				} catch {
					address.focus()
					address.select()
				}
			})
			const port = h('input', { class: 'field', inputmode: 'numeric', maxlength: 5, 'aria-label': t('settingsPort'), autocomplete: 'off' })
			const shown = () => String(state.program.dock.port)
			const setPort = () => {
				if (port.value === shown()) return
				const n = portOf(port.value)
				if (n) send({ port: n }).then((ok) => ok || dialogPaint?.())
				else port.setAttribute('aria-invalid', 'true')
			}
			port.addEventListener('input', () => port.removeAttribute('aria-invalid'))
			port.addEventListener('keydown', (e) => e.key === 'Enter' && setPort())
			port.addEventListener('blur', setPort)
			const busy = h('p', { class: 'warn', role: 'status' }, t('dockBusy'))
			let drawn
			add(() => {
				address.value = `http://127.0.0.1:${shown()}/`
				busy.hidden = state.program.dock.state !== 'port-busy'
				if (drawn === shown()) return // keeps what is being typed
				port.value = drawn = shown()
			})

			return [
				row(t('settingsLanguage'), language),
				row(t('settingsStart'), start, t('settingsStartNote')),
				row(t('settingsDock'), h('div', { class: 'pair' }, address, copy)),
				row(t('settingsPort'), port, t('settingsPortNote')), busy,
				h('div', { class: 'about' }, h('b', {}, t('about')), h('p', {}, `${t('version')} ${state.program.version}`), h('p', {}, t('unofficial')), h('p', {}, t('licenses'))),
				ending(button(t('close'), close)),
			]
		}).dataset.settings = ''
	}

	// --- the page ---

	/** One line of what is going on, with its buttons; the most pressing first. */
	function notices() {
		const line = (text, { bad = false, small, buttons = [] } = {}) => h('div', { class: `notice${bad ? ' bad' : ''}` }, h('p', {}, text, ...(small ? [h('small', {}, small)] : [])), ...buttons)
		const now = situation(linked, state, workspaces)
		const list = now ? [line(t(now), { bad: now === 'connecting' || now === 'offline' })] : []
		if (now === 'connecting' || now?.startsWith('plugin')) return list
		if (state.program.relay === 'on') list.push(line(t('pluginLinked')))
		if (state.program.dock.state === 'port-busy') list.push(line(t('dockBusy'), { buttons: [button(t('settings'), settingsDialog)] }))
		const { running, block, closedAt, error } = state.app
		if (editing) list.push(line(t('editNote'), { small: running ? t('editApp') : undefined }))
		if (state.namesFailed) list.push(line(t('namesFailed'), { bad: true }))
		const small = t('appUnsaved')
		if (error) list.push(line(t(`app-${error}`), { bad: true }))
		if (block === 'off' && running) list.push(line(t('appRunning'), { small, buttons: [button(t('appClose'), () => app('close'))] }))
		if (block === 'ask') list.push(line(t('appAsk'), { small, buttons: [button(t('appClose'), () => app('close')), button(t('appLeave'), () => app('allow'))] }))
		if (block === 'allowed') list.push(line(t('appAllowed'), { small: running ? small : undefined, buttons: [button(t('appResume'), () => app('resume'))] }))
		const ago = Date.now() - closedAt
		if (block === 'blocking' && closedAt && ago < 30_000) {
			list.push(line(t('appClosed'), { buttons: [button(t('appAllow'), () => app('allow'))] }))
			setTimeout(paint, 30_000 - ago + 50)
		}
		return list
	}

	function cell(add, mix, channel) {
		const at = { kind: 'mix', mix, channel }
		const name = () => `${nameOf(`mix.${mix}`)} ${nameOf(`sound.${channel}`)}`
		const read = () => state.mixes[mix][channel]
		const muted = () => read().mute.some(Boolean)
		const el = h('div', { class: `cell k${mix}`, 'data-mix': mix },
			...volume(add, `vol ${mix} ${channel}`, name, { read: () => top(read().vol), body: (db) => ({ op: 'vol', ...at, db }), details: () => stripDetails(mix, channel) }),
			toggle(add, 'M', () => `${name()} ${t('mute')}`, muted, { op: 'mute', ...at }, 'm'))
		add(() => {
			const solo = read().solo.some(Boolean)
			const others = Object.values(state.mixes[mix]).some((c) => c.solo.some(Boolean))
			el.classList.toggle('solo', solo)
			el.classList.toggle('off', muted() || (others && !solo)) // a solo silences the rest of its Mix
		})
		return hides(add, el, `mix.${mix}`, `sound.${channel}`)
	}

	function inputRow(add, input) {
		const name = () => nameOf(`input.${input}`)
		const set = (option, text) => toggle(add, text, () => `${name()} ${text}`, () => state.inputs[input][option], { op: 'input', input, option }, option === 'mute' ? 'm' : '')
		const el = h('div', { class: 'row in' }, nameBox(add, `input.${input}`),
			...volume(add, `gain ${input}`, name, { gain: true, read: () => state.inputs[input].gain, body: (db) => ({ op: 'gain', input, db }), details: () => gainDetails(input) }),
			h('div', { class: 'btns' }, set('mute', t('mute')), set('phase', t('phase')), ...(input === 'mobile' ? [] : [set('inst', 'INST'), set('mon', t('monitor')), phantom(add, input)])))
		add(() => el.classList.toggle('off', state.inputs[input].mute))
		return hides(add, el, `input.${input}`)
	}

	function routeRow(add, id, index) {
		const at = { kind: isOutput(id) ? 'output' : 'loopback', channel: id }
		const read = () => state.routes[id]
		const muted = () => read().mute.some(Boolean)
		const name = () => nameOf(`route.${id}`)
		const select = h('select', { title: t('sourceNote') }, ...Object.entries(SOURCES).map(([value, text]) => h('option', { value }, text)))
		add(() => {
			select.setAttribute('aria-label', `${name()} ${t('source')}`)
			for (const o of select.options) {
				o.textContent = (original ? undefined : state.sources.names[o.value]) ?? SOURCES[o.value]
				// the one in use stays, or the list would show nothing
				o.hidden = o.disabled = state.sources.hidden.includes(o.value) && o.value !== read().source
			}
		})
		select.addEventListener('change', () => act({ op: 'source', target: id, source: select.value }).then((ok) => ok || paint()))
		const [el, out] = volume(add, `vol ${id}`, name, { read: () => top(read().vol), body: (db) => ({ op: 'vol', ...at, db }), details: () => routeDetails(id) })
		const row = h('div', { class: 'row out' }, nameBox(add, `route.${id}`), select, h('div', { class: 'vol' }, meter(6 + index), el), out, toggle(add, 'M', () => `${name()} ${t('mute')}`, muted, { op: 'mute', ...at }, 'm'))
		if (id === 'out12') {
			const room = (key, text) => toggle(add, text, text, () => state.room[key], { op: 'room', button: key })
			const gain = toggle(add, '', t('hpGain'), () => state.room.gain, { op: 'room', button: 'gain' })
			add(() => (gain.textContent = `${t('hpGain')} ${state.room.gain ? 'HIGH' : 'LOW'}`))
			row.append(h('div', { class: 'btns' }, gain, room('hp', 'HP'), room('trs', 'TRS'), room('aux', 'AUX')))
		}
		add(() => {
			select.value = read().source ?? ''
			const mix = ['mixA', 'mixB', 'mixC', 'mixD'].indexOf(read().source)
			select.className = mix < 0 ? '' : `k${mix}`
			row.classList.toggle('off', muted())
		})
		return hides(add, row, `route.${id}`)
	}

	const noticeBox = h('div', { role: 'status' })
	let noticed
	let main
	let picker
	let heard
	let heardTimer
	/** Says on the edit button that something hidden makes sound; the note stays 2 s after the last sound. */
	function listenHidden() {
		if (!state || !hiddenHeard(state, levels)) return
		heard.hidden = false
		clearTimeout(heardTimer)
		heardTimer = setTimeout(() => (heard.hidden = true), 2000)
	}

	function build() {
		const settings = dialog && 'settings' in dialog.dataset // a new language: the dialog comes back in it
		dialog?.close()
		paints = []
		meters = []
		noticed = undefined
		const add = (f) => paints.push(f)
		document.documentElement.lang = language
		document.title = t('title')

		picker = h('select', { class: 'plain', 'aria-label': t('workspace') })
		const blockButton = button(t('block'), () => state && blockDialog())
		add(() => (blockButton.textContent = `${t('block')}: ${state.app.block === 'off' ? t('blockOff') : t('blockOn')}`))
		const editText = h('span')
		heard = h('span', { class: 'heard', hidden: true }, t('hiddenHeard'))
		const edit = h('button', { type: 'button', class: 'plain', on: { click: () => ((editing = !editing), paint()) } }, editText, heard)
		keep(add, () => {
			const count = state?.hidden.length ?? 0
			editText.textContent = editing ? t('editDone') : `${t('edit')}${count ? ` (${t('hiddenCount')} ${count})` : ''}`
			edit.classList.toggle('strong', editing)
			if (!count) heard.hidden = true
		})
		const which = button('', () => ((original = !original), paint()))
		keep(add, () => {
			which.textContent = `${t('name')}: ${original ? t('namesOriginal') : t('namesOwn')}`
			which.hidden = editing || !Object.keys(state?.names ?? {}).length // nothing to switch
		})
		const header = h('header', { class: 'top' }, h('h1', {}, t('title')), picker,
			button(t('load'), () => picker.value && act({ op: 'workspace', action: 'load', name: picker.value })), button(t('save'), () => saveDialog(picker.value)), which, edit, blockButton, button(t('settings'), settingsDialog))
		// while the plugin runs and is not followed, only the settings work
		const loadSave = [...header.querySelectorAll('button')].slice(0, 2)
		add(() => [picker, ...loadSave, edit, blockButton].forEach((el) => (el.disabled = held(state))))

		const heads = MIXES.map((m, i) => {
			const outputs = h('span', { class: 'to' })
			add(() => (outputs.textContent = Object.keys(ROUTES).filter((id) => state.routes[id].source === `mix${m}`).map((id) => nameOf(`route.${id}`)).join(', ') || t('noOutput')))
			return hides(add, h('div', { class: `head k${i}`, 'data-mix': i }, nameBox(add, `mix.${i}`, 'b'), outputs), `mix.${i}`)
		})
		const table = h('section', { class: 'mix', 'aria-label': t('mixTable') }, h('div', { class: 'head none' }, t('sound')), ...heads,
			...Object.keys(SOUNDS).flatMap((id, row) => [hides(add, h('div', { class: 'name' }, nameBox(add, `sound.${id}`), meter(row)), `sound.${id}`), ...MIXES.map((_, i) => cell(add, i, id))]))
		const tabs = h('div', { class: 'tabs', role: 'group', 'aria-label': 'Mix' }, ...MIXES.map((_, i) => hides(add, h('button', { type: 'button', class: `k${i}`, on: { click: () => ((mixTab = i), paint()) } }), `mix.${i}`)))
		add(() => {
			// the Mix that Out 1/2 plays, until the user picks another
			const shown = MIXES.map((_, i) => i).filter((i) => editing || !isHidden(`mix.${i}`))
			const wanted = mixTab ?? ['mixA', 'mixB', 'mixC', 'mixD'].indexOf(state.routes.out12.source)
			const now = shown.includes(wanted) ? wanted : shown[0]
			table.style.setProperty('--mixes', Math.max(1, shown.length))
			;[...tabs.children].forEach((b, i) => {
				b.setAttribute('aria-pressed', i === now)
				b.textContent = b.title = nameOf(`mix.${i}`)
			})
			for (const el of table.querySelectorAll('[data-mix]')) el.classList.toggle('now', Number(el.dataset.mix) === now)
		})
		const ins = h('section', { 'aria-label': t('inputs') }, h('h2', {}, t('inputs')), ...Object.keys(INPUTS).map((id) => inputRow(add, id)))
		const outs = h('section', { 'aria-label': t('outputs') }, h('h2', {}, t('outputs'), h('small', {}, t('sourceNote'))), ...Object.keys(ROUTES).map((id, i) => routeRow(add, id, i)))
		const under = h('div', { class: 'under' }, ins, outs)
		add(() => {
			const none = (group, names) => !editing && Object.keys(names).every((id) => isHidden(`${group}.${id}`))
			ins.hidden = none('input', INPUTS)
			outs.hidden = none('route', ROUTES)
			table.hidden = tabs.hidden = none('sound', SOUNDS) || none('mix', MIXES)
			under.classList.toggle('one', ins.hidden || outs.hidden)
			main.classList.toggle('editing', editing)
		})
		main = h('main', {}, tabs, table, under)
		document.body.replaceChildren(header, noticeBox, main, toastBox)
		toastBox.hidden = true
		listWorkspaces()
		paint()
		meters.forEach((f) => f())
		if (settings) {
			settingsDialog()
			dialog.querySelector('select').focus()
		}
	}

	function listWorkspaces() {
		if (!workspaces) return
		const chosen = chooseWorkspace(workspaces, [savedName, picker.value, state?.workspace])
		if (chosen && chosen.toLowerCase() === savedName?.toLowerCase()) savedName = undefined
		picker.replaceChildren(h('option', { value: '', disabled: true, hidden: true }, t('pick')), ...workspaces.map((n) => h('option', { value: n }, n)))
		picker.value = chosen
	}

	function paint() {
		if (state && held(state)) editing = false
		const usable = linked && !!state?.online && state.loaded
		main.inert = !usable
		if (!usable && dialog?.className) dialog.close() // the ones that change mixer values (they carry a class)
		const key = JSON.stringify([situation(linked, state, workspaces), state?.program.relay, state?.program.dock.state, editing, state?.namesFailed, state?.app, Date.now() - state?.app.closedAt < 30_000])
		if (key !== noticed) {
			noticed = key
			noticeBox.replaceChildren(...notices())
		}
		if (!state) return
		paints.forEach((f) => f())
		dialogPaint?.()
		listenHidden()
	}

	function listen() {
		const source = new EventSource('/events')
		source.addEventListener('state', (e) => {
			const loaded = state?.workspace
			state = JSON.parse(e.data)
			linked = true
			if (state.language !== language) {
				language = state.language
				return build()
			}
			if (state.workspace !== loaded) picker.value = chooseWorkspace(workspaces ?? [], [state.workspace, picker.value])
			paint()
		})
		source.addEventListener('meters', (e) => {
			levels = JSON.parse(e.data)
			meters.forEach((f) => f())
			listenHidden()
		})
		source.addEventListener('workspaces', (e) => {
			workspaces = JSON.parse(e.data)
			listWorkspaces()
			paint()
		})
		source.addEventListener('error', () => {
			linked = false
			levels = []
			meters.forEach((f) => f())
			paint()
			if (source.readyState === EventSource.CLOSED) setTimeout(listen, 3000)
		})
	}

	build()
	listen()
}

if (typeof document !== 'undefined') start()
