import { InvoiceType, LniError, NwcError } from '@sunnyln/lni';
import type {
  CreateInvoiceParams,
  CreateOfferParams,
  InvoiceEventCallback,
  LightningNode,
  OnchainPayments,
  OnchainFeePreference,
  OnchainTransaction,
  PrepareOnchainTransactionParams,
  PayOnchainOptions,
  PayOnchainResponse,
  ListTransactionsParams,
  LookupInvoiceParams,
  NodeInfo,
  Offer,
  OnInvoiceEventParams,
  PayInvoiceParams,
  PayInvoiceResponse,
  Permissions,
  Transaction,
  TransactionType,
} from '@sunnyln/lni';

import {
  InvoiceType as NativeInvoiceType,
  LexeNode,
  OnchainFeePayer as NativeOnchainFeePayer,
  OnchainFeeSpeed as NativeOnchainFeeSpeed,
  OnchainFeePreferenceType as NativeOnchainFeePreferenceType,
} from './generated/react_native_lexe';
import type {
  CreateInvoiceParams as NativeCreateInvoiceParams,
  CreateOfferParams as NativeCreateOfferParams,
  HumanBitcoinAddress as NativeHumanBitcoinAddress,
  LexeNodeLike as NativeLexeNodeLike,
  ListTransactionsParams as NativeListTransactionsParams,
  NodeInfo as NativeNodeInfo,
  Offer as NativeOffer,
  OnInvoiceEventCallback as NativeInvoiceEventCallback,
  OnInvoiceEventParams as NativeOnInvoiceEventParams,
  PayInvoiceParams as NativePayInvoiceParams,
  PayInvoiceResponse as NativePayInvoiceResponse,
  Permissions as NativePermissions,
  OnchainFeePreference as NativeOnchainFeePreference,
  OnchainTransaction as NativeOnchainTransaction,
  Transaction as NativeTransaction,
} from './generated/react_native_lexe';

/** Wallet-specific fee estimates; Lexe cannot enforce a fee cap. */
export interface LexeOnchainTransaction extends OnchainTransaction {
  feeLimitSupported: false;
}

export interface LexeLniNodeConfig {
  clientCredentials: string;
  dataDir?: string;
  network?: string;
}

export type LexeClientInfo = {
  kind: string;
  clientPubkey?: string;
  label?: string;
  createdAtMs?: number;
  expiresAtMs?: number;
  scopes: string[];
  permissions: string[];
  effectivePermissions: string[];
};

export type LexeHumanBitcoinAddress = {
  humanBitcoinAddress: string;
  lightningAddress: string;
  offer: string;
  updatable: boolean;
};

/** Receiving support reported by the authenticated node, not the mobile app. */
export type LexeReceivingCapabilities = {
  nodeVersion: string;
  exclusiveAddresses: boolean;
};

export type LexeAddressCheck = {
  receivedTxids: string[];
  syncedBlockHeight: number;
};

type NativeLexeNode = NativeLexeNodeLike & {
  uniffiDestroy(): void;
};

function invalidInteger(field: string, value: number): LniError {
  return new LniError(
    'InvalidInput',
    `${field} must be a safe integer; received ${String(value)}`
  );
}

function toBigInt(value: number, field: string): bigint {
  if (!Number.isSafeInteger(value)) {
    throw invalidInteger(field, value);
  }
  return BigInt(value);
}

function toOptionalBigInt(
  value: number | undefined,
  field: string
): bigint | undefined {
  return value === undefined ? undefined : toBigInt(value, field);
}

function toFiniteNumber(value: number | undefined, field: string) {
  if (value !== undefined && !Number.isFinite(value)) {
    throw new LniError(
      'InvalidInput',
      `${field} must be a finite number; received ${String(value)}`
    );
  }
  return value;
}

function toSafeNumber(value: bigint, field: string): number {
  const numberValue = Number(value);
  if (!Number.isSafeInteger(numberValue) || BigInt(numberValue) !== value) {
    throw new LniError(
      'InvalidInput',
      `${field} is outside JavaScript's safe-integer range: ${value.toString()}`
    );
  }
  return numberValue;
}

function toOptionalSafeNumber(
  value: bigint | undefined,
  field: string
): number | undefined {
  return value === undefined ? undefined : toSafeNumber(value, field);
}

