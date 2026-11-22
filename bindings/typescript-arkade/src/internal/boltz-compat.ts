import {
  assertValidServerUnrollScript as assertCurrentServerUnrollScript,
  isVtxoSpent,
  ServerResponseMismatchError,
} from '@arkade-os/sdk';

export * from '@arkade-os/sdk';

// The deprecated Boltz package imports SDK names removed in 0.5. Keep the
// compatibility boundary here, using the current SDK's canonical checks.
export const hasTerminalSpend = isVtxoSpent;

export function isRecoverable(vtxo: Parameters<typeof isVtxoSpent>[0]): boolean {
  return Boolean(vtxo.isSwept) && !isVtxoSpent(vtxo);
}

type CheckpointNetwork = Parameters<typeof assertCurrentServerUnrollScript>[1];

type CheckpointPolicy = {
  network: CheckpointNetwork;
  minSeconds: bigint;
  advertisedForfeitPubkey?: Uint8Array;
};

// SDK 0.5 only enforces a 512s checkpoint exit delay. Boltz swaps were built
// against SDK 0.4, which required a day on mainnet (and hosted signet/mutinynet
// floors) so users keep time to exit unilaterally. Keep those floors here.
const NOMINAL_BLOCK_SECONDS = 600n;
const DEFAULT_MIN_CHECKPOINT_EXIT_DELAY_SECONDS = 86_400n;
const REGTEST_MIN_CHECKPOINT_EXIT_DELAY_SECONDS = 1_200n;
const HOSTED_MIN_CHECKPOINT_EXIT_DELAY_SECONDS: Record<string, bigint> = {
  signet: 86_016n,
  mutinynet: 4_096n,
};

function minCheckpointExitDelaySeconds(network: CheckpointNetwork): bigint {
  if (network.bech32 === 'bcrt') {
    return REGTEST_MIN_CHECKPOINT_EXIT_DELAY_SECONDS;
  }
  const name = (network as { name?: string }).name;
  return (name && HOSTED_MIN_CHECKPOINT_EXIT_DELAY_SECONDS[name]) ||
    DEFAULT_MIN_CHECKPOINT_EXIT_DELAY_SECONDS;
}

export function resolveCheckpointExitDelayPolicy(
  network: CheckpointNetwork,
  overrides: Pick<CheckpointPolicy, 'advertisedForfeitPubkey'> = {}
): CheckpointPolicy {
  return { network, minSeconds: minCheckpointExitDelaySeconds(network), ...overrides };
}

export function assertValidServerUnrollScript(
  script: Parameters<typeof assertCurrentServerUnrollScript>[0],
  policy: CheckpointPolicy
) {
  // The SDK check decodes the script, verifies the forfeit key, and rejects
  // block-typed timelocks outside regtest; then apply the network floor.
  const decoded = assertCurrentServerUnrollScript(
    script,
    policy.network,
    policy.advertisedForfeitPubkey
  );
  const { timelock } = decoded.params;
  const seconds = timelock.type === 'seconds'
    ? timelock.value
    : timelock.value * NOMINAL_BLOCK_SECONDS;
  if (seconds < policy.minSeconds) {
    throw new ServerResponseMismatchError(
      `checkpoint exit delay rejected: ${timelock.value} ${timelock.type} is below the ${policy.minSeconds}s floor`
    );
  }
  return decoded;
}
