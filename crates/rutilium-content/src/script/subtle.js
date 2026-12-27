// `crypto.subtle` (Web Cryptography API), écrit en JavaScript par-dessus les
// primitives du moteur.
//
// Fonction appelée par le moteur avec (les octets sont des chaînes binaires,
// un caractère de code 0 à 255 par octet) :
//   cryptoDigest(fonction, données)            -> condensat, ou null ;
//   cryptoHmac(fonction, clé, données)         -> signature, ou null ;
//   cryptoEqual(a, b)                          -> égalité, sans arrêt précoce ;
//   cryptoAesGcm(chiffrer, clé, iv, données, donnéesAssociées)
//                                              -> résultat, ou null si l'opération échoue ;
//   cryptoPbkdf2(fonction, motDePasse, sel, itérations, longueur) -> octets, ou null ;
//   cryptoHkdf(fonction, clé, sel, info, longueur)                -> octets, ou null.
//
// Pris en charge : `digest` (SHA-1, SHA-256, SHA-384, SHA-512) ; HMAC
// (`generateKey`, `importKey`, `exportKey`, `sign`, `verify`) ; AES-GCM à clé
// de 128 ou 256 bits (`generateKey`, `importKey`, `exportKey`, `encrypt`,
// `decrypt`) ; PBKDF2 et HKDF (`importKey`, `deriveBits`, `deriveKey`) ;
// formats de clé `raw` et `jwk`.
//
// LIMITES CONNUES : pas de cryptographie à clé publique (RSA, ECDSA, ECDH,
// Ed25519), ni AES-CBC, AES-CTR, AES-KW ; AES-GCM seulement avec un vecteur
// de 12 octets et un sceau de 128 bits ; pas de `wrapKey` ni `unwrapKey` ;
// `crypto.subtle` existe aussi hors d'un contexte sûr ; une clé n'est pas
// clonable par `structuredClone`.
(function (cryptoDigest, cryptoHmac, cryptoEqual, cryptoAesGcm, cryptoPbkdf2, cryptoHkdf) {
  "use strict";
  const global = globalThis;
  const define = Object.defineProperty;
  const DOMException = global.DOMException;
  const fail = (name, message) => new DOMException(message, name);

  const toBinary = (bytes) => {
    let out = "";
    for (let i = 0; i < bytes.length; i += 8192) {
      out += String.fromCharCode.apply(null, bytes.subarray(i, i + 8192));
    }
    return out;
  };
  const fromBinary = (text) => {
    const bytes = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
    return bytes;
  };
  // Copie des octets d'un tampon ou d'une vue.
  const bytesOf = (source, what) => {
    if (source instanceof ArrayBuffer) return new Uint8Array(source.slice(0));
    if (ArrayBuffer.isView(source)) {
      return new Uint8Array(source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength));
    }
    throw new TypeError(what + ": a byte buffer is expected");
  };
  const base64url = (bytes) => global.btoa(toBinary(bytes)).replace(/\+/g, "-").replace(/\//g, "_")
    .replace(/=+$/, "");
  const fromBase64url = (text) => {
    try {
      return fromBinary(global.atob(String(text).replace(/-/g, "+").replace(/_/g, "/")));
    } catch {
      throw fail("DataError", "unreadable JWK key");
    }
  };

  const HASHES = { "SHA-1": 512, "SHA-256": 512, "SHA-384": 1024, "SHA-512": 1024 };
  const JWK_HMAC = { "SHA-1": "HS1", "SHA-256": "HS256", "SHA-384": "HS384", "SHA-512": "HS512" };
  const NAMES = ["HMAC", "AES-GCM", "PBKDF2", "HKDF", ...Object.keys(HASHES)];
  // Algorithme sous sa forme d'objet, au nom écrit comme la norme l'écrit.
  const normalize = (algorithm) => {
    const given = typeof algorithm === "string" ? { name: algorithm } : algorithm;
    if (given === null || typeof given !== "object" || given.name === undefined) {
      throw new TypeError("algorithm expected: a name or an object with `name`");
    }
    const wanted = String(given.name).toUpperCase();
    const name = NAMES.find((known) => known === wanted);
    if (name === undefined) throw fail("NotSupportedError", "algorithm not supported: " + given.name);
    return { ...given, name };
  };
  const hashOf = (algorithm) => {
    if (algorithm.hash === undefined) throw new TypeError("the algorithm must name its hash function");
    const hash = normalize(algorithm.hash).name;
    if (!(hash in HASHES)) throw fail("NotSupportedError", "fonction de hachage non prise en charge");
    return hash;
  };

  // ---- CryptoKey -----------------------------------------------------------------------
  const secrets = new WeakMap();
  let building = false;
  class CryptoKey {
    #type;
    #extractable;
    #algorithm;
    #usages;
    constructor(type, extractable, algorithm, usages) {
      if (!building) throw new TypeError("illegal constructor");
      this.#type = type;
      this.#extractable = extractable;
      this.#algorithm = Object.freeze(algorithm);
      this.#usages = Object.freeze([...usages]);
    }
    get type() { return this.#type; }
    get extractable() { return this.#extractable; }
    get algorithm() { return this.#algorithm; }
    get usages() { return this.#usages; }
  }
  define(CryptoKey.prototype, Symbol.toStringTag, { value: "CryptoKey", configurable: true });
  const USAGES = {
    HMAC: ["sign", "verify"],
    "AES-GCM": ["encrypt", "decrypt", "wrapKey", "unwrapKey"],
    PBKDF2: ["deriveKey", "deriveBits"],
    HKDF: ["deriveKey", "deriveBits"],
  };
  const makeKey = (bytes, algorithm, extractable, usages) => {
    const list = Array.from(usages ?? [], String);
    const allowed = USAGES[algorithm.name];
    if (list.some((usage) => !allowed.includes(usage))) {
      throw fail("SyntaxError", "key usage incompatible with " + algorithm.name);
    }
    if (list.length === 0) throw fail("SyntaxError", "a secret key must have at least one usage");
    building = true;
    let key;
    try {
      key = new CryptoKey("secret", Boolean(extractable), algorithm, [...new Set(list)]);
    } finally {
      building = false;
    }
    secrets.set(key, bytes);
    return key;
  };
  // Octets de `key`, après contrôle de son algorithme et de son usage.
  const secretOf = (key, name, usage) => {
    const bytes = secrets.get(key);
    if (bytes === undefined) throw new TypeError("a key (CryptoKey) is expected");
    if (key.algorithm.name !== name) {
      throw fail("InvalidAccessError", "this key is not a key for " + name);
    }
    if (!key.usages.includes(usage)) {
      throw fail("InvalidAccessError", "this key does not allow ' " + usage + "'");
    }
    return bytes;
  };
  // Algorithme enregistré dans une clé, et octets attendus.
  const keyAlgorithm = (algorithm, length) => {
    if (algorithm.name === "HMAC") {
      const hash = hashOf(algorithm);
      const bits = algorithm.length === undefined ? (length ?? HASHES[hash]) : Number(algorithm.length);
      if (!(bits > 0)) throw fail("DataError", "invalid HMAC key length");
      return { name: "HMAC", hash: { name: hash }, length: bits };
    }
    if (algorithm.name === "AES-GCM") {
      const bits = length ?? Number(algorithm.length);
      if (bits === 192) throw fail("NotSupportedError", "AES with a 192-bit key is not supported");
      if (bits !== 128 && bits !== 256) throw fail("DataError", "an AES key is 128 or 256 bits long");
      return { name: "AES-GCM", length: bits };
    }
    if (algorithm.name === "PBKDF2" || algorithm.name === "HKDF") return { name: algorithm.name };
    throw fail("NotSupportedError", algorithm.name + " has no key");
  };

  // ---- Opérations ------------------------------------------------------------------------
  const derive = (algorithm, baseKey, length) => {
    const bytes = Math.floor(length / 8);
    if (!(length > 0) || length % 8 !== 0) throw fail("OperationError", "invalid length to derive");
    const hash = hashOf(algorithm);
    let out;
    if (algorithm.name === "PBKDF2") {
      const iterations = Number(algorithm.iterations);
      if (!(iterations >= 1)) throw fail("OperationError", "invalid iteration count");
      out = cryptoPbkdf2(hash, toBinary(baseKey), toBinary(bytesOf(algorithm.salt, "sel")), iterations, bytes);
    } else {
      out = cryptoHkdf(hash, toBinary(baseKey), toBinary(bytesOf(algorithm.salt, "sel")),
        toBinary(bytesOf(algorithm.info, "info")), bytes);
    }
    if (out === null) throw fail("OperationError", "derivation refused");
    return fromBinary(out);
  };
  // Chaque méthode rend une promesse : une faute devient un rejet.
  const promised = (work) => new Promise((resolve) => resolve(work()));

  class SubtleCrypto {
    constructor() {
      if (!building) throw new TypeError("illegal constructor");
    }
    digest(algorithm, data) {
      return promised(() => {
        const name = normalize(algorithm).name;
        if (!(name in HASHES)) throw fail("NotSupportedError", name + " is not a hash function");
        return fromBinary(cryptoDigest(name, toBinary(bytesOf(data, "digest")))).buffer;
      });
    }
    generateKey(algorithm, extractable, usages) {
      return promised(() => {
        const wanted = normalize(algorithm);
        if (wanted.name === "PBKDF2" || wanted.name === "HKDF") {
          throw fail("NotSupportedError", wanted.name + " does not generate a key");
        }
        const stored = keyAlgorithm(wanted);
        const bytes = global.crypto.getRandomValues(new Uint8Array(Math.ceil(stored.length / 8)));
        return makeKey(bytes, stored, extractable, usages);
      });
    }
    importKey(format, keyData, algorithm, extractable, usages) {
      return promised(() => {
        const wanted = normalize(algorithm);
        let bytes;
        if (format === "raw") {
          bytes = bytesOf(keyData, "importKey");
        } else if (format === "jwk") {
          if (keyData === null || typeof keyData !== "object" || keyData.kty !== "oct") {
            throw fail("DataError", "JWK key expected, of type 'oct'");
          }
          if (wanted.name !== "HMAC" && wanted.name !== "AES-GCM") {
            throw fail("NotSupportedError", "JWK format not supported for " + wanted.name);
          }
          bytes = fromBase64url(keyData.k);
        } else {
          throw fail("NotSupportedError", "key format not supported: " + format);
        }
        if (wanted.name === "PBKDF2" || wanted.name === "HKDF") {
          if (extractable) throw fail("SyntaxError", "a key for " + wanted.name + " is not extractable");
          return makeKey(bytes, { name: wanted.name }, false, usages);
        }
        if (bytes.length === 0) throw fail("DataError", "empty key");
        return makeKey(bytes, keyAlgorithm(wanted, bytes.length * 8), extractable, usages);
      });
    }
    exportKey(format, key) {
      return promised(() => {
        const bytes = secrets.get(key);
        if (bytes === undefined) throw new TypeError("a key (CryptoKey) is expected");
        if (!key.extractable) throw fail("InvalidAccessError", "this key is not extractable");
        if (format === "raw") return bytes.slice().buffer;
        if (format !== "jwk") throw fail("NotSupportedError", "key format not supported: " + format);
        const alg = key.algorithm.name === "HMAC"
          ? JWK_HMAC[key.algorithm.hash.name]
          : "A" + key.algorithm.length + "GCM";
        return { kty: "oct", k: base64url(bytes), alg, ext: true, key_ops: [...key.usages] };
      });
    }
    sign(algorithm, key, data) {
      return promised(() => {
        const wanted = normalize(algorithm);
        if (wanted.name !== "HMAC") throw fail("NotSupportedError", wanted.name + " does not sign");
        const secret = secretOf(key, "HMAC", "sign");
        const mac = cryptoHmac(key.algorithm.hash.name, toBinary(secret), toBinary(bytesOf(data, "sign")));
        return fromBinary(mac).buffer;
      });
    }
    verify(algorithm, key, signature, data) {
      return promised(() => {
        const wanted = normalize(algorithm);
        if (wanted.name !== "HMAC") throw fail("NotSupportedError", wanted.name + " does not verify");
        const secret = secretOf(key, "HMAC", "verify");
        const mac = cryptoHmac(key.algorithm.hash.name, toBinary(secret), toBinary(bytesOf(data, "verify")));
        return cryptoEqual(mac, toBinary(bytesOf(signature, "verify")));
      });
    }
    #cipher(encrypting, algorithm, key, data) {
      const wanted = normalize(algorithm);
      if (wanted.name !== "AES-GCM") throw fail("NotSupportedError", wanted.name + " does not encrypt");
      const secret = secretOf(key, "AES-GCM", encrypting ? "encrypt" : "decrypt");
      const iv = bytesOf(wanted.iv, "iv");
      if (wanted.tagLength !== undefined && Number(wanted.tagLength) !== 128) {
        throw fail("NotSupportedError", "only a 128-bit tag is supported");
      }
      if (iv.length !== 12) throw fail("NotSupportedError", "only a 12-byte vector is supported");
      const aad = wanted.additionalData === undefined ? new Uint8Array(0) : bytesOf(wanted.additionalData, "aad");
      const out = cryptoAesGcm(encrypting, toBinary(secret), toBinary(iv),
        toBinary(bytesOf(data, encrypting ? "encrypt" : "decrypt")), toBinary(aad));
      if (out === null) throw fail("OperationError", encrypting ? "encryption refused" : "decryption refused");
      return fromBinary(out).buffer;
    }
    encrypt(algorithm, key, data) {
      return promised(() => this.#cipher(true, algorithm, key, data));
    }
    decrypt(algorithm, key, data) {
      return promised(() => this.#cipher(false, algorithm, key, data));
    }
    deriveBits(algorithm, baseKey, length) {
      return promised(() => {
        const wanted = normalize(algorithm);
        if (wanted.name !== "PBKDF2" && wanted.name !== "HKDF") {
          throw fail("NotSupportedError", wanted.name + " does not derive");
        }
        return derive(wanted, secretOf(baseKey, wanted.name, "deriveBits"), Number(length)).buffer;
      });
    }
    deriveKey(algorithm, baseKey, derivedKeyAlgorithm, extractable, usages) {
      return promised(() => {
        const wanted = normalize(algorithm);
        if (wanted.name !== "PBKDF2" && wanted.name !== "HKDF") {
          throw fail("NotSupportedError", wanted.name + " does not derive");
        }
        const stored = keyAlgorithm(normalize(derivedKeyAlgorithm));
        if (stored.length === undefined) throw fail("NotSupportedError", "derived key without a length");
        const bytes = derive(wanted, secretOf(baseKey, wanted.name, "deriveKey"), stored.length);
        return makeKey(bytes, stored, extractable, usages);
      });
    }
  }
  define(SubtleCrypto.prototype, Symbol.toStringTag, { value: "SubtleCrypto", configurable: true });
  building = true;
  const subtle = new SubtleCrypto();
  building = false;
  define(global.crypto, "subtle", { value: subtle, enumerable: true, configurable: true });
  for (const [name, value] of [["CryptoKey", CryptoKey], ["SubtleCrypto", SubtleCrypto]]) {
    define(global, name, { value, writable: true, enumerable: false, configurable: true });
  }
})