function toNativeInvoiceType(
  invoiceType: InvoiceType | undefined
): NativeInvoiceType | undefined {
  switch (invoiceType) {
    case undefined:
      return undefined;
    case InvoiceType.Bolt11:
      return NativeInvoiceType.Bolt11;
    case InvoiceType.Bolt12:
      return NativeInvoiceType.Bolt12;
    default:
      throw new LniError(
        'InvalidInput',
        `Unsupported invoice type: ${String(invoiceType)}`
      );
  }
}

function toTransactionType(type: string): TransactionType {
  if (type === 'incoming' || type === 'outgoing') {
    return type;
  }
  throw new LniError(
    'InvalidInput',
    `Unsupported Lexe transaction type: ${type}`
  );
}

function toTransaction(transaction: NativeTransaction): Transaction {
  return {
    type: toTransactionType(transaction.type),
    invoice: transaction.invoice,
    description: transaction.description,
    descriptionHash: transaction.descriptionHash,
    preimage: transaction.preimage,
    paymentHash: transaction.paymentHash,
    amountMsats: toSafeNumber(transaction.amountMsats, 'amountMsats'),
    feesPaid: toSafeNumber(transaction.feesPaid, 'feesPaid'),
    createdAt: toSafeNumber(transaction.createdAt, 'createdAt'),
    expiresAt: toSafeNumber(transaction.expiresAt, 'expiresAt'),
    settledAt: toSafeNumber(transaction.settledAt, 'settledAt'),
    payerNote: transaction.payerNote,
    externalId: transaction.externalId,
  };
}

function toOffer(offer: NativeOffer): Offer {
  return {
    offerId: offer.offerId,
    bolt12: offer.bolt12,
    label: offer.label,
    active: offer.active,
    singleUse: offer.singleUse,
    used: offer.used,
    amountMsats: toOptionalSafeNumber(offer.amountMsats, 'amountMsats'),
  };
}

function toNodeInfo(info: NativeNodeInfo): NodeInfo {
  return {
    alias: info.alias,
    color: info.color,
    pubkey: info.pubkey,
    network: info.network,
    blockHeight: toSafeNumber(info.blockHeight, 'blockHeight'),
    blockHash: info.blockHash,
    sendBalanceMsat: toSafeNumber(info.sendBalanceMsat, 'sendBalanceMsat'),
    receiveBalanceMsat: toSafeNumber(
      info.receiveBalanceMsat,
      'receiveBalanceMsat'
    ),
    feeCreditBalanceMsat: toSafeNumber(
      info.feeCreditBalanceMsat,
      'feeCreditBalanceMsat'
    ),
    unsettledSendBalanceMsat: toSafeNumber(
      info.unsettledSendBalanceMsat,
      'unsettledSendBalanceMsat'
    ),
    unsettledReceiveBalanceMsat: toSafeNumber(
      info.unsettledReceiveBalanceMsat,
      'unsettledReceiveBalanceMsat'
    ),
    pendingOpenSendBalance: toSafeNumber(
      info.pendingOpenSendBalance,
      'pendingOpenSendBalance'
    ),
    pendingOpenReceiveBalance: toSafeNumber(
      info.pendingOpenReceiveBalance,
      'pendingOpenReceiveBalance'
    ),
  };
}

function toHumanBitcoinAddress(
  address: NativeHumanBitcoinAddress
): LexeHumanBitcoinAddress {
  return {
    humanBitcoinAddress: address.humanBitcoinAddress,
    lightningAddress: address.lightningAddress,
    offer: address.offer,
    updatable: address.updatable,
  };
}

function toPermissions(permissions: NativePermissions): Permissions {
  return {
    getInfo: permissions.getInfo,
    createInvoice: permissions.createInvoice,
    payInvoice: permissions.payInvoice,
    createOffer: permissions.createOffer,
    getOffer: permissions.getOffer,
    listOffers: permissions.listOffers,
    payOffer: permissions.payOffer,
    lookupInvoice: permissions.lookupInvoice,
    listTransactions: permissions.listTransactions,
    decode: permissions.decode,
    onInvoiceEvents: permissions.onInvoiceEvents,
  };
}

function toPayInvoiceResponse(
  response: NativePayInvoiceResponse
): PayInvoiceResponse {
  return {
    paymentHash: response.paymentHash,
    preimage: response.preimage,
    feeMsats: toSafeNumber(response.feeMsats, 'feeMsats'),
  };
}

