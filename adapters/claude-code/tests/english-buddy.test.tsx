// Mod tests under `claude plugin test`: the core binary and the model are
// stubbed beneath the plugin, so these check routing and fail-open
// behaviour, not language quality (that is the core's tests).

import type { On } from 'claude-code'
import { expect, test } from 'claude-code/testing'
import type { EngineCall } from 'claude-code/testing'
import { bandText, DIFF_HEADING, diffSegments, maskBuddyCommandRow, outputBlocks } from '../hooks/format'

type Call = { method: string; params: Record<string, unknown> }

// What the engine stamps on a typed command and a typed prompt.
const TYPED = { origin: { kind: 'composer' }, presentation: { isFullscreen: false, columns: 100 } } as const
const buddy = (args: string) => ({ command: 'buddy', args, ...TYPED })

// The project root every test session reports (`$.session.root()`).
const ROOT = '/work/api'

function stubCore(on: On, answer: (c: Call) => unknown, calls: Call[] = []) {
  on('session.root', () => ({ value: ROOT }))
  on('process.run', (_, e) => {
    const req = JSON.parse(e.init?.stdin ?? '{}')
    const call = { method: req.method, params: req.params ?? {} }
    calls.push(call)
    const result = answer(call)
    const body = result instanceof Error ? { v: 1, error: { code: 'internal', message: result.message } } : { v: 1, result }
    return { value: { exitCode: 0, stdout: JSON.stringify(body), stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }
  })
  return calls
}

test('/buddy status prints the core text and is not sent to the model', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ text: 'Mode: auto' }))
  const root = ROOT
  // w h e n
  const out = await $.command.run(buddy('status'))
  // t h e n
  expect(out.text).toBe('Mode: auto')
  expect(out.isTextDisplayOnly).toBe(true)
  expect(calls[calls.length - 1]).toEqual({ method: 'status', params: { layers: { project: root }, format: 'text' } })
})

test('/buddy mode validates its argument before calling the core', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ text: 'ok' }))
  const before = calls.length
  // w h e n
  const out = await $.command.run(buddy('mode sometimes'))
  // t h e n
  expect(out.text).toContain('Usage')
  expect(calls.length).toBe(before)
})

// The prompt a test submits, and the `transform.prepare` call it led to.
const typed = (text: string) => ({ text, wait: false, origin: { kind: 'composer' } }) as never
const prepared = (calls: Call[]) => calls.filter(c => c.method === 'transform.prepare').map(c => c.params)
const skip = { action: 'skip', outcome: { decision: { kind: 'skipped', reason: 'off' }, original: 'x', submit: 'x', detection: { language: null, confidence: 0, uncertain: true, mixed: false }, target: 'en-GB', findings: [], diff: [] } }

test('/buddy mode sets this session only and travels as its level (AT-051)', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, c => (c.method === 'transform.prepare' ? skip : { text: 'ok' }))
  on('prompt.submit', (_, e) => ({ text: e.text }))
  const root = ROOT
  // w h e n
  await $.command.run(buddy('mode off'))
  await $.prompt.submit(typed('hola, revisa esto'))
  await $.command.run(buddy('mode default'))
  await $.prompt.submit(typed('y esto también'))
  // t h e n
  expect(prepared(calls).map(p => p.layers)).toEqual([
    { session: 'off', project: root },
    { project: root },
  ])
  expect(calls.some(c => c.method === 'mode.set')).toBe(false)
})

test('/buddy mode --project stores the mode for the session project root (AT-051)', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ text: 'Mode for this project: off.' }))
  const root = ROOT
  // w h e n
  await $.command.run(buddy('mode off --project'))
  await $.command.run(buddy('mode default --project'))
  // t h e n
  expect(calls.filter(c => c.method === 'mode.set').map(c => c.params)).toEqual([
    { mode: 'off', scope: 'project', project: root, format: 'text' },
    { mode: 'default', scope: 'project', project: root, format: 'text' },
  ])
})

