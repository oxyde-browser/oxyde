// Prélude des pages : API du web écrites en JavaScript (URL Standard, Fetch,
// HTML Standard, DOM Standard). Le script rend une fabrique, appelée avec
// les opérations que seul le moteur sait faire :
//   parseUrl(texte, base)        -> composants de l'adresse, ou null ;
//   changeUrl(href, rang, valeur) -> composants après modification, ou null ;
//   observe, disconnect, takeRecords -> observateurs de mutation ;
//   locationHref()               -> adresse courante du document ;
//   navigate(nature, valeur)     -> demande de navigation à l'embarqueur ;
//   focusedElement()             -> élément qui a le focus, ou null ;
//   randomBytes(n)               -> tableau de n octets aléatoires (source du système) ;
//   fireTrusted(cible, événement) -> distribue un événement du navigateur (`isTrusted`) ;
//   encodingName(étiquette)      -> nom de l'encodage désigné, ou null ;
//   callerWindow()               -> fenêtre d'où est appelée la fonction en cours ;
//   foreign(op, context, …)      -> what may be done with a window of another origin, named by the
//                                   number of its browsing context (see `frames.rs`) ;
//   decodeBytes(nom, octets, strict) -> texte décodé (`octets` : une chaîne, un
//                                   caractère par octet), ou null si `strict` et invalide.
//   scrollToFragment()           -> scrolls to the element that the address names ;
//   scrollWindow(x, y)           -> scrolls the window there.
// Elle rend les fonctions que le moteur appelle en retour (`traverse`, `key`).
// Les composants sont, dans l'ordre : href, protocol, username, password,
// host, hostname, port, pathname, search, hash, origin.
//
// LIMITES CONNUES : `structuredClone` ne transfère que les `ArrayBuffer` et
// les `MessagePort`, et rend un `Blob` tel quel au lieu de le copier ; `matchMedia` ne comprend
// que les largeurs, les hauteurs et `prefers-color-scheme`.
(function (parseUrl, changeUrl, observe, disconnect, takeRecords, locationHref, navigate, focusedElement, randomBytes,
  fireTrusted, encodingName, decodeBytes, callerWindow, foreign, scrollToFragment, scrollWindow) {
  "use strict";
  const global = globalThis;
  const define = Object.defineProperty;
  const expose = (name, value) => {
    define(global, name, { value, writable: true, enumerable: false, configurable: true });
  };
  const tag = (ctor, name) => {
    define(ctor.prototype, Symbol.toStringTag, { value: name, configurable: true });
  };

  // ---- DOMException --------------------------------------------------------------------
  const exceptionCodes = {
    IndexSizeError: 1, HierarchyRequestError: 3, WrongDocumentError: 4,
    InvalidCharacterError: 5, NoModificationAllowedError: 7, NotFoundError: 8,
    NotSupportedError: 9, InUseAttributeError: 10, InvalidStateError: 11,
    SyntaxError: 12, InvalidModificationError: 13, NamespaceError: 14,
    InvalidAccessError: 15, TypeMismatchError: 17, SecurityError: 18,
    NetworkError: 19, AbortError: 20, URLMismatchError: 21, QuotaExceededError: 22,
    TimeoutError: 23, InvalidNodeTypeError: 24, DataCloneError: 25,
  };
  class DOMException extends Error {
    #name;
    constructor(message = "", name = "Error") {
      super(String(message));
      this.#name = String(name);
    }
    get name() { return this.#name; }
    get code() { return exceptionCodes[this.#name] ?? 0; }
  }
  tag(DOMException, "DOMException");
  expose("DOMException", DOMException);

  // ---- application/x-www-form-urlencoded ------------------------------------------------
  // Décodage tolérant des `%XX` : une séquence invalide reste telle quelle.
  function percentDecode(text) {
    try {
      return decodeURIComponent(text);
    } catch {
      return text.replace(/(?:%[0-9A-Fa-f]{2})+/g, (run) => {
        try { return decodeURIComponent(run); } catch { return run; }
      });
    }
  }
  function parseForm(text) {
    const list = [];
    for (const piece of text.split("&")) {
      if (piece === "") continue;
      const cut = piece.indexOf("=");
      const name = cut < 0 ? piece : piece.slice(0, cut);
      const value = cut < 0 ? "" : piece.slice(cut + 1);
      list.push([
        percentDecode(name.replace(/\+/g, " ")),
        percentDecode(value.replace(/\+/g, " ")),
      ]);
    }
    return list;
  }
  function formEncode(text) {
    return encodeURIComponent(text)
      .replace(/%20/g, "+")
      .replace(/[!'()~]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase());
  }
  function serializeForm(list) {
    return list.map(([name, value]) => formEncode(name) + "=" + formEncode(value)).join("&");
  }

  // ---- URLSearchParams ---------------------------------------------------------------------
  // Paramètres liés à une URL : fonction qui y reporte chaque modification.
  const owners = new WeakMap();
  class URLSearchParams {
    #list = [];
    constructor(init = "") {
      if (init === null || init === undefined) return;
      if (typeof init === "object" || typeof init === "function") {
        if (typeof init[Symbol.iterator] === "function") {
          for (const pair of init) {
            const items = [...pair];
            if (items.length !== 2) {
              throw new TypeError("URLSearchParams: each entry must be a pair");
            }
            this.#list.push([String(items[0]), String(items[1])]);
          }
        } else {
          for (const key of Object.keys(init)) this.#list.push([key, String(init[key])]);
        }
      } else {
        const text = String(init);
        this.#list = parseForm(text.startsWith("?") ? text.slice(1) : text);
      }
    }
    #update() {
      const report = owners.get(this);
      if (report) report(serializeForm(this.#list));
    }
    // Remplace le contenu sans prévenir l'URL liée (elle vient de changer).
    static #reset(params, text) { params.#list = parseForm(text); }
    static reset(params, text) { URLSearchParams.#reset(params, text); }
    get size() { return this.#list.length; }
    append(name, value) {
      this.#list.push([String(name), String(value)]);
      this.#update();
    }
    delete(name, value) {
      const wanted = String(name);
      const exact = value === undefined ? undefined : String(value);
      this.#list = this.#list.filter(
        ([n, v]) => !(n === wanted && (exact === undefined || v === exact)),
      );
      this.#update();
    }
    get(name) {
      const wanted = String(name);
      const found = this.#list.find(([n]) => n === wanted);
      return found ? found[1] : null;
    }
    getAll(name) {
      const wanted = String(name);
      return this.#list.filter(([n]) => n === wanted).map(([, v]) => v);
    }
    has(name, value) {
      const wanted = String(name);
      const exact = value === undefined ? undefined : String(value);
      return this.#list.some(([n, v]) => n === wanted && (exact === undefined || v === exact));
    }
    set(name, value) {
      const wanted = String(name);
      const text = String(value);
      const first = this.#list.findIndex(([n]) => n === wanted);
      if (first < 0) {
        this.#list.push([wanted, text]);
      } else {
        this.#list[first][1] = text;
        this.#list = this.#list.filter(([n], index) => n !== wanted || index === first);
      }
      this.#update();
    }
    sort() {
      // Tri stable par nom, en unités de code UTF-16.
      this.#list.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
      this.#update();
    }
    // Le parcours suit la liste telle qu'elle est à chaque pas : une
    // suppression ou un ajout en cours de route se voit.
    forEach(callback, thisArg) {
      if (typeof callback !== "function") throw new TypeError("forEach: a function is expected");
      for (let i = 0; i < this.#list.length; i++) {
        const [name, value] = this.#list[i];
        callback.call(thisArg, value, name, this);
      }
    }
    *entries() { for (let i = 0; i < this.#list.length; i++) yield [...this.#list[i]]; }
    *keys() { for (let i = 0; i < this.#list.length; i++) yield this.#list[i][0]; }
    *values() { for (let i = 0; i < this.#list.length; i++) yield this.#list[i][1]; }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return serializeForm(this.#list); }
  }
  const resetParams = URLSearchParams.reset;
  delete URLSearchParams.reset;
  tag(URLSearchParams, "URLSearchParams");
  expose("URLSearchParams", URLSearchParams);

  // ---- URL -------------------------------------------------------------------------------------
  const HREF = 0, PROTOCOL = 1, USERNAME = 2, PASSWORD = 3, HOST = 4, HOSTNAME = 5,
    PORT = 6, PATHNAME = 7, SEARCH = 8, HASH = 9, ORIGIN = 10;
  const optional = (base) => (base === undefined ? undefined : String(base));
  class URL {
    #parts;
    #params = null;
    constructor(url, base) {
      if (arguments.length === 0) throw new TypeError("URL: an address is required");
      const parts = parseUrl(String(url), optional(base));
      if (parts === null) throw new TypeError("invalid URL: " + String(url));
      this.#parts = parts;
    }
    static canParse(url, base) {
      return parseUrl(String(url), optional(base)) !== null;
    }
    static parse(url, base) {
      return URL.canParse(url, base) ? new URL(url, base) : null;
    }
    #change(rank, value) {
      const parts = changeUrl(this.#parts[HREF], rank, String(value));
      if (parts === null) return;
      this.#parts = parts;
      if (this.#params !== null) resetParams(this.#params, parts[SEARCH].slice(1));
    }
    get href() { return this.#parts[HREF]; }
    set href(value) {
      const parts = parseUrl(String(value));
      if (parts === null) throw new TypeError("invalid URL: " + String(value));
      this.#parts = parts;
      if (this.#params !== null) resetParams(this.#params, parts[SEARCH].slice(1));
    }
    get origin() { return this.#parts[ORIGIN]; }
    get protocol() { return this.#parts[PROTOCOL]; }
    set protocol(value) { this.#change(PROTOCOL, value); }
    get username() { return this.#parts[USERNAME]; }
    set username(value) { this.#change(USERNAME, value); }
    get password() { return this.#parts[PASSWORD]; }
    set password(value) { this.#change(PASSWORD, value); }
    get host() { return this.#parts[HOST]; }
    set host(value) { this.#change(HOST, value); }
    get hostname() { return this.#parts[HOSTNAME]; }
    set hostname(value) { this.#change(HOSTNAME, value); }
    get port() { return this.#parts[PORT]; }
    set port(value) { this.#change(PORT, value); }
    get pathname() { return this.#parts[PATHNAME]; }
    set pathname(value) { this.#change(PATHNAME, value); }
    get search() { return this.#parts[SEARCH]; }
    set search(value) { this.#change(SEARCH, value); }
    get hash() { return this.#parts[HASH]; }
    set hash(value) { this.#change(HASH, value); }
    get searchParams() {
      if (this.#params === null) {
        this.#params = new URLSearchParams(this.#parts[SEARCH]);
        owners.set(this.#params, (text) => {
          const parts = changeUrl(this.#parts[HREF], SEARCH, text);
          if (parts !== null) this.#parts = parts;
        });
      }
      return this.#params;
    }
    toString() { return this.#parts[HREF]; }
    toJSON() { return this.#parts[HREF]; }
  }
  tag(URL, "URL");
  expose("URL", URL);

  // ---- Headers -----------------------------------------------------------------------------------
  const tokenPattern = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
  class Headers {
    #list = [];
    constructor(init) {
      if (init === undefined || init === null) return;
      if (typeof init !== "object" && typeof init !== "function") {
        throw new TypeError("Headers: an object or a list of pairs is expected");
      }
      if (typeof init[Symbol.iterator] === "function") {
        for (const pair of init) {
          const items = [...pair];
          if (items.length !== 2) throw new TypeError("Headers: each entry must be a pair");
          this.append(items[0], items[1]);
        }
      } else {
        for (const key of Object.keys(init)) this.append(key, init[key]);
      }
    }
    static #name(name) {
      const text = String(name);
      if (!tokenPattern.test(text)) throw new TypeError("invalid header name: ' " + text + "'");
      return text.toLowerCase();
    }
    static #value(value) {
      const text = String(value).replace(/^[\t\n\r ]+|[\t\n\r ]+$/g, "");
      if (/[\0\r\n]/.test(text)) throw new TypeError("invalid header value");
      return text;
    }
    append(name, value) {
      this.#list.push([Headers.#name(name), Headers.#value(value)]);
    }
    delete(name) {
      const wanted = Headers.#name(name);
      this.#list = this.#list.filter(([n]) => n !== wanted);
    }
    get(name) {
      const wanted = Headers.#name(name);
      const values = this.#list.filter(([n]) => n === wanted).map(([, v]) => v);
      return values.length > 0 ? values.join(", ") : null;
    }
    getSetCookie() {
      return this.#list.filter(([n]) => n === "set-cookie").map(([, v]) => v);
    }
    has(name) {
      const wanted = Headers.#name(name);
      return this.#list.some(([n]) => n === wanted);
    }
    set(name, value) {
      const wanted = Headers.#name(name);
      const text = Headers.#value(value);
      this.#list = this.#list.filter(([n]) => n !== wanted);
      this.#list.push([wanted, text]);
    }
    // Triés par nom, les valeurs d'un même nom réunies (sauf `set-cookie`).
    #sorted() {
      const names = [...new Set(this.#list.map(([n]) => n))].sort();
      const out = [];
      for (const name of names) {
        if (name === "set-cookie") {
          for (const value of this.getSetCookie()) out.push([name, value]);
        } else {
          out.push([name, this.get(name)]);
        }
      }
      return out;
    }
    forEach(callback, thisArg) {
      for (const [name, value] of this.#sorted()) callback.call(thisArg, value, name, this);
    }
    *entries() { yield* this.#sorted(); }
    *keys() { for (const [name] of this.#sorted()) yield name; }
    *values() { for (const [, value] of this.#sorted()) yield value; }
    [Symbol.iterator]() { return this.entries(); }
  }
  tag(Headers, "Headers");
  expose("Headers", Headers);

  // ---- MutationObserver (DOM Standard §4.3) -------------------------------------------------------
  class MutationObserver {
    #callback;
    constructor(callback) {
      if (typeof callback !== "function") {
        throw new TypeError("MutationObserver: a callback function is expected");
      }
      this.#callback = callback;
    }
    observe(target, options = {}) {
      observe(this, this.#callback, target, options);
    }
    disconnect() {
      disconnect(this);
    }
    takeRecords() {
      return takeRecords(this);
    }
  }
  tag(MutationObserver, "MutationObserver");
  expose("MutationObserver", MutationObserver);

  // ---- Microtâches, erreurs, temps libre ------------------------------------------------------------
  const resolved = Promise.resolve();
  const then = Promise.prototype.then;
  const consoleError = console.error.bind(console);
  // « Signaler l'exception » (HTML Standard §8.1.4.6) : un `ErrorEvent`
  // annulable sur la fenêtre, puis la console si personne ne l'annule.
  // `text` : description déjà mise en forme par le moteur.
  let reporting = false;
  function reportException(error, text) {
    let message = text;
    if (message === undefined) {
      try {
        message = String(error);
      } catch (failure) {
        message = "exception without a description";
      }
    }
    let handled = false;
    // Une exception levée pendant le signalement ne relance pas d'événement.
    if (!reporting) {
      reporting = true;
      try {
        const event = new global.ErrorEvent("error", {
          message: "Uncaught " + message.split("\n")[0], filename: locationHref(),
          lineno: 0, colno: 0, error, cancelable: true,
        });
        handled = !fireTrusted(global, event);
      } catch (failure) {
        handled = false;
      } finally {
        reporting = false;
      }
    }
    if (!handled) consoleError("Uncaught exception: " + message);
  }
  function reportError(error) {
    if (arguments.length === 0) throw new TypeError("reportError: an argument is expected");
    reportException(error);
  }
  expose("reportError", reportError);
  expose("queueMicrotask", function queueMicrotask(callback) {
    if (typeof callback !== "function") {
      throw new TypeError("queueMicrotask: a function is expected");
    }
    then.call(resolved, () => {
      try {
        callback();
      } catch (error) {
        reportError(error);
      }
    });
  });
  const startTimer = setTimeout;
  const stopTimer = clearTimeout;
  expose("requestIdleCallback", function requestIdleCallback(callback) {
    return startTimer(() => callback({ didTimeout: false, timeRemaining: () => 50 }), 1);
  });
  expose("cancelIdleCallback", function cancelIdleCallback(handle) {
    stopTimer(handle);
  });

  // ---- Base64 (HTML Standard §8.3) -----------------------------------------------------------------------
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  function invalidCharacter(what) {
    return new DOMException(what, "InvalidCharacterError");
  }
  expose("btoa", function btoa(data) {
    const text = String(data);
    let out = "";
    for (let i = 0; i < text.length; i += 3) {
      const codes = [text.charCodeAt(i), text.charCodeAt(i + 1), text.charCodeAt(i + 2)];
      for (const code of codes) {
        if (code > 255) throw invalidCharacter("btoa: character outside the Latin-1 range");
      }
      const [a, b, c] = codes;
      out += alphabet[a >> 2];
      out += alphabet[((a & 3) << 4) | (b >> 4 || 0)];
      out += i + 1 < text.length ? alphabet[((b & 15) << 2) | (c >> 6 || 0)] : "=";
      out += i + 2 < text.length ? alphabet[c & 63] : "=";
    }
    return out;
  });
  expose("atob", function atob(data) {
    let text = String(data).replace(/[\t\n\f\r ]/g, "");
    if (text.length % 4 === 0) text = text.replace(/={1,2}$/, "");
    if (text.length % 4 === 1 || /[^A-Za-z0-9+/]/.test(text)) {
      throw invalidCharacter("atob: the string is not valid base64");
    }
    let out = "";
    let buffer = 0;
    let bits = 0;
    for (const char of text) {
      buffer = (buffer << 6) | alphabet.indexOf(char);
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        out += String.fromCharCode((buffer >> bits) & 255);
      }
    }
    return out;
  });

  // ---- TextEncoder et TextDecoder (Encoding Standard, UTF-8 seulement) -----------------------------------------
  function utf8Bytes(text) {
    const bytes = [];
    for (const char of text) {
      const code = char.codePointAt(0);
      if (code < 0x80) {
        bytes.push(code);
      } else if (code < 0x800) {
        bytes.push(0xc0 | (code >> 6), 0x80 | (code & 63));
      } else if (code < 0x10000) {
        bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
      } else {
        bytes.push(
          0xf0 | (code >> 18),
          0x80 | ((code >> 12) & 63),
          0x80 | ((code >> 6) & 63),
          0x80 | (code & 63),
        );
      }
    }
    return bytes;
  }
  class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(input = "") { return new Uint8Array(utf8Bytes(String(input))); }
    encodeInto(source, destination) {
      let read = 0;
      let written = 0;
      for (const char of String(source)) {
        const bytes = utf8Bytes(char);
        if (written + bytes.length > destination.length) break;
        for (const byte of bytes) destination[written++] = byte;
        read += char.length;
      }
      return { read, written };
    }
  }
  tag(TextEncoder, "TextEncoder");
  expose("TextEncoder", TextEncoder);

  function bytesOf(input) {
    if (input === undefined) return new Uint8Array(0);
    if (input instanceof ArrayBuffer) return new Uint8Array(input);
    if (ArrayBuffer.isView(input)) {
      return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    }
    throw new TypeError("TextDecoder.decode: a byte buffer is expected");
  }
  // Marque d'ordre d'octets des encodages qui en ont une.
  const BOMS = { "UTF-8": "\xef\xbb\xbf", "UTF-16LE": "\xff\xfe", "UTF-16BE": "\xfe\xff" };
  class TextDecoder {
    #fatal;
    #ignoreBOM;
    #name;
    // Octets d'un flux pas encore décodés (une chaîne, un caractère par
    // octet), et début de flux déjà passé.
    #pending = "";
    #started = false;
    // ISO-2022-JP garde un état d'un caractère au suivant : son flux est
    // redécodé depuis le début, et seul le texte nouveau est rendu.
    #emitted = 0;
    constructor(label = "utf-8", options = {}) {
      const name = encodingName(String(label));
      if (name === null) {
        throw new RangeError("TextDecoder: encoding not supported: " + String(label));
      }
      this.#name = name;
      this.#fatal = Boolean(options && options.fatal);
      this.#ignoreBOM = Boolean(options && options.ignoreBOM);
    }
    get encoding() { return this.#name.toLowerCase(); }
    get fatal() { return this.#fatal; }
    get ignoreBOM() { return this.#ignoreBOM; }
    #reset() {
      this.#pending = "";
      this.#started = false;
      this.#emitted = 0;
    }
    // Le moteur décode ; ici, la marque d'ordre d'octets et les octets d'un
    // caractère coupé entre deux morceaux d'un flux, gardés pour la suite.
    decode(input = undefined, options = undefined) {
      const stream = Boolean(options?.stream);
      const bytes = bytesOf(input);
      const parts = [];
      for (let i = 0; i < bytes.length; i++) parts.push(String.fromCharCode(bytes[i]));
      let data = this.#pending + parts.join("");
      const bom = BOMS[this.#name];
      if (bom !== undefined && !this.#started) {
        // Une marque peut arriver en plusieurs morceaux.
        if (stream && data.length < bom.length && bom.startsWith(data)) {
          this.#pending = data;
          return "";
        }
        this.#started = true;
        if (!this.#ignoreBOM && data.startsWith(bom)) data = data.slice(bom.length);
      }
      const result = decodeBytes(this.#name, data, this.#fatal, stream);
      if (result === null) {
        this.#reset();
        throw new TypeError("TextDecoder: invalid byte sequence in " + this.#name);
      }
      if (!stream) {
        const fresh = result.slice(this.#emitted);
        this.#reset();
        return fresh;
      }
      // Premier caractère : le nombre d'octets de fin qui attendent la suite.
      const text = result.slice(1);
      const fresh = text.slice(this.#emitted);
      if (this.#name === "ISO-2022-JP") {
        this.#pending = data;
        this.#emitted = text.length;
      } else {
        this.#pending = data.slice(data.length - result.charCodeAt(0));
      }
      return fresh;
    }
  }
  tag(TextDecoder, "TextDecoder");
  expose("TextDecoder", TextDecoder);

  // ---- StaticRange (DOM Standard §5.4) ----------------------------------------------------------------------------
  {
    const ranges = new WeakMap();
    const boundary = (init, name) => {
      const node = init[name + "Container"];
      const offset = init[name + "Offset"];
      if (node === undefined || offset === undefined) {
        throw new TypeError("StaticRange: " + name + "Container and " + name + "Offset are required");
      }
      if (node === null || typeof node !== "object" || typeof node.nodeType !== "number") {
        throw new TypeError("StaticRange: a node is expected");
      }
      // Ni DOCTYPE ni attribut.
      if (node.nodeType === 10 || node.nodeType === 2) {
        throw new DOMException("this node cannot bound a range", "InvalidNodeTypeError");
      }
      return [node, Number(offset) >>> 0];
    };
    class StaticRange {
      constructor(init) {
        if (init === null || typeof init !== "object") {
          throw new TypeError("StaticRange: a dictionary is expected");
        }
        const [endContainer, endOffset] = boundary(init, "end");
        const [startContainer, startOffset] = boundary(init, "start");
        ranges.set(this, { startContainer, startOffset, endContainer, endOffset });
      }
      get startContainer() { return ranges.get(this).startContainer; }
      get startOffset() { return ranges.get(this).startOffset; }
      get endContainer() { return ranges.get(this).endContainer; }
      get endOffset() { return ranges.get(this).endOffset; }
      get collapsed() {
        const range = ranges.get(this);
        return range.startContainer === range.endContainer && range.startOffset === range.endOffset;
      }
    }
    tag(StaticRange, "StaticRange");
    expose("StaticRange", StaticRange);
  }
  // Les méthodes de ChildNode et de ParentNode ne masquent pas les variables
  // d'un gestionnaire en attribut (`with`).
  if (global.Node !== undefined) {
    const hidden = Object.create(null);
    for (const name of ["before", "after", "replaceWith", "remove", "prepend", "append",
      "replaceChildren", "moveBefore", "slot"]) hidden[name] = true;
    define(global.Node.prototype, Symbol.unscopables, { value: hidden, configurable: true });
  }

  // ---- AbortController et AbortSignal (DOM Standard §3) -----------------------------------------------------------
  const EventTargetBase = EventTarget;
  const EventCtor = Event;
  // État d'un signal : `algorithms` s'exécutent à l'abandon, avant
  // l'événement ; un signal `dependent` (rendu par `any()`) suit ses
  // `sources`, qui le tiennent dans leurs `dependents`.
  // LIMITE : ces liens sont forts ; un signal dépendant n'est lâché par ses
  // sources qu'à son abandon.
  const signals = new WeakMap();
  const signalKey = {};
  const signalState = (signal) => {
    const state = signals.get(signal);
    if (state === undefined) throw new TypeError("an AbortSignal is expected");
    return state;
  };
  class AbortSignal extends EventTargetBase {
    constructor(key) {
      if (key !== signalKey) throw new TypeError("AbortSignal: illegal constructor");
      super();
      signals.set(this, {
        aborted: false, reason: undefined, algorithms: new Set(),
        dependent: false, sources: new Set(), dependents: new Set(),
      });
    }
    get aborted() { return signalState(this).aborted; }
    get reason() { return signalState(this).reason; }
    throwIfAborted() {
      const state = signalState(this);
      if (state.aborted) throw state.reason;
    }
    static abort(reason) {
      const signal = new AbortSignal(signalKey);
      const state = signals.get(signal);
      state.aborted = true;
      state.reason = abortReason(reason);
      return signal;
    }
    static timeout(milliseconds) {
      const signal = new AbortSignal(signalKey);
      startTimer(() => {
        abortSignal(signal, new DOMException("the timeout has elapsed", "TimeoutError"));
      }, milliseconds);
      return signal;
    }
    static any(list) {
      const sources = Array.from(list);
      for (const source of sources) signalState(source);
      const signal = new AbortSignal(signalKey);
      const state = signals.get(signal);
      state.dependent = true;
      for (const source of sources) {
        if (source.aborted) {
          state.aborted = true;
          state.reason = source.reason;
          return signal;
        }
      }
      const follow = (source) => {
        state.sources.add(source);
        signals.get(source).dependents.add(signal);
      };
      for (const source of sources) {
        const other = signals.get(source);
        // Un signal dépendant est suivi par ses propres sources.
        if (other.dependent) other.sources.forEach(follow);
        else follow(source);
      }
      return signal;
    }
  }
  const abortReason = (reason) => (reason === undefined
    ? new DOMException("the operation was aborted", "AbortError")
    : reason);
  // Algorithmes d'abandon, puis événement `abort`.
  function runAbortSteps(signal) {
    const state = signals.get(signal);
    const algorithms = [...state.algorithms];
    state.algorithms.clear();
    for (const algorithm of algorithms) algorithm();
    for (const source of state.sources) signals.get(source).dependents.delete(signal);
    state.sources.clear();
    fireTrusted(signal, new EventCtor("abort"));
  }
  function abortSignal(signal, reason) {
    const state = signals.get(signal);
    if (state.aborted) return;
    state.aborted = true;
    state.reason = abortReason(reason);
    // Les signaux dépendants sont marqués avant tout écouteur, puis
    // préviennent dans l'ordre, après leur source.
    const followers = [];
    for (const dependent of state.dependents) {
      const other = signals.get(dependent);
      if (other.aborted) continue;
      other.aborted = true;
      other.reason = state.reason;
      followers.push(dependent);
    }
    state.dependents.clear();
    runAbortSteps(signal);
    for (const dependent of followers) runAbortSteps(dependent);
  }
  const addAbortAlgorithm = (signal, algorithm) => {
    const state = signalState(signal);
    if (!state.aborted) state.algorithms.add(algorithm);
  };
  const removeAbortAlgorithm = (signal, algorithm) => {
    signalState(signal).algorithms.delete(algorithm);
  };
  // Option `signal` de `addEventListener` : l'écouteur est retiré à
  // l'abandon du signal ; un signal déjà abandonné n'en pose aucun.
  {
    const proto = EventTargetBase.prototype;
    const nativeAdd = proto.addEventListener;
    const nativeRemove = proto.removeEventListener;
    define(proto, "addEventListener", {
      value: function addEventListener(type, callback, options) {
        if (arguments.length < 2 || options === null || typeof options !== "object") {
          return nativeAdd.apply(this, arguments);
        }
        const init = { capture: Boolean(options.capture), once: Boolean(options.once) };
        const passive = options.passive;
        if (passive !== undefined) init.passive = Boolean(passive);
        const signal = options.signal;
        if (signal === undefined) return nativeAdd.call(this, type, callback, init);
        if (signalState(signal).aborted) return undefined;
        nativeAdd.call(this, type, callback, init);
        if (callback !== null && callback !== undefined) {
          addAbortAlgorithm(signal, () => nativeRemove.call(this, type, callback, init.capture));
        }
        return undefined;
      },
      writable: true, enumerable: true, configurable: true,
    });
    // La fenêtre répond par les mêmes fonctions.
    for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) {
      if (Object.getOwnPropertyDescriptor(global, name)?.configurable !== true) continue;
      if (Object.getPrototypeOf(global)?.[name] === proto[name]) delete global[name];
      else define(global, name, { value: proto[name], writable: true, enumerable: true, configurable: true });
    }
  }
  class AbortController {
    #signal = new AbortSignal(signalKey);
    get signal() { return this.#signal; }
    abort(reason) { abortSignal(this.#signal, reason); }
  }
  tag(AbortSignal, "AbortSignal");
  tag(AbortController, "AbortController");
  expose("AbortSignal", AbortSignal);
  expose("AbortController", AbortController);

  // ---- structuredClone (HTML Standard §2.7) ---------------------------------------------------------------------------
  // Les valeurs peuvent venir d'un autre royaume (cadre, worker) : leur
  // nature se lit à leur étiquette, pas à `instanceof`, et la copie est
  // toujours faite d'objets de ce royaume-ci.
  const brandOf = (value) => Object.prototype.toString.call(value).slice(8, -1);
  const VIEWS = new Set(["Int8Array", "Uint8Array", "Uint8ClampedArray", "Int16Array", "Uint16Array",
    "Int32Array", "Uint32Array", "Float32Array", "Float64Array", "BigInt64Array", "BigUint64Array"]);
  const ERRORS = new Set(["Error", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError",
    "URIError"]);
  const copyBuffer = (buffer) => {
    const bytes = new Uint8Array(buffer);
    const copy = new ArrayBuffer(bytes.length);
    new Uint8Array(copy).set(bytes);
    return copy;
  };
  function cloneValue(value, seen) {
    if (value === null || (typeof value !== "object" && typeof value !== "function")) {
      if (typeof value === "symbol") {
        throw new DOMException("a symbol cannot be cloned", "DataCloneError");
      }
      return value;
    }
    if (typeof value === "function") {
      throw new DOMException("a function cannot be cloned", "DataCloneError");
    }
    if (seen.has(value)) return seen.get(value);
    const brand = brandOf(value);
    let copy;
    if (brand === "Date") {
      copy = new Date(Date.prototype.getTime.call(value));
      seen.set(value, copy);
    } else if (brand === "RegExp") {
      copy = new RegExp(value.source, value.flags);
      seen.set(value, copy);
    } else if (brand === "Map") {
      copy = new Map();
      seen.set(value, copy);
      Map.prototype.forEach.call(value, (item, key) => {
        copy.set(cloneValue(key, seen), cloneValue(item, seen));
      });
    } else if (brand === "Set") {
      copy = new Set();
      seen.set(value, copy);
      Set.prototype.forEach.call(value, (item) => {
        copy.add(cloneValue(item, seen));
      });
    } else if (brand === "ArrayBuffer") {
      copy = copyBuffer(value);
      seen.set(value, copy);
    } else if (ArrayBuffer.isView(value)) {
      // Le tampon est cloné une fois, même vu par plusieurs tableaux.
      const buffer = cloneValue(value.buffer, seen);
      copy = brand === "DataView"
        ? new DataView(buffer, value.byteOffset, value.byteLength)
        : new (VIEWS.has(brand) ? global[brand] : Uint8Array)(buffer, value.byteOffset, value.length);
      seen.set(value, copy);
    } else if (brand === "Error" || brand === "DOMException") {
      const name = String(value.name);
      copy = brand === "DOMException"
        ? new DOMException(String(value.message), name)
        : new (ERRORS.has(name) ? global[name] : Error)(String(value.message));
      seen.set(value, copy);
    } else if (brand === "Boolean" || brand === "Number" || brand === "String" || brand === "BigInt") {
      copy = Object(value.valueOf());
      seen.set(value, copy);
    } else if (Array.isArray(value)) {
      copy = [];
      seen.set(value, copy);
      for (let i = 0; i < value.length; i++) {
        if (i in value) copy[i] = cloneValue(value[i], seen);
      }
      copy.length = value.length;
    } else if (typeof value.nodeType === "number") {
      throw new DOMException("a DOM node cannot be cloned", "DataCloneError");
    } else if (brand === "Blob" || brand === "File") {
      // Immuable : l'objet lui-même tient lieu de copie.
      copy = value;
      seen.set(value, copy);
    } else if (brand === "Object") {
      copy = {};
      seen.set(value, copy);
      for (const key of Object.keys(value)) copy[key] = cloneValue(value[key], seen);
    } else {
      throw new DOMException("a ' " + brand + " ' object cannot be cloned", "DataCloneError");
    }
    return copy;
  }
  expose("structuredClone", function structuredClone(value, options = undefined) {
    if (arguments.length < 1) throw new TypeError("structuredClone: a value is required");
    const seen = new Map();
    const list = options === undefined || options === null ? undefined : options.transfer;
    const transferred = [];
    if (list !== undefined && list !== null) {
      for (const item of list) {
        const brand = item === null || typeof item !== "object" ? "" : brandOf(item);
        if ((brand !== "ArrayBuffer" && brand !== "MessagePort") || seen.has(item)) {
          throw new DOMException("this object cannot be transferred", "DataCloneError");
        }
        if (brand === "ArrayBuffer") {
          // La copie reçoit le contenu une fois le message cloné : c'est
          // alors seulement qu'un tampon détaché (avant, ou par un accesseur
          // du message) fait échouer le transfert.
          const target = new ArrayBuffer(item.detached ? 0 : item.byteLength);
          seen.set(item, target);
          transferred.push([item, target]);
        } else {
          // Un port vit dans la machine de la page : il change de mains
          // tel quel.
          seen.set(item, item);
        }
      }
    }
    const copy = cloneValue(value, seen);
    for (const [buffer, target] of transferred) {
      if (buffer.detached || buffer.byteLength !== target.byteLength) {
        throw new DOMException("this buffer is detached", "DataCloneError");
      }
    }
    for (const [buffer, target] of transferred) {
      new Uint8Array(target).set(new Uint8Array(buffer));
      ArrayBuffer.prototype.transfer.call(buffer);
    }
    return copy;
  });

  // ---- Événements d'interface (UI Events) ---------------------------------------------------------------------------------
  // Fabrique une interface d'événement : chaque membre de `defaults` devient
  // un attribut en lecture seule, initialisé depuis le dictionnaire reçu et
  // converti au type de sa valeur par défaut.
  // Par interface : fixe les champs d'un événement déjà construit (pour
  // les anciennes méthodes `init…Event`).
  const eventSetters = new Map();
  function eventInterface(name, Base, defaults) {
    const data = new WeakMap();
    const keys = Object.keys(defaults);
    const Interface = {
      [name]: class extends Base {
        constructor(type, init = {}) {
          super(type, init);
          const values = {};
          for (const key of keys) {
            const given = init === null || init === undefined ? undefined : init[key];
            const fallback = defaults[key];
            // `view` : une fenêtre, ou rien.
            if (key === "view" && given !== undefined && given !== null
              && (typeof given !== "object" || given.window !== given)) {
              throw new TypeError(name + ": 'view' must be a window");
            }
            if (given === undefined) values[key] = fallback;
            else if (typeof fallback === "boolean") values[key] = Boolean(given);
            else if (typeof fallback === "number") values[key] = Number(given);
            else if (typeof fallback === "string") values[key] = String(given);
            else values[key] = given;
          }
          data.set(this, values);
        }
      },
    }[name];
    for (const key of keys) {
      define(Interface.prototype, key, {
        get() { return data.get(this)[key]; },
        enumerable: true,
        configurable: true,
      });
    }
    eventSetters.set(name, (event, values) => {
      const own = data.get(event);
      if (own === undefined) return;
      for (const key of keys) {
        if (key in values) own[key] = values[key];
      }
    });
    tag(Interface, name);
    expose(name, Interface);
    return Interface;
  }
  // Ancienne méthode `method(type, bubbles, cancelable, …fields)` de
  // l'interface `name` : sans effet pendant la distribution.
  const legacyInit = (name, method, fields) => {
    define(global[name].prototype, method, {
      value: { [method](type, bubbles, cancelable, ...rest) {
        if (arguments.length === 0) throw new TypeError(method + ": the type is expected");
        if (this.eventPhase !== 0) return;
        this.initEvent(type, bubbles, cancelable);
        const values = {};
        fields.forEach(([key, convert], index) => { values[key] = convert(rest[index]); });
        for (const setter of [eventSetters.get("UIEvent"), eventSetters.get(name)]) setter(this, values);
      } }[method],
      writable: true, enumerable: true, configurable: true,
    });
  };
  const asView = (value) => (value === undefined ? null : value);
  const asLong = (value) => Number(value) | 0;
  const asText = (value) => (value === undefined ? "" : String(value));
  const modifiers = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  const UIEvent = eventInterface("UIEvent", EventCtor, { view: null, detail: 0 });
  const MouseEvent = eventInterface("MouseEvent", UIEvent, {
    screenX: 0, screenY: 0, clientX: 0, clientY: 0, ...modifiers,
    button: 0, buttons: 0, relatedTarget: null, movementX: 0, movementY: 0, pseudoTarget: null,
  });
  // Position dans la page : celle dans la fenêtre, plus le défilement.
  for (const [name, source, scroll] of [["pageX", "clientX", "scrollX"],
    ["pageY", "clientY", "scrollY"]]) {
    define(MouseEvent.prototype, name, {
      get() { return this[source] + (Number(global[scroll]) || 0); },
      enumerable: true,
      configurable: true,
    });
  }
  // `offsetX`, `offsetY` : position dans la boîte de marge intérieure de la
  // cible pendant la distribution ; hors d'elle, celle de la page.
  for (const [name, client, page, side, border] of [
    ["offsetX", "clientX", "pageX", "left", "clientLeft"],
    ["offsetY", "clientY", "pageY", "top", "clientTop"]]) {
    define(MouseEvent.prototype, name, {
      get() {
        const target = this.target;
        if (this.eventPhase === 0 || target === null || target.nodeType !== 1) return this[page];
        return this[client] - target.getBoundingClientRect()[side] - (target[border] || 0);
      },
      enumerable: true,
      configurable: true,
    });
  }
  for (const [alias, source] of [["x", "clientX"], ["y", "clientY"]]) {
    define(MouseEvent.prototype, alias, {
      get() { return this[source]; },
      enumerable: true,
      configurable: true,
    });
  }
  eventInterface("PointerEvent", MouseEvent, {
    pointerId: 0, width: 1, height: 1, pressure: 0, pointerType: "", isPrimary: false,
  });
  const WheelEvent = eventInterface("WheelEvent", MouseEvent, {
    deltaX: 0, deltaY: 0, deltaZ: 0, deltaMode: 0,
  });
  // Anciens attributs : 120 par cran de molette, de signe opposé.
  for (const [name, source] of [["wheelDeltaX", "deltaX"], ["wheelDeltaY", "deltaY"],
    ["wheelDelta", "deltaY"]]) {
    define(WheelEvent.prototype, name, {
      get() { return Math.round(-this[source] * 1.2) || 0; },
      enumerable: true,
      configurable: true,
    });
  }
  eventInterface("KeyboardEvent", UIEvent, {
    key: "", code: "", location: 0, repeat: false, isComposing: false, ...modifiers,
    keyCode: 0, charCode: 0, which: 0,
  });
  legacyInit("UIEvent", "initUIEvent", [["view", asView], ["detail", asLong]]);
  legacyInit("MouseEvent", "initMouseEvent", [
    ["view", asView], ["detail", asLong], ["screenX", asLong], ["screenY", asLong],
    ["clientX", asLong], ["clientY", asLong], ["ctrlKey", Boolean], ["altKey", Boolean],
    ["shiftKey", Boolean], ["metaKey", Boolean], ["button", asLong],
    ["relatedTarget", asView],
  ]);
  legacyInit("KeyboardEvent", "initKeyboardEvent", [
    ["view", asView], ["key", asText], ["location", asLong], ["ctrlKey", Boolean],
    ["altKey", Boolean], ["shiftKey", Boolean], ["metaKey", Boolean],
  ]);
  eventInterface("InputEvent", UIEvent, { data: null, inputType: "", isComposing: false });
  eventInterface("FocusEvent", UIEvent, { relatedTarget: null });
  eventInterface("ProgressEvent", EventCtor, { lengthComputable: false, loaded: 0, total: 0 });
  eventInterface("ErrorEvent", EventCtor, {
    message: "", filename: "", lineno: 0, colno: 0, error: undefined,
  });
  eventInterface("PopStateEvent", EventCtor, { state: null });
  eventInterface("PromiseRejectionEvent", EventCtor, { promise: undefined, reason: undefined });
  eventInterface("SubmitEvent", EventCtor, { submitter: null });
  eventInterface("HashChangeEvent", EventCtor, { oldURL: "", newURL: "" });
  eventInterface("CompositionEvent", UIEvent, { data: "" });
  legacyInit("CompositionEvent", "initCompositionEvent", [["view", asView], ["data", asText]]);
  eventInterface("TextEvent", UIEvent, { data: "" });
  eventInterface("BeforeUnloadEvent", EventCtor, { returnValue: "" });
  eventInterface("DragEvent", MouseEvent, { dataTransfer: null });
  // Points de contact (Touch Events) : `Touch`, `TouchList`, `TouchEvent`.
  const touchListKey = {};
  class Touch {
    constructor(init) {
      if (init === null || typeof init !== "object"
        || init.identifier === undefined || init.target === undefined) {
        throw new TypeError("Touch: `identifier` and `target` are required");
      }
      const number = (name, fallback) => (init[name] === undefined ? fallback : Number(init[name]));
      const fields = {
        identifier: Math.trunc(Number(init.identifier)) || 0, target: init.target,
        clientX: number("clientX", 0), clientY: number("clientY", 0),
        screenX: number("screenX", 0), screenY: number("screenY", 0),
        pageX: number("pageX", 0), pageY: number("pageY", 0),
        radiusX: number("radiusX", 0), radiusY: number("radiusY", 0),
        rotationAngle: number("rotationAngle", 0), force: number("force", 0),
      };
      for (const [name, value] of Object.entries(fields)) {
        define(this, name, { value, enumerable: true, configurable: true });
      }
    }
  }
  tag(Touch, "Touch");
  expose("Touch", Touch);
  class TouchList {
    constructor(key) {
      if (key !== touchListKey) throw new TypeError("TouchList: illegal constructor");
    }
    item(index) { return this[Math.trunc(Number(index)) || 0] ?? null; }
    [Symbol.iterator]() { return Array.prototype[Symbol.iterator].call(this); }
  }
  tag(TouchList, "TouchList");
  expose("TouchList", TouchList);
  const touchList = (touches) => {
    const list = new TouchList(touchListKey);
    Array.from(touches ?? []).forEach((touch, index) => {
      define(list, index, { value: touch, enumerable: true, configurable: true });
    });
    define(list, "length", { value: touches?.length ?? 0, configurable: true });
    return list;
  };
  {
    const data = new WeakMap();
    const lists = ["touches", "targetTouches", "changedTouches"];
    class TouchEvent extends UIEvent {
      constructor(type, init = {}) {
        super(type, init);
        const state = {};
        for (const name of lists) {
          const given = init?.[name];
          state[name] = given instanceof TouchList ? given : touchList(given);
        }
        for (const name of Object.keys(modifiers)) state[name] = Boolean(init?.[name]);
        data.set(this, state);
      }
    }
    for (const name of [...lists, ...Object.keys(modifiers)]) {
      define(TouchEvent.prototype, name, {
        get() { return data.get(this)[name]; }, enumerable: true, configurable: true,
      });
    }
    tag(TouchEvent, "TouchEvent");
    expose("TouchEvent", TouchEvent);
  }
  // Points de contact en cours, par identifiant.
  const activeTouches = new Map();

  // `document.createEvent(interface)` : un événement à initialiser ensuite.
  const legacyEvents = {
    event: "Event", events: "Event", htmlevents: "Event", customevent: "CustomEvent",
    uievent: "UIEvent", uievents: "UIEvent", mouseevent: "MouseEvent",
    mouseevents: "MouseEvent", keyboardevent: "KeyboardEvent", focusevent: "FocusEvent",
    beforeunloadevent: "BeforeUnloadEvent", compositionevent: "CompositionEvent",
    dragevent: "DragEvent", hashchangeevent: "HashChangeEvent", messageevent: "MessageEvent",
    storageevent: "StorageEvent", svgevents: "Event", textevent: "TextEvent",
    devicemotionevent: "DeviceMotionEvent",
    deviceorientationevent: "DeviceOrientationEvent",
  };
  define(Document.prototype, "createEvent", {
    value: function createEvent(kind) {
      const name = legacyEvents[String(kind).toLowerCase()];
      if (name === undefined || typeof global[name] !== "function") {
        throw new DOMException("unknown event interface: " + String(kind), "NotSupportedError");
      }
      return new global[name]("");
    },
    writable: true,
    configurable: true,
  });

  // ---- Éléments créés par constructeur, sérialisation -------------------------------------------------------------------------
  expose("Image", function Image(width, height) {
    if (!new.target) throw new TypeError("Image must be called with 'new'");
    const image = document.createElement("img");
    if (width !== undefined) image.setAttribute("width", String(width));
    if (height !== undefined) image.setAttribute("height", String(height));
    return image;
  });
  expose("Option", function Option(text, value) {
    if (!new.target) throw new TypeError("Option must be called with 'new'");
    const option = document.createElement("option");
    if (text !== undefined) option.textContent = String(text);
    if (value !== undefined) option.setAttribute("value", String(value));
    return option;
  });
  class XMLSerializer {
    serializeToString(node) {
      if (node === null || typeof node !== "object" || typeof node.nodeType !== "number") {
        throw new TypeError("XMLSerializer.serializeToString: a node is expected");
      }
      const one = (item) => {
        switch (item.nodeType) {
          case 1: return item.outerHTML;
          case 3: return item.data.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
          case 8: return "<!--" + item.data + "-->";
          case 10: return "<!DOCTYPE " + item.name + ">";
          default: return Array.from(item.childNodes, one).join("");
        }
      };
      return one(node);
    }
  }
  tag(XMLSerializer, "XMLSerializer");
  expose("XMLSerializer", XMLSerializer);

  // ---- Fenêtre, écran, navigateur --------------------------------------------------------------------------------------------------
  const lazy = (target, name, get) => define(target, name, { get, enumerable: true, configurable: true });
  const screen = {};
  for (const [name, source] of [["width", "innerWidth"], ["height", "innerHeight"],
    ["availWidth", "innerWidth"], ["availHeight", "innerHeight"]]) {
    lazy(screen, name, () => global[source]);
  }
  screen.colorDepth = 24;
  screen.pixelDepth = 24;
  expose("screen", screen);
  expose("devicePixelRatio", 1);
  Object.assign(navigator, {
    onLine: true, platform: "Win32", vendor: "", cookieEnabled: true,
    hardwareConcurrency: 1, maxTouchPoints: 0,
    appCodeName: "Mozilla", appName: "Netscape", product: "Gecko", productSub: "20030107",
    vendorSub: "", doNotTrack: null, pdfViewerEnabled: false, webdriver: false,
    appVersion: navigator.userAgent.replace(/^Mozilla\//, ""),
    // Ni modules d'extension ni Java.
    plugins: Object.assign([], { item: () => null, namedItem: () => null, refresh() {} }),
    mimeTypes: Object.assign([], { item: () => null, namedItem: () => null }),
    javaEnabled() { return false; },
    sendBeacon(url, data) {
      try {
        fetch(url, data === undefined || data === null ? { method: "POST" } : { method: "POST", body: data });
        return true;
      } catch {
        return false;
      }
    },
  });
  if (typeof console.table !== "function") console.table = console.log;

  // ---- matchMedia (CSSOM View) ----------------------------------------------------------------------------------------------------------
  function featureMatches(feature) {
    const match = /^\(\s*([a-z-]+)\s*(?::\s*([^)]+?)\s*)?\)$/.exec(feature);
    if (match === null) return false;
    const [, name, value] = match;
    const pixels = value === undefined ? NaN : parseFloat(value) * (/(?:em|rem)$/.test(value) ? 16 : 1);
    switch (name) {
      case "min-width": return global.innerWidth >= pixels;
      case "max-width": return global.innerWidth <= pixels;
      case "min-height": return global.innerHeight >= pixels;
      case "max-height": return global.innerHeight <= pixels;
      case "width": return global.innerWidth === pixels;
      case "height": return global.innerHeight === pixels;
      case "orientation":
        return (global.innerWidth >= global.innerHeight ? "landscape" : "portrait") === value;
      case "prefers-color-scheme": return value === "light";
      case "prefers-reduced-motion": return value === "no-preference";
      case "hover": return value === "hover";
      case "pointer": return value === "fine";
      default: return false;
    }
  }
  function queryMatches(query) {
    return query.split(",").some((alternative) => {
      let text = alternative.trim().toLowerCase();
      let negate = false;
      if (text.startsWith("not ")) {
        negate = true;
        text = text.slice(4).trim();
      } else if (text.startsWith("only ")) {
        text = text.slice(5).trim();
      }
      const result = text.split(/\s+and\s+/).every((part) => {
        if (part === "all" || part === "screen" || part === "") return true;
        if (part === "print" || part === "speech") return false;
        return featureMatches(part);
      });
      return negate ? !result : result;
    });
  }
  class MediaQueryList extends EventTargetBase {
    #media;
    constructor(key, media) {
      if (key !== signalKey) throw new TypeError("MediaQueryList: illegal constructor");
      super();
      this.#media = media;
    }
    get media() { return this.#media; }
    get matches() { return queryMatches(this.#media); }
    addListener(callback) { this.addEventListener("change", callback); }
    removeListener(callback) { this.removeEventListener("change", callback); }
  }
  tag(MediaQueryList, "MediaQueryList");
  expose("MediaQueryList", MediaQueryList);
  expose("matchMedia", function matchMedia(query) {
    return new MediaQueryList(signalKey, String(query));
  });

  // ---- performance (User Timing, simplifié) ------------------------------------------------------------------------------------------------
  const entries = [];
  const timeOrigin = Date.now() - performance.now();
  // `performance.navigation` (Navigation Timing Level 1, kept for old
  // scripts). LIMIT: every load counts as a plain navigation, never a
  // reload or a move in the history.
  class PerformanceNavigation {
    get type() { return 0; }
    get redirectCount() { return 0; }
    toJSON() { return { type: 0, redirectCount: 0 }; }
  }
  for (const [name, value] of [["TYPE_NAVIGATE", 0], ["TYPE_RELOAD", 1], ["TYPE_BACK_FORWARD", 2],
    ["TYPE_RESERVED", 255]]) {
    define(PerformanceNavigation, name, { value, enumerable: true });
    define(PerformanceNavigation.prototype, name, { value, enumerable: true });
  }
  tag(PerformanceNavigation, "PerformanceNavigation");
  expose("PerformanceNavigation", PerformanceNavigation);
  Object.assign(performance, {
    timeOrigin,
    navigation: new PerformanceNavigation(),
    // LIMITE : les étapes du chargement ne sont pas mesurées ; toutes valent
    // l'instant de départ.
    timing: Object.fromEntries(["navigationStart", "unloadEventStart", "unloadEventEnd", "redirectStart",
      "redirectEnd", "fetchStart", "domainLookupStart", "domainLookupEnd", "connectStart", "connectEnd",
      "secureConnectionStart", "requestStart", "responseStart", "responseEnd", "domLoading",
      "domInteractive", "domContentLoadedEventStart", "domContentLoadedEventEnd", "domComplete",
      "loadEventStart", "loadEventEnd"].map((name) => [name, Math.round(timeOrigin)])),
    mark(name, options) {
      const given = options !== null && typeof options === "object" ? options : {};
      const startTime = given.startTime === undefined ? performance.now() : Number(given.startTime);
      if (!(startTime >= 0)) throw new TypeError("performance.mark: startTime must be positive");
      const detail = given.detail === undefined ? null : structuredClone(given.detail);
      const entry = { name: String(name), entryType: "mark", startTime, duration: 0, detail };
      entries.push(entry);
      return entry;
    },
    measure(name, start, end) {
      // Deuxième forme (User Timing 3) : `measure(nom, { start, end, duration, detail })`.
      // Une borne y est un instant en millisecondes ou le nom d'une marque.
      if (start !== null && typeof start === "object"
        && ["start", "end", "duration", "detail"].some((key) => start[key] !== undefined)) {
        const given = start;
        if (end !== undefined) throw new TypeError("performance.measure: options and an end mark at the same time");
        if (given.start === undefined && given.end === undefined) {
          throw new TypeError("performance.measure: neither start nor end");
        }
        if (given.start !== undefined && given.end !== undefined && given.duration !== undefined) {
          throw new TypeError("performance.measure: start, end and duration at the same time");
        }
        const instant = (bound) => {
          if (typeof bound === "number") {
            if (!(bound >= 0)) throw new TypeError("performance.measure: negative time");
            return bound;
          }
          const found = entries.findLast((e) => e.entryType === "mark" && e.name === String(bound));
          if (found !== undefined) return found.startTime;
          if (String(bound) in performance.timing) return performance.timing[String(bound)] - Math.round(timeOrigin);
          throw new DOMException("unknown mark: " + String(bound), "SyntaxError");
        };
        const duration = given.duration === undefined ? undefined : Number(given.duration);
        let endTime;
        if (given.end !== undefined) endTime = instant(given.end);
        else if (given.start !== undefined && duration !== undefined) endTime = instant(given.start) + duration;
        else endTime = performance.now();
        let startTime;
        if (given.start !== undefined) startTime = instant(given.start);
        else if (duration !== undefined) startTime = endTime - duration;
        else startTime = 0;
        const entry = {
          name: String(name), entryType: "measure", startTime, duration: endTime - startTime,
          detail: given.detail === undefined ? null : structuredClone(given.detail),
        };
        entries.push(entry);
        return entry;
      }
      const at = (mark, fallback) => {
        if (mark === undefined) return fallback;
        const found = entries.findLast((e) => e.entryType === "mark" && e.name === String(mark));
        if (found === undefined) {
          // Un instant de `performance.timing` vaut aussi : compté depuis l'origine.
          if (String(mark) in performance.timing) return performance.timing[String(mark)] - Math.round(timeOrigin);
          throw new DOMException("unknown mark: " + String(mark), "SyntaxError");
        }
        return found.startTime;
      };
      // Un objet sans aucune option ne désigne pas de marque de départ.
      const startTime = at(start !== null && typeof start === "object" ? undefined : start, 0);
      const entry = {
        name: String(name), entryType: "measure", startTime,
        duration: at(end, performance.now()) - startTime, detail: null,
      };
      entries.push(entry);
      return entry;
    },
    getEntries() { return entries.slice(); },
    getEntriesByType(type) { return entries.filter((e) => e.entryType === type); },
    getEntriesByName(name, type) {
      return entries.filter((e) => e.name === name && (type === undefined || e.entryType === type));
    },
    clearMarks(name) {
      for (let i = entries.length - 1; i >= 0; i--) {
        if (entries[i].entryType === "mark" && (name === undefined || entries[i].name === name)) {
          entries.splice(i, 1);
        }
      }
    },
    clearMeasures(name) {
      for (let i = entries.length - 1; i >= 0; i--) {
        if (entries[i].entryType === "measure" && (name === undefined || entries[i].name === name)) {
          entries.splice(i, 1);
        }
      }
    },
  });

  // ---- location (HTML Standard §7.2.4) ----------------------------------------------------------------------------------------------------
  const here = () => parseUrl(locationHref());
  const fireLater = (event) => startTimer(() => global.dispatchEvent(event), 0);
  // Changement de fragment : même document, événement `hashchange`.
  function setHash(value) {
    const before = locationHref();
    const parts = changeUrl(before, HASH, String(value));
    if (parts === null || parts[HREF] === before) return;
    toFragment(parts[HREF], false);
  }
  // The place of the window goes with the entry that is left.
  const keepPlace = () => {
    sessionEntries[position].place = [global.scrollX, global.scrollY];
  };
  // Goes to `href`, an address of this document that differs by its fragment at
  // most: no page is loaded, the window scrolls to the element it names.
  function toFragment(href, replace) {
    const before = locationHref();
    if (href !== before) {
      const entry = { state: null, url: href };
      if (replace) {
        sessionEntries[position] = entry;
      } else {
        keepPlace();
        sessionEntries.length = position + 1;
        sessionEntries.push(entry);
        position++;
      }
      navigate(replace ? "replaceState" : "pushState", href);
      fireLater(new global.HashChangeEvent("hashchange", { oldURL: before, newURL: href }));
    }
    scrollToFragment();
  }
  const locationObject = {
    assign(url) { navigate("assign", String(url)); },
    replace(url) { navigate("replace", String(url)); },
    reload() { navigate("reload"); },
    toString() { return locationHref(); },
  };
  for (const [name, rank] of [["href", HREF], ["protocol", PROTOCOL], ["host", HOST],
    ["hostname", HOSTNAME], ["port", PORT], ["pathname", PATHNAME], ["search", SEARCH],
    ["hash", HASH], ["origin", ORIGIN]]) {
    define(locationObject, name, {
      get() { return here()[rank]; },
      set(value) {
        if (rank === ORIGIN) return;
        if (rank === HASH) {
          setHash(value);
        } else if (rank === HREF) {
          navigate("assign", String(value));
        } else {
          const parts = changeUrl(locationHref(), rank, String(value));
          if (parts !== null) navigate("assign", parts[HREF]);
        }
      },
      enumerable: true,
      configurable: false,
    });
  }
  // `location = address` navigates, as `location.href = address` does.
  define(global, "location", {
    get() { return locationObject; },
    set(value) { navigate("assign", String(value)); },
    enumerable: true,
    configurable: false,
  });
  define(Document.prototype, "location", {
    // Un document sans fenêtre (`createHTMLDocument`, `new Document()`) n'a pas d'adresse.
    get() { return this === global.document ? locationObject : null; },
    set(value) { if (this === global.document) navigate("assign", String(value)); },
    enumerable: true,
    configurable: true,
  });

  // ---- history (HTML Standard §7.2.5) -------------------------------------------------------------------------------------------------------
  // Entrées de ce document : celle du chargement, puis celles de `pushState`.
  const sessionEntries = [{ state: null, url: locationHref() }];
  let position = 0;
  function changeState(state, url, replace) {
    const current = locationHref();
    let next = current;
    if (url !== undefined && url !== null) {
      const parts = parseUrl(String(url), current);
      if (parts === null || parts[ORIGIN] !== here()[ORIGIN]) {
        throw new DOMException(
          "history: the address must stay within the origin of the document",
          "SecurityError",
        );
      }
      next = parts[HREF];
    }
    const entry = { state: cloneValue(state, new Map()), url: next };
    if (replace) {
      sessionEntries[position] = entry;
    } else {
      keepPlace();
      sessionEntries.length = position + 1;
      sessionEntries.push(entry);
      position++;
    }
    navigate(replace ? "replaceState" : "pushState", next);
  }
  const historyObject = {
    get length() { return sessionEntries.length; },
    get state() { return sessionEntries[position].state; },
    scrollRestoration: "auto",
    pushState(state, unused, url) { changeState(state, url, false); },
    replaceState(state, unused, url) { changeState(state, url, true); },
    back() { navigate("traverse", -1); },
    forward() { navigate("traverse", 1); },
    go(delta = 0) {
      const steps = Math.trunc(Number(delta)) || 0;
      if (steps === 0) navigate("reload");
      else navigate("traverse", steps);
    },
  };
  expose("history", historyObject);

  // L'élément qui a le focus ; à défaut, `<body>`.
  define(Document.prototype, "activeElement", {
    get() { return focusedElement() ?? this.body ?? this.documentElement; },
    enumerable: true,
    configurable: true,
  });
  // Codes hérités (`keyCode`, `which`) des touches courantes.
  const legacyCodes = {
    Backspace: 8, Tab: 9, Enter: 13, Shift: 16, Control: 17, Alt: 18, Escape: 27, " ": 32,
    PageUp: 33, PageDown: 34, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38,
    ArrowRight: 39, ArrowDown: 40, Delete: 46,
  };
  function legacyCode(key) {
    if (key in legacyCodes) return legacyCodes[key];
    if (key.length === 1) return key.toUpperCase().charCodeAt(0);
    const functionKey = /^F(\d{1,2})$/.exec(key);
    return functionKey ? 111 + Number(functionKey[1]) : 0;
  }

  // `performance` est une cible d'événements (`resourcetimingbufferfull`).
  {
    const target = new EventTargetBase();
    for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) {
      if (typeof performance[name] !== "function") performance[name] = target[name].bind(target);
    }
  }

  // ---- Fenêtre : ce que les pages lisent sans vérifier -----------------------------------------------------------
  // Gestionnaires d'événements de la fenêtre : `null` tant qu'aucun n'est posé.
  for (const kind of ["load", "error", "beforeunload", "unload", "resize", "scroll", "scrollend", "message",
    "popstate", "hashchange", "focus", "blur", "pageshow", "pagehide", "storage",
    "unhandledrejection", "rejectionhandled", "online", "offline", "languagechange",
    "click", "keydown", "keyup", "keypress", "mousedown", "mouseup", "mousemove",
    "DOMContentLoaded", "visibilitychange", "abort", "orientationchange"]) {
    const name = "on" + kind;
    if (!(name in global)) {
      define(global, name, { value: null, writable: true, enumerable: true, configurable: true });
    }
  }
  const fenetre = (name, value) => {
    if (!(name in global)) define(global, name, { value, writable: true, enumerable: true, configurable: true });
  };
  // `frames` est la fenêtre elle-même ; `length` compte ses cadres.
  fenetre("frames", global);
  if (!("length" in global)) {
    lazy(global, "length", () => document.querySelectorAll("iframe, frame").length);
  }
  fenetre("name", "");
  fenetre("status", "");
  fenetre("opener", null);
  fenetre("closed", false);
  fenetre("crossOriginIsolated", false);
  fenetre("clientInformation", global.navigator);
  for (const name of ["screenX", "screenY", "screenLeft", "screenTop"]) fenetre(name, 0);
  for (const name of ["locationbar", "menubar", "personalbar", "scrollbars", "statusbar", "toolbar"]) {
    fenetre(name, { visible: true });
  }
  // The origin of the document, which its address does not always say: a
  // sandboxed document has an opaque one ("null").
  if (!("origin" in global)) lazy(global, "origin", () => foreign("origin"));
  if (!("isSecureContext" in global)) {
    lazy(global, "isSecureContext", () => global.location.protocol === "https:");
  }
  if (!("outerWidth" in global)) lazy(global, "outerWidth", () => global.innerWidth);
  if (!("outerHeight" in global)) lazy(global, "outerHeight", () => global.innerHeight);
  // LIMITE : pas de fenêtre surgissante ni d'impression ; `open` rend `null`,
  // comme un navigateur qui bloque la fenêtre.
  fenetre("open", function open() { return null; });
  // LIMIT: the loading of the page itself goes on.
  fenetre("stop", function stop() { navigate("stop"); });
  for (const name of ["close", "print", "focus", "blur"]) {
    fenetre(name, { [name]() {} }[name]);
  }
  if (!("visualViewport" in global)) {
    const viewport = new EventTargetBase();
    lazy(viewport, "width", () => global.innerWidth);
    lazy(viewport, "height", () => global.innerHeight);
    lazy(viewport, "pageLeft", () => global.scrollX ?? 0);
    lazy(viewport, "pageTop", () => global.scrollY ?? 0);
    Object.assign(viewport, { scale: 1, offsetLeft: 0, offsetTop: 0 });
    fenetre("visualViewport", viewport);
  }

  // ---- Messages ------------------------------------------------------------------------------------------------------
  eventInterface("MessageEvent", EventCtor, {
    data: null, origin: "", lastEventId: "", source: null, ports: null,
  });
  eventInterface("PromiseRejectionEvent", EventCtor, { promise: null, reason: undefined });
  eventInterface("StorageEvent", EventCtor, {
    key: null, oldValue: null, newValue: null, url: "", storageArea: null,
  });
  eventInterface("ClipboardEvent", EventCtor, { clipboardData: null });
  eventInterface("CloseEvent", EventCtor, { wasClean: false, code: 0, reason: "" });
  eventInterface("PageTransitionEvent", EventCtor, { persisted: false });
  const later = (task) => startTimer(task, 0);
  // `postMessage` vers cette fenêtre, depuis elle-même ou depuis une autre
  // (son parent, un de ses cadres) : le message, cloné ici, arrive dans une
  // tâche ultérieure ; `source` et `origin` sont ceux de la fenêtre qui
  // appelle. Une origine cible qui n'est pas celle de cette fenêtre fait
  // ignorer le message.
  fenetre("postMessage", function postMessage(message, target = "*", transfer = undefined) {
    if (arguments.length < 1) throw new TypeError("postMessage: a message is required");
    const options = typeof target === "object" && target !== null;
    const wanted = options ? target.targetOrigin ?? "*" : String(target);
    const list = options ? target.transfer : transfer;
    const moved = list === undefined || list === null ? [] : Array.from(list);
    const source = callerWindow();
    // Only a window of this very origin holds this function.
    const origin = foreign("origin");
    if (wanted !== "*" && wanted !== "/") {
      let aimed;
      try {
        aimed = new global.URL(wanted).origin;
      } catch {
        throw new DOMException("postMessage: invalid target origin", "SyntaxError");
      }
      if (aimed !== origin) return;
    }
    const data = global.structuredClone(message, { transfer: moved });
    const ports = moved.filter((item) => Object.prototype.toString.call(item) === "[object MessagePort]");
    later(() => global.dispatchEvent(new global.MessageEvent("message", { data, origin, source, ports })));
  });
  // ---- Windows of another origin (HTML Standard §7.2.3) ------------------------------------------------------------------
  // A window of another origin lives in the same machine, but its objects
  // must never reach this realm, nor ours reach it: one object is enough to
  // climb to its global (`object.constructor.constructor("return this")()`).
  // So such a window is known here by the number of its browsing context
  // only, every operation on it goes through `foreign`, and a message
  // crosses as text: packed in the realm that sends it, rebuilt in the one
  // that receives it.
  const dataCloneError = (what) => new DOMException(what + " cannot be cloned", "DataCloneError");
  const bytesToText = (bytes) => {
    let text = "";
    for (let i = 0; i < bytes.length; i += 4096) {
      text += String.fromCharCode.apply(null, Array.from(bytes.subarray(i, i + 4096)));
    }
    return text;
  };
  const textToBuffer = (text) => {
    const bytes = new Uint8Array(text.length);
    for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
    return bytes.buffer;
  };
  // The message as JSON text: `[root, table]`. A value is itself (null,
  // boolean, string, finite number) or a tagged array: ["u"] undefined,
  // ["n", text] a number JSON cannot write, ["b", text] a BigInt, ["r", id]
  // the object `table[id]`, ["h"] a hole of an array. An object is written
  // once, so shared and circular references survive.
  function packMessage(value) {
    const ids = new Map();
    const table = [];
    const pack = (item) => {
      if (item === undefined) return ["u"];
      if (item === null || typeof item === "boolean" || typeof item === "string") return item;
      if (typeof item === "number") {
        if (Number.isFinite(item) && !Object.is(item, -0)) return item;
        return ["n", Object.is(item, -0) ? "-0" : String(item)];
      }
      if (typeof item === "bigint") return ["b", String(item)];
      if (typeof item === "symbol") throw dataCloneError("a symbol");
      if (typeof item === "function") throw dataCloneError("a function");
      if (ids.has(item)) return ["r", ids.get(item)];
      const id = table.length;
      ids.set(item, id);
      table.push(null);
      const brand = brandOf(item);
      let node;
      if (brand === "Date") {
        node = ["d", pack(Date.prototype.getTime.call(item))];
      } else if (brand === "RegExp") {
        node = ["x", String(item.source), String(item.flags)];
      } else if (brand === "Map") {
        const entries = [];
        Map.prototype.forEach.call(item, (entry, key) => { entries.push([pack(key), pack(entry)]); });
        node = ["m", entries];
      } else if (brand === "Set") {
        const entries = [];
        Set.prototype.forEach.call(item, (entry) => { entries.push(pack(entry)); });
        node = ["s", entries];
      } else if (brand === "ArrayBuffer") {
        node = ["B", bytesToText(new Uint8Array(item))];
      } else if (ArrayBuffer.isView(item)) {
        node = ["v", brand, pack(item.buffer), item.byteOffset,
          brand === "DataView" ? item.byteLength : item.length];
      } else if (brand === "Error" || brand === "DOMException") {
        node = ["e", brand, String(item.name), String(item.message)];
      } else if (brand === "Boolean" || brand === "Number" || brand === "String" || brand === "BigInt") {
        node = ["w", pack(item.valueOf())];
      } else if (Array.isArray(item)) {
        const entries = [];
        for (let i = 0; i < item.length; i++) entries.push(i in item ? pack(item[i]) : ["h"]);
        node = ["a", entries];
      } else if (brand === "Object" && typeof item.nodeType !== "number") {
        node = ["o", Object.keys(item).map((key) => [key, pack(item[key])])];
      } else {
        throw dataCloneError("this object (" + brand + ")");
      }
      table[id] = node;
      return ["r", id];
    };
    const root = pack(value);
    return JSON.stringify([root, table]);
  }
  function unpackMessage(text) {
    const [root, table] = JSON.parse(text);
    const made = new Map();
    const unpack = (item) => {
      if (item === null || typeof item !== "object") return item;
      if (item[0] === "u") return undefined;
      if (item[0] === "n") return item[1] === "-0" ? -0 : Number(item[1]);
      if (item[0] === "b") return BigInt(item[1]);
      if (item[0] === "r") return build(item[1]);
      throw dataCloneError("this message");
    };
    const build = (id) => {
      if (made.has(id)) return made.get(id);
      const node = table[id];
      const keep = (object) => { made.set(id, object); return object; };
      switch (node[0]) {
        case "d": return keep(new Date(unpack(node[1])));
        case "x": return keep(new RegExp(node[1], node[2]));
        case "m": {
          const map = keep(new Map());
          for (const [key, entry] of node[1]) map.set(unpack(key), unpack(entry));
          return map;
        }
        case "s": {
          const set = keep(new Set());
          for (const entry of node[1]) set.add(unpack(entry));
          return set;
        }
        case "B": return keep(textToBuffer(node[1]));
        case "v": {
          const buffer = unpack(node[2]);
          const View = node[1] === "DataView" ? DataView : VIEWS.has(node[1]) ? global[node[1]] : Uint8Array;
          return keep(new View(buffer, node[3], node[4]));
        }
        case "e":
          return keep(node[1] === "DOMException"
            ? new DOMException(node[3], node[2])
            : new (ERRORS.has(node[2]) ? global[node[2]] : Error)(node[3]));
        case "w": return keep(Object(unpack(node[1])));
        case "a": {
          const array = keep([]);
          node[1].forEach((entry, i) => {
            if (entry === null || typeof entry !== "object" || entry[0] !== "h") array[i] = unpack(entry);
          });
          array.length = node[1].length;
          return array;
        }
        case "o": {
          const object = keep({});
          for (const [key, entry] of node[1]) {
            define(object, key, { value: unpack(entry), writable: true, enumerable: true, configurable: true });
          }
          return object;
        }
        default: throw dataCloneError("this message");
      }
    };
    return unpack(root);
  }
  const opaqueWindows = new Map();
  const OPAQUE_NAMES = ["window", "self", "location", "close", "closed", "focus", "blur", "frames", "length",
    "top", "opener", "parent", "postMessage"];
  const frameRank = (key) => (typeof key === "string" && /^(0|[1-9][0-9]{0,8})$/.test(key) ? Number(key) : -1);
  // The window of the browsing context `context`, of another origin, as
  // scripts of this realm may hold it: `postMessage`, the tree of frames,
  // `closed`, a `location` that can only be written. Everything else throws
  // a `SecurityError`. The same object stands for the context whatever
  // document it shows.
  function opaqueWindow(context) {
    let proxy = opaqueWindows.get(context);
    if (proxy !== undefined) return proxy;
    const denied = () => new DOMException("this window belongs to another origin", "SecurityError");
    const goTo = (url) => {
      const parts = parseUrl(String(url), locationHref());
      if (parts === null) throw new DOMException("invalid address: " + url, "SyntaxError");
      foreign("navigate", context, parts[HREF]);
    };
    const location = Object.create(null);
    define(location, "href", { get() { throw denied(); }, set: goTo, enumerable: false, configurable: false });
    define(location, "replace", { value: function replace(url) { goTo(url); } });
    Object.freeze(location);
    const methods = {
      postMessage(message, target = "*", transfer = undefined) {
        if (arguments.length < 1) throw new TypeError("postMessage: a message is required");
        const options = typeof target === "object" && target !== null;
        let wanted = String(options ? target.targetOrigin ?? "*" : target);
        const list = options ? target.transfer : transfer;
        if (list !== undefined && list !== null && Array.from(list).length > 0) {
          throw new DOMException("an object cannot be transferred to a window of another origin yet",
            "DataCloneError");
        }
        const packed = packMessage(message);
        // This window is of another origin, by definition.
        if (wanted === "/") return;
        if (wanted !== "*") {
          try {
            wanted = new global.URL(wanted).origin;
          } catch {
            throw new DOMException("postMessage: invalid target origin", "SyntaxError");
          }
        }
        const failure = foreign("post", context, packed, wanted);
        if (typeof failure === "string") {
          const cut = failure.indexOf("\n");
          throw new DOMException(failure.slice(cut + 1), failure.slice(0, cut));
        }
      },
      close() {},
      focus() {},
      blur() {},
    };
    const read = (key) => {
      switch (key) {
        case "window": case "self": case "frames": return proxy;
        case "location": return location;
        case "closed": return false;
        case "opener": return null;
        case "parent": return foreign("parent", context);
        case "top": return foreign("top", context);
        case "length": return foreign("count", context);
        case "postMessage": case "close": case "focus": case "blur": return methods[key];
        // A thenable test (`await`, `Promise.resolve`) and the usual probes get no answer rather than an error.
        case "then": case Symbol.toStringTag: case Symbol.hasInstance: case Symbol.isConcatSpreadable:
          return undefined;
        default: {
          const rank = frameRank(key);
          if (rank >= 0) return foreign("child", context, rank);
          throw denied();
        }
      }
    };
    const known = (key) => OPAQUE_NAMES.includes(key) || (frameRank(key) >= 0 && read(key) !== undefined);
    proxy = new Proxy(Object.create(null), {
      get: (_target, key) => read(key),
      set(_target, key, value) {
        if (key !== "location") throw denied();
        goTo(value);
        return true;
      },
      has: (_target, key) => known(key),
      ownKeys: () => OPAQUE_NAMES.slice(),
      getOwnPropertyDescriptor(_target, key) {
        if (!known(key)) {
          if (key === "then" || typeof key === "symbol") return undefined;
          throw denied();
        }
        return { value: read(key), writable: false, enumerable: false, configurable: true };
      },
      defineProperty() { throw denied(); },
      deleteProperty() { throw denied(); },
      getPrototypeOf: () => null,
      setPrototypeOf: (_target, proto) => proto === null,
      isExtensible: () => true,
      preventExtensions: () => false,
    });
    opaqueWindows.set(context, proxy);
    return proxy;
  }
  // A message from a window of another origin (`foreign("post")`): `text`
  // was packed by its realm, `wanted` is the origin it aims at, `context`
  // names its browsing context and `origin` is its own, as the engine knows
  // it. Returns the failure to report to the sender, as "Name\nmessage".
  function receiveText(text, wanted, context, origin) {
    // No origin is named "null": two opaque origins only look alike.
    if (wanted !== "*" && (wanted === "null" || wanted !== foreign("origin"))) return undefined;
    let data;
    try {
      data = unpackMessage(text);
    } catch {
      return "DataCloneError\nthe message could not be rebuilt";
    }
    const source = foreign("view", context);
    later(() => global.dispatchEvent(new global.MessageEvent("message", { data, origin, source, ports: [] })));
    return undefined;
  }
  class MessagePort extends EventTargetBase {
    #other = null;
    #started = false;
    #closed = false;
    #queue = [];
    #handler = null;
    static pair(a, b) {
      a.#other = b;
      b.#other = a;
    }
    postMessage(message, options = undefined) {
      const list = Array.isArray(options) ? options : options?.transfer;
      const ports = list === undefined || list === null ? [] : Array.from(list);
      if (ports.includes(this)) {
        throw new DOMException("a port cannot be transferred through itself", "DataCloneError");
      }
      const data = global.structuredClone(message, { transfer: ports });
      const other = this.#other;
      if (this.#closed || other === null || other.#closed) return;
      other.#receive(data, ports.filter((port) => port instanceof MessagePort));
    }
    #receive(data, ports) {
      if (!this.#started) {
        this.#queue.push([data, ports]);
        return;
      }
      later(() => {
        if (!this.#closed) this.dispatchEvent(new global.MessageEvent("message", { data, ports }));
      });
    }
    start() {
      if (this.#started) return;
      this.#started = true;
      for (const [data, ports] of this.#queue.splice(0)) this.#receive(data, ports);
    }
    close() {
      this.#closed = true;
    }
    // Poser `onmessage` ouvre le port, comme `start()`.
    get onmessage() { return this.#handler; }
    set onmessage(handler) {
      this.#handler = typeof handler === "function" ? handler : null;
      this.start();
    }
  }
  tag(MessagePort, "MessagePort");
  expose("MessagePort", MessagePort);
  class MessageChannel {
    constructor() {
      this.port1 = new MessagePort();
      this.port2 = new MessagePort();
      MessagePort.pair(this.port1, this.port2);
    }
  }
  tag(MessageChannel, "MessageChannel");
  expose("MessageChannel", MessageChannel);
  // LIMITE : un canal ne relie que les objets de cette page ; les autres
  // onglets de la même origine ne le reçoivent pas.
  const channels = new Map();
  class BroadcastChannel extends EventTargetBase {
    #name;
    #closed = false;
    constructor(name) {
      super();
      this.#name = String(name);
      if (!channels.has(this.#name)) channels.set(this.#name, new Set());
      channels.get(this.#name).add(this);
      this.onmessage = null;
    }
    get name() { return this.#name; }
    postMessage(message) {
      if (this.#closed) throw new DOMException("the channel is closed", "InvalidStateError");
      const data = global.structuredClone(message);
      for (const other of channels.get(this.#name) ?? []) {
        if (other === this) continue;
        later(() => {
          if (!other.#closed) {
            other.dispatchEvent(new global.MessageEvent("message", { data, origin: global.origin }));
          }
        });
      }
    }
    close() {
      this.#closed = true;
      channels.get(this.#name)?.delete(this);
    }
  }
  tag(BroadcastChannel, "BroadcastChannel");
  expose("BroadcastChannel", BroadcastChannel);

  // ---- crypto --------------------------------------------------------------------------------------------------------
  // `crypto.subtle` est posé par `subtle.js`.
  const integerArrays = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array,
    Int32Array, Uint32Array, BigInt64Array, BigUint64Array];
  const crypto = {
    getRandomValues(array) {
      if (!integerArrays.some((type) => array instanceof type)) {
        throw new DOMException("an integer typed array is expected", "TypeMismatchError");
      }
      if (array.byteLength > 65536) {
        throw new DOMException("au plus 65536 octets par appel", "QuotaExceededError");
      }
      const bytes = new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
      const random = randomBytes(bytes.length);
      for (let i = 0; i < bytes.length; i++) bytes[i] = random[i];
      return array;
    },
    randomUUID() {
      const bytes = randomBytes(16);
      bytes[6] = (bytes[6] & 0x0f) | 0x40;
      bytes[8] = (bytes[8] & 0x3f) | 0x80;
      const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
      return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join("-");
    },
  };
  define(crypto, Symbol.toStringTag, { value: "Crypto", configurable: true });
  expose("crypto", crypto);

  // ---- Géométrie ------------------------------------------------------------------------------------------------------
  class DOMRectReadOnly {
    #x; #y; #width; #height;
    constructor(x = 0, y = 0, width = 0, height = 0) {
      this.#x = Number(x);
      this.#y = Number(y);
      this.#width = Number(width);
      this.#height = Number(height);
    }
    static fromRect(rect = {}) {
      return new this(rect.x, rect.y, rect.width, rect.height);
    }
    get x() { return this.#x; }
    get y() { return this.#y; }
    get width() { return this.#width; }
    get height() { return this.#height; }
    get left() { return Math.min(this.#x, this.#x + this.#width); }
    get right() { return Math.max(this.#x, this.#x + this.#width); }
    get top() { return Math.min(this.#y, this.#y + this.#height); }
    get bottom() { return Math.max(this.#y, this.#y + this.#height); }
    toJSON() {
      const { x, y, width, height, top, right, bottom, left } = this;
      return { x, y, width, height, top, right, bottom, left };
    }
  }
  tag(DOMRectReadOnly, "DOMRectReadOnly");
  expose("DOMRectReadOnly", DOMRectReadOnly);
  class DOMRect extends DOMRectReadOnly {}
  tag(DOMRect, "DOMRect");
  expose("DOMRect", DOMRect);

  // DOMPoint and DOMMatrix (Geometry Interfaces Module Level 1).
  class DOMPointReadOnly {
    #v;
    constructor(x = 0, y = 0, z = 0, w = 1) {
      this.#v = [Number(x), Number(y), Number(z), Number(w)];
    }
    static fromPoint(point = {}) {
      return new this(point.x ?? 0, point.y ?? 0, point.z ?? 0, point.w ?? 1);
    }
    static _set(point, index, value) { point.#v[index] = Number(value); }
    get x() { return this.#v[0]; }
    get y() { return this.#v[1]; }
    get z() { return this.#v[2]; }
    get w() { return this.#v[3]; }
    matrixTransform(matrix) {
      return DOMMatrixReadOnly.fromMatrix(matrix).transformPoint(this);
    }
    toJSON() {
      return { x: this.x, y: this.y, z: this.z, w: this.w };
    }
  }
  const setPoint = DOMPointReadOnly._set;
  delete DOMPointReadOnly._set;
  class DOMPoint extends DOMPointReadOnly {}
  ["x", "y", "z", "w"].forEach((name, index) => {
    const get = Object.getOwnPropertyDescriptor(DOMPointReadOnly.prototype, name).get;
    define(DOMPoint.prototype, name, {
      get, set(value) { setPoint(this, index, value); }, enumerable: false, configurable: true,
    });
  });
  tag(DOMPointReadOnly, "DOMPointReadOnly");
  tag(DOMPoint, "DOMPoint");
  expose("DOMPointReadOnly", DOMPointReadOnly);
  expose("DOMPoint", DOMPoint);

  // A matrix is kept as 16 numbers, column by column (m11, m12, … m44).
  const matrixNames = ["m11", "m12", "m13", "m14", "m21", "m22", "m23", "m24",
    "m31", "m32", "m33", "m34", "m41", "m42", "m43", "m44"];
  const matrixAliases = { a: 0, b: 1, c: 4, d: 5, e: 12, f: 13 };
  const identity = () => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  const from2d = ([a, b, c, d, e, f]) => [a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1];
  // a × b, for column vectors.
  const multiplyValues = (a, b) => {
    const out = new Array(16);
    for (let column = 0; column < 4; column += 1) {
      for (let row = 0; row < 4; row += 1) {
        let sum = 0;
        for (let k = 0; k < 4; k += 1) sum += a[k * 4 + row] * b[column * 4 + k];
        out[column * 4 + row] = sum;
      }
    }
    return out;
  };
  const invertValues = (m) => {
    const inv = new Array(16);
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    const det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    // A matrix that cannot be inverted becomes all NaN, as the standard says.
    if (det === 0 || !Number.isFinite(det)) return new Array(16).fill(NaN);
    return inv.map((value) => value / det);
  };
  const radians = (degrees) => (Number(degrees) * Math.PI) / 180;
  const translation = (x, y, z) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1];
  const scaling = (x, y, z) => [x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1];
  const axisRotation = (x, y, z, degrees) => {
    const length = Math.hypot(x, y, z);
    if (length === 0) return identity();
    [x, y, z] = [x / length, y / length, z / length];
    const half = radians(degrees) / 2;
    const sc = Math.sin(half) * Math.cos(half);
    const sq = Math.sin(half) ** 2;
    return [
      1 - 2 * (y * y + z * z) * sq, 2 * (x * y * sq + z * sc), 2 * (x * z * sq - y * sc), 0,
      2 * (x * y * sq - z * sc), 1 - 2 * (x * x + z * z) * sq, 2 * (y * z * sq + x * sc), 0,
      2 * (x * z * sq + y * sc), 2 * (y * z * sq - x * sc), 1 - 2 * (x * x + y * y) * sq, 0,
      0, 0, 0, 1,
    ];
  };
  // LIMIT: a transform list only takes numbers, `px` lengths and angles in
  // `deg`, `rad` or `turn`; any other unit is a SyntaxError.
  const parseTransform = (text) => {
    const source = String(text).trim();
    if (source === "" || source === "none") return { values: identity(), is2D: true };
    let values = identity();
    let is2D = true;
    const pattern = /\s*([a-zA-Z0-9]+)\(([^)]*)\)\s*/y;
    let end = 0;
    for (;;) {
      pattern.lastIndex = end;
      const found = pattern.exec(source);
      if (found === null) break;
      end = pattern.lastIndex;
      const name = found[1].toLowerCase();
      const angle = name.startsWith("rotate") || name.startsWith("skew");
      const args = found[2].split(",").map((piece) => {
        const part = /^\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)(px|deg|rad|turn|grad)?\s*$/i.exec(piece);
        if (part === null) throw new DOMException("unsupported transform value", "SyntaxError");
        const number = Number(part[1]);
        const unit = (part[2] ?? "").toLowerCase();
        if (unit === "rad") return (number * 180) / Math.PI;
        if (unit === "turn") return number * 360;
        if (unit === "grad") return number * 0.9;
        if (unit !== "" && unit !== (angle ? "deg" : "px")) {
          throw new DOMException("unsupported transform value", "SyntaxError");
        }
        return number;
      });
      const [a = 0, b, c] = args;
      let step;
      switch (name) {
        case "matrix":
          if (args.length !== 6) throw new DOMException("matrix() takes 6 values", "SyntaxError");
          step = from2d(args);
          break;
        case "matrix3d":
          if (args.length !== 16) throw new DOMException("matrix3d() takes 16 values", "SyntaxError");
          step = args;
          is2D = false;
          break;
        case "translate": step = translation(a, b ?? 0, 0); break;
        case "translatex": step = translation(a, 0, 0); break;
        case "translatey": step = translation(0, a, 0); break;
        case "translatez": step = translation(0, 0, a); is2D = false; break;
        case "translate3d": step = translation(a, b ?? 0, c ?? 0); is2D = false; break;
        case "scale": step = scaling(a, b ?? a, 1); break;
        case "scalex": step = scaling(a, 1, 1); break;
        case "scaley": step = scaling(1, a, 1); break;
        case "scalez": step = scaling(1, 1, a); is2D = false; break;
        case "scale3d": step = scaling(a, b ?? 1, c ?? 1); is2D = false; break;
        case "rotate": case "rotatez": step = axisRotation(0, 0, 1, a); break;
        case "rotatex": step = axisRotation(1, 0, 0, a); is2D = false; break;
        case "rotatey": step = axisRotation(0, 1, 0, a); is2D = false; break;
        case "skewx": step = identity(); step[4] = Math.tan(radians(a)); break;
        case "skewy": step = identity(); step[1] = Math.tan(radians(a)); break;
        case "skew":
          step = identity();
          step[4] = Math.tan(radians(a));
          step[1] = Math.tan(radians(b ?? 0));
          break;
        default: throw new DOMException("unsupported transform function", "SyntaxError");
      }
      values = multiplyValues(values, step);
    }
    if (end !== source.length) throw new DOMException("invalid transform list", "SyntaxError");
    return { values, is2D };
  };
  const matrixInit = (init) => {
    if (init === undefined) return { values: identity(), is2D: true };
    if (typeof init === "string") return parseTransform(init);
    const numbers = Array.from(init, Number);
    if (numbers.length === 6) return { values: from2d(numbers), is2D: true };
    if (numbers.length === 16) return { values: numbers, is2D: false };
    throw new TypeError("a matrix takes 6 or 16 numbers");
  };
  class DOMMatrixReadOnly {
    #m; #is2D;
    constructor(init) {
      const { values, is2D } = matrixInit(init);
      this.#m = values;
      this.#is2D = is2D;
    }
    static _values(matrix) { return matrix.#m; }
    static _replace(matrix, values, is2D) {
      matrix.#m = values;
      matrix.#is2D = matrix.#is2D && is2D;
      return matrix;
    }
    static fromMatrix(other = {}) {
      if (other instanceof DOMMatrixReadOnly) {
        return matrixSet(new this(), other.#m.slice(), other.#is2D);
      }
      const values = identity();
      let is2D = other.is2D !== false;
      matrixNames.forEach((name, index) => {
        if (other[name] !== undefined) {
          values[index] = Number(other[name]);
          if (![0, 1, 4, 5, 12, 13].includes(index) && values[index] !== identity()[index]) is2D = false;
        }
      });
      for (const [alias, index] of Object.entries(matrixAliases)) {
        if (other[alias] !== undefined && other[matrixNames[index]] === undefined) values[index] = Number(other[alias]);
      }
      return matrixSet(new this(), values, is2D);
    }
    static fromFloat32Array(array) { return new this(Array.from(array)); }
    static fromFloat64Array(array) { return new this(Array.from(array)); }
    get is2D() { return this.#is2D; }
    get isIdentity() { return this.#m.every((value, index) => value === identity()[index]); }
    multiply(other) { return DOMMatrix.fromMatrix(this).multiplySelf(other); }
    translate(x, y, z) { return DOMMatrix.fromMatrix(this).translateSelf(x, y, z); }
    scale(...args) { return DOMMatrix.fromMatrix(this).scaleSelf(...args); }
    scaleNonUniform(x = 1, y = 1) { return DOMMatrix.fromMatrix(this).scaleSelf(x, y); }
    scale3d(...args) { return DOMMatrix.fromMatrix(this).scale3dSelf(...args); }
    rotate(...args) { return DOMMatrix.fromMatrix(this).rotateSelf(...args); }
    rotateFromVector(x, y) { return DOMMatrix.fromMatrix(this).rotateFromVectorSelf(x, y); }
    rotateAxisAngle(...args) { return DOMMatrix.fromMatrix(this).rotateAxisAngleSelf(...args); }
    skewX(angle) { return DOMMatrix.fromMatrix(this).skewXSelf(angle); }
    skewY(angle) { return DOMMatrix.fromMatrix(this).skewYSelf(angle); }
    inverse() { return DOMMatrix.fromMatrix(this).invertSelf(); }
    flipX() { return DOMMatrix.fromMatrix(this).multiplySelf(new DOMMatrix([-1, 0, 0, 1, 0, 0])); }
    flipY() { return DOMMatrix.fromMatrix(this).multiplySelf(new DOMMatrix([1, 0, 0, -1, 0, 0])); }
    transformPoint(point = {}) {
      const m = this.#m;
      const [x, y, z, w] = [Number(point.x ?? 0), Number(point.y ?? 0), Number(point.z ?? 0), Number(point.w ?? 1)];
      return new DOMPoint(
        m[0] * x + m[4] * y + m[8] * z + m[12] * w,
        m[1] * x + m[5] * y + m[9] * z + m[13] * w,
        m[2] * x + m[6] * y + m[10] * z + m[14] * w,
        m[3] * x + m[7] * y + m[11] * z + m[15] * w,
      );
    }
    toFloat32Array() { return new Float32Array(this.#m); }
    toFloat64Array() { return new Float64Array(this.#m); }
    toJSON() {
      const out = {};
      for (const alias of Object.keys(matrixAliases)) out[alias] = this[alias];
      for (const name of matrixNames) out[name] = this[name];
      out.is2D = this.is2D;
      out.isIdentity = this.isIdentity;
      return out;
    }
    toString() {
      const m = this.#m;
      if (m.some((value) => !Number.isFinite(value))) {
        throw new DOMException("the matrix has a value that is not finite", "InvalidStateError");
      }
      return this.#is2D
        ? `matrix(${[m[0], m[1], m[4], m[5], m[12], m[13]].join(", ")})`
        : `matrix3d(${m.join(", ")})`;
    }
  }
  const matrixValues = DOMMatrixReadOnly._values;
  // Replaces the values of `matrix`; its 2D flag can only be cleared.
  const matrixSet = DOMMatrixReadOnly._replace;
  delete DOMMatrixReadOnly._values;
  delete DOMMatrixReadOnly._replace;
  const postMultiply = (matrix, step, is2D) =>
    matrixSet(matrix, multiplyValues(matrixValues(matrix), step), is2D);
  class DOMMatrix extends DOMMatrixReadOnly {
    multiplySelf(other = {}) {
      const right = DOMMatrixReadOnly.fromMatrix(other);
      return postMultiply(this, matrixValues(right), right.is2D);
    }
    preMultiplySelf(other = {}) {
      const left = DOMMatrixReadOnly.fromMatrix(other);
      return matrixSet(this, multiplyValues(matrixValues(left), matrixValues(this)), left.is2D);
    }
    translateSelf(x = 0, y = 0, z = 0) {
      return postMultiply(this, translation(Number(x), Number(y), Number(z)), Number(z) === 0);
    }
    scaleSelf(x = 1, y = x, z = 1, originX = 0, originY = 0, originZ = 0) {
      [x, y, z] = [Number(x), Number(y), Number(z)];
      this.translateSelf(originX, originY, originZ);
      postMultiply(this, scaling(x, y, z), z === 1);
      return this.translateSelf(-originX, -originY, -originZ);
    }
    scale3dSelf(scale = 1, originX = 0, originY = 0, originZ = 0) {
      return this.scaleSelf(scale, scale, scale, originX, originY, originZ);
    }
    rotateSelf(x = 0, y, z) {
      // One argument turns around the z axis.
      if (y === undefined && z === undefined) [x, y, z] = [0, 0, x];
      [x, y, z] = [Number(x), Number(y ?? 0), Number(z ?? 0)];
      postMultiply(this, axisRotation(0, 0, 1, z), true);
      if (y !== 0) postMultiply(this, axisRotation(0, 1, 0, y), false);
      if (x !== 0) postMultiply(this, axisRotation(1, 0, 0, x), false);
      return this;
    }
    rotateFromVectorSelf(x = 0, y = 0) {
      const angle = x === 0 && y === 0 ? 0 : (Math.atan2(Number(y), Number(x)) * 180) / Math.PI;
      return postMultiply(this, axisRotation(0, 0, 1, angle), true);
    }
    rotateAxisAngleSelf(x = 0, y = 0, z = 0, angle = 0) {
      [x, y, z] = [Number(x), Number(y), Number(z)];
      return postMultiply(this, axisRotation(x, y, z, angle), x === 0 && y === 0);
    }
    skewXSelf(angle = 0) {
      const step = identity();
      step[4] = Math.tan(radians(angle));
      return postMultiply(this, step, true);
    }
    skewYSelf(angle = 0) {
      const step = identity();
      step[1] = Math.tan(radians(angle));
      return postMultiply(this, step, true);
    }
    invertSelf() {
      const inverted = invertValues(matrixValues(this));
      return matrixSet(this, inverted, !Number.isNaN(inverted[0]));
    }
    setMatrixValue(text) {
      // LIMIT: a matrix that was 3D stays flagged 3D.
      const { values, is2D } = parseTransform(text);
      return matrixSet(this, values, is2D);
    }
  }
  matrixNames.forEach((name, index) => {
    const get = function () { return matrixValues(this)[index]; };
    define(DOMMatrixReadOnly.prototype, name, { get, enumerable: false, configurable: true });
    define(DOMMatrix.prototype, name, {
      get,
      set(value) {
        const values = matrixValues(this).slice();
        values[index] = Number(value);
        const flat = [0, 1, 4, 5, 12, 13].includes(index) || values[index] === identity()[index];
        matrixSet(this, values, flat);
      },
      enumerable: false,
      configurable: true,
    });
  });
  for (const [alias, index] of Object.entries(matrixAliases)) {
    for (const Matrix of [DOMMatrixReadOnly, DOMMatrix]) {
      define(Matrix.prototype, alias, Object.getOwnPropertyDescriptor(Matrix.prototype, matrixNames[index]));
    }
  }
  tag(DOMMatrixReadOnly, "DOMMatrixReadOnly");
  tag(DOMMatrix, "DOMMatrix");
  expose("DOMMatrixReadOnly", DOMMatrixReadOnly);
  expose("DOMMatrix", DOMMatrix);
  // Old names of the same interface.
  expose("WebKitCSSMatrix", DOMMatrix);
  expose("SVGMatrix", DOMMatrix);

  // ---- Observateurs de géométrie ------------------------------------------------------------------------------------
  // `IntersectionObserver` et `ResizeObserver` relisent la géométrie de leurs
  // cibles à intervalle régulier tant qu'ils en observent.
  //
  // LIMITES CONNUES : la géométrie est relue toutes les 100 ms, pas à chaque
  // image ; l'intersection est calculée avec la zone d'affichage ou avec la
  // boîte de `root`, sans le rognage des ancêtres défilants ; `rootMargin`
  // ne comprend que les pixels et les pourcentages.
  const POLL = 100;
  const watching = new Set();
  let polling = false;
  function poll() {
    polling = false;
    // Every observer measures before any callback runs, as the standard
    // says: the changes a callback makes would otherwise have the page laid
    // out again for each of the observers that follow.
    const observers = Array.from(watching);
    for (const step of [CHECK, DELIVER]) {
      for (const observer of observers) {
        try {
          observer[step]();
        } catch (error) {
          reportError(error);
        }
      }
    }
    schedule();
  }
  function schedule() {
    if (!polling && watching.size > 0) {
      polling = true;
      startTimer(poll, POLL);
    }
  }
  const CHECK = Symbol("relevé");
  const DELIVER = Symbol("deliver");
  // Interface whose instances hold the members of `init` named `names`.
  function entryInterface(name, names) {
    const values = new WeakMap();
    const Entry = { [name]: class {
      constructor(init) { values.set(this, init); }
    } }[name];
    for (const member of names) {
      const get = function () {
        const init = values.get(this);
        if (init === undefined) throw new TypeError(`${name}.${member}: illegal invocation`);
        return init[member];
      };
      define(Entry.prototype, member, { get, enumerable: true, configurable: true });
    }
    tag(Entry, name);
    expose(name, Entry);
    return Entry;
  }
  // `IntersectionObserver` is replaced by scripts where the prototype of its
  // entries lacks `intersectionRatio`.
  const IntersectionObserverEntry = entryInterface("IntersectionObserverEntry", [
    "time", "rootBounds", "boundingClientRect", "intersectionRect", "isIntersecting",
    "intersectionRatio", "target",
  ]);
  const ResizeObserverEntry = entryInterface("ResizeObserverEntry", [
    "target", "contentRect", "borderBoxSize", "contentBoxSize", "devicePixelContentBoxSize",
  ]);
  const rectOf = (x, y, width, height) => new DOMRectReadOnly(x, y, width, height);
  function margins(text) {
    const parts = String(text ?? "0px").trim().split(/\s+/).filter(Boolean);
    if (parts.length === 0) parts.push("0px");
    if (parts.length > 4 || !parts.every((part) => /^-?\d*\.?\d+(px|%)$/.test(part))) {
      throw new SyntaxError("rootMargin: lengths in px or in % are expected");
    }
    const [top, right = top, bottom = top, left = right] = parts;
    return [top, right, bottom, left];
  }
  class IntersectionObserver {
    #callback;
    #root;
    #margins;
    #thresholds;
    #targets = new Map();
    #entries = [];
    constructor(callback, options = {}) {
      if (typeof callback !== "function") throw new TypeError("IntersectionObserver: a function is expected");
      this.#callback = callback;
      this.#root = options?.root ?? null;
      this.#margins = margins(options?.rootMargin);
      const given = options?.threshold ?? 0;
      this.#thresholds = (Array.isArray(given) ? given.map(Number) : [Number(given)]).sort((a, b) => a - b);
      if (this.#thresholds.length === 0) this.#thresholds = [0];
      if (this.#thresholds.some((value) => !(value >= 0 && value <= 1))) {
        throw new RangeError("IntersectionObserver: a threshold is between 0 and 1");
      }
    }
    get root() { return this.#root; }
    get rootMargin() { return this.#margins.join(" "); }
    get thresholds() { return this.#thresholds.slice(); }
    observe(target) {
      if (!(target instanceof Element)) throw new TypeError("IntersectionObserver.observe: an element is expected");
      if (!this.#targets.has(target)) this.#targets.set(target, undefined);
      watching.add(this);
      schedule();
    }
    unobserve(target) {
      this.#targets.delete(target);
      if (this.#targets.size === 0) watching.delete(this);
    }
    disconnect() {
      this.#targets.clear();
      this.#entries = [];
      watching.delete(this);
    }
    takeRecords() {
      const entries = this.#entries;
      this.#entries = [];
      return entries;
    }
    [CHECK]() {
      const root = this.#root instanceof Element ? this.#root.getBoundingClientRect()
        : { left: 0, top: 0, right: global.innerWidth, bottom: global.innerHeight };
      const [width, height] = [root.right - root.left, root.bottom - root.top];
      const grow = (text, size) => (text.endsWith("%") ? parseFloat(text) * size / 100 : parseFloat(text));
      const [top, right, bottom, left] = this.#margins;
      const bounds = {
        left: root.left - grow(left, width), top: root.top - grow(top, height),
        right: root.right + grow(right, width), bottom: root.bottom + grow(bottom, height),
      };
      for (const [target, previous] of this.#targets) {
        const box = target.getBoundingClientRect();
        // Une boîte toute nulle : l'élément n'est pas dessiné.
        const drawn = target.isConnected
          && (box.width !== 0 || box.height !== 0 || box.left !== 0 || box.top !== 0);
        const [x0, y0] = [Math.max(box.left, bounds.left), Math.max(box.top, bounds.top)];
        const [x1, y1] = [Math.min(box.right, bounds.right), Math.min(box.bottom, bounds.bottom)];
        const isIntersecting = drawn && x0 <= x1 && y0 <= y1;
        const area = box.width * box.height;
        const ratio = !isIntersecting ? 0 : area > 0 ? Math.min(((x1 - x0) * (y1 - y0)) / area, 1) : 1;
        const rank = isIntersecting ? this.#thresholds.filter((value) => value <= ratio).length : -1;
        if (rank === previous) continue;
        this.#targets.set(target, rank);
        this.#entries.push(new IntersectionObserverEntry({
          time: performance.now(),
          target,
          rootBounds: rectOf(bounds.left, bounds.top, bounds.right - bounds.left, bounds.bottom - bounds.top),
          boundingClientRect: rectOf(box.left, box.top, box.width, box.height),
          intersectionRect: isIntersecting ? rectOf(x0, y0, x1 - x0, y1 - y0) : rectOf(0, 0, 0, 0),
          isIntersecting,
          intersectionRatio: ratio,
        }));
      }
    }
    [DELIVER]() {
      const entries = this.#entries;
      this.#entries = [];
      if (entries.length > 0) this.#callback.call(this, entries, this);
    }
  }
  tag(IntersectionObserver, "IntersectionObserver");
  expose("IntersectionObserver", IntersectionObserver);

  class ResizeObserver {
    #callback;
    #targets = new Map();
    #entries = [];
    constructor(callback) {
      if (typeof callback !== "function") throw new TypeError("ResizeObserver: a function is expected");
      this.#callback = callback;
    }
    observe(target) {
      if (!(target instanceof Element)) throw new TypeError("ResizeObserver.observe: an element is expected");
      if (!this.#targets.has(target)) this.#targets.set(target, "0x0");
      watching.add(this);
      schedule();
    }
    unobserve(target) {
      this.#targets.delete(target);
      if (this.#targets.size === 0) watching.delete(this);
    }
    disconnect() {
      this.#targets.clear();
      this.#entries = [];
      watching.delete(this);
    }
    [CHECK]() {
      for (const [target, previous] of this.#targets) {
        const box = target.getBoundingClientRect();
        const size = box.width + "x" + box.height;
        if (size === previous) continue;
        this.#targets.set(target, size);
        // LIMITE : la boîte de contenu est prise égale à la boîte de bordure.
        const sizes = [{ inlineSize: box.width, blockSize: box.height }];
        this.#entries.push(new ResizeObserverEntry({
          target,
          contentRect: rectOf(0, 0, box.width, box.height),
          borderBoxSize: sizes,
          contentBoxSize: sizes,
          devicePixelContentBoxSize: sizes,
        }));
      }
    }
    [DELIVER]() {
      const entries = this.#entries;
      this.#entries = [];
      if (entries.length > 0) this.#callback.call(this, entries, this);
    }
  }
  tag(ResizeObserver, "ResizeObserver");
  expose("ResizeObserver", ResizeObserver);

  // LIMITE : aucune mesure n'est publiée ; l'observateur ne reçoit rien.
  class PerformanceObserver {
    static supportedEntryTypes = Object.freeze([]);
    constructor(callback) {
      if (typeof callback !== "function") throw new TypeError("PerformanceObserver: a function is expected");
    }
    observe() {}
    disconnect() {}
    takeRecords() { return []; }
  }
  tag(PerformanceObserver, "PerformanceObserver");
  expose("PerformanceObserver", PerformanceObserver);

  return {
    // Touche enfoncée (`down`) ou relâchée : `keydown` (puis `keypress` pour
    // un caractère) ou `keyup`, sur l'élément actif. Rend `false` si
    // l'action par défaut a été annulée.
    key(down, key, code, ctrlKey, shiftKey, altKey, metaKey, repeat, focused) {
      const target = focused ?? document.activeElement ?? document;
      const keyCode = legacyCode(key);
      const init = {
        key, code, ctrlKey, shiftKey, altKey, metaKey, repeat, keyCode, which: keyCode,
        bubbles: true, cancelable: true, composed: true, view: global,
      };
      let proceed = target.dispatchEvent(new global.KeyboardEvent(down ? "keydown" : "keyup", init));
      if (down && proceed && key.length === 1 && !ctrlKey && !altKey && !metaKey) {
        const charCode = key.charCodeAt(0);
        proceed = target.dispatchEvent(new global.KeyboardEvent("keypress", {
          ...init, keyCode: charCode, charCode, which: charCode,
        }));
      }
      return proceed;
    },
    // Fabrique l'événement de souris `kind` au point (`x`, `y`) de la
    // fenêtre ; le moteur le distribue ensuite comme un événement du
    // navigateur (`isTrusted`).
    mouse(kind, x, y, button, buttons, detail, ctrlKey, shiftKey, altKey, metaKey,
      relatedTarget, deltaX, deltaY, cancelable) {
      // `mouseenter` et `mouseleave` ne remontent pas et ne s'annulent pas.
      const local = kind.endsWith("enter") || kind.endsWith("leave");
      const init = {
        bubbles: !local, cancelable: cancelable && !local, composed: true, view: global,
        detail, clientX: x, clientY: y, screenX: x, screenY: y, button, buttons,
        ctrlKey, shiftKey, altKey, metaKey, relatedTarget,
      };
      if (kind === "wheel" || kind === "mousewheel") {
        return new global.WheelEvent(kind, { ...init, deltaX, deltaY });
      }
      if (kind.startsWith("pointer")) {
        return new global.PointerEvent(kind, {
          ...init, pointerId: 1, pointerType: "mouse", isPrimary: true,
          pressure: buttons === 0 ? 0 : 0.5,
        });
      }
      return new global.MouseEvent(kind, init);
    },
    // Fabrique l'événement tactile `kind` pour le point de contact `id` au
    // point (`x`, `y`) de la fenêtre ; `target` : l'élément touché, pour
    // `touchstart`. Rend [événement, cible], la cible étant l'élément où le
    // contact a commencé ; `null` si le contact est inconnu.
    touch(kind, target, id, x, y, scrollX, scrollY, cancelable) {
      const origin = kind === "touchstart" ? target : activeTouches.get(id)?.target;
      if (origin === undefined || origin === null) return null;
      const touch = new global.Touch({
        identifier: id, target: origin, clientX: x, clientY: y, screenX: x, screenY: y,
        pageX: x + scrollX, pageY: y + scrollY, radiusX: 1, radiusY: 1, force: 1,
      });
      if (kind === "touchend" || kind === "touchcancel") activeTouches.delete(id);
      else activeTouches.set(id, touch);
      const touches = [...activeTouches.values()];
      const event = new global.TouchEvent(kind, {
        bubbles: true, cancelable, composed: true, view: global,
        touches, targetTouches: touches.filter((other) => other.target === origin),
        changedTouches: [touch],
      });
      return [event, origin];
    },
    // Un module inséré par un script : `load` ou `error` selon l'import.
    moduleScript(element, imported) {
      imported.then(
        () => element.dispatchEvent(new Event("load")),
        (error) => {
          reportError(error);
          element.dispatchEvent(new Event("error"));
        },
      );
    },
    // Promesse rejetée sans gestionnaire : `unhandledrejection` sur la
    // fenêtre ; rend `true` si un écouteur a annulé l'événement.
    rejection(promise, reason) {
      const event = new global.PromiseRejectionEvent("unhandledrejection", {
        promise, reason, cancelable: true,
      });
      return !fireTrusted(global, event);
    },
    // Exception non rattrapée, signalée par le moteur.
    report: reportException,
    // Algorithmes d'abandon d'un signal, pour les autres scripts du socle.
    abort: { add: addAbortAlgorithm, remove: removeAbortAlgorithm },
    // Windows of another origin: the opaque object that stands for one, and
    // the delivery of a message one of them sends here.
    opaque: opaqueWindow,
    receiveText,
    // Fabrique des exceptions du DOM levées par le moteur.
    domException(name, message) {
      return new DOMException(message, name);
    },
    // L'embarqueur a parcouru l'historique de `delta` entrées sans quitter
    // ce document : `popstate`, et `hashchange` si seul le fragment change.
    toFragment,
    traverse(delta, before) {
      keepPlace();
      position = Math.min(Math.max(position + delta, 0), sessionEntries.length - 1);
      const after = locationHref();
      global.dispatchEvent(new global.PopStateEvent("popstate", { state: sessionEntries[position].state }));
      if (historyObject.scrollRestoration !== "manual") {
        const place = sessionEntries[position].place;
        if (place !== undefined) scrollWindow(...place);
        else if (locationHref().includes("#")) scrollToFragment();
      }
      const strip = (href) => href.replace(/#.*$/, "");
      if (before !== after && strip(before) === strip(after)) {
        global.dispatchEvent(new global.HashChangeEvent("hashchange", { oldURL: before, newURL: after }));
      }
    },
  };
})