function toNativeCreateInvoiceParams(
  params: CreateInvoiceParams
): NativeCreateInvoiceParams {
  return {
    invoiceType: toNativeInvoiceType(params.invoiceType),
    amountMsats: toOptionalBigInt(params.amountMsats, 'amountMsats'),
    offer: params.offer,
    description: params.description,
    descriptionHash: params.descriptionHash,
    expiry: toOptionalBigInt(params.expiry, 'expiry'),
    rPreimage: params.rPreimage,
    isBlinded: params.isBlinded,
    isKeysend: params.isKeysend,
    isAmp: params.isAmp,
    isPrivate: params.isPrivate,
  };
}

function toNativePayInvoiceParams(
  params: PayInvoiceParams
): NativePayInvoiceParams {
  return {
    invoice: params.invoice,
    feeLimitMsat: toOptionalBigInt(params.feeLimitMsat, 'feeLimitMsat'),
    feeLimitPercentage: toFiniteNumber(
      params.feeLimitPercentage,
      'feeLimitPercentage'
    ),
    timeoutSeconds: toOptionalBigInt(params.timeoutSeconds, 'timeoutSeconds'),
    amountMsats: toOptionalBigInt(params.amountMsats, 'amountMsats'),
    maxParts: toOptionalBigInt(params.maxParts, 'maxParts'),
    firstHopPubkey: params.firstHopPubkey,
    lastHopPubkey: params.lastHopPubkey,
    allowSelfPayment: params.allowSelfPayment,
    isAmp: params.isAmp,
  };
}

function toNativeCreateOfferParams(
  params: CreateOfferParams
): NativeCreateOfferParams {
  return {
    description: params.description,
    amountMsats: toOptionalBigInt(params.amountMsats, 'amountMsats'),
  };
}

function toNativeListTransactionsParams(
  params: ListTransactionsParams
): NativeListTransactionsParams {
  return {
    from: toBigInt(params.from, 'from'),
    limit: toBigInt(params.limit, 'limit'),
    paymentHash: params.paymentHash,
    search: params.search,
    createdAfter: toOptionalBigInt(params.createdAfter, 'createdAfter'),
    createdBefore: toOptionalBigInt(params.createdBefore, 'createdBefore'),
  };
}

function toNativeInvoiceEventParams(
  params: OnInvoiceEventParams
): NativeOnInvoiceEventParams {
  return {
    paymentHash: params.paymentHash,
    search: params.search,
    pollingDelaySec: toBigInt(params.pollingDelaySec, 'pollingDelaySec'),
    maxPollingSec: toBigInt(params.maxPollingSec, 'maxPollingSec'),
  };
}

function toNativeFee(
  fee: OnchainFeePreference = { type: 'default' }
): NativeOnchainFeePreference {
  switch (fee.type) {
    case 'default':
      return { preferenceType: NativeOnchainFeePreferenceType.Default };
    case 'speed': {
      const speed = {
        fast: NativeOnchainFeeSpeed.Fast,
        normal: NativeOnchainFeeSpeed.Normal,
        slow: NativeOnchainFeeSpeed.Slow,
        free: NativeOnchainFeeSpeed.Free,
      }[fee.speed];
      if (speed === undefined)
        throw new LniError('InvalidInput', 'Invalid fee speed');
      return { preferenceType: NativeOnchainFeePreferenceType.Speed, speed };
    }
    default:
      throw new LniError(
        'InvalidInput',
        'Lexe supports only default or fast/normal/slow on-chain fee speeds'
      );
  }
}

function fromNativeFee(fee: NativeOnchainFeePreference): OnchainFeePreference {
  if (fee.preferenceType === NativeOnchainFeePreferenceType.Default)
    return { type: 'default' };
  const speed =
    fee.speed === NativeOnchainFeeSpeed.Fast
      ? 'fast'
      : fee.speed === NativeOnchainFeeSpeed.Normal
        ? 'normal'
        : fee.speed === NativeOnchainFeeSpeed.Slow
          ? 'slow'
          : undefined;
  if (fee.preferenceType !== NativeOnchainFeePreferenceType.Speed || !speed) {
    throw new LniError('InvalidInput', 'Invalid Lexe fee preference');
  }
  return { type: 'speed', speed };
}