test('/buddy mode with no value shows every level', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ text: 'Mode in force:  auto · English Buddy’s setting' }))
  const root = ROOT
  // w h e n
  const out = await $.command.run(buddy('mode'))
  // t h e n
  expect(out.text).toContain('Mode in force')
  expect(calls[calls.length - 1]).toEqual({ method: 'mode.get', params: { layers: { project: root }, format: 'text' } })
})

test('the user level comes from /config (pluginConfigs) (AT-051)', { options: { mode: 'review' } }, async ($, on) => {
  // g i v e n
  const calls = stubCore(on, c => (c.method === 'transform.prepare' ? skip : { text: 'ok' }))
  on('prompt.submit', (_, e) => ({ text: e.text }))
  // w h e n
  await $.prompt.submit(typed('hola, revisa esto'))
  await $.command.run(buddy('status'))
  // t h e n
  expect(prepared(calls)[0]?.layers).toMatchObject({ user: 'review' })
  expect(calls[calls.length - 1]?.params).toMatchObject({ layers: { user: 'review' } })
})

test('with the mode off English Buddy stays silent: no band, no typeahead (FR-011, UX-13)', async ($, on) => {
  // g i v e n
  let mode = 'auto'
  stubCore(on, c => {
    if (c.method === 'transform.prepare') return { ...skip, mode }
    if (c.method === 'suggest.dictionary') return { entries: [{ from: 'teh', to: 'the', note: 'typo' }] }
    return { mode, text: 'ok' }
  })
  on('prompt.submit', (_, e) => ({ text: e.text }))
  on('prompt.autocomplete', () => ({ suggestions: [] }))
  const band = async () => {
    const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'AbovePrompt', props: { hasSurvey: false, isCollapsed: false, isWorking: false } as never })
    return ui.findAll({ type: 'Text', text: /Buddy/ })
  }
  // The engine raises prompt.autocomplete itself; the kit runs it but does not type it on a test's $.
  const prompt = $.prompt as unknown as { autocomplete: EngineCall<'prompt.autocomplete'> }
  const typeahead = () => prompt.autocomplete({ text: 'teh', cursor: 3, token: 'teh', start: 0 } as never)
  // w h e n
  await $.command.run(buddy('set target en-GB'))
  await $.prompt.submit(typed('hola'))
  const bandOn = await band()
  const typeaheadOn = await typeahead()
  mode = 'off'
  await $.prompt.submit(typed('hola otra vez'))
  const bandOff = await band()
  const typeaheadOff = await typeahead()
  // t h e n
  expect(bandOn.length).toBeGreaterThan(0)
  expect(typeaheadOn.suggestions.map(s => s.text)).toEqual(['the'])
  expect(bandOff).toEqual([])
  expect(typeaheadOff.suggestions).toEqual([])
})

for (const surface of ['terminal', 'desktop'] as const) {
  test(`the band's diff button shows the last diff under the line and closes it again (${surface})`, async ($, on) => {
    // g i v e n
    const calls = stubCore(on, c => {
      if (c.method === 'transform.prepare') return { ...skip, mode: 'auto' }
      if (c.method === 'suggest.dictionary') return { entries: [] }
      if (c.method === 'last') return { text: 'Rewritten (es → en-GB)\n- hola\n+ hello' }
      return { mode: 'auto', text: 'ok' }
    })
    on('prompt.submit', (_, e) => ({ text: e.text }))
    await $.command.run(buddy('set target en-GB'))
    await $.prompt.submit(typed('hola'))
    const ui = await $.ui.mount({ plugin: 'english-buddy', surface, component: 'AbovePrompt', props: { hasSurvey: false, isCollapsed: false, isWorking: false } as never })
    const buttons = await ui.findAll({ type: 'Button' })
    // w h e n
    await ui.press({ key: 'diff' })
    const opened = await ui.drawn().then(JSON.stringify)
    await ui.press({ key: 'diff' })
    const closed = await ui.drawn().then(JSON.stringify)
    // t h e n
    expect(buttons.map(b => [b.key, b.props.hotkey])).toEqual([['diff', 'd'], ['hide', 'h']])
    expect(calls.filter(c => c.method === 'last')).toHaveLength(1)
    expect(opened).toContain('hello')
    expect(closed).not.toContain('hello')
  })

  test(`Hide hides the band and a new prompt brings it back with the diff closed (${surface})`, async ($, on) => {
    // g i v e n
    stubCore(on, c => {
      if (c.method === 'transform.prepare') return { ...skip, mode: 'auto' }
      if (c.method === 'suggest.dictionary') return { entries: [] }
      if (c.method === 'last') return { text: '- hola\n+ hello' }
      return { mode: 'auto', text: 'ok' }
    })
    on('prompt.submit', (_, e) => ({ text: e.text }))
    await $.command.run(buddy('set target en-GB'))
    await $.prompt.submit(typed('hola'))
    const ui = await $.ui.mount({ plugin: 'english-buddy', surface, component: 'AbovePrompt', props: { hasSurvey: false, isCollapsed: false, isWorking: false } as never })
    await ui.press({ key: 'diff' })
    // w h e n
    await ui.press({ key: 'hide' })
    const hidden = await ui.findAll({ type: 'Text', text: /Buddy/ })
    await $.prompt.submit(typed('adiós'))
    await ui.redraw()
    const back = await ui.drawn().then(JSON.stringify)
    // t h e n
    expect(hidden).toEqual([])
    expect(back).toContain('Buddy')
    expect(back).not.toContain('hello')
  })
}

