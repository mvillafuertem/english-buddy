// English Buddy for Claude Code: a thin adapter over the Rust core.
//
// - prompt.submit: rewrite the prompt into the writing target before Claude
//   reads it (ADR-0001), keeping the original locally (ADR-0002). Fails open:
//   any error submits the original untouched.
// - AbovePrompt band: what happened to the last prompt, and where it went.
// - prompt.autocomplete: typeahead rows from the personal dictionary.
// - /buddy: status, diff, mode, progress, explain, challenge, answer, ...
// - session.append: the model reads a /buddy line without its free text.
//
// All language logic lives in the core (`ebuddy rpc`); this file only routes.

import { atom, read, update } from 'claude-code'
import type { EngineInterface, PromptSubmitInput, Register } from 'claude-code'

type Elements = ReturnType<EngineInterface['ui']['resolve']>

import type { Mode, Outcome } from '../types'
import { bandText, coreProblem, isRichOutput, maskBuddyCommandRow, outputBlocks, summarise } from './format'
import type { OutputBlock, Span, Style } from './format'
import { complete, rpc, twoPhase } from './rpc'
import type { ModelRequest } from './rpc'

const last = atom({ plugin: 'english-buddy', key: 'last' } as const, null, { shape: 'last-2' })
const isHidden = atom({ plugin: 'english-buddy', key: 'isHidden' } as const, false)
const bandDiff = atom({ plugin: 'english-buddy', key: 'bandDiff' } as const, null as string | null)
const exerciseId = atom({ plugin: 'english-buddy', key: 'exerciseId' } as const, null, { shape: 'exercise-1' })
const sessionMode = atom({ plugin: 'english-buddy', key: 'sessionMode' } as const, null as Mode | null)

const MODES: readonly string[] = ['auto', 'review', 'off']
const MODE_USAGE = 'Usage: /buddy mode [auto|review|off|default] [--project]'

// The mode levels this session knows, for the core to resolve, most specific
// first, as Claude Code orders its settings (ADR-0003): this session, the
// project (stored by the core under the session's root), then the user's
// /config value. Claude Code reads plugin options only from user settings,
// so a project's mode lives in the user's data, never in the repository.
type Layers = { session?: Mode; project: string; user?: Mode }
async function modeLayers($: EngineInterface, user: Mode | undefined): Promise<Layers> {
  const session = await read($, sessionMode)
  return {
    ...(session ? { session } : {}),
    project: await $.session.root(),
    ...(user ? { user } : {}),
  }
}

// Only prompts a person wrote are rewritten. Notifications, peers, scheduled
// triggers and other plugins' prompts pass through untouched (AT-023).
const ELIGIBLE_ORIGINS = new Set(['composer', 'bridge', 'sdk'])

type Prepared = { mode?: Mode } & (
  | { action: 'complete'; request: ModelRequest; pending: { mode: string } & Record<string, unknown> }
  | { action: 'skip' | 'done'; outcome: Outcome }
)

type Dictionary = Map<string, { to: string; note: string }>

// The personal dictionary, loaded once per session (and after /buddy set) so
// typeahead never spawns a process per key.
let dictionary: Dictionary = new Map()
let reviewOffered = false
let coreFailureToasted = false

// The mode in force as last reported by the core: at session start, with
// every prompt and after /buddy mode or /buddy set. While it is `off` the mod
// shows nothing: no band and no typeahead (FR-011, UX-13).
let modeInForce: Mode | null = null

async function refreshMode($: EngineInterface, user: Mode | undefined): Promise<void> {
  const r = await rpc<{ mode: Mode }>($, 'mode.get', { layers: await modeLayers($, user) })
  if (r.ok) modeInForce = r.result.mode
}