function toNativeFeePayer(
  payer: OnchainTransaction['feePayer'] = 'sender'
): NativeOnchainFeePayer {
  if (payer !== 'sender')
    throw new LniError(
      'InvalidInput',
      'Lexe supports only sender-paid on-chain fees'
    );
  return NativeOnchainFeePayer.Sender;
}

function fromNativeOnchain(
  transaction: NativeOnchainTransaction
): LexeOnchainTransaction {
  if (transaction.feeLimitSupported !== false) {
    throw new LniError(
      'Api',
      'Unexpected Lexe fee capabilities; rebuild the native app'
    );
  }
  return {
    feeLimitSupported: transaction.feeLimitSupported,
    id: transaction.id,
    address: transaction.address,
    amountSats: toSafeNumber(transaction.amountSats, 'amountSats'),
    feeSats: toOptionalSafeNumber(transaction.feeSats, 'feeSats'),
    totalAmountSats: toOptionalSafeNumber(
      transaction.totalAmountSats,
      'totalAmountSats'
    ),
    recipientAmountSats: toOptionalSafeNumber(
      transaction.recipientAmountSats,
      'recipientAmountSats'
    ),
    feePayer:
      transaction.feePayer === NativeOnchainFeePayer.Sender
        ? 'sender'
        : 'recipient',
    fee: fromNativeFee(transaction.fee),
    expiresAt: toOptionalSafeNumber(transaction.expiresAt, 'expiresAt'),
    estimatedDeliverySeconds: toOptionalSafeNumber(
      transaction.estimatedDeliverySeconds,
      'estimatedDeliverySeconds'
    ),
    raw:
      transaction.raw === undefined ? undefined : JSON.parse(transaction.raw),
  };
}

/** The variant and fields of a native `LexeError`, read without trusting it. */
function nativeErrorDetails(error: unknown): {
  tag?: string;
  code?: string;
  message?: string;
} {
  if (typeof error !== 'object' || error === null || !('inner' in error)) {
    return {};
  }
  const inner = error.inner;
  if (typeof inner !== 'object' || inner === null) {
    return {};
  }
  const field = (value: unknown) =>
    typeof value === 'string' && value.length > 0 ? value : undefined;
  return {
    tag: 'tag' in error ? field(error.tag) : undefined,
    code: 'code' in inner ? field(inner.code) : undefined,
    message: 'message' in inner ? field(inner.message) : undefined,
  };
}

/**
 * Rebuilds LNI's error from the native `LexeError` variant, so callers branch
 * on `code` and `nwcCode` (such as INSUFFICIENT_BALANCE) instead of the text.
 */
function toLniError(error: unknown): LniError {
  if (error instanceof LniError) {
    return error;
  }

  const details = nativeErrorDetails(error);
  const message =
    details.message ??
    (error instanceof Error && error.message.length > 0
      ? error.message
      : 'Unknown Lexe error');
  switch (details.tag) {
    case 'Nwc':
      // No `cause`: the code and message are already copied, and callers
      // read an NwcError wrapping an uncoded cause as an unreadable reply,
      // which would turn every Lexe rejection into an unknown outcome.
      return details.code
        ? new NwcError(details.code, message, { provider: 'lexe' })
        : new LniError('Api', message, { cause: error });
    case 'Network':
      return new LniError('NetworkError', message, { cause: error });
    case 'InvalidInput':
      return new LniError('InvalidInput', message, { cause: error });
    default:
      return new LniError('Api', message, { cause: error });
  }
}

/** Adapts the native Lexe binding to the shared `LightningNode` interface. */
export class LexeLniNode implements LightningNode, OnchainPayments {
  readonly #nativeNode: NativeLexeNode;
  #closed = false;

  constructor(config: LexeLniNodeConfig);
  /** @internal Native-node injection is only for package adapter tests. */
  constructor(config: LexeLniNodeConfig, nativeNode: NativeLexeNode);
  constructor(config: LexeLniNodeConfig, nativeNode?: NativeLexeNode) {
    try {
      this.#nativeNode = nativeNode ?? new LexeNode(config);
    } catch (error) {
      throw toLniError(error);
    }
  }

  async getPermissions(): Promise<Permissions> {
    return toPermissions(
      await this.#call(() => this.#nativeNode.getPermissions())
    );
  }