test('/buddy delete needs --confirm (AT-032)', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ deleted: true, text: 'Deleted' }))
  // w h e n
  const refused = await $.command.run(buddy('delete'))
  const done = await $.command.run(buddy('delete --confirm'))
  // t h e n
  expect(refused.text).toContain('--confirm')
  expect(done.text).toBe('Deleted')
  expect(calls.filter(c => c.method === 'data.delete').length).toBe(1)
})

test('a core error is reported, not thrown', async ($, on) => {
  // g i v e n
  stubCore(on, () => new Error('storage: disk full'))
  // w h e n
  const out = await $.command.run(buddy('progress'))
  // t h e n
  expect(out.text).toContain('storage: disk full')
})

test('a prompt from another plugin is never rewritten (AT-023)', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, () => ({ action: 'complete' }))
  const reached: string[] = []
  on('prompt.submit', (_, e) => {
    reached.push(e.text)
    return { text: e.text }
  })
  // w h e n
  await $.prompt.submit({ text: 'quiero que revises esto', wait: false, origin: { kind: 'plugin', name: 'other' } } as never)
  // t h e n
  expect(reached).toEqual(['quiero que revises esto'])
  expect(calls.some(c => c.method === 'transform.prepare')).toBe(false)
})

test('/buddy challenge runs the model through the session and remembers the exercise (AT-011)', async ($, on) => {
  // g i v e n
  const calls = stubCore(on, c => {
    if (c.method === 'challenge.prepare') {
      return { action: 'complete', request: { system: 's', prompt: 'p', max_tokens: 100, model: 'haiku', timeout_ms: 1000 }, pending: { k: 1 } }
    }
    if (c.method === 'challenge.finish') return { exercise: { id: 42 }, text: 'Exercise #42' }
    if (c.method === 'challenge.assess.prepare') {
      return { action: 'complete', request: { system: 's', prompt: 'p', max_tokens: 100, model: 'haiku', timeout_ms: 1000 }, pending: { a: 1 } }
    }
    return { text: 'Score: 90/100' }
  })
  on('model.complete', () => ({ value: { isAnswered: true, text: '{}', usage: { inputTokens: 1, outputTokens: 1 } } }) as never)
  // w h e n
  const ex = await $.command.run(buddy('challenge rewriting'))
  const ans = await $.command.run(buddy('answer I want you to check it'))
  // t h e n
  expect(ex.text).toContain('Exercise #42')
  expect(ans.text).toBe('Your answer: I want you to check it\n\nScore: 90/100')
  expect(ans.isTextDisplayOnly).toBe(true)
  const assess = calls.find(c => c.method === 'challenge.assess.prepare')
  expect(assess?.params.exercise_id).toBe(42)
  expect(calls.find(c => c.method === 'challenge.finish')?.params.completion).toEqual({ ok: true, text: '{}' })
})

