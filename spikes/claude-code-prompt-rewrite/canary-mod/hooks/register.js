// PoC mod: rewrites the submitted prompt in the prompt.submit middleware chain.
const LOG_DIR = '<POC_DIR>/logs'
let n = 0
export function register(on) {
  on('prompt.submit', async ($, e, next) => {
    n += 1
    const out = e.text.replace('ORIGINAL-CANARY-1', 'TRANSFORMED-CANARY-2')
    await $.fs.write(LOG_DIR + '/mod-rewrite-' + n + '-' + Date.now() + '.json',
      JSON.stringify({ n, before: e.text, after: out, origin: e.origin, command: e.command ?? null, isMeta: e.isMeta ?? false }))
    return next({ ...e, text: out })
  })
}
