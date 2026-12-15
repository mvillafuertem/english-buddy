// Presentation only: turns core results into the text /buddy prints and the
// band shows. No language logic lives here (the core decides everything).

import type { BandSummary, DiffOp, Outcome } from '../types'

export function summarise(o: Outcome): BandSummary {
  const changes = countChanges(o.diff ?? [])
  return {
    decision: o.decision.kind,
    reason: 'reason' in o.decision ? o.decision.reason : null,
    from: o.detection?.language ?? null,
    target: o.target,
    changes,
    findings: (o.findings ?? []).length,
    remote: o.provider?.remote ?? false,
    provider: o.provider?.kind ?? null,
    destination: o.provider?.destination ?? null,
  }
}

export function countChanges(ops: readonly DiffOp[]): number {
  let groups = 0
  let inChange = false
  for (const op of ops) {
    const changed = op.op !== 'equal'
    if (changed && !inChange) groups += 1
    inChange = changed
  }
  return groups
}

export function bandText(s: BandSummary): string {
  const route = s.from && s.from !== s.target ? `${s.from} → ${s.target}` : s.target
  switch (s.decision) {
    case 'rewritten':
      return `Buddy: ${route}, ${plural(s.changes, 'change')}${where(s)}`
    case 'unchanged':
      return `Buddy: no changes needed (${route})`
    case 'original_kept':
      return `Buddy kept your original: ${s.reason ?? 'no reason given'}`
    case 'skipped':
      return `Buddy skipped this prompt: ${s.reason ?? 'no reason given'}`
  }
}

// The band is one line above the prompt, so the destination is named briefly;
// the band's diff button, `/buddy diff` and `ebuddy status` give the full text.
function where(s: BandSummary): string {
  if (s.provider === 'host') return ' · via Claude Code'
  if (!s.destination) return ''
  if (s.remote) return ` · sent to ${s.destination}`
  return s.provider === 'mock' ? ' · mock, nothing left this device' : ` · ${s.destination}, nothing left this device`
}

