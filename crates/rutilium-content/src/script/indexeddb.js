// IndexedDB (Indexed Database API 3.0), kept in the memory of the page.
//
// LIMITS:
// - nothing is written to disk: a database lives as long as its page, and
//   each document has its own, so that two documents of the same origin
//   share nothing;
// - a request is carried out when it is made, and only its event is
//   deferred; two transactions open on the same store therefore interleave
//   instead of running one after the other;
// - an event does not travel from a request to its transaction and its
//   database as one event: `error` and `abort` are fired again on each;
// - what a listener throws does not abort the transaction;
// - an upgrade does not wait for other connections to close (`blocked` is
//   never fired).
(function (task) {
  "use strict";
  const global = globalThis;
  const define = Object.defineProperty;
  const { setTimeout, structuredClone, DOMException, Event, EventTarget } = global;
  const later = (task) => setTimeout(task, 0);
  const expose = (name, value) => {
    define(global, name, { value, writable: true, enumerable: false, configurable: true });
  };
  const tag = (ctor, name) => {
    define(ctor.prototype, Symbol.toStringTag, { value: name, configurable: true });
  };
  const fail = (name, message) => new DOMException(message, name);
  // Marks the constructors that scripts cannot call.
  const internal = Symbol("internal");
  const guard = (token) => {
    if (token !== internal) throw new TypeError("Illegal constructor");
  };

  // ---- Keys ----------------------------------------------------------------------------------
  const isBinary = (value) => value instanceof ArrayBuffer || ArrayBuffer.isView(value);
  const bytesOf = (value) => (value instanceof ArrayBuffer
    ? new Uint8Array(value)
    : new Uint8Array(value.buffer, value.byteOffset, value.byteLength));
  // The key that `value` stands for, or `undefined` if it is not a valid key.
  const toKey = (value, seen = []) => {
    if (typeof value === "number") return Number.isNaN(value) ? undefined : value;
    if (typeof value === "string") return value;
    if (value instanceof Date) {
      const time = value.getTime();
      return Number.isNaN(time) ? undefined : new Date(time);
    }
    if (isBinary(value)) return bytesOf(value).slice();
    if (Array.isArray(value)) {
      if (seen.includes(value)) return undefined;
      const out = [];
      for (let index = 0; index < value.length; index += 1) {
        if (!Object.hasOwn(value, index)) return undefined;
        const key = toKey(value[index], [...seen, value]);
        if (key === undefined) return undefined;
        out.push(key);
      }
      return out;
    }
    return undefined;
  };
  const validKey = (value) => {
    const key = toKey(value);
    if (key === undefined) throw fail("DataError", "the value is not a valid key");
    return key;
  };
  const rank = (key) => {
    if (typeof key === "number") return 1;
    if (key instanceof Date) return 2;
    if (typeof key === "string") return 3;
    if (key instanceof Uint8Array) return 4;
    return 5;
  };
  const compare = (a, b) => {
    const [ra, rb] = [rank(a), rank(b)];
    if (ra !== rb) return ra < rb ? -1 : 1;
    if (ra === 2) [a, b] = [a.getTime(), b.getTime()];
    if (ra <= 3) return a < b ? -1 : a > b ? 1 : 0;
    const length = Math.min(a.length, b.length);
    for (let index = 0; index < length; index += 1) {
      const order = ra === 4 ? Math.sign(a[index] - b[index]) : compare(a[index], b[index]);
      if (order !== 0) return order;
    }
    return Math.sign(a.length - b.length);
  };
  // What a script receives for a stored key: a fresh value each time.
  const keyOut = (key) => {
    if (key instanceof Date) return new Date(key.getTime());
    if (key instanceof Uint8Array) return key.slice().buffer;
    if (Array.isArray(key)) return key.map(keyOut);
    return key;
  };
  const validKeyPath = (path) => {
    const one = (text) => text === "" || text.split(".").every((part) => /^[\p{ID_Start}$_][\p{ID_Continue}$\u200c\u200d]*$/u.test(part));
    if (Array.isArray(path)) return path.length > 0 && path.every((item) => typeof item === "string" && one(item));
    return typeof path === "string" && one(path);
  };
  const normalPath = (path) => (Array.isArray(path) ? path.map(String) : String(path));
  // The value at `path` in `value`; `undefined` if a step is missing.
  const atPath = (value, path) => {
    if (path === "") return value;
    let current = value;
    for (const part of path.split(".")) {
      if (current === null || current === undefined) return undefined;
      if (typeof current === "string" && part === "length") {
        current = current.length;
      } else if (typeof current !== "object" || !Object.hasOwn(current, part)) {
        if (Array.isArray(current) && part === "length") current = current.length;
        else return undefined;
      } else {
        current = current[part];
      }
    }
    return current;
  };
  // The key of `value` by `path`: `undefined` if absent, `null` if what is
  // there is not a valid key.
  const extractKey = (value, path) => {
    if (Array.isArray(path)) {
      const out = [];
      for (const item of path) {
        const key = extractKey(value, item);
        if (key === undefined || key === null) return key;
        out.push(key);
      }
      return out;
    }
    const found = atPath(value, path);
    if (found === undefined) return undefined;
    return toKey(found) ?? null;
  };
  const injectKey = (value, path, key) => {
    const parts = path.split(".");
    let current = value;
    for (const part of parts.slice(0, -1)) {
      if (!Object.hasOwn(current, part)) {
        define(current, part, { value: {}, writable: true, enumerable: true, configurable: true });
      }
      current = current[part];
      if (current === null || typeof current !== "object") throw fail("DataError", "the key cannot be stored at the key path");
    }
    // Defined, not assigned: a setter on a prototype must not see the key.
    define(current, parts.at(-1), { value: key, writable: true, enumerable: true, configurable: true });
  };

  // ---- IDBKeyRange ---------------------------------------------------------------------------
  class IDBKeyRange {
    #lower; #upper; #lowerOpen; #upperOpen;
    constructor(token, lower, upper, lowerOpen, upperOpen) {
      guard(token);
      this.#lower = lower;
      this.#upper = upper;
      this.#lowerOpen = lowerOpen;
      this.#upperOpen = upperOpen;
    }
    get lower() { return this.#lower === undefined ? undefined : keyOut(this.#lower); }
    get upper() { return this.#upper === undefined ? undefined : keyOut(this.#upper); }
    get lowerOpen() { return this.#lowerOpen; }
    get upperOpen() { return this.#upperOpen; }
    static _holds(range, key) {
      if (range.#lower !== undefined) {
        const order = compare(key, range.#lower);
        if (order < 0 || (order === 0 && range.#lowerOpen)) return false;
      }
      if (range.#upper !== undefined) {
        const order = compare(key, range.#upper);
        if (order > 0 || (order === 0 && range.#upperOpen)) return false;
      }
      return true;
    }
    static _lower(range) { return range.#lower; }
    includes(key) { return holds(this, validKey(key)); }
    static only(value) {
      const key = validKey(value);
      return new IDBKeyRange(internal, key, key, false, false);
    }
    static lowerBound(lower, open = false) {
      return new IDBKeyRange(internal, validKey(lower), undefined, Boolean(open), true);
    }
    static upperBound(upper, open = false) {
      return new IDBKeyRange(internal, undefined, validKey(upper), true, Boolean(open));
    }
    static bound(lower, upper, lowerOpen = false, upperOpen = false) {
      const [low, high] = [validKey(lower), validKey(upper)];
      const order = compare(low, high);
      if (order > 0 || (order === 0 && (lowerOpen || upperOpen))) {
        throw fail("DataError", "the lower bound is above the upper bound");
      }
      return new IDBKeyRange(internal, low, high, Boolean(lowerOpen), Boolean(upperOpen));
    }
  }
  const holds = IDBKeyRange._holds;
  const lowerOf = IDBKeyRange._lower;
  delete IDBKeyRange._holds;
  delete IDBKeyRange._lower;
  tag(IDBKeyRange, "IDBKeyRange");
  expose("IDBKeyRange", IDBKeyRange);
  // The range a query stands for; `null` for every record.
  const toRange = (query, required) => {
    if (query === undefined || query === null) {
      if (required) throw fail("DataError", "a key or a key range is required");
      return null;
    }
    return query instanceof IDBKeyRange ? query : IDBKeyRange.only(query);
  };

  // ---- Stored data ---------------------------------------------------------------------------
  // name → { name, version, stores: Map(name → store), connections: Set }
  // store: { name, keyPath, autoIncrement, nextKey, records: [{ key, value }]
  //          sorted by key, indexes: Map(name → { name, keyPath, unique, multiEntry }) }
  const databases = new Map();
  const position = (records, key) => {
    let [low, high] = [0, records.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      if (compare(records[middle].key, key) < 0) low = middle + 1;
      else high = middle;
    }
    return low;
  };
  const findRecord = (store, key) => {
    const at = position(store.records, key);
    return at < store.records.length && compare(store.records[at].key, key) === 0 ? at : -1;
  };
  // The keys `value` has in `index`.
  const indexKeys = (index, value) => {
    if (index.multiEntry && !Array.isArray(index.keyPath)) {
      const found = atPath(value, index.keyPath);
      if (Array.isArray(found)) {
        const keys = [];
        for (const item of found) {
          const key = toKey(item);
          if (key !== undefined && !keys.some((other) => compare(other, key) === 0)) keys.push(key);
        }
        return keys;
      }
    }
    const key = extractKey(value, index.keyPath);
    return key === undefined || key === null ? [] : [key];
  };
  // The entries of `index`, sorted by key then primary key.
  const indexEntries = (store, index) => {
    const entries = [];
    for (const record of store.records) {
      for (const key of indexKeys(index, record.value)) {
        entries.push({ key, primaryKey: record.key, value: record.value });
      }
    }
    return entries.sort((a, b) => compare(a.key, b.key) || compare(a.primaryKey, b.primaryKey));
  };
  const storeEntries = (store) => store.records.map((record) => ({
    key: record.key, primaryKey: record.key, value: record.value,
  }));
  const copyStore = (store) => ({
    ...store,
    records: store.records.slice(),
    indexes: new Map(Array.from(store.indexes, ([name, index]) => [name, { ...index }])),
  });
  const nameList = (names) => {
    const list = Array.from(names).sort();
    define(list, "contains", { value: (name) => list.includes(String(name)) });
    define(list, "item", { value: (index) => list[index] ?? null });
    return Object.freeze(list);
  };

  // ---- Requests ------------------------------------------------------------------------------
  class IDBRequest extends EventTarget {
    #state = { result: undefined, error: null, done: false, source: null, transaction: null };
    constructor(token) {
      guard(token);
      super();
      this.onsuccess = null;
      this.onerror = null;
    }
    static _state(request) { return request.#state; }
    get result() {
      if (!this.#state.done) throw fail("InvalidStateError", "the request is still pending");
      return this.#state.result;
    }
    get error() {
      if (!this.#state.done) throw fail("InvalidStateError", "the request is still pending");
      return this.#state.error;
    }
    get source() { return this.#state.source; }
    get transaction() { return this.#state.transaction; }
    get readyState() { return this.#state.done ? "done" : "pending"; }
  }
  const requestState = IDBRequest._state;
  delete IDBRequest._state;
  class IDBOpenDBRequest extends IDBRequest {
    constructor(token) {
      super(token);
      this.onblocked = null;
      this.onupgradeneeded = null;
    }
  }
  class IDBVersionChangeEvent extends Event {
    #oldVersion; #newVersion;
    constructor(type, init = {}) {
      super(type, init);
      this.#oldVersion = Number(init.oldVersion ?? 0);
      this.#newVersion = init.newVersion === undefined || init.newVersion === null ? null : Number(init.newVersion);
    }
    get oldVersion() { return this.#oldVersion; }
    get newVersion() { return this.#newVersion; }
  }
  // Fires an event, reporting what a listener throws instead of losing it.
  const fire = (target, event) => {
    try {
      return target.dispatchEvent(event);
    } catch (error) {
      global.reportError?.(error);
      return true;
    }
  };

  // A transaction takes requests while the task that created it runs, and
  // while one of its requests is being answered: `active` is that task, as
  // numbered by the host (`task()` is the number of the running one).
  const activate = (t) => { t.active = task(); };

  // ---- Transactions --------------------------------------------------------------------------
  class IDBTransaction extends EventTarget {
    #t;
    constructor(token, connection, names, mode, durability) {
      guard(token);
      super();
      this.#t = {
        connection, names, mode, durability, pending: 0, finished: false, aborted: false,
        error: null, saved: null, handles: new Map(), onDone: null, checking: false, active: -1,
      };
      activate(this.#t);
      this.oncomplete = null;
      this.onerror = null;
      this.onabort = null;
    }
    static _t(transaction) { return transaction.#t; }
    get objectStoreNames() { return nameList(this.#t.names); }
    get mode() { return this.#t.mode; }
    get durability() { return this.#t.durability; }
    get db() { return this.#t.connection.handle; }
    get error() { return this.#t.error; }
    objectStore(name) {
      const t = this.#t;
      if (t.finished) throw fail("InvalidStateError", "the transaction is finished");
      name = String(name);
      const store = t.connection.database.stores.get(name);
      if (!t.names.includes(name) || store === undefined) {
        throw fail("NotFoundError", "no object store has this name in the transaction");
      }
      if (!t.handles.has(name)) t.handles.set(name, new IDBObjectStore(internal, this, name));
      return t.handles.get(name);
    }
    commit() {
      const t = this.#t;
      if (t.finished) throw fail("InvalidStateError", "the transaction is finished");
      settle(this);
    }
    abort() {
      if (this.#t.finished) throw fail("InvalidStateError", "the transaction is finished");
      abortTransaction(this, null);
    }
  }
  const state = IDBTransaction._t;
  delete IDBTransaction._t;
  // Keeps what `transaction` must restore if it is aborted.
  const saveForAbort = (transaction) => {
    const t = state(transaction);
    if (t.saved !== null) return;
    const { database } = t.connection;
    t.saved = {
      version: database.version,
      stores: new Map(Array.from(database.stores, ([name, store]) => [name, copyStore(store)])),
    };
  };
  // Completes `transaction` once no request is pending. The check is
  // deferred, so that a listener or its microtasks can make more requests.
  const settle = (transaction) => {
    const t = state(transaction);
    if (t.checking || t.finished) return;
    t.checking = true;
    later(() => {
      t.checking = false;
      if (t.finished || t.pending > 0) return;
      t.finished = true;
      fire(transaction, new Event("complete"));
      t.onDone?.();
    });
  };
  const abortTransaction = (transaction, error) => {
    const t = state(transaction);
    if (t.finished) return;
    t.aborted = true;
    t.error = error;
    if (t.saved !== null) {
      const { database } = t.connection;
      // Only the stores in scope go back; an upgrade restores everything.
      if (t.mode === "versionchange") {
        database.stores = t.saved.stores;
        database.version = t.saved.version;
      } else {
        for (const name of t.names) {
          if (t.saved.stores.has(name)) database.stores.set(name, t.saved.stores.get(name));
        }
      }
    }
    t.finished = true;
    later(() => {
      fire(transaction, new Event("abort", { bubbles: true }));
      fire(t.connection.handle, new Event("abort"));
      t.onDone?.();
    });
  };
  // Runs `work` now and reports its outcome on a new request, later.
  const request = (transaction, source, work, existing) => {
    const t = state(transaction);
    if (t.finished || t.active !== task()) {
      throw fail("TransactionInactiveError", "the transaction is not active");
    }
    const made = existing ?? new IDBRequest(internal);
    const r = requestState(made);
    r.source = source;
    r.transaction = transaction;
    r.done = false;
    let result;
    let error = null;
    try {
      result = work();
    } catch (thrown) {
      // A constraint that fails is reported on the request, not thrown.
      if (!(thrown instanceof DOMException) || thrown.name !== "ConstraintError") throw thrown;
      error = thrown;
    }
    t.pending += 1;
    later(() => {
      t.pending -= 1;
      activate(t);
      if (t.aborted) {
        r.done = true;
        r.result = undefined;
        r.error = fail("AbortError", "the transaction was aborted");
        fire(made, new Event("error", { bubbles: true, cancelable: true }));
        return;
      }
      r.done = true;
      if (error === null) {
        r.result = result;
        r.error = null;
        fire(made, new Event("success"));
      } else {
        r.result = undefined;
        r.error = error;
        const kept = fire(made, new Event("error", { bubbles: true, cancelable: true }));
        fire(transaction, new Event("error"));
        fire(t.connection.handle, new Event("error"));
        if (kept) abortTransaction(transaction, error);
      }
      if (t.pending === 0) settle(transaction);
    });
    return made;
  };

  // ---- Object stores and indexes -------------------------------------------------------------
  const live = (handle) => {
    const { transaction, name } = handle;
    const t = state(transaction);
    const store = t.connection.database.stores.get(name);
    if (store === undefined || handle.deleted) throw fail("InvalidStateError", "the object store was deleted");
    if (t.finished || t.active !== task()) {
      throw fail("TransactionInactiveError", "the transaction is not active");
    }
    return store;
  };
  const writable = (handle) => {
    const store = live(handle);
    if (state(handle.transaction).mode === "readonly") {
      throw fail("ReadOnlyError", "the transaction is read-only");
    }
    saveForAbort(handle.transaction);
    return store;
  };
  const storeHandles = new WeakMap();
  const directions = ["next", "nextunique", "prev", "prevunique"];
  const many = (entries, range, count, pick) => {
    const limit = count === undefined || count === 0 ? Infinity : Number(count) >>> 0 || Infinity;
    const out = [];
    for (const entry of entries) {
      if (range !== null && !holds(range, entry.key)) continue;
      out.push(pick(entry));
      if (out.length >= limit) break;
    }
    return out;
  };
  // The arguments of `getAll` and its kin: a query and a count, or one
  // dictionary `{ query, count, direction }`.
  const listOptions = (query, count) => {
    const plain = query !== null && typeof query === "object" && !(query instanceof IDBKeyRange)
      && !(query instanceof Date) && !Array.isArray(query) && !isBinary(query);
    if (!plain) return { range: toRange(query, false), count, direction: "next" };
    const direction = query.direction === undefined ? "next" : String(query.direction);
    if (!directions.includes(direction)) throw new TypeError("unknown direction");
    return { range: toRange(query.query, false), count: query.count, direction };
  };
  // The entries a list request returns, in the order of its direction.
  const listed = (entries, options, pick) => {
    let list = entries.filter((entry) => options.range === null || holds(options.range, entry.key));
    if (options.direction.endsWith("unique")) {
      list = list.filter((entry, at) => at === 0 || compare(list[at - 1].key, entry.key) !== 0);
    }
    if (options.direction.startsWith("prev")) list.reverse();
    return many(list, null, options.count, pick);
  };
  class IDBRecord {
    #entry;
    constructor(token, entry) {
      guard(token);
      this.#entry = entry;
    }
    get key() { return keyOut(this.#entry.key); }
    get primaryKey() { return keyOut(this.#entry.primaryKey); }
    get value() { return this.#entry.shown ??= valueOut(this.#entry.value); }
  }
  const first = (entries, range) => entries.find((entry) => range === null || holds(range, entry.key));
  const valueOut = (value) => structuredClone(value);
  // The entry a cursor moves to: the first one after `from` (a position
  // `{ key, primaryKey }`, or `null` at the start) in `direction`, at or
  // past `target` when one is given.
  const step = (entries, range, direction, from, target, targetPrimary) => {
    const forward = direction.startsWith("next");
    const unique = direction.endsWith("unique");
    const list = entries.filter((entry) => range === null || holds(range, entry.key));
    if (!forward) list.reverse();
    const sign = forward ? 1 : -1;
    let found = null;
    for (const entry of list) {
      if (from !== null) {
        const order = sign * compare(entry.key, from.key);
        if (order < 0) continue;
        if (order === 0 && (unique || sign * compare(entry.primaryKey, from.primaryKey) <= 0)) continue;
      }
      if (target !== undefined) {
        const order = sign * compare(entry.key, target);
        if (order < 0) continue;
        if (order === 0 && targetPrimary !== undefined
          && sign * compare(entry.primaryKey, targetPrimary) < 0) continue;
      }
      found = entry;
      break;
    }
    // Backwards and unique: the entry of that key with the lowest primary key.
    if (found !== null && !forward && unique) {
      found = entries.find((entry) => compare(entry.key, found.key) === 0) ?? found;
    }
    return found;
  };
  class IDBCursor {
    #c;
    constructor(token, cursorState) {
      guard(token);
      this.#c = cursorState;
    }
    static _c(cursor) { return cursor.#c; }
    get source() { return this.#c.source; }
    get direction() { return this.#c.direction; }
    get key() { return keyOut(this.#c.at.key); }
    get primaryKey() { return keyOut(this.#c.at.primaryKey); }
    get request() { return this.#c.request; }
    #move(target, targetPrimary, count = 1) {
      const c = this.#c;
      if (!c.ready) throw fail("InvalidStateError", "the cursor is already moving");
      c.ready = false;
      request(c.transaction, c.source, () => {
        let entry = null;
        for (let moved = 0; moved < count; moved += 1) {
          entry = step(c.entries(), c.range, c.direction, c.at, target, targetPrimary);
          if (entry === null) break;
          c.at = { key: entry.key, primaryKey: entry.primaryKey, value: entry.value };
        }
        if (entry === null) return null;
        c.ready = true;
        return this;
      }, c.request);
    }
    continue(key) {
      const c = this.#c;
      live(c.store);
      let target;
      if (key !== undefined) {
        target = validKey(key);
        const order = compare(target, c.at.key);
        if (order === 0 || (order < 0) === c.direction.startsWith("next")) {
          throw fail("DataError", "the key is not ahead of the cursor");
        }
      }
      this.#move(target);
    }
    continuePrimaryKey(key, primaryKey) {
      const c = this.#c;
      live(c.store);
      if (!(c.source instanceof IDBIndex) || c.direction.endsWith("unique")) {
        throw fail("InvalidAccessError", "continuePrimaryKey needs an index and a non-unique direction");
      }
      const [target, targetPrimary] = [validKey(key), validKey(primaryKey)];
      const sign = c.direction === "next" ? 1 : -1;
      const order = sign * compare(target, c.at.key);
      if (order < 0 || (order === 0 && sign * compare(targetPrimary, c.at.primaryKey) <= 0)) {
        throw fail("DataError", "the position is not ahead of the cursor");
      }
      this.#move(target, targetPrimary);
    }
    advance(count) {
      count = Number(count);
      if (!(count > 0) || !Number.isFinite(count)) throw new TypeError("advance() takes a positive count");
      live(this.#c.store);
      this.#move(undefined, undefined, Math.floor(count));
    }
    update(value) {
      const c = this.#c;
      const store = writable(c.store);
      if (!c.ready || c.keyOnly) throw fail("InvalidStateError", "the cursor has no value to update");
      const clone = structuredClone(value);
      if (store.keyPath !== null) {
        const key = extractKey(clone, store.keyPath);
        if (key === undefined || key === null || compare(key, c.at.primaryKey) !== 0) {
          throw fail("DataError", "the value does not keep the key of the record");
        }
      }
      return request(c.transaction, this, () => putRecord(store, clone, c.at.primaryKey, true));
    }
    delete() {
      const c = this.#c;
      const store = writable(c.store);
      if (!c.ready || c.keyOnly) throw fail("InvalidStateError", "the cursor has no record to delete");
      return request(c.transaction, this, () => {
        const at = findRecord(store, c.at.primaryKey);
        if (at >= 0) store.records.splice(at, 1);
        return undefined;
      });
    }
  }
  const cursorState = IDBCursor._c;
  delete IDBCursor._c;
  class IDBCursorWithValue extends IDBCursor {
    get value() {
      const c = cursorState(this);
      // The same object between two moves, as scripts may edit it before `update`.
      if (c.shown !== c.at) {
        c.shown = c.at;
        c.shownValue = valueOut(c.at.value);
      }
      return c.shownValue;
    }
  }
  const openCursor = (source, storeHandle, entries, query, direction, keyOnly) => {
    direction = direction === undefined ? "next" : String(direction);
    if (!directions.includes(direction)) throw new TypeError("unknown cursor direction");
    const range = toRange(query, false);
    const { transaction } = storeHandle;
    const made = new IDBRequest(internal);
    const c = {
      source, store: storeHandle, transaction, entries, range, direction, keyOnly,
      at: null, ready: false, request: made,
    };
    const cursor = keyOnly ? new IDBCursor(internal, c) : new IDBCursorWithValue(internal, c);
    return request(transaction, source, () => {
      const entry = step(entries(), range, direction, null);
      if (entry === null) return null;
      c.at = { key: entry.key, primaryKey: entry.primaryKey, value: entry.value };
      c.ready = true;
      return cursor;
    }, made);
  };
  // Stores `value` under `key`; `replace` allows an existing record.
  const putRecord = (store, value, key, replace) => {
    const at = position(store.records, key);
    const exists = at < store.records.length && compare(store.records[at].key, key) === 0;
    if (exists && !replace) throw fail("ConstraintError", "a record already has this key");
    for (const index of store.indexes.values()) {
      if (!index.unique) continue;
      const keys = indexKeys(index, value);
      for (const record of store.records) {
        if (compare(record.key, key) === 0) continue;
        if (indexKeys(index, record.value).some((other) => keys.some((mine) => compare(mine, other) === 0))) {
          throw fail("ConstraintError", "a unique index already has this key");
        }
      }
    }
    if (exists) store.records[at] = { key, value };
    else store.records.splice(at, 0, { key, value });
    return keyOut(key);
  };
  class IDBIndex {
    #store; #name;
    constructor(token, store, name) {
      guard(token);
      this.#store = store;
      this.#name = name;
    }
    // The index, after the checks in the order of the standard: deleted
    // (InvalidStateError), then not active (TransactionInactiveError).
    #index() {
      const { transaction, name, deleted } = this.#store;
      const store = state(transaction).connection.database.stores.get(name);
      const index = deleted ? undefined : store?.indexes.get(this.#name);
      if (index === undefined) throw fail("InvalidStateError", "the index was deleted");
      live(this.#store);
      return index;
    }
    #entries() {
      const index = this.#index();
      return indexEntries(live(this.#store), index);
    }
    #ask(work) {
      this.#index();
      return request(this.#store.transaction, this, work);
    }
    get name() { return this.#name; }
    set name(value) {
      const next = String(value);
      const transaction = this.#store.transaction;
      if (state(transaction).mode !== "versionchange") {
        throw fail("InvalidStateError", "an index is renamed during an upgrade");
      }
      const index = this.#index();
      const store = writable(this.#store);
      if (next === this.#name) return;
      if (store.indexes.has(next)) throw fail("ConstraintError", "the object store already has this index");
      store.indexes.delete(this.#name);
      index.name = next;
      store.indexes.set(next, index);
      this.#store.object._renamed(this.#name, next, this);
      this.#name = next;
    }
    get objectStore() { return this.#store.object; }
    get keyPath() {
      const path = this.#index().keyPath;
      return Array.isArray(path) ? path.slice() : path;
    }
    get unique() { return this.#index().unique; }
    get multiEntry() { return this.#index().multiEntry; }
    get(query) {
      this.#index();
      const range = toRange(query, true);
      return this.#ask(() => {
        const entry = first(this.#entries(), range);
        return entry === undefined ? undefined : valueOut(entry.value);
      });
    }
    getKey(query) {
      this.#index();
      const range = toRange(query, true);
      return this.#ask(() => {
        const entry = first(this.#entries(), range);
        return entry === undefined ? undefined : keyOut(entry.primaryKey);
      });
    }
    getAll(query, count) {
      this.#index();
      const options = listOptions(query, count);
      return this.#ask(() => listed(this.#entries(), options, (entry) => valueOut(entry.value)));
    }
    getAllKeys(query, count) {
      this.#index();
      const options = listOptions(query, count);
      return this.#ask(() => listed(this.#entries(), options, (entry) => keyOut(entry.primaryKey)));
    }
    getAllRecords(options = {}) {
      this.#index();
      const given = listOptions(options ?? {}, undefined);
      return this.#ask(() => listed(this.#entries(), given, (entry) => new IDBRecord(internal, { ...entry })));
    }
    count(query) {
      this.#index();
      const range = toRange(query, false);
      return this.#ask(() => many(this.#entries(), range, undefined, () => 0).length);
    }
    openCursor(query, direction) {
      this.#index();
      return openCursor(this, this.#store, () => this.#entries(), query, direction, false);
    }
    openKeyCursor(query, direction) {
      this.#index();
      return openCursor(this, this.#store, () => this.#entries(), query, direction, true);
    }
  }
  class IDBObjectStore {
    #indexes = new Map();
    constructor(token, transaction, name) {
      guard(token);
      storeHandles.set(this, { transaction, name, deleted: false, object: this });
    }
    get #h() { return storeHandles.get(this); }
    get name() { return this.#h.name; }
    set name(value) {
      const next = String(value);
      const h = this.#h;
      const t = state(h.transaction);
      if (t.mode !== "versionchange") {
        throw fail("InvalidStateError", "an object store is renamed during an upgrade");
      }
      const store = writable(h);
      if (next === h.name) return;
      const { stores } = t.connection.database;
      if (stores.has(next)) throw fail("ConstraintError", "an object store already has this name");
      stores.delete(h.name);
      store.name = next;
      stores.set(next, store);
      t.handles.delete(h.name);
      t.handles.set(next, this);
      t.names = t.names.map((name) => (name === h.name ? next : name));
      h.name = next;
    }
    _renamed(from, to, index) {
      this.#indexes.delete(from);
      this.#indexes.set(to, index);
    }
    get transaction() { return this.#h.transaction; }
    get keyPath() {
      const path = live(this.#h).keyPath;
      return Array.isArray(path) ? path.slice() : path;
    }
    get autoIncrement() { return live(this.#h).autoIncrement; }
    get indexNames() { return nameList(live(this.#h).indexes.keys()); }
    #store(value, key, replace) {
      const store = writable(this.#h);
      if (store.keyPath !== null && key !== undefined) {
        throw fail("DataError", "the object store takes its keys from the values");
      }
      if (store.keyPath === null && !store.autoIncrement && key === undefined) {
        throw fail("DataError", "the object store needs a key");
      }
      let given = key === undefined ? undefined : validKey(key);
      const clone = structuredClone(value);
      if (store.keyPath !== null) {
        const found = extractKey(clone, store.keyPath);
        if (found === null) throw fail("DataError", "the value at the key path is not a valid key");
        if (found === undefined && (!store.autoIncrement || clone === null || typeof clone !== "object")) {
          throw fail("DataError", "the value has no key at the key path");
        }
        given = found;
      }
      return request(this.#h.transaction, this, () => {
        let recordKey = given;
        if (recordKey === undefined) {
          recordKey = store.nextKey;
          store.nextKey += 1;
          if (store.keyPath !== null) injectKey(clone, store.keyPath, recordKey);
        } else if (store.autoIncrement && typeof recordKey === "number" && recordKey >= store.nextKey) {
          store.nextKey = Math.floor(recordKey) + 1;
        }
        return putRecord(store, clone, recordKey, replace);
      });
    }
    put(value, key) { return this.#store(value, key, true); }
    add(value, key) { return this.#store(value, key, false); }
    delete(query) {
      const store = writable(this.#h);
      const range = toRange(query, true);
      return request(this.#h.transaction, this, () => {
        store.records = store.records.filter((record) => !holds(range, record.key));
        return undefined;
      });
    }
    clear() {
      const store = writable(this.#h);
      return request(this.#h.transaction, this, () => {
        store.records = [];
        return undefined;
      });
    }
    #ask(work) {
      const store = live(this.#h);
      return request(this.#h.transaction, this, () => work(store));
    }
    get(query) {
      live(this.#h);
      const range = toRange(query, true);
      return this.#ask((store) => {
        const entry = first(storeEntries(store), range);
        return entry === undefined ? undefined : valueOut(entry.value);
      });
    }
    getKey(query) {
      live(this.#h);
      const range = toRange(query, true);
      return this.#ask((store) => {
        const entry = first(storeEntries(store), range);
        return entry === undefined ? undefined : keyOut(entry.key);
      });
    }
    getAll(query, count) {
      live(this.#h);
      const options = listOptions(query, count);
      return this.#ask((store) => listed(storeEntries(store), options, (entry) => valueOut(entry.value)));
    }
    getAllKeys(query, count) {
      live(this.#h);
      const options = listOptions(query, count);
      return this.#ask((store) => listed(storeEntries(store), options, (entry) => keyOut(entry.key)));
    }
    getAllRecords(options = {}) {
      live(this.#h);
      const given = listOptions(options ?? {}, undefined);
      return this.#ask((store) => listed(storeEntries(store), given, (entry) => new IDBRecord(internal, { ...entry })));
    }
    count(query) {
      live(this.#h);
      const range = toRange(query, false);
      return this.#ask((store) => many(storeEntries(store), range, undefined, () => 0).length);
    }
    openCursor(query, direction) {
      live(this.#h);
      return openCursor(this, this.#h, () => storeEntries(live(this.#h)), query, direction, false);
    }
    openKeyCursor(query, direction) {
      live(this.#h);
      return openCursor(this, this.#h, () => storeEntries(live(this.#h)), query, direction, true);
    }
    index(name) {
      name = String(name);
      const store = live(this.#h);
      if (!store.indexes.has(name)) throw fail("NotFoundError", "the object store has no index of this name");
      if (!this.#indexes.has(name)) this.#indexes.set(name, new IDBIndex(internal, this.#h, name));
      return this.#indexes.get(name);
    }
    createIndex(name, keyPath, options = {}) {
      if (state(this.#h.transaction).mode !== "versionchange") {
        throw fail("InvalidStateError", "an index is created during an upgrade");
      }
      const store = writable(this.#h);
      name = String(name);
      if (store.indexes.has(name)) throw fail("ConstraintError", "the object store already has this index");
      if (!validKeyPath(keyPath)) throw fail("SyntaxError", "the key path is not valid");
      const multiEntry = Boolean(options?.multiEntry);
      if (multiEntry && Array.isArray(keyPath)) {
        throw fail("InvalidAccessError", "a multiEntry index cannot have an array key path");
      }
      const index = { name, keyPath: normalPath(keyPath), unique: Boolean(options?.unique), multiEntry };
      store.indexes.set(name, index);
      if (index.unique) {
        const keys = indexEntries(store, index).map((entry) => entry.key);
        if (keys.some((key, at) => at > 0 && compare(keys[at - 1], key) === 0)) {
          abortTransaction(this.#h.transaction, fail("ConstraintError", "the records break the unique index"));
        }
      }
      return this.index(name);
    }
    deleteIndex(name) {
      if (state(this.#h.transaction).mode !== "versionchange") {
        throw fail("InvalidStateError", "an index is deleted during an upgrade");
      }
      const store = writable(this.#h);
      name = String(name);
      if (!store.indexes.delete(name)) throw fail("NotFoundError", "the object store has no index of this name");
      this.#indexes.delete(name);
    }
  }
  // ---- Databases -----------------------------------------------------------------------------
  class IDBDatabase extends EventTarget {
    #connection;
    constructor(token, connection) {
      guard(token);
      super();
      this.#connection = connection;
      connection.handle = this;
      this.onabort = null;
      this.onclose = null;
      this.onerror = null;
      this.onversionchange = null;
    }
    get name() { return this.#connection.database.name; }
    get version() { return this.#connection.version; }
    get objectStoreNames() { return nameList(this.#connection.database.stores.keys()); }
    #upgrade() {
      const transaction = this.#connection.upgrade;
      if (!transaction || state(transaction).finished) {
        throw fail("InvalidStateError", "object stores change during an upgrade");
      }
      if (state(transaction).active !== task()) {
        throw fail("TransactionInactiveError", "the upgrade transaction is not active");
      }
      saveForAbort(transaction);
      return transaction;
    }
    createObjectStore(name, options = {}) {
      const transaction = this.#upgrade();
      name = String(name);
      const keyPath = options?.keyPath ?? null;
      if (keyPath !== null && !validKeyPath(keyPath)) throw fail("SyntaxError", "the key path is not valid");
      const { stores } = this.#connection.database;
      if (stores.has(name)) throw fail("ConstraintError", "an object store already has this name");
      const autoIncrement = Boolean(options?.autoIncrement);
      if (autoIncrement && (keyPath === "" || Array.isArray(keyPath))) {
        throw fail("InvalidAccessError", "a key generator needs a plain key path");
      }
      stores.set(name, {
        name, keyPath: keyPath === null ? null : normalPath(keyPath), autoIncrement, nextKey: 1,
        records: [], indexes: new Map(),
      });
      state(transaction).names.push(name);
      return transaction.objectStore(name);
    }
    deleteObjectStore(name) {
      const transaction = this.#upgrade();
      name = String(name);
      if (!this.#connection.database.stores.delete(name)) {
        throw fail("NotFoundError", "no object store has this name");
      }
      const t = state(transaction);
      const handle = t.handles.get(name);
      if (handle) storeHandles.get(handle).deleted = true;
      t.handles.delete(name);
      t.names = t.names.filter((other) => other !== name);
    }
    transaction(names, mode = "readonly", options = {}) {
      const connection = this.#connection;
      if (connection.upgrade && !state(connection.upgrade).finished) {
        throw fail("InvalidStateError", "an upgrade is running");
      }
      if (connection.closed) throw fail("InvalidStateError", "the connection is closed");
      const scope = Array.from(new Set(typeof names === "string" ? [names] : Array.from(names, String)));
      for (const name of scope) {
        if (!connection.database.stores.has(name)) throw fail("NotFoundError", "no object store has this name");
      }
      if (scope.length === 0) throw fail("InvalidAccessError", "a transaction needs an object store");
      if (mode !== "readonly" && mode !== "readwrite") throw new TypeError("unknown transaction mode");
      const transaction = new IDBTransaction(internal, connection, scope, mode, options?.durability ?? "default");
      // Without a request by the end of this task, it completes.
      settle(transaction);
      return transaction;
    }
    close() {
      this.#connection.closed = true;
      this.#connection.database.connections.delete(this.#connection);
    }
  }

  // ---- The factory ---------------------------------------------------------------------------
  const settleOpen = (made, work) => {
    later(() => {
      const r = requestState(made);
      r.request = made;
      try {
        work(r);
      } catch (error) {
        r.done = true;
        r.result = undefined;
        r.error = error;
        fire(made, new Event("error", { bubbles: true, cancelable: true }));
      }
    });
    return made;
  };
  const succeed = (made, result) => {
    const r = requestState(made);
    r.done = true;
    r.result = result;
    r.error = null;
    fire(made, new Event("success"));
  };
  class IDBFactory {
    constructor(token) { guard(token); }
    open(name, version) {
      name = String(name);
      if (version !== undefined) {
        version = Number(version);
        if (!(version >= 1) || !Number.isSafeInteger(Math.floor(version))) {
          throw new TypeError("the version must be a positive integer");
        }
        version = Math.floor(version);
      }
      return settleOpen(new IDBOpenDBRequest(internal), (r) => {
        let database = databases.get(name);
        const created = database === undefined;
        if (created) {
          database = { name, version: 0, stores: new Map(), connections: new Set() };
          databases.set(name, database);
        }
        const wanted = version ?? (database.version || 1);
        if (wanted < database.version) {
          throw fail("VersionError", "the database has a higher version");
        }
        const connection = { database, version: wanted, closed: false, upgrade: null, handle: null };
        const handle = new IDBDatabase(internal, connection);
        const made = r.request;
        if (wanted === database.version) {
          database.connections.add(connection);
          succeed(made, handle);
          return;
        }
        const oldVersion = database.version;
        for (const other of Array.from(database.connections)) {
          fire(other.handle, new IDBVersionChangeEvent("versionchange", { oldVersion, newVersion: wanted }));
        }
        const transaction = new IDBTransaction(
          internal, connection, Array.from(database.stores.keys()), "versionchange", "default",
        );
        connection.upgrade = transaction;
        saveForAbort(transaction);
        database.version = wanted;
        database.connections.add(connection);
        r.done = true;
        r.result = handle;
        r.transaction = transaction;
        state(transaction).onDone = () => {
          r.transaction = null;
          connection.upgrade = null;
          if (state(transaction).aborted || connection.closed) {
            if (state(transaction).aborted) connection.version = oldVersion;
            connection.closed = true;
            database.connections.delete(connection);
            if (created) databases.delete(name);
            r.result = undefined;
            r.error = fail("AbortError", "the upgrade was aborted");
            fire(made, new Event("error", { bubbles: true, cancelable: true }));
          } else {
            later(() => succeed(made, handle));
          }
        };
        activate(state(transaction));
        fire(made, new IDBVersionChangeEvent("upgradeneeded", { oldVersion, newVersion: wanted }));
        settle(transaction);
      });
    }
    deleteDatabase(name) {
      name = String(name);
      return settleOpen(new IDBOpenDBRequest(internal), (r) => {
        const database = databases.get(name);
        const oldVersion = database?.version ?? 0;
        if (database) {
          for (const other of Array.from(database.connections)) {
            fire(other.handle, new IDBVersionChangeEvent("versionchange", { oldVersion, newVersion: null }));
            other.closed = true;
          }
          databases.delete(name);
        }
        r.done = true;
        r.result = undefined;
        r.error = null;
        fire(r.request, new IDBVersionChangeEvent("success", { oldVersion, newVersion: null }));
      });
    }
    databases() {
      return Promise.resolve(Array.from(databases.values())
        .filter((database) => database.version > 0)
        .map((database) => ({ name: database.name, version: database.version })));
    }
    cmp(first, second) {
      return compare(validKey(first), validKey(second));
    }
  }

  for (const [name, Interface] of Object.entries({
    IDBRequest, IDBOpenDBRequest, IDBVersionChangeEvent, IDBTransaction, IDBCursor,
    IDBCursorWithValue, IDBIndex, IDBObjectStore, IDBDatabase, IDBFactory, IDBRecord,
  })) {
    tag(Interface, name);
    expose(name, Interface);
  }
  const factory = new IDBFactory(internal);
  define(global, "indexedDB", { get: () => factory, enumerable: true, configurable: true });
})