test('a due review is offered once as ghost text after an answered turn (FR-022)', async ($, on) => {
  // g i v e n
  stubCore(on, () => ({ mode: 'auto', languages: [{ due_reviews: 2 }] }))
  const offered: string[] = []
  on('prompt.suggest', (_, e) => {
    offered.push(e.text)
    return { isShown: true }
  })
  on('turn.complete', (_, e) => ({ text: e.answer }))
  const turn = { answer: 'ok', durationMs: 10, isAborted: false, turnId: 't1', reason: 'answer' } as const
  // w h e n
  await $.turn.complete(turn)
  await $.turn.complete({ ...turn, turnId: 't2' })
  // t h e n
  expect(offered).toEqual(['/buddy challenge'])
})

test('no ghost text while English Buddy is off', async ($, on) => {
  // g i v e n
  stubCore(on, () => ({ mode: 'off', languages: [{ due_reviews: 5 }] }))
  const offered: string[] = []
  on('prompt.suggest', (_, e) => {
    offered.push(e.text)
    return { isShown: true }
  })
  on('turn.complete', (_, e) => ({ text: e.answer }))
  // w h e n
  await $.turn.complete({ answer: 'ok', durationMs: 10, isAborted: false, turnId: 't1', reason: 'answer' })
  // t h e n
  expect(offered).toEqual([])
})

test('the band names the destination briefly so it fits on one line', async () => {
  // g i v e n
  const base = { decision: 'rewritten', reason: null, from: 'es', target: 'en-GB', changes: 3, findings: 0 } as const
  // w h e n
  const host = bandText({ ...base, remote: true, provider: 'host', destination: 'the model endpoint of your Claude Code session (Anthropic API, or Bedrock, Vertex or a gateway if Claude Code is configured for one)' })
  const api = bandText({ ...base, remote: true, provider: 'anthropic', destination: 'api.anthropic.com' })
  const local = bandText({ ...base, remote: false, provider: 'openai_compatible', destination: '127.0.0.1:11434' })
  // t h e n
  expect(host).toBe('Buddy: es → en-GB, 3 changes · via Claude Code')
  // Room for ` [ diff ] [ Hide ]` and the engine's ` [-]` on an 80-column
  // terminal.
  expect(host.length).toBeLessThanOrEqual(58)
  expect(api).toContain('sent to api.anthropic.com')
  expect(local).toContain('127.0.0.1:11434, nothing left this device')
})

test('the model reads only the /buddy subcommand, never the text after it', async () => {
  // g i v e n
  const head = '<command-name>/buddy</command-name>\n<command-message>buddy</command-message>\n'
  const answer = [{ type: 'text', text: `${head}<command-args>answer my secret words</command-args>` }]
  const bare = [{ type: 'text', text: `${head}<command-args>diff</command-args>` }]
  const output = [{ type: 'text', text: '<command-name>/buddy</command-name><local-command-stdout>Score 80</local-command-stdout>' }]
  const other = [{ type: 'text', text: '<command-name>/cost</command-name>\n<command-args>a b</command-args>' }]
  // w h e n
  const masked = maskBuddyCommandRow(answer)
  // t h e n
  expect(masked).toEqual([{ type: 'text', text: `${head}<command-args>answer</command-args>` }])
  expect(maskBuddyCommandRow(bare)).toBe(null)
  expect(maskBuddyCommandRow(output)).toBe(null)
  expect(maskBuddyCommandRow(other)).toBe(null)
})

