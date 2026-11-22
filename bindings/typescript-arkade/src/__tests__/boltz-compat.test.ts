import { describe, expect, it } from 'vitest';
import { CSVMultisigTapscript, networks, type VirtualCoin } from '@arkade-os/sdk';
import {
  assertValidServerUnrollScript,
  hasTerminalSpend,
  isRecoverable,
  resolveCheckpointExitDelayPolicy,
} from '../internal/boltz-compat.js';

function coin(overrides: Partial<VirtualCoin> = {}): VirtualCoin {
  return {
    txid: '00'.repeat(32), vout: 0, value: 1000,
    status: { confirmed: false }, createdAt: new Date(0),
    script: '51', isUnrolled: false,
    ...overrides,
  };
}

const publicKey = Uint8Array.from(Buffer.from(
  '79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798', 'hex'
));

function checkpoint(type: 'seconds' | 'blocks', value: bigint): string {
  return Buffer.from(CSVMultisigTapscript.encode({
    pubkeys: [publicKey], timelock: { type, value },
  }).script).toString('hex');
}

describe('Boltz compatibility with the current Arkade SDK', () => {
  it.each([
    { isSpent: true }, { spentBy: 'checkpoint' }, { settledBy: 'settlement' },
  ])('does not classify a swept, consumed output as recoverable: %o', (spent) => {
    const output = coin({ isSwept: true, ...spent });
    expect(hasTerminalSpend(output)).toBe(true);
    expect(isRecoverable(output)).toBe(false);
  });

  it('requires a swept output before attempting recovery', () => {
    expect(isRecoverable(coin({ isSwept: true }))).toBe(true);
    expect(isRecoverable(coin())).toBe(false);
  });

  it('requires a one-day checkpoint exit delay on mainnet', () => {
    const policy = resolveCheckpointExitDelayPolicy(networks.bitcoin, {
      advertisedForfeitPubkey: publicKey,
    });
    expect(assertValidServerUnrollScript(checkpoint('seconds', 86_528n), policy).params.timelock)
      .toEqual({ type: 'seconds', value: 86_528n });
    expect(() => assertValidServerUnrollScript(checkpoint('seconds', 86_016n), policy))
      .toThrow(/below the 86400s floor/);
    expect(() => assertValidServerUnrollScript(checkpoint('seconds', 1024n), policy))
      .toThrow(/below the 86400s floor/);
    expect(() => assertValidServerUnrollScript(checkpoint('blocks', 144n), policy)).toThrow();
  });

  it.each([
    { name: 'signet', network: networks.signet, accepted: 86_016n, rejected: 85_504n },
    { name: 'mutinynet', network: networks.mutinynet, accepted: 4_096n, rejected: 3_584n },
    { name: 'regtest', network: networks.regtest, accepted: 1_536n, rejected: 1_024n },
  ])('applies the $name checkpoint exit delay floor', ({ network, accepted, rejected }) => {
    const policy = resolveCheckpointExitDelayPolicy(network);
    expect(() => assertValidServerUnrollScript(checkpoint('seconds', accepted), policy))
      .not.toThrow();
    expect(() => assertValidServerUnrollScript(checkpoint('seconds', rejected), policy))
      .toThrow(/floor/);
  });

  it('measures regtest block timelocks against the floor', () => {
    const policy = resolveCheckpointExitDelayPolicy(networks.regtest);
    expect(() => assertValidServerUnrollScript(checkpoint('blocks', 2n), policy)).not.toThrow();
    expect(() => assertValidServerUnrollScript(checkpoint('blocks', 1n), policy))
      .toThrow(/floor/);
  });

  it('rejects a checkpoint that commits to a different forfeit key', () => {
    const policy = resolveCheckpointExitDelayPolicy(networks.bitcoin, {
      advertisedForfeitPubkey: new Uint8Array(32).fill(1),
    });
    expect(() => assertValidServerUnrollScript(checkpoint('seconds', 86_528n), policy))
      .toThrow(/forfeitPubkey/);
  });
});