// The core could not be reached or answered nonsense (missing binary, crash,
// garbage). The prompt is still sent unchanged (fail open); the person is
// told, or they would think English Buddy is checking prompts it is not.
async function coreUnavailable($: EngineInterface, error: string): Promise<void> {
  $.ui.log(`english-buddy: ${error}`, { to: 'debug' })
  const reason = `English Buddy is not working (${coreProblem(error)}); prompts are sent unchanged`
  await update($, last, () => ({
    decision: 'skipped' as const,
    reason,
    from: null,
    target: '',
    changes: 0,
    findings: 0,
    remote: false,
    provider: null,
    destination: null,
  }))
  await update($, isHidden, () => false)
  await update($, bandDiff, () => null)
  if (!coreFailureToasted) {
    coreFailureToasted = true
    $.ui.toast(`${reason}. See /buddy status.`)
  }
}

async function refreshDictionary($: EngineInterface): Promise<void> {
  const r = await rpc<{ entries: { from: string; to: string; note: string }[] }>($, 'suggest.dictionary')
  if (r.ok) dictionary = new Map(r.result.entries.map(e => [e.from.toLowerCase(), { to: e.to, note: e.note }]))
}

const USAGE_ROWS: [string, string][] = [
  ['status', 'languages, mode, provider and where data goes'],
  ['diff', 'original vs rewrite of the last prompt, with explanations'],
  ['mode [<mode>] [--project]', 'auto, review, off or default: this session, or this project with --project'],
  ['progress [lang]', 'progress per learning language'],
  ['explain', 'your most frequent recent mistakes, explained'],
  ['challenge [kind] [topic]', 'start an exercise (free_writing, translation, rewriting, ...)'],
  ['answer [#id] <text>', 'answer the current (or a named) exercise; it is scored 0-100'],
  ['set <key> <value>', 'e.g. set target fr-FR · set explain es-ES · set learn ja-JP'],
  ['context <id|none>', 'switch professional context'],
  ['capabilities [lang]', 'what each language supports with the current provider'],
  ['export', 'write all local data to a JSON file'],
  ['delete --confirm', 'delete all local data'],
]
const USAGE = ['Usage: /buddy <command>', ...USAGE_ROWS.map(([c, d]) => `  ${c.padEnd(26)}${d}`)].join('\n')

// How each style of a /buddy output is drawn (format.ts names the styles),
// in a choice of palettes. `theme` uses Claude Code's theme colours, so it
// reads in a light or a dark theme; the `catppuccin-*` palettes use one of
// Catppuccin's flavours (https://catppuccin.com/palette): Latte for a light
// terminal, Frappé, Macchiato or Mocha for a dark one.
type Look = { bold?: true; dimColor?: true; italic?: true; strikethrough?: true; color?: string }
type Palette = Record<Style, Look>

const THEME: Palette = {
  title: { bold: true, color: 'suggestion' },
  'title-ok': { bold: true, color: 'success' },
  'title-warn': { bold: true, color: 'warning' },
  strong: { bold: true },
  label: { dimColor: true },
  dim: { dimColor: true },
  tag: { dimColor: true, italic: true },
  from: { color: 'error' },
  to: { bold: true, color: 'success' },
  removed: { color: 'error', strikethrough: true },
  added: { color: 'success' },
  example: { italic: true },
  good: { color: 'success' },
  warn: { color: 'warning' },
  bad: { color: 'error' },
  command: { bold: true, color: 'suggestion' },
}

// Catppuccin's four flavours, from the official palette (catppuccin/palette
// palette.json v1.8.0, MIT). Only the colours used below are listed.
type Flavour = Record<
  'red' | 'yellow' | 'green' | 'teal' | 'blue' | 'lavender' | 'mauve' | 'subtext1' | 'subtext0' | 'overlay1',
  string
>