  /** Inspect the actual grant using this credential's authenticated node API. */
  async getClientInfo(): Promise<LexeClientInfo> {
    const info = await this.#call(() => this.#nativeNode.getClientInfo());
    return {
      kind: info.kind,
      clientPubkey: info.clientPubkey,
      label: info.label,
      createdAtMs: toOptionalSafeNumber(info.createdAtMs, 'createdAtMs'),
      expiresAtMs: toOptionalSafeNumber(info.expiresAtMs, 'expiresAtMs'),
      scopes: [...info.scopes],
      permissions: [...info.permissions],
      effectivePermissions: [...info.effectivePermissions],
    };
  }

  async getInfo(): Promise<NodeInfo> {
    return toNodeInfo(await this.#call(() => this.#nativeNode.getInfo()));
  }

  async getReceivingCapabilities(): Promise<LexeReceivingCapabilities> {
    const capabilities = await this.#call(() =>
      this.#nativeNode.getReceivingCapabilities()
    );
    return {
      nodeVersion: capabilities.nodeVersion,
      exclusiveAddresses: capabilities.exclusiveAddresses,
    };
  }

  /** Requires node v0.10.9 or later. Sync incoming funds with checkAddress. */
  async getExclusiveAddress(): Promise<string> {
    return this.#call(() => this.#nativeNode.getExclusiveAddress());
  }

