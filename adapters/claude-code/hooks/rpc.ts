// Thin client for `ebuddy rpc` (shared/contracts/RPC.md): one process per
// request, JSON on stdin and stdout. Every failure resolves to `{ ok: false }`
// so callers can fail open; nothing here throws.

import type { EngineInterface } from 'claude-code'

import { EBUDDY_BIN } from './binary'

export type RpcResult<T> = { ok: true; result: T } | { ok: false; error: string }

let seq = 0

export async function rpc<T>(
  $: EngineInterface,
  method: string,
  params: Record<string, unknown> = {},
  timeoutMs = 15_000,
): Promise<RpcResult<T>> {
  seq += 1
  const request = JSON.stringify({ v: 1, id: `cc-${seq}`, method, params })
  let run
  try {
    run = await $.process.run([EBUDDY_BIN, 'rpc'], { stdin: request, timeoutMs })
  } catch (err) {
    return { ok: false, error: `could not run ebuddy: ${String(err).slice(0, 200)}` }
  }
  if (run.exitCode !== 0) {
    // stderr never carries prompt text (RPC.md), so it is safe to show.
    return { ok: false, error: `ebuddy exited ${run.exitCode}: ${run.stderr.slice(0, 200)}` }
  }
  try {
    const response = JSON.parse(run.stdout)
    if (response && typeof response === 'object' && 'result' in response) {
      return { ok: true, result: response.result as T }
    }
    const message = response?.error?.message ?? 'malformed response'
    return { ok: false, error: `${response?.error?.code ?? 'error'}: ${message}` }
  } catch {
    return { ok: false, error: 'ebuddy returned invalid JSON' }
  }
}

export type ModelRequest = {
  system: string
  prompt: string
  max_tokens: number
  model: string
  timeout_ms: number
}

export type Completion = { ok: true; text: string } | { ok: false; reason: string }

/** Runs a core-built request through the session's own model client. */
export async function complete($: EngineInterface, req: ModelRequest): Promise<Completion> {
  try {
    const reply = await $.model.complete({
      model: req.model,
      system: req.system,
      prompt: req.prompt,
      maxTokens: req.max_tokens,
      timeoutMs: req.timeout_ms,
    })
    if (reply.isAnswered) return { ok: true, text: reply.text }
    return { ok: false, reason: reply.reason }
  } catch (err) {
    return { ok: false, reason: `refused: ${String(err).slice(0, 200)}` }
  }
}

/**
 * The two-phase host-delegated call: prepare in the core, run the model here,
 * finish in the core. `T` is what `finish` returns.
 */
export async function twoPhase<T>(
  $: EngineInterface,
  prepareMethod: string,
  finishMethod: string,
  params: Record<string, unknown>,
): Promise<RpcResult<{ ready: true; value: unknown } | { ready: false; value: T }>> {
  type Prepared =
    | { action: 'complete'; request: ModelRequest; pending: unknown }
    | { action: string; [key: string]: unknown }
  const prep = await rpc<Prepared>($, prepareMethod, params)
  if (!prep.ok) return prep
  if (prep.result.action !== 'complete') {
    return { ok: true, result: { ready: true, value: prep.result } }
  }
  const prepared = prep.result as { request: ModelRequest; pending: unknown }
  const completion = await complete($, prepared.request)
  const fin = await rpc<T>($, finishMethod, { pending: prepared.pending, completion })
  if (!fin.ok) return fin
  return { ok: true, result: { ready: false, value: fin.result } }
}