const FLAVOURS: Record<'latte' | 'frappe' | 'macchiato' | 'mocha', Flavour> = {
  latte: {
    red: '#d20f39',
    yellow: '#df8e1d',
    green: '#40a02b',
    teal: '#179299',
    blue: '#1e66f5',
    lavender: '#7287fd',
    mauve: '#8839ef',
    subtext1: '#5c5f77',
    subtext0: '#6c6f85',
    overlay1: '#8c8fa1',
  },
  frappe: {
    red: '#e78284',
    yellow: '#e5c890',
    green: '#a6d189',
    teal: '#81c8be',
    blue: '#8caaee',
    lavender: '#babbf1',
    mauve: '#ca9ee6',
    subtext1: '#b5bfe2',
    subtext0: '#a5adce',
    overlay1: '#838ba7',
  },
  macchiato: {
    red: '#ed8796',
    yellow: '#eed49f',
    green: '#a6da95',
    teal: '#8bd5ca',
    blue: '#8aadf4',
    lavender: '#b7bdf8',
    mauve: '#c6a0f6',
    subtext1: '#b8c0e0',
    subtext0: '#a5adcb',
    overlay1: '#8087a2',
  },
  mocha: {
    red: '#f38ba8',
    yellow: '#f9e2af',
    green: '#a6e3a1',
    teal: '#94e2d5',
    blue: '#89b4fa',
    lavender: '#b4befe',
    mauve: '#cba6f7',
    subtext1: '#bac2de',
    subtext0: '#a6adc8',
    overlay1: '#7f849c',
  },
}

// Roles follow Catppuccin's style guide (catppuccin/catppuccin
// docs/style-guide.md): section titles bold in Subtext 1 (sub-headlines), the
// result bold in the body colour, labels Subtext 0, subtle text Overlay 1,
// success Green, warnings Yellow, errors Red, commands (links) Blue. Body text
// keeps the terminal's own colour (Text). The headword in Mauve and examples
// in Teal are this mod's accents, where the guide names no role. Tried and
// dropped because they drew the eye away from the corrections: titles in Sky,
// a green result, and a correction's kind in Blue (the guide's colour for
// tags); the kind is Lavender here.
function catppuccin(c: Flavour): Palette {
  return {
    title: { bold: true, color: c.subtext1 },
    'title-ok': { bold: true },
    'title-warn': { bold: true, color: c.yellow },
    strong: { bold: true, color: c.mauve },
    label: { color: c.subtext0 },
    dim: { color: c.overlay1 },
    tag: { italic: true, color: c.lavender },
    from: { color: c.red },
    to: { bold: true, color: c.green },
    removed: { color: c.red, strikethrough: true },
    added: { color: c.green },
    example: { italic: true, color: c.teal },
    good: { color: c.green },
    warn: { color: c.yellow },
    bad: { color: c.red },
    command: { bold: true, color: c.blue },
  }
}

const PALETTES: Record<string, Palette> = {
  theme: THEME,
  'catppuccin-latte': catppuccin(FLAVOURS.latte),
  'catppuccin-frappe': catppuccin(FLAVOURS.frappe),
  'catppuccin-macchiato': catppuccin(FLAVOURS.macchiato),
  'catppuccin-mocha': catppuccin(FLAVOURS.mocha),
}

// Set by each /buddy run: a terminal without colour keeps the plain marks.
let colorless = false

