/**
 * Browser stand-in for the Node `crypto` module in the API documentation bundle.
 *
 * The only importer is `form-data` (through the code snippet generator), which calls
 * `randomBytes(n).toString('hex')` to build multipart boundaries. The usual `crypto-browserify`
 * polyfill would also ship `elliptic`, which has an unfixed security advisory, for signature
 * functions nothing here calls.
 *
 * If a dependency starts using another function of `crypto`, add it here.
 */

/**
 * Returns random bytes from the Web Crypto API.
 *
 * @param {number} size - number of bytes, at most 65536 (limit of `getRandomValues`)
 * @returns {Buffer} a Buffer, so that `toString('hex')` works as it does in Node
 */
function randomBytes(size) {
  // `Buffer` is injected by webpack's ProvidePlugin
  return Buffer.from(globalThis.crypto.getRandomValues(new Uint8Array(size)));
}

module.exports = { randomBytes };
