# @sunnyln/react-native-lni-lexe

React Native bindings for the Lexe Lightning wallet, generated from Rust with
`uniffi-bindgen-react-native`.

## Connect an existing Lexe wallet

Use `LexeConnect` to request credentials through Lexe's approval screen, then
pass the approved `clientCredentials` to `LexeLniNode`. It supports encrypted
app callbacks, HTTPS POST delivery, and mailbox polling with cancellation.
The same protocol implementation is available in Rust as
`lni::lexe::LexeConnectSession`.

See [LexeConnect usage and lifecycle](../../docs/LEXE_CONNECT.md) for Rust and
React Native examples. Native libraries and the app must be rebuilt to use these
new bridge methods.

## Requirements

- React Native 0.75 or later with Hermes and the New Architecture enabled
- iOS 13.4 or newer with React Native 0.75, iOS 15.1 or newer from 0.76
- Android API 23 or newer with React Native 0.75, API 24 or newer from 0.76
- An app-writable directory for Lexe state

This is a native package, so it does not run in Expo Go. Expo apps must use a
development build or a prebuilt native project.

## Installation

```sh
npm install @sunnyln/lni @sunnyln/react-native-lni-lexe
```

For iOS, install the CocoaPods dependencies after adding the package:

```sh
cd ios && pod install
```

To install the package from a local LNI checkout while developing another app,
first build the native libraries for the platforms you use:

```sh
cd /path/to/lni/bindings/react-native-lexe
corepack yarn install --immutable
corepack yarn ubrn:ios
corepack yarn ubrn:android
corepack yarn build
```

Then return to the consuming app and pass npm the package directory:

```sh
cd /path/to/your-react-native-app
npm install /path/to/lni/bindings/react-native-lexe
```

Adjust the relative paths for your checkout layout. A published npm package
already contains the native libraries; only source-checkout development needs
the Rust, Xcode, and Android NDK build steps. Rebuild and reinstall the local
package whenever its Rust or generated native code changes.

## Usage

`LexeLniNode` implements the shared `LightningNode` and `OnchainPayments` interfaces from
`@sunnyln/lni`. Supply an app-writable directory; the package does not choose or
create a filesystem location.

```ts
import { LexeLniNode } from '@sunnyln/react-native-lni-lexe';

const node = new LexeLniNode({
  clientCredentials,
  dataDir: appWritableDataDirectory,
  network: 'mainnet',
});

const info = await node.getInfo();
const address = await node.getHumanBitcoinAddress();
const payment = await node.payInvoice({ invoice, timeoutSeconds: 60 });

node.close();

// address contains humanBitcoinAddress, lightningAddress, offer, and updatable.
// payment contains paymentHash, preimage, and feeMsats.
```

`payInvoice` and `payOffer` keep one request open for up to 30 seconds while the
Lexe node waits for the payment to finish. If the app is suspended or the network
changes in that time, the call can reject with an `LniError` whose `nwcCode` is
`PAYMENT_INDETERMINATE` even though the payment went through. Do not pay again
until `lookupInvoice({ paymentHash })` shows what happened to the first payment.
For an offer, pass the payment id from the error message as `search`. Lookups need
the `read_payments` scope.

The adapter accepts the shared LNI `number` fields and safely converts them to
the native binding's 64-bit `bigint` fields. Native response values outside
JavaScript's safe-integer range are rejected with `LniError` instead of being
silently rounded. Native UniFFI errors are also exposed as the consumer's
`@sunnyln/lni` `LniError` class.

The generated `LexeNode`, record factories, and native `bigint` API remain
available as lower-level exports from this package for applications that need
them.

For an Expo development-build application, create the directory in application
code and pass its path to the adapter. For example, ZapriteP2P should create
`Documents/lexe` with Expo FileSystem, construct `LexeLniNode` with that path,
and pass the node directly to `payLniLightningQuote`. Expo FileSystem is not a
dependency of this package.

Keep client credentials and returned payment preimages in secure app storage.
Do not include them in source control or production logs.

## RFC 9497 OPRF helpers

