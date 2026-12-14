// The Nix package replaces the placeholder with the store path of `ebuddy`,
// so an installed mod never resolves a binary from $PATH. During development
// (placeholder left in place) the binary is looked up on $PATH.
const BAKED = '@EBUDDY_BIN@'

export const EBUDDY_BIN = BAKED.startsWith('@') ? 'ebuddy' : BAKED