test('an unreachable core sends the prompt unchanged and says so once (AT-033)', async ($, on) => {
  // g i v e n
  on('session.root', () => ({ value: ROOT }))
  on('process.run', () => ({ value: { exitCode: 0, stdout: 'this is not json', stderr: '', isStdoutTruncated: false, isStderrTruncated: false } }))
  const toasts: string[] = []
  on('ui.toast', (_, e) => {
    toasts.push(e.text)
    return { value: undefined } as never
  })
  const reached: string[] = []
  on('prompt.submit', (_, e) => {
    reached.push(e.text)
    return { text: e.text }
  })
  // w h e n
  await $.prompt.submit({ text: 'hola, revisa esto', wait: false, origin: { kind: 'composer' } } as never)
  await $.prompt.submit({ text: 'y esto también', wait: false, origin: { kind: 'composer' } } as never)
  // t h e n
  expect(reached).toEqual(['hola, revisa esto', 'y esto también'])
  expect(toasts.length).toBe(1)
  expect(toasts[0]).toContain('English Buddy is not working')
  expect(toasts[0]).toContain('(ebuddy gave an unreadable reply)')
  expect(toasts[0]).toContain('prompts are sent unchanged')
})

// The innermost Text with a style whose text matches: a line's outer Text
// shows the same words when it holds a single span.
type Mounted = { findAll: (q: { type: string; text: RegExp }) => Promise<{ props: Record<string, unknown> }[]> }
const styled = async (ui: Mounted, text: RegExp) =>
  (await ui.findAll({ type: 'Text', text })).find(t => ['bold', 'italic', 'dimColor', 'color'].some(k => k in t.props))

const DIFF_OUTPUT = [
  'english-buddy: Rewritten (en → en-GB)',
  '',
  'Original:',
  '    can you explain me how works the git rebase?',
  '',
  DIFF_HEADING,
  '    [-can-]{+Can+} you explain {+to +}me how[- works-] the git rebase{+ works+}?',
  '',
  'Corrections:',
  '1. [grammar, error] "explain me" → "explain to me"',
  '   «Explain» necesita «to» antes del destinatario.',
  '   e.g. Can you explain to me how this works?',
  '',
  'Processed by host (haiku) at the model endpoint — the text left this device.',
].join('\n')

test('the word diff marks become removed and added segments', () => {
  // g i v e n
  const line = '[-can-]{+Can+} you {+to +}me'
  // w h e n
  const segments = diffSegments(line)
  // t h e n
  expect(segments).toEqual([
    { kind: 'removed', text: 'can' },
    { kind: 'added', text: 'Can' },
    { kind: 'same', text: ' you ' },
    { kind: 'added', text: 'to ' },
    { kind: 'same', text: 'me' },
  ])
})

for (const surface of ['terminal', 'desktop'] as const) {
  test(`/buddy diff draws removed words red and added words green (${surface})`, async $ => {
    // g i v e n
    const props = { command: 'buddy', args: 'diff', text: DIFF_OUTPUT, isErrored: false }
    // w h e n
    const ui = await $.ui.mount({ plugin: 'english-buddy', surface, component: 'CommandOutput', props })
    // t h e n
    const removed = await ui.findAll({ type: 'Text', text: /^ works$/ })
    const added = await ui.find({ type: 'Text', text: /^to $/ })
    expect(removed[0]?.props.color).toBe('error')
    expect(removed[0]?.props.strikethrough).toBe(true)
    expect(added?.props.color).toBe('success')
    expect(await ui.find({ type: 'Text', text: /\[-|\{\+/ })).toBeUndefined()
    expect(await ui.find({ type: 'Text', text: /explain to me/ })).toBeDefined()
    await ui.unmount()
  })
}

test('a /buddy output with nothing to style is left to the engine', async $ => {
  // g i v e n
  const props = { command: 'buddy', args: 'explain', text: 'No recurring mistakes recorded yet.', isErrored: false }
  // w h e n
  const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'CommandOutput', props })
  // t h e n
  expect(await ui.find({ type: 'Box' })).toBeUndefined()
  await ui.unmount()
})