export function plural(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? '' : 's'}`
}

// A typed `/buddy …` line is recorded by the engine as a row the next request
// carries, arguments included, even though the command's output is for the
// person alone (`isTextDisplayOnly`). The arguments can hold the person's own
// words (`/buddy answer …`, `/buddy set glossary …`), so only the subcommand
// is kept: the screen still reads `/buddy answer`, and the model never reads
// the text after it.

type Block = { type: string; text?: string }

const ARGS = /<command-args>([\s\S]*?)<\/command-args>/

// The content to keep for a row that records a typed `/buddy` command, or
// null when the row needs no change (another command, the output row, or a
// line with no text after its subcommand).
export function maskBuddyCommandRow(content: readonly Block[]): Block[] | null {
  let changed = false
  const out = content.map(b => {
    if (b.type !== 'text' || !b.text) return b
    if (!b.text.includes('<command-name>/buddy</command-name>') || b.text.includes('<local-command-stdout>')) return b
    const text = b.text.replace(ARGS, (_, args: string) => `<command-args>${args.trim().split(/\s+/)[0] ?? ''}</command-args>`)
    if (text === b.text) return b
    changed = true
    return { ...b, text }
  })
  return changed ? out : null
}

// A short cause for the band when the core cannot be used; the full error
// goes to the debug log. Matches the messages `rpc()` builds.
export function coreProblem(error: string): string {
  if (error.startsWith('could not run ebuddy')) return 'ebuddy could not be started'
  if (error.startsWith('ebuddy exited')) return 'ebuddy failed'
  if (error.startsWith('ebuddy returned invalid JSON') || error.startsWith('error: malformed')) {
    return 'ebuddy gave an unreadable reply'
  }
  return error.slice(0, 80)
}

// /buddy output, drawn like a dictionary. The core writes plain text (the
// CLI and the stored row keep it, with the word diff's `[-removed-]` and
// `{+added+}` marks); the mod reads that text back, line by line, into spans
// that each carry a style, and draws every style the same way everywhere:
// titles bold, labels dim, a correction's original red and its fix bold
// green, kinds in dim italics, examples in italics, levels green, amber or
// red, and entries with a hanging indent so wrapped lines line up.

export const DIFF_HEADING = 'Diff ([-removed-] {+added+}):'

export type Style =
  | 'title'
  | 'title-ok'
  | 'title-warn'
  | 'strong'
  | 'label'
  | 'dim'
  | 'tag'
  | 'from'
  | 'to'
  | 'removed'
  | 'added'
  | 'example'
  | 'good'
  | 'warn'
  | 'bad'
  | 'command'

export type Span = { text: string; style?: Style }

export type OutputBlock =
  | { kind: 'line'; indent: number; spans: Span[] }
  | { kind: 'entry'; n: string; lines: Span[][] }
  // A label column and a value that wraps under itself, not under the label.
  | { kind: 'field'; indent: number; label: Span[]; value: Span[] }
  | { kind: 'blank' }

export type Segment = { kind: 'same' | 'removed' | 'added'; text: string }

const MARK = /\[-([\s\S]*?)-\]|\{\+([\s\S]*?)\+\}/g

export function diffSegments(s: string): Segment[] {
  const out: Segment[] = []
  let pos = 0
  for (const m of s.matchAll(MARK)) {
    const at = m.index ?? 0
    if (at > pos) out.push({ kind: 'same', text: s.slice(pos, at) })
    out.push(m[1] !== undefined ? { kind: 'removed', text: m[1] } : { kind: 'added', text: m[2] ?? '' })
    pos = at + m[0].length
  }
  if (pos < s.length) out.push({ kind: 'same', text: s.slice(pos) })
  return out
}

const segmentSpans = (segments: Segment[]): Span[] =>
  segments.map(g => (g.kind === 'same' ? { text: g.text } : { text: g.text, style: g.kind }))

// What the engine puts before a plugin's command output.
const PLUGIN_PREFIX = /^english-buddy: /
const HEADLINE = /^(Rewritten|No changes needed) \((.+)\)$|^(Original kept|Skipped): (.+)$/
const EXERCISE = /^(Exercise #\d+)( · .+)$/
const CORRECTION = /^(\d+)\. \[([^,\]]+), ([^\]]+)\] "(.*)" → "(.*)"$/
const MISTAKE = /^(\d+)\. (\S+) (\(.+\) ×\d+)$/
const FROM_TO = /^"(.*)" → "(.*)"$/
const RECURRING = /^(\S+)( ×\d+ — e\.g\. )"(.*)" → "(.*)"$/
const SKILL = /^(\S+)(\s+)(.+?)(\s+)(confidence \w+)$/
const CAPABILITY_HEADER = /^language\s+translation\s+correction/
const CAPABILITY_ROW = /^[a-z]{2,3}(-[A-Za-z0-9]+)*\s+(high|medium|low|experimental|unsupported)\b/
const FIELD = /^([A-Z][A-Za-z ()]{0,30}?):(\s+)(.+)$/
const USAGE_ROW = /^(\S+(?: \S+)*?)(\s{2,})(\S.*)$/
const NOTES = [
  'Processed by ',
  'Write your answer with:',
  '(Prompt text is not stored',
  'Not enough writing yet',
  'Language detection was',
  'Using starter settings',
]
const SECTIONS: Record<string, 'original' | 'sent' | 'list'> = {
  'Original:': 'original',
  'Sent to the assistant:': 'sent',
  'Proposed (not sent):': 'sent',
  'Corrections:': 'list',
  'Your most frequent recent mistakes:': 'list',
  'Recurring:': 'list',
}

const LEVEL: Record<string, Style> = {
  high: 'good',
  yes: 'good',
  medium: 'warn',
  experimental: 'warn',
  low: 'bad',
  unsupported: 'bad',
  no: 'dim',
}

// A value with a trailing "(…)" keeps the aside dim.
function valueSpans(label: string, value: string): Span[] {
  if (label === 'Score') {
    const n = Number(/^\d+/.exec(value)?.[0] ?? 0)
    return [{ text: value, style: n >= 90 ? 'good' : n >= 60 ? 'warn' : 'bad' }]
  }
  if (label === 'Well done on') return [{ text: value, style: 'good' }]
  if (label === 'Data leaves this device') {
    const [word = '', ...rest] = value.split(' ')
    return [{ text: word, style: word === 'yes' ? 'warn' : 'good' }, { text: rest.length ? ` ${rest.join(' ')}` : '' }]
  }
  const aside = /^(.*?\S)(\s+\(.*\)\.?)$/.exec(value)
  return aside ? [{ text: aside[1] ?? '' }, { text: aside[2] ?? '', style: 'dim' }] : [{ text: value }]
}

const fromTo = (from: string, to: string): Span[] => [
  { text: from, style: 'from' },
  { text: ' → ', style: 'dim' },
  { text: to, style: 'to' },
]

export function outputBlocks(text: string): OutputBlock[] {
  const lines = text.replace(PLUGIN_PREFIX, '').split('\n')
  const out: OutputBlock[] = []
  const many = lines.length > 1
  let i = 0
  let usage = false
  let capabilities = false
  const indented = (n: number): string[] => {
    const body: string[] = []
    const pad = ' '.repeat(n)
    while (i < lines.length && (lines[i] ?? '').startsWith(pad)) body.push((lines[i++] ?? '').slice(n))
    return body
  }
  const line = (indent: number, spans: Span[]) => out.push({ kind: 'line', indent, spans })
  while (i < lines.length) {
    const first = i === 0
    const raw = lines[i++] ?? ''
    const body = raw.trimStart()
    const indent = raw.length - body.length

    if (raw === '') {
      out.push({ kind: 'blank' })
      continue
    }
    if (body.startsWith('English Buddy error:') || body.startsWith('Unknown command')) {
      line(indent, [{ text: body, style: 'bad' }])
      continue
    }
    if (first) {
      const h = HEADLINE.exec(raw)
      if (h) {
        line(0, h[1]
          ? [{ text: h[1], style: 'title-ok' }, { text: `  ${h[2] ?? ''}`, style: 'dim' }]
          : [{ text: h[3] ?? '', style: 'title-warn' }, { text: `  ${h[4] ?? ''}`, style: 'dim' }])
        continue
      }
      const x = EXERCISE.exec(raw)
      if (x) {
        line(0, [{ text: x[1] ?? '', style: 'title' }, { text: x[2] ?? '', style: 'dim' }])
        continue
      }
    }
    if (raw.startsWith('Usage:')) {
      usage = true
      line(0, [{ text: raw, style: 'title' }])
      continue
    }
    if (raw === DIFF_HEADING) {
      line(0, [
        { text: 'Diff', style: 'title' },
        { text: '  ' },
        { text: 'removed', style: 'removed' },
        { text: ' · ', style: 'dim' },
        { text: 'added', style: 'added' },
      ])
      const diff = indented(4)
      if (diff.length > 0) line(4, segmentSpans(diffSegments(diff.join('\n'))))
      continue
    }
    const section = SECTIONS[body]
    if (section) {
      line(indent, [{ text: body.slice(0, -1), style: 'title' }])
      if (section !== 'list') {
        const quote = indented(4)
        if (quote.length > 0) line(4, [{ text: quote.join('\n'), style: section === 'original' ? 'dim' : undefined }])
      }
      continue
    }
    const c = CORRECTION.exec(raw)
    if (c) {
      const rest = indented(3)
      out.push({
        kind: 'entry',
        n: c[1] ?? '',
        lines: [
          fromTo(c[4] ?? '', c[5] ?? ''),
          [{ text: `${c[2]} · ${c[3]}`, style: 'tag' }],
          ...rest.map((l): Span[] =>
            l.startsWith('e.g. ') ? [{ text: 'e.g. ', style: 'dim' }, { text: l.slice(5), style: 'example' }] : [{ text: l }],
          ),
        ],
      })
      continue
    }
    const m = MISTAKE.exec(raw)
    if (m) {
      const rest = indented(3)
      const pair = FROM_TO.exec(rest[0] ?? '')
      out.push({
        kind: 'entry',
        n: m[1] ?? '',
        lines: [
          [{ text: m[2] ?? '', style: 'strong' }, { text: ' ' }, { text: m[3] ?? '', style: 'tag' }],
          ...(pair ? [fromTo(pair[1] ?? '', pair[2] ?? '')] : rest[0] !== undefined ? [[{ text: rest[0] }]] : []),
          ...rest.slice(1).map((l): Span[] => [{ text: l }]),
        ],
      })
      continue
    }
    const r = RECURRING.exec(body)
    if (r) {
      line(indent, [{ text: r[1] ?? '' }, { text: r[2] ?? '', style: 'dim' }, ...fromTo(r[3] ?? '', r[4] ?? '')])
      continue
    }
    if (NOTES.some(n => body.startsWith(n))) {
      line(indent, [{ text: body, style: 'dim' }])
      continue
    }
    if (CAPABILITY_HEADER.test(raw)) {
      capabilities = true
      line(0, [{ text: raw, style: 'title' }])
      continue
    }
    if (capabilities && CAPABILITY_ROW.test(raw)) {
      line(0, raw.split(/(\s+)/).map((t, k) => ({ text: t, style: k === 0 ? 'strong' : LEVEL[t] })))
      continue
    }
    if (capabilities && indent >= 10) {
      line(indent, [{ text: body, style: 'dim' }])
      continue
    }
    const sk = indent > 0 ? SKILL.exec(body) : null
    if (sk) {
      const rate = sk[3] ?? ''
      line(indent, [
        { text: `${sk[1]}${sk[2]}`, style: 'tag' },
        { text: rate, style: rate === '—' ? 'dim' : undefined },
        { text: `${sk[4]}${sk[5]}`, style: 'dim' },
      ])
      continue
    }
    if (usage && indent > 0) {
      const u = USAGE_ROW.exec(body)
      if (u) {
        out.push({
          kind: 'field',
          indent,
          label: [{ text: u[1] ?? '', style: 'command' }, { text: u[2] ?? '' }],
          value: [{ text: u[3] ?? '', style: 'dim' }],
        })
        continue
      }
    }
    const f = FIELD.exec(body)
    if (f) {
      const label = f[1] ?? ''
      out.push({ kind: 'field', indent, label: [{ text: `${label}:${f[2]}`, style: 'label' }], value: valueSpans(label, f[3] ?? '') })
      continue
    }
    // The first line of a longer output names what follows.
    line(indent, [{ text: body, style: first && many ? 'title' : undefined }])
  }
  return out
}

// Whether the mod draws the output itself: anything with a style to show.
export function isRichOutput(blocks: readonly OutputBlock[]): boolean {
  return blocks.some(b => b.kind === 'entry' || b.kind === 'field' || (b.kind === 'line' && b.spans.some(s => s.style !== undefined)))
}
