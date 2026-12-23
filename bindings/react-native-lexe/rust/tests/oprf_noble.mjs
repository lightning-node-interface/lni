// Peer for tests/oprf_noble.rs. Reads lines of comma-separated hex fields on
// stdin (input, blind, blinded) and answers each with one line of them on stdout.
import { createRequire } from 'node:module';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

const require = createRequire(`${process.env.NOBLE_CURVES_DIR}/`);
const path = require.resolve('@noble/curves/ed25519.js');
const { ristretto255_oprf } = await import(pathToFileURL(path).href);
const { oprf } = ristretto255_oprf;

const bytes = (hex) => new Uint8Array(Buffer.from(hex, 'hex'));
const hex = (value) => Buffer.from(value).toString('hex');
const { secretKey } = oprf.generateKeyPair();

for await (const line of createInterface({ input: process.stdin })) {
  const [input, blind, blinded] = line.split(',').map(bytes);
  // Native blind, noble server and noble finalize.
  const evaluated = oprf.blindEvaluate(secretKey, blinded);
  const output = oprf.finalize(input, blind, evaluated);
  // Noble blind and noble server, for native finalize.
  const own = oprf.blind(input);
  const ownEvaluated = oprf.blindEvaluate(secretKey, own.blinded);
  console.log([evaluated, output, own.blind, ownEvaluated].map(hex).join(','));
}