test('a correction is read back as a dictionary entry', () => {
  // g i v e n
  const text = DIFF_OUTPUT
  // w h e n
  const blocks = outputBlocks(text)
  const entry = blocks.find(b => b.kind === 'entry')
  // t h e n
  expect(blocks[0]).toEqual({
    kind: 'line',
    indent: 0,
    spans: [
      { text: 'Rewritten', style: 'title-ok' },
      { text: '  en → en-GB', style: 'dim' },
    ],
  })
  expect(entry).toEqual({
    kind: 'entry',
    n: '1',
    lines: [
      [
        { text: 'explain me', style: 'from' },
        { text: ' → ', style: 'dim' },
        { text: 'explain to me', style: 'to' },
      ],
      [{ text: 'grammar · error', style: 'tag' }],
      [{ text: '«Explain» necesita «to» antes del destinatario.' }],
      [
        { text: 'e.g. ', style: 'dim' },
        { text: 'Can you explain to me how this works?', style: 'example' },
      ],
    ],
  })
})

for (const surface of ['terminal', 'desktop'] as const) {
  test(`corrections read like a dictionary: fix in bold, kind and example in italics (${surface})`, async $ => {
    // g i v e n
    const props = { command: 'buddy', args: 'diff', text: DIFF_OUTPUT, isErrored: false }
    // w h e n
    const ui = await $.ui.mount({ plugin: 'english-buddy', surface, component: 'CommandOutput', props })
    // t h e n
    const from = await styled(ui, /^explain me$/)
    const to = await styled(ui, /^explain to me$/)
    const kind = await styled(ui, /^grammar · error$/)
    const example = await styled(ui, /^Can you explain to me how this works\?$/)
    const title = await styled(ui, /^Corrections$/)
    const note = await styled(ui, /^Processed by/)
    expect(from?.props.color).toBe('error')
    expect(to?.props).toMatchObject({ bold: true, color: 'success' })
    expect(kind?.props).toMatchObject({ italic: true, dimColor: true })
    expect(example?.props.italic).toBe(true)
    expect(title?.props.bold).toBe(true)
    expect(note?.props.dimColor).toBe(true)
    await ui.unmount()
  })
}

const style = (text: string, wanted: RegExp) =>
  outputBlocks(text)
    .flatMap(b =>
      b.kind === 'line' ? b.spans : b.kind === 'entry' ? b.lines.flat() : b.kind === 'field' ? [...b.label, ...b.value] : [],
    )
    .find(sp => wanted.test(sp.text))?.style

test('status: labels dim, asides dim, a warning when text leaves the device', () => {
  // g i v e n
  const text = [
    'English Buddy 0.1.2',
    'Mode:            auto (rewrite and send)',
    'Data leaves this device: yes — prompt text is sent to the provider above when transforming',
  ].join('\n')
  // w h e n / t h e n
  expect(style(text, /^English Buddy 0\.1\.2$/)).toBe('title')
  expect(style(text, /^Mode: +$/)).toBe('label')
  expect(style(text, /^auto$/)).toBeUndefined()
  expect(style(text, /^ \(rewrite and send\)$/)).toBe('dim')
  expect(style(text, /^yes$/)).toBe('warn')
})

test('progress: skills as kinds, recurring mistakes as corrections', () => {
  // g i v e n
  const text = [
    'British English (en-GB)',
    '  Writing observed: 26 words in 4 prompts',
    '  grammar      —                      confidence insufficient',
    '  Recurring:',
    '    sentence-initial-capital ×2 — e.g. "hey" → "Hey"',
    '  Reviews due: 0',
  ].join('\n')
  // w h e n / t h e n
  expect(style(text, /^British English/)).toBe('title')
  expect(style(text, /^grammar +$/)).toBe('tag')
  expect(style(text, /^ +confidence insufficient$/)).toBe('dim')
  expect(style(text, /^Recurring$/)).toBe('title')
  expect(style(text, /^hey$/)).toBe('from')
  expect(style(text, /^Hey$/)).toBe('to')
  expect(style(text, /^Reviews due: $/)).toBe('label')
})

test('capabilities: levels green, amber or red; notes dim', () => {
  // g i v e n
  const text = [
    'Provider: local mock',
    '',
    'language  translation   correction    explanation   local rules  offline',
    'en        high          medium        low           yes          no',
    '          not benchmarked by English Buddy',
  ].join('\n')
  // w h e n / t h e n
  expect(style(text, /^high$/)).toBe('good')
  expect(style(text, /^medium$/)).toBe('warn')
  expect(style(text, /^low$/)).toBe('bad')
  expect(style(text, /^no$/)).toBe('dim')
  expect(style(text, /^not benchmarked/)).toBe('dim')
})