  /** Sync an exclusive address; pass the returned height on subsequent checks. */
  async checkAddress(
    address: string,
    syncedBlockHeight?: number
  ): Promise<LexeAddressCheck> {
    if (
      syncedBlockHeight !== undefined &&
      (!Number.isInteger(syncedBlockHeight) ||
        syncedBlockHeight < 0 ||
        syncedBlockHeight > 0xffffffff)
    ) {
      throw new LniError(
        'InvalidInput',
        'syncedBlockHeight must be an unsigned 32-bit integer'
      );
    }
    const check = await this.#call(() =>
      this.#nativeNode.checkAddress(address, syncedBlockHeight)
    );
    return {
      receivedTxids: [...check.receivedTxids],
      syncedBlockHeight: check.syncedBlockHeight,
    };
  }

  async getHumanBitcoinAddress(): Promise<LexeHumanBitcoinAddress> {
    return toHumanBitcoinAddress(
      await this.#call(() => this.#nativeNode.getHumanBitcoinAddress())
    );
  }

  async createInvoice(params: CreateInvoiceParams): Promise<Transaction> {
    return toTransaction(
      await this.#call(() =>
        this.#nativeNode.createInvoice(toNativeCreateInvoiceParams(params))
      )
    );
  }

  async payInvoice(params: PayInvoiceParams): Promise<PayInvoiceResponse> {
    return toPayInvoiceResponse(
      await this.#call(() =>
        this.#nativeNode.payInvoice(toNativePayInvoiceParams(params))
      )
    );
  }

  /** Fetch a fee estimate; reuse the payment ID when refreshing before submission. */
  async prepareOnchainTransaction(
    params: PrepareOnchainTransactionParams
  ): Promise<LexeOnchainTransaction> {
    return fromNativeOnchain(
      await this.#call(() =>
        this.#nativeNode.prepareOnchainTransaction({
          address: params.address,
          amountSats: toBigInt(params.amountSats, 'amountSats'),
          fee: toNativeFee(params.fee),
          feePayer: toNativeFeePayer(params.feePayer),
          description: params.description,
          idempotencyKey: params.idempotencyKey,
        })
      )
    );
  }

  /** Uses provider-determined fees. Explicit fee guardrails are unsupported. */
  async payOnchain(
    transaction: OnchainTransaction,
    options: PayOnchainOptions = {}
  ): Promise<PayOnchainResponse> {
    if (options.feeGuardrail !== undefined) {
      throw new LniError(
        'InvalidInput',
        'Lexe does not support a maximum network fee; omit feeGuardrail to use provider-determined fees'
      );
    }
    const payment = await this.#call(() =>
      this.#nativeNode.payOnchain(
        {
          id: transaction.id,
          address: transaction.address,
          amountSats: toBigInt(transaction.amountSats, 'amountSats'),
          feeSats: toOptionalBigInt(transaction.feeSats, 'feeSats'),
          totalAmountSats: toOptionalBigInt(
            transaction.totalAmountSats,
            'totalAmountSats'
          ),
          recipientAmountSats: toOptionalBigInt(
            transaction.recipientAmountSats,
            'recipientAmountSats'
          ),
          feePayer: toNativeFeePayer(transaction.feePayer),
          fee: toNativeFee(transaction.fee),
          expiresAt: toOptionalBigInt(transaction.expiresAt, 'expiresAt'),
          estimatedDeliverySeconds: toOptionalBigInt(
            transaction.estimatedDeliverySeconds,
            'estimatedDeliverySeconds'
          ),
          raw:
            transaction.raw === undefined
              ? undefined
              : JSON.stringify(transaction.raw),
        },
        {
          dangerouslyDisableFeeGuardrail:
            options.dangerouslyDisableFeeGuardrail ?? false,
          feeGuardrail: undefined,
        }
      )
    );
    return {
      paymentId: payment.paymentId,
      txid: payment.txid,
      state: payment.state,
      address: payment.address,
      amountSats: toSafeNumber(payment.amountSats, 'amountSats'),
      feeSats: toOptionalSafeNumber(payment.feeSats, 'feeSats'),
      totalAmountSats: toOptionalSafeNumber(
        payment.totalAmountSats,
        'totalAmountSats'
      ),
      recipientAmountSats: toOptionalSafeNumber(
        payment.recipientAmountSats,
        'recipientAmountSats'
      ),
      createdAt: toOptionalSafeNumber(payment.createdAt, 'createdAt'),
      raw: payment.raw === undefined ? undefined : JSON.parse(payment.raw),
    };
  }

  async createOffer(params: CreateOfferParams): Promise<Offer> {
    return toOffer(
      await this.#call(() =>
        this.#nativeNode.createOffer(toNativeCreateOfferParams(params))
      )
    );
  }

  async getOffer(search?: string): Promise<Offer> {
    return toOffer(await this.#call(() => this.#nativeNode.getOffer(search)));
  }

  async listOffers(search?: string): Promise<Offer[]> {
    return (await this.#call(() => this.#nativeNode.listOffers(search))).map(
      toOffer
    );
  }

  async payOffer(
    offer: string,
    amountMsats: number,
    payerNote?: string
  ): Promise<PayInvoiceResponse> {
    return toPayInvoiceResponse(
      await this.#call(() =>
        this.#nativeNode.payOffer(
          offer,
          toBigInt(amountMsats, 'amountMsats'),
          payerNote
        )
      )
    );
  }

  async lookupInvoice(params: LookupInvoiceParams): Promise<Transaction> {
    return toTransaction(
      await this.#call(() => this.#nativeNode.lookupInvoice(params))
    );
  }

  async listTransactions(
    params: ListTransactionsParams
  ): Promise<Transaction[]> {
    return (
      await this.#call(() =>
        this.#nativeNode.listTransactions(
          toNativeListTransactionsParams(params)
        )
      )
    ).map(toTransaction);
  }

  async decode(value: string): Promise<string> {
    return this.#call(() => this.#nativeNode.decode(value));
  }

  async decodeOffer(offer: string): Promise<string> {
    return this.#call(() => this.#nativeNode.decodeOffer(offer));
  }

  async onInvoiceEvents(
    params: OnInvoiceEventParams,
    callback: InvoiceEventCallback
  ): Promise<void> {
    const nativeCallback: NativeInvoiceEventCallback = {
      success: (transaction) =>
        callback(
          'success',
          transaction === undefined ? undefined : toTransaction(transaction)
        ),
      pending: (transaction) =>
        callback(
          'pending',
          transaction === undefined ? undefined : toTransaction(transaction)
        ),
      failure: (transaction) =>
        callback(
          'failure',
          transaction === undefined ? undefined : toTransaction(transaction)
        ),
    };

    await this.#call(() =>
      this.#nativeNode.onInvoiceEvents(
        toNativeInvoiceEventParams(params),
        nativeCallback
      )
    );
  }

  close(): void {
    if (this.#closed) {
      return;
    }
    this.#closed = true;
    try {
      this.#nativeNode.uniffiDestroy();
    } catch (error) {
      throw toLniError(error);
    }
  }

  async #call<T>(operation: () => Promise<T>): Promise<T> {
    if (this.#closed) {
      throw new LniError('Api', 'Lexe node is closed');
    }
    try {
      return await operation();
    } catch (error) {
      throw toLniError(error);
    }
  }
}