export const register: Register = (on, options) => {
  const STYLE = PALETTES[String(options.palette)] ?? THEME
  const userMode = MODES.includes(String(options.mode)) ? (options.mode as Mode) : undefined
  // /buddy output drawn like a dictionary (see format.ts), for the
  // CommandOutput rows and the diff in the band alike.
  const outputTree = (ui: Elements, text: string) => {
    const { Box, Text } = ui
    const blocks = outputBlocks(text)
    const spans = (list: readonly Span[]) =>
      list.map((s, k) => (s.style ? <Text key={String(k)} {...STYLE[s.style]}>{s.text}</Text> : s.text))
    const draw = (b: OutputBlock, i: number) => {
      if (b.kind === 'blank') return <Text key={String(i)}> </Text>
      if (b.kind === 'field') {
        const width = b.label.reduce((n, l) => n + l.text.length, 0)
        return (
          <Box key={String(i)} paddingLeft={b.indent} flexDirection="row">
            <Box width={width} flexShrink={0}>
              <Text>{spans(b.label)}</Text>
            </Box>
            <Box flexShrink={1}>
              <Text>{spans(b.value)}</Text>
            </Box>
          </Box>
        )
      }
      if (b.kind === 'line') {
        return (
          <Box key={String(i)} paddingLeft={b.indent}>
            <Text>{spans(b.spans)}</Text>
          </Box>
        )
      }
      return (
        <Box key={String(i)} flexDirection="row">
          <Box width={4} flexShrink={0}>
            <Text {...STYLE.dim}>{`${b.n}.`}</Text>
          </Box>
          <Box flexDirection="column" flexShrink={1}>
            {b.lines.map((l, j) => (
              <Text key={`l${j}`}>{spans(l)}</Text>
            ))}
          </Box>
        </Box>
      )
    }
    return <Box flexDirection="column">{blocks.map(draw)}</Box>
  }

  on('session.start', async ($, e, next) => {
    const started = await next(e)
    await $.command.register({
      name: 'buddy',
      description: 'English Buddy: diff, progress, challenges and settings',
      argumentHint: '[status|diff|mode|progress|explain|challenge|answer|set|context|capabilities|export|delete]',
    })
    void refreshDictionary($)
    void refreshMode($, userMode)
    return started
  })

  on('prompt.submit', async ($, e, next) => {
    if (!isEligible(e)) return next(e)
    const origin = e.origin.kind === 'sdk' ? 'sdk' : 'user'
    const prep = await rpc<Prepared>($, 'transform.prepare', { text: e.text, origin, layers: await modeLayers($, userMode) })
    if (!prep.ok) {
      await coreUnavailable($, prep.error)
      return next(e)
    }
    const p = prep.result
    if (p.mode) modeInForce = p.mode
    if (p.mode === 'off') {
      // Off means nothing happens, visibly too: no band for this prompt.
      await update($, last, () => null)
      return next(e)
    }
    if (p.action === 'complete' && p.pending.mode === 'review') {
      // Review mode never holds the submission: the original goes now and
      // the corrections arrive in the band when the analysis finishes.
      void (async () => {
        const completion = await complete($, p.request)
        const fin = await rpc<Outcome>($, 'transform.finish', { pending: p.pending, completion })
        if (fin.ok) await update($, last, () => summarise(fin.result))
      })()
      return next(e)
    }
    let outcome: Outcome
    if (p.action === 'complete') {
      const completion = await complete($, p.request)
      const fin = await rpc<Outcome>($, 'transform.finish', { pending: p.pending, completion })
      if (!fin.ok) {
        await coreUnavailable($, fin.error)
        return next(e)
      }
      outcome = fin.result
    } else {
      // `skip`, or `done` when the core ran its own provider.
      outcome = p.outcome
    }
    await update($, last, () => summarise(outcome))
    await update($, isHidden, () => false)
    await update($, bandDiff, () => null)
    if (outcome.decision.kind === 'rewritten' && outcome.submit.trim() !== '') {
      return next({ ...e, text: outcome.submit })
    }
    if (outcome.decision.kind === 'original_kept') {
      $.ui.toast(`English Buddy kept your original: ${outcome.decision.reason}`)
    }
    return next(e)
  }).catch(($, e, next) => next(e))

  // Ghost text (FR-022): once per session, after a turn the model answered,
  // propose a review when some are due. Claude Code shows it only while the
  // prompt box is empty; Tab takes it, typing ignores it.
  on('turn.complete', async ($, e, next) => {
    const done = await next(e)
    if (!reviewOffered && e.reason === 'answer') {
      reviewOffered = true
      const r = await rpc<{ mode: string; languages: { due_reviews: number }[] }>($, 'progress.get', { layers: await modeLayers($, userMode) })
      const due = r.ok && r.result.mode !== 'off' ? r.result.languages.reduce((n, l) => n + l.due_reviews, 0) : 0
      if (due > 0) await $.prompt.suggest({ text: '/buddy challenge' })
    }
    return done
  })

  // A /buddy line is for English Buddy, not for Claude: drop the free text
  // after its subcommand before the row is stored and sent.
  on('session.append', { door: 'command' }, ($, e, next) => {
    const masked = maskBuddyCommandRow(e.message.content)
    return masked ? next({ ...e, message: { ...e.message, content: masked } }) : next(e)
  })

  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    const summary = await read($, last)
    if (e.props.hasSurvey || summary === null || (await read($, isHidden))) return next(e)
    const diff = await read($, bandDiff)
    const ui = $.ui.resolve(e)
    const { Box, Button, Text } = ui
    // Plain buttons draw their key on the terminal ("d: diff"); the key
    // presses them once the band has the focus (ctrl+x tab, or a click).
    // diff opens and closes; its label stays short so the line fits 80
    // columns.
    const toggleDiff = async () => {
      if ((await read($, bandDiff)) !== null) return update($, bandDiff, () => null)
      const r = await rpc<{ text: string }>($, 'last', { format: 'text' })
      return update($, bandDiff, () => (r.ok ? r.result.text : `English Buddy error: ${r.error}`))
    }
    const hide = async () => {
      await update($, bandDiff, () => null)
      await update($, isHidden, () => true)
    }
    return (
      <Box flexDirection="column">
        <Box flexDirection="row">
          <Text dimColor>{bandText(summary)} </Text>
          <Button key="diff" label="diff" hotkey="d" plain onPress={toggleDiff} />
          <Text> </Text>
          <Button key="hide" label="Hide" hotkey="h" plain onPress={hide} />
        </Box>
        {diff === null ? null : outputTree(ui, diff)}
      </Box>
    )
  })

  on('prompt.autocomplete', async ($, e, next) => {
    const base = await next(e)
    if (modeInForce === 'off') return base
    const word = e.token.replace(/^[^\p{L}]+|[^\p{L}'’-]+$/gu, '')
    const hit = word ? dictionary.get(word.toLowerCase()) : undefined
    if (!hit) return base
    return {
      suggestions: [
        ...base.suggestions,
        { text: e.token.replace(word, matchCase(word, hit.to)), label: matchCase(word, hit.to), description: `English Buddy: ${hit.note}` },
      ],
    }
  })

  on('command.run', { command: 'buddy' }, async ($, e) => {
    colorless = e.presentation?.isColorless === true
    const text = await runBuddy($, e.args.trim(), userMode)
    return { text, isTextDisplayOnly: true }
  })

  // An output in a terminal without colour, an error row and an output
  // with nothing to style are the engine's plain text.
  on('ui.render', { component: 'CommandOutput', props: { command: 'buddy' } }, async ($, e, next) => {
    if (colorless || e.props.isErrored) return next(e)
    if (!isRichOutput(outputBlocks(e.props.text))) return next(e)
    return outputTree($.ui.resolve(e), e.props.text)
  })
}

function isEligible(e: PromptSubmitInput): boolean {
  return !e.command && !e.isMeta && ELIGIBLE_ORIGINS.has(e.origin.kind) && e.text.trim() !== ''
}

function matchCase(source: string, target: string): string {
  if (source === source.toUpperCase() && source.length > 1) return target.toUpperCase()
  const first = source[0]
  if (first !== undefined && first === first.toUpperCase() && first !== first.toLowerCase()) {
    return target.charAt(0).toUpperCase() + target.slice(1)
  }
  return target
}

async function runBuddy($: EngineInterface, args: string, userMode: Mode | undefined): Promise<string> {
  const [sub = 'status', ...rest] = args.split(/\s+/).filter(Boolean)
  const tail = rest.join(' ')
  const text = async (method: string, params: Record<string, unknown> = {}) => {
    const r = await rpc<{ text: string }>($, method, { ...params, format: 'text' })
    return r.ok ? r.result.text : `English Buddy error: ${r.error}`
  }
  switch (sub) {
    case 'status':
      return text('status', { layers: await modeLayers($, userMode) })
    case 'diff':
      return text('last')
    case 'mode': {
      // No value shows every level; a value sets this session, or with
      // --project the session's project; `default` clears that level.
      const isProject = rest.includes('--project')
      const values = rest.filter(w => w !== '--project')
      const value = values[0] ?? ''
      if (values.length === 0 && !isProject) return text('mode.get', { layers: await modeLayers($, userMode) })
      if (values.length !== 1 || !(MODES.includes(value) || value === 'default')) return MODE_USAGE
      if (isProject) {
        const out = await text('mode.set', { mode: value, scope: 'project', project: await $.session.root() })
        await refreshMode($, userMode)
        return out
      }
      await update($, sessionMode, () => (value === 'default' ? null : (value as Mode)))
      await refreshMode($, userMode)
      const done = value === 'default' ? 'This session no longer sets a mode.' : `Mode for this session: ${value}.`
      return `${done}\n\n${await text('mode.get', { layers: await modeLayers($, userMode) })}`
    }
    case 'progress':
      return text('progress.get', tail ? { language: tail } : {})
    case 'explain':
      return text('explain.recent', { limit: 8 })
    case 'capabilities':
      return text('capabilities', tail ? { language: tail } : {})
    case 'set': {
      const [key, ...value] = rest
      if (!key || value.length === 0) return 'Usage: /buddy set <key> <value>'
      const out = await text('settings.set', { key, value: value.join(' ') })
      await refreshDictionary($)
      await refreshMode($, userMode)
      return out
    }
    case 'context':
      return text('settings.set', { key: 'context', value: tail || 'none' })
    case 'export':
      return text('data.export', { to_file: true })
    case 'delete':
      if (tail !== '--confirm') return 'This deletes all English Buddy data on this device. Run: /buddy delete --confirm'
      return text('data.delete', { confirm: 'delete-all-local-data' })
    case 'challenge': {
      const [kind, ...topic] = rest
      const params: Record<string, unknown> = { format: 'text' }
      if (kind) params.kind = kind
      if (topic.length) params.topic = topic.join(' ')
      const r = await twoPhase<{ exercise: { id: number }; text: string }>($, 'challenge.prepare', 'challenge.finish', params)
      if (!r.ok) return `English Buddy error: ${r.error}`
      const value = r.result.value as { exercise: { id: number }; text: string }
      await update($, exerciseId, () => value.exercise.id)
      return `${value.text}\n\nWrite your answer with: /buddy answer <your text>  (or /buddy answer #${value.exercise.id} <your text> later)`
    }
    case 'answer': {
      // `/buddy answer #42 text` names the exercise; otherwise the current one.
      const named = /^#(\d+)$/.exec(rest[0] ?? '')
      const id = named ? Number(named[1]) : await read($, exerciseId)
      const answer = named ? rest.slice(1).join(' ') : tail
      if (id === null) return 'No exercise in progress. Start one with /buddy challenge.'
      if (!answer) return 'Usage: /buddy answer [#id] <your text>'
      const r = await twoPhase<{ text: string }>($, 'challenge.assess.prepare', 'challenge.assess.finish', {
        exercise_id: id,
        answer,
        format: 'text',
      })
      if (!r.ok) return `English Buddy error: ${r.error}`
      await update($, exerciseId, () => null)
      // The typed line keeps only `/buddy answer` (session.append), so the
      // answer is shown here, in the output the model never reads.
      return `Your answer: ${answer}\n\n${(r.result.value as { text: string }).text}`
    }
    case 'help':
      return USAGE
    default:
      return `Unknown command "${sub}".\n\n${USAGE}`
  }
}
