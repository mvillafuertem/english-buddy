export type Outcome = {
  decision:
    | { kind: 'rewritten' }
    | { kind: 'unchanged' }
    | { kind: 'original_kept'; reason: string }
    | { kind: 'skipped'; reason: string }
  original: string
  submit: string
  proposed?: string | null
  detection: { language: string | null; confidence: number; uncertain: boolean; mixed: boolean }
  target: string
  findings: Finding[]
  diff: DiffOp[]
  provider?: { kind: string; model: string; destination: string; remote: boolean } | null
  record_id?: number | null
}

export type Finding = {
  category: string
  severity: string
  original: string
  corrected: string
  explanation: string
  concept: string
  example?: string | null
  source?: string
}

export type DiffOp = { op: 'equal' | 'delete' | 'insert'; text: string }

export type BandSummary = {
  decision: Outcome['decision']['kind']
  reason: string | null
  from: string | null
  target: string
  changes: number
  findings: number
  remote: boolean
  /** The provider kind (`host`, `anthropic`, ...), so the band can name it briefly. */
  provider: string | null
  destination: string | null
}


declare module 'claude-code' {
  interface PluginState {
    'english-buddy': {
      last: Shaped<BandSummary | null>
      isHidden: boolean
      exerciseId: Shaped<number | null>
    }
  }
}