test('help: commands bold, descriptions dim; an assessment score is coloured', () => {
  // g i v e n
  const help = ['Usage: /buddy <command>', '  status                 languages, mode, provider'].join('\n')
  const assessment = ['Your answer: I went home.', '', 'Score: 95/100', 'Correct.'].join('\n')
  const weak = ['Score: 40/100', 'Not quite.'].join('\n')
  // w h e n / t h e n
  expect(style(help, /^status$/)).toBe('command')
  expect(style(help, /^languages, mode, provider$/)).toBe('dim')
  expect(style(assessment, /^95\/100$/)).toBe('good')
  expect(style(weak, /^40\/100$/)).toBe('bad')
})

test('a field keeps its label in a column; help is styled after an error line too', () => {
  // g i v e n
  const status = 'English Buddy 0.1.2\nProvider:        host · haiku · the model endpoint (a long aside)'
  const unknown = 'Unknown command "nope".\n\nUsage: /buddy <command>\n  status                 languages, mode'
  // w h e n
  const field = outputBlocks(status)[1]
  // t h e n
  expect(field).toEqual({
    kind: 'field',
    indent: 0,
    label: [{ text: 'Provider:        ', style: 'label' }],
    value: [{ text: 'host · haiku · the model endpoint' }, { text: ' (a long aside)', style: 'dim' }],
  })
  expect(style(unknown, /^Unknown command/)).toBe('bad')
  expect(style(unknown, /^status$/)).toBe('command')
})

const SECTION_ONLY = { command: 'buddy', args: 'diff', text: DIFF_OUTPUT, isErrored: false }

test('the default palette follows the Claude Code theme, with an accent on titles', async $ => {
  // g i v e n
  const props = SECTION_ONLY
  // w h e n
  const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'CommandOutput', props })
  // t h e n
  expect((await styled(ui, /^Corrections$/))?.props).toMatchObject({ bold: true, color: 'suggestion' })
  expect((await styled(ui, /^explain to me$/))?.props).toMatchObject({ bold: true, color: 'success' })
  await ui.unmount()
})

test('palette catppuccin-mocha draws with the Mocha colours', { options: { palette: 'catppuccin-mocha' } }, async $ => {
  // g i v e n
  const props = SECTION_ONLY
  // w h e n
  const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'CommandOutput', props })
  // t h e n
  expect((await styled(ui, /^Corrections$/))?.props).toMatchObject({ bold: true, color: '#bac2de' })
  expect((await styled(ui, /^explain me$/))?.props.color).toBe('#f38ba8')
  expect((await styled(ui, /^explain to me$/))?.props).toMatchObject({ bold: true, color: '#a6e3a1' })
  expect((await styled(ui, /^grammar · error$/))?.props).toMatchObject({ italic: true, color: '#b4befe' })
  await ui.unmount()
})

test('palette catppuccin-latte uses the light flavour', { options: { palette: 'catppuccin-latte' } }, async $ => {
  // g i v e n
  const props = SECTION_ONLY
  // w h e n
  const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'CommandOutput', props })
  // t h e n
  expect((await styled(ui, /^Corrections$/))?.props.color).toBe('#5c5f77')
  expect((await styled(ui, /^explain me$/))?.props.color).toBe('#d20f39')
  expect((await styled(ui, /^explain to me$/))?.props.color).toBe('#40a02b')
  await ui.unmount()
})

test('an unknown palette falls back to the theme colours', { options: { palette: 'neon' } }, async $ => {
  // g i v e n
  const props = SECTION_ONLY
  // w h e n
  const ui = await $.ui.mount({ plugin: 'english-buddy', surface: 'terminal', component: 'CommandOutput', props })
  // t h e n
  expect((await styled(ui, /^Corrections$/))?.props.color).toBe('suggestion')
  await ui.unmount()
})