`oprfBlind` and `oprfFinalize` are the client side of the
[RFC 9497](https://www.rfc-editor.org/rfc/rfc9497.html) OPRF in base mode with
the ristretto255-SHA512 suite. They are independent of the Lexe wallet and need
no node or credentials.

```ts
import { oprfBlind, oprfFinalize } from '@sunnyln/react-native-lni-lexe';

const blinded = await oprfBlind(inputs); // ArrayBuffer[], up to 65535 bytes each
const evaluated = await evaluateOnServer(blinded.map((item) => item.blinded));
const outputs = await oprfFinalize(
  inputs.map((input, i) => ({
    input,
    blind: blinded[i].blind,
    evaluated: evaluated[i],
  }))
); // 64 bytes each, in order
```

To pass a `Uint8Array`, use `new Uint8Array(bytes).buffer`, which copies exactly
those bytes. `bytes.buffer` can be a larger buffer that `bytes` is only a view
of, and an `input` with extra bytes gives a wrong output rather than an error.

Never send, log or store `blind`: together with `blinded` it lets anyone test
guesses of the input. A malformed item rejects its whole batch with an
`OprfError` that carries the item's index in `error.inner.index`. Batches run on
a background thread and cannot be interrupted, so split large jobs into chunks.
Base mode does not prove which key the server used.

## Building the bindings

The npm package contains prebuilt Rust libraries, but those binaries are not
stored in Git. Maintainers can generate them from the repository root with:

```sh
cd bindings/react-native-lexe
yarn install
yarn ubrn:ios
yarn ubrn:android
yarn build
```

`yarn release:dry-run` rebuilds the iOS and Android libraries, runs the adapter
tests, lint, and type checking, links the React Native Android example for
`arm64-v8a`, verifies that both iOS libraries and all four Android ABIs are
present, and shows the contents of the npm package without publishing it.
Generated TypeScript and C++ bindings remain versioned so their changes can be
reviewed.

The scoped npm name is intentionally separate from the internal native identity.
`ubrn.config.yaml` pins that identity to `react-native-lni-lexe`, which generates
`NativeLniLexe`, `LniLexeModule`, the `lnilexe` C++ namespace, and the
`react-native-lni-lexe` Android shared library.

## Publishing

The package version is declared in `package.json` and is currently `0.2.28`.
GitHub Actions builds and publishes it
(`.github/workflows/build-react-native-lexe.yml`):

1. Bump `version` in `package.json` and merge the change. An npm version can
   only be published once.
2. Push a tag that names the version:

   ```sh
   git tag react-native-lni-lexe-v0.2.28
   git push origin react-native-lni-lexe-v0.2.28
   ```

3. The workflow builds the Android libraries on Linux and the iOS framework on
   macOS, checks that the regenerated bindings match the committed ones, runs
   the lint, type and unit checks, and packs the tarball.
4. The publish job waits in the `npm-publish` environment until a maintainer
   approves it. It then stages the tested tarball on npm with provenance and
   attaches it to a GitHub release.
5. A maintainer approves the staged version with 2FA, on the package's page on
   npmjs.com or with `npm stage list @sunnyln/react-native-lni-lexe` and
   `npm stage approve <stage-id>`. Only then can anyone install it.

npm accepts the upload through trusted publishing (GitHub OIDC), so the
repository stores no npm token. A maintainer sets this up once in the
package's npm settings: a trusted publisher with repository
`lightning-node-interface/lni`, workflow `build-react-native-lexe.yml` and
environment `npm-publish`, with "Allow npm publish" left off so the workflow
can only stage. Only tags matching `react-native-lni-lexe-v*` may deploy to
that environment. A version with a pre-release suffix, such as
`0.2.29-rc.1`, is published under the `next` dist-tag instead of `latest`.

Pull requests that touch the package or `crates/lni` run the same build and
checks without publishing.

To build the tarball on a Mac instead, for example to test it in an app
before tagging:

```sh
cd bindings/react-native-lexe
corepack yarn install --immutable
corepack yarn release:pack
```

`release:pack` creates `sunnyln-react-native-lni-lexe-0.2.28.tgz` in this
directory.

## License

MIT

### Authenticated credential inspection

`await node.getClientInfo()` calls Lexe's authenticated `client-info` API.
It returns `kind`, `clientPubkey`, `createdAtMs`, optional `expiresAtMs`,
`scopes`, `permissions`, and `effectivePermissions`. Timestamps are Unix
milliseconds; an absent expiry means the credential does not expire.

Use this API to validate an app-to-app credential before saving it: require
`client_credentials`, match the client public key and the exact requested
scopes, reject unexpected explicit permissions, and check expiry. Inspection
errors must fail closed. `getPermissions()` only describes the adapter's
supported operations; it is not proof of this credential's authorization.

This requires Lexe SDK 0.1.23 or newer and a rebuilt native application. Updating the
JavaScript package alone does not add the native method. No budget enforcement
or authenticated budget inspection is exposed by this bridge.

### On-chain payments

`LexeLniNode` implements LNI's `OnchainPayments` interface using Lexe SDK
`0.1.27` and its stable `pay_onchain_preflight` API. Preparation validates the
address/network, amount, fee preference, notes, and payment ID, then fetches
wallet-specific fee estimates. It requires network access and credentials
authorized to spend. It does **not** broadcast or reserve funds.

```ts
const transaction = await node.prepareOnchainTransaction({
  address: recipientAddress,
  amountSats: 10_000,
  fee: { type: 'speed', speed: 'normal' },
  // Optional: a fresh 64-character hex ID for this payment.
  idempotencyKey: paymentId,
});

// Estimated miner fee and total debit in integer satoshis:
const estimatedFeeSats = transaction.feeSats;
const estimatedTotalSats = transaction.totalAmountSats;
const recipientSats = transaction.recipientAmountSats;

// Persist transaction before sending; reuse it for retries.
const payment = await node.payOnchain(transaction);
// payment.feeSats is the actual fee after submission.
```

`feeSats` and `totalAmountSats` are estimates, not locked quotes. The recipient
receives `recipientAmountSats`, equal to the requested amount for sender-paid
fees. Prepared transactions still report `feeLimitSupported: false`. Ordinary
sends use Lexe's provider-determined fees; no override flag is needed.
Passing any `feeGuardrail` (including an empty one)
is rejected before sending, even if `dangerouslyDisableFeeGuardrail` is also set.
Supplying `feeSats` in the prepared object cannot enforce a cap. The actual fee
is returned after execution. Label displayed fees as estimates.

Refresh by preparing again with the same `idempotencyKey`, address, amount,
and note; change only the desired speed. Keep the ID when fetching estimates
for Slow / Medium / Fast. Preflight failures reject preparation without sending;
a missing fast estimate does not fall back to another priority. Lexe requires
normal priority to be affordable before returning even slow estimates. The
SDK's generic errors do not reliably distinguish insufficient funds from other
wallet, authorization, or node/version errors. See the
[preflight guide](../../docs/LEXE_ONCHAIN_PREFLIGHT.md) for details.

Supported speeds are `fast`, `normal`, and `slow`, mapped to Lexe's `high`,
`normal`, and `background` priorities. The default is `normal`. Recipient-paid
fees, `free`, confirmation targets, custom fee rates, and backend fee settings
are unsupported. `description` becomes a personal note visible only to the sender.

A generated payment ID is stored in `transaction.id` when no `idempotencyKey`
is provided. Persist and reuse the same prepared transaction after a timeout or
unknown outcome. Preparing again without the same ID creates a new payment.
Lexe returns the existing payment for repeated IDs, including failed payments.
Preflight rejects already-submitted IDs, so do not refresh before retrying a
send. Retry the persisted preparation directly, including older preparations
without fee fields. Rebuild native libraries to enable preflight; updating
JavaScript alone is insufficient.
Execution returns without waiting for confirmations, usually with state
`pending`; this is not confirmation that the transaction has settled.

Rust exposes the same flow through `LexeNode::prepare_onchain_transaction` and
`LexeNode::pay_onchain`. Use `pay_onchain_with_options` only when options are
needed; explicit `fee_guardrail` values are unsupported.

Across the shared LNI interface, omitted fee options use the adapter's provider
policy. Strike and Blink retain their default quote/estimate checks. Lexe uses
provider-determined fees. Applications requiring a fee check should pass an
explicit `feeGuardrail` and handle an unsupported error. Capability fields are
optional for older adapters; missing values mean unknown, not supported.

The ignored Rust test `lexe::lib::tests::test_pay_onchain_e2e` exercises a real
send. Run it only deliberately with `LEXE_ONCHAIN_SEND_CONFIRM=YES`,
`LEXE_CLIENT_CREDENTIALS`, `LEXE_ONCHAIN_ADDRESS`, `LEXE_ONCHAIN_AMOUNT_SATS`, and
`LEXE_ONCHAIN_IDEMPOTENCY_KEY` set. It uses mainnet and spends real funds.

API reference: [Lexe pay-onchain](https://docs.lexe.tech/cli/#pay-onchain).

### Exclusive Bitcoin receiving addresses

`getReceivingCapabilities()` queries the authenticated node. Check
`exclusiveAddresses` before enabling onchain receiving. The required **node**
version is v0.10.9 or later; the installed mobile app has its own version.

```ts
const capabilities = await node.getReceivingCapabilities();
if (!capabilities.exclusiveAddresses) {
  throw new Error(`Update Lexe node ${capabilities.nodeVersion} before receiving`);
}
const address = await node.getExclusiveAddress();
// Persist this address against its checkout/order and reuse it on refresh.
const firstCheck = await node.checkAddress(address);
const nextCheck = await node.checkAddress(address, firstCheck.syncedBlockHeight);
// nextCheck.receivedTxids identifies incoming transactions found by the check.
```

Each `getExclusiveAddress()` call allocates an address exclusive to that caller.
The wrapper does not cache addresses. Applications must retain an order's address
and periodically call `checkAddress` to sync incoming funds into the Lexe wallet.
The optional previous height is an unsigned 32-bit integer, including zero.
`LexeReceivingCapabilities` and `LexeAddressCheck` are exported wrapper types.

Receiving support is separate from credential authorization. Use
`getClientInfo()` to inspect the actual grant. Capability inspection needs read
info access; address allocation and the receive-only sync use receiving access.
These calls do not request spending permissions.

The native methods use the released
[Lexe Rust SDK v0.1.30](https://github.com/lexe-app/lexe-public/blob/lexe-sdk-rust-v0.1.30/lexe/src/wallet.rs)
through LNI's core Rust implementation. Generated TypeScript, FFI and C++ files
must be regenerated together after changing the Rust bridge. Consumers must
rebuild their Android/iOS native libraries and app before using these methods;
updating JavaScript alone does not update an installed app's native API.
