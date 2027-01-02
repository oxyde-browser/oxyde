// Éléments personnalisés, `DOMParser` et contenu des gabarits.
//
// Fonction appelée par le moteur avec :
//   parseHtmlDocument(texte) -> nouveau document HTML analysé depuis `texte` ;
//   attachShadowRoot(hôte, ouvert) -> racine du nouvel arbre fantôme, ou null ;
//   shadowRootOf(élément)       -> sa racine fantôme (ouverte ou non), ou null ;
//   shadowHostOf(nœud)          -> l'hôte dont il est la racine fantôme, ou null ;
//   assignedSlotOf(nœud)        -> l'emplacement où il est distribué, ou null ;
//   assignedNodesOf(emplacement) -> tableau des nœuds qui y sont distribués ;
//   deepFocused()               -> l'élément qui a le focus, fût-il dans un arbre fantôme ;
//   shadowRootList()            -> [racine, ouverte, …] pour chaque arbre fantôme du document ;
//   parseXmlDocument(texte, type) -> nouveau document XML de type `type`, ou, si `texte`
//                                  est mal formé, le message de la faute (une chaîne) ;
//   defineCustomElement(nom, attributs) -> enregistre la définition dans le document, qui met
//                                  dès lors en file les réactions de ses éléments ;
//   markCustomElement(élément)  -> l'élément est personnalisé : ses mutations réagissent ;
//   setInterface(object, prototype) -> gives a host object the prototype of its own interface,
//                                  which does not count as a change made by the page;
//   documentAll(document)       -> the live collection of `document.all`, false in a condition;
//   setReactionHandler(fonction) -> la fonction que le moteur appelle pour chaque réaction.
//
// LIMITES CONNUES
// - Éléments personnalisés : le document met les réactions en file à
//   chaque mutation et le moteur les remet ici à la fin de l'opération
//   qui les a causées (voir `reactions.rs`) ; ce fichier ne garde que les
//   définitions, les constructeurs et l'appel des rappels. Pas d'éléments
//   natifs personnalisés (`extends`, attribut `is`) ; `ElementInternals`
//   existe sans effet sur les formulaires ; une copie (`cloneNode`) n'est mise à niveau
//   qu'à son insertion dans le document.
// - Shadow DOM : `adoptedStyleSheets` est rendu par des éléments `<style>`
//   ajoutés à l'arbre (voir plus bas) ; l'arbre fantôme déclaratif
//   (`<template shadowrootmode>`) n'est pris qu'à l'analyse du document de
//   la page (ni cadres, ni `setHTMLUnsafe`), sans ses options
//   (`shadowrootdelegatesfocus`…) ; pas de `slot.assign()` ; `innerHTML`
//   d'une racine fantôme analyse son texte comme le contenu d'un `<div>` ;
//   `slotchange` ne part que pour un hôte relié au document, à la fin de
//   la tâche ; `delegatesFocus` est retenu sans effet ; les rappels d'un
//   élément personnalisé d'un arbre fantôme partent dans l'ordre des
//   mutations, parfois avant ceux de son hôte.
// - `DOMParser` : un document XML mal formé rend un document `parsererror`
//   (à la manière de Firefox), sans le début du document fautif.
// - `template.content` : le contenu reste sous l'élément tant qu'un script
//   n'a pas lu `content` ; il passe alors dans un document sans fenêtre.
// - `document.write()` : le document est déjà analysé en entier quand les
//   scripts s'exécutent ; pendant un script, le texte écrit est analysé à
//   part et inséré juste après ce script (dans `<body>` s'il s'agit de
//   contenu écrit depuis `<head>`). Chaque appel est analysé seul : une
//   balise ouverte par un appel et fermée par un autre se referme dès le
//   premier. Un script externe écrit ainsi se charge sans bloquer la suite.
//   Hors d'un script (minuteur, événement), `write()` remplace le document,
//   sans retirer ses écouteurs ni relancer `load`.
(function (parseHtmlDocument, attachShadowRoot, shadowRootOf, shadowHostOf, assignedSlotOf,
  assignedNodesOf, deepFocused, shadowRootList, parseXmlDocument, defineCustomElement,
  markCustomElement, setReactionHandler, setSheetText, sheetNumber, elementsUnder, hostServes, hostGet, hostSet,
  setInterface, documentAll, elementShadowGetter,
  setTemplateContent) {
  "use strict";
  const global = globalThis;
  const define = Object.defineProperty;
  const expose = (name, value) => {
    define(global, name, { value, writable: true, enumerable: false, configurable: true });
  };

  const tag = (ctor, name) => {
    define(ctor.prototype, Symbol.toStringTag, { value: name, configurable: true });
  };

  // ---- Interfaces que les pages nomment sans s'en servir --------------------------------------------------
  // Des bibliothèques lisent `Window.prototype`, `SVGElement.prototype`… dès
  // leur chargement : l'interface doit exister, même réduite.
  const illegal = (name) => ({ [name]: function () { throw new TypeError("illegal constructor"); } }[name]);
  // Interface d'un objet unique (`window`, `navigator`…) : son prototype
  // s'intercale devant celui de l'objet.
  const singleton = (name, instance) => {
    if (name in global || instance === undefined || instance === null) return;
    const Interface = illegal(name);
    try {
      const prototype = Object.create(Object.getPrototypeOf(instance));
      setInterface(instance, prototype);
      Interface.prototype = prototype;
      define(prototype, "constructor", { value: Interface, writable: true, configurable: true });
    } catch {
      Interface.prototype = Object.getPrototypeOf(instance);
    }
    tag(Interface, name);
    expose(name, Interface);
  };
  // La fenêtre est une cible d'événements : ses méthodes d'écoute se lisent
  // aussi sur `EventTarget.prototype`, où des bibliothèques vont les chercher.
  if (typeof global.EventTarget?.prototype?.addEventListener === "function"
    && Object.getPrototypeOf(global) === Object.prototype) {
    try {
      setInterface(global, global.EventTarget.prototype);
    } catch {
      // L'objet global garde alors son prototype.
    }
  }
  singleton("Window", global);
  // Accès par nom et par rang dans les collections.
  const collection = global.HTMLCollection?.prototype;
  if (collection !== undefined && typeof collection.namedItem !== "function") {
    define(collection, "namedItem", {
      value: function namedItem(name) {
        const wanted = String(name);
        if (wanted === "") return null;
        for (const element of Array.from(this)) {
          if (element.id === wanted || element.getAttribute("name") === wanted) return element;
        }
        return null;
      },
      writable: true, enumerable: true, configurable: true,
    });
  }
  singleton("Navigator", global.navigator);
  singleton("Performance", global.performance);
  singleton("Screen", global.screen);
  singleton("History", global.history);
  singleton("Location", global.location);
  singleton("Crypto", global.crypto);
  singleton("VisualViewport", global.visualViewport);
  singleton("BarProp", global.locationbar);
  // Interfaces dérivées d'une interface connue.
  const derived = (name, Parent, belongs) => {
    if (name in global || typeof Parent !== "function") return;
    const Interface = illegal(name);
    Interface.prototype = Object.create(Parent.prototype, {
      constructor: { value: Interface, writable: true, configurable: true },
    });
    Object.setPrototypeOf(Interface, Parent);
    if (belongs !== undefined) {
      define(Interface, Symbol.hasInstance, { value: (item) => belongs(item), configurable: true });
    }
    tag(Interface, name);
    expose(name, Interface);
  };
  const SVG_NS = "http://www.w3.org/2000/svg";
  const isSvg = (item) => item instanceof global.Element && item.namespaceURI === SVG_NS;
  derived("SVGElement", global.Element, isSvg);
  derived("SVGGraphicsElement", global.SVGElement, isSvg);
  derived("SVGSVGElement", global.SVGGraphicsElement, (item) => isSvg(item) && item.localName === "svg");
  derived("HTMLUnknownElement", global.HTMLElement, () => false);
  if (!("HTMLDocument" in global)) expose("HTMLDocument", global.Document);
  for (const name of ["MutationRecord", "DOMStringMap", "ValidityState", "FileList", "StyleSheet"]) {
    if (!(name in global)) {
      const Interface = illegal(name);
      tag(Interface, name);
      expose(name, Interface);
    }
  }
  // ---- Listes que les pages parcourent sans attendre de contenu ------------------------------------------
  // Une bibliothèque lit `input.files.length`, `video.textTracks.length` ou
  // `event.dataTransfer.types` sans vérifier que la liste existe : chacune
  // doit être un objet, même vide.
  const indexed = (list, items) => {
    items.forEach((item, rank) => {
      define(list, rank, { value: item, enumerable: true, configurable: true });
    });
  };
  // `FileList` (File API §5). LIMITE : aucun sélecteur de fichiers, la liste
  // d'un champ est toujours vide ; seul `DataTransfer` en remplit une.
  const fileLists = new WeakMap();
  const newFileList = (files) => {
    const list = Object.create(FileList.prototype);
    fileLists.set(list, files);
    indexed(list, files);
    return list;
  };
  class FileList {
    constructor() { throw new TypeError("illegal constructor"); }
    get length() { return fileLists.get(this).length; }
    item(rank) { return fileLists.get(this)[rank >>> 0] ?? null; }
    [Symbol.iterator]() { return fileLists.get(this)[Symbol.iterator](); }
  }
  tag(FileList, "FileList");
  expose("FileList", FileList);
  const inputFiles = new WeakMap();
  define(global.HTMLInputElement.prototype, "files", {
    get() {
      if (this.type !== "file") return null;
      if (!inputFiles.has(this)) inputFiles.set(this, newFileList([]));
      return inputFiles.get(this);
    },
    set(value) {
      if (this.type === "file" && value instanceof FileList) inputFiles.set(this, value);
    },
    enumerable: true,
    configurable: true,
  });

  // `DataTransfer` (HTML §6.11.3). LIMITE : pas de glisser-déposer ni de
  // presse-papiers pilotés par le navigateur ; l'objet sert aux pages qui
  // en construisent un et aux événements qu'elles fabriquent.
  class DataTransferItem {
    #kind; #type; #data;
    constructor(kind, type, data) {
      if (!creatingItem) throw new TypeError("illegal constructor");
      this.#kind = kind; this.#type = type; this.#data = data;
    }
    get kind() { return this.#kind; }
    get type() { return this.#type; }
    getAsFile() { return this.#kind === "file" ? this.#data : null; }
    getAsString(callback) {
      if (this.#kind !== "string" || typeof callback !== "function") return;
      const data = this.#data;
      queueMicrotask(() => callback(data));
    }
  }
  let creatingItem = false;
  const newItem = (kind, type, data) => {
    creatingItem = true;
    try {
      const item = new DataTransferItem(kind, type, data);
      itemData.set(item, data);
      return item;
    } finally { creatingItem = false; }
  };
  const itemData = new WeakMap();
  tag(DataTransferItem, "DataTransferItem");
  expose("DataTransferItem", DataTransferItem);
  class DataTransferItemList {
    #items;
    constructor(items) {
      if (!Array.isArray(items) || !itemLists.has(items)) throw new TypeError("illegal constructor");
      this.#items = items;
    }
    // Rangs lisibles (`items[0]`) : reposés après chaque changement.
    #renumber(before) {
      for (let rank = 0; rank < before; rank += 1) delete this[rank];
      indexed(this, this.#items);
    }
    get length() { return this.#items.length; }
    add(data, type) {
      if (data instanceof global.File) {
        const item = newItem("file", data.type, data);
        this.#items.push(item);
        this.#renumber(this.#items.length - 1);
        return item;
      }
      if (arguments.length < 2) throw new TypeError("add expects a datum and a type");
      const format = String(type).toLowerCase();
      if (this.#items.some((item) => item.kind === "string" && item.type === format)) {
        throw new DOMException("this type is already present", "NotSupportedError");
      }
      const item = newItem("string", format, String(data));
      this.#items.push(item);
      this.#renumber(this.#items.length - 1);
      return item;
    }
    remove(rank) {
      const before = this.#items.length;
      this.#items.splice(rank >>> 0, 1);
      this.#renumber(before);
    }
    clear() {
      const before = this.#items.length;
      this.#items.length = 0;
      this.#renumber(before);
    }
    [Symbol.iterator]() { return this.#items[Symbol.iterator](); }
  }
  const itemLists = new WeakSet();
  tag(DataTransferItemList, "DataTransferItemList");
  expose("DataTransferItemList", DataTransferItemList);
  const format = (name) => {
    const lower = String(name).toLowerCase();
    return lower === "text" ? "text/plain" : lower === "url" ? "text/uri-list" : lower;
  };
  class DataTransfer {
    #items = [];
    #list;
    dropEffect = "none";
    effectAllowed = "none";
    constructor() {
      itemLists.add(this.#items);
      this.#list = new DataTransferItemList(this.#items);
    }
    get items() { return this.#list; }
    get types() {
      const types = this.#items.filter((item) => item.kind === "string").map((item) => item.type);
      if (this.#items.some((item) => item.kind === "file")) types.push("Files");
      return Object.freeze(types);
    }
    get files() {
      return newFileList(this.#items.filter((item) => item.kind === "file").map((item) => item.getAsFile()));
    }
    getData(name) {
      const wanted = format(name);
      const item = this.#items.find((entry) => entry.kind === "string" && entry.type === wanted);
      return item ? itemData.get(item) : "";
    }
    setData(name, data) {
      const wanted = format(name);
      const rank = this.#items.findIndex((item) => item.kind === "string" && item.type === wanted);
      if (rank >= 0) this.#list.remove(rank);
      this.#list.add(String(data), wanted);
    }
    clearData(name) {
      const wanted = name === undefined ? null : format(name);
      for (let rank = this.#items.length - 1; rank >= 0; rank -= 1) {
        const item = this.#items[rank];
        if (item.kind === "string" && (wanted === null || item.type === wanted)) this.#list.remove(rank);
      }
    }
    setDragImage() {}
  }
  tag(DataTransfer, "DataTransfer");
  expose("DataTransfer", DataTransfer);

  // Pistes et plages d'un média (HTML §4.8.11). LIMITE : pas de lecture, donc
  // aucune piste et aucune plage ; les listes existent et restent vides.
  const emptyList = (name, Parent, members = {}) => {
    const Interface = illegal(name);
    if (Parent) {
      Object.setPrototypeOf(Interface.prototype, Parent.prototype);
      Object.setPrototypeOf(Interface, Parent);
    }
    define(Interface.prototype, "length", { get() { return 0; }, enumerable: true, configurable: true });
    for (const [key, value] of Object.entries(members)) {
      define(Interface.prototype, key, { value, writable: true, enumerable: true, configurable: true });
    }
    define(Interface.prototype, Symbol.iterator, {
      value: function values() { return [][Symbol.iterator](); }, writable: true, configurable: true,
    });
    tag(Interface, name);
    expose(name, Interface);
    return Interface;
  };
  const trackMembers = {
    getTrackById() { return null; }, onchange: null, onaddtrack: null, onremovetrack: null,
  };
  const TextTrackList = emptyList("TextTrackList", global.EventTarget, trackMembers);
  const AudioTrackList = emptyList("AudioTrackList", global.EventTarget, trackMembers);
  const VideoTrackList = emptyList("VideoTrackList", global.EventTarget, trackMembers);
  const outOfRange = () => { throw new DOMException("index out of range", "IndexSizeError"); };
  const TimeRanges = emptyList("TimeRanges", null, { start: outOfRange, end: outOfRange });
  const mediaLists = new WeakMap();
  const mediaList = (name, Interface) => ({
    get() {
      let lists = mediaLists.get(this);
      if (!lists) mediaLists.set(this, lists = {});
      // Une piste garde son identité ; une plage est un instantané neuf.
      if (Interface === TimeRanges) return Object.create(Interface.prototype);
      return lists[name] ??= Object.create(Interface.prototype);
    },
    enumerable: true,
    configurable: true,
  });
  for (const Media of [global.HTMLVideoElement, global.HTMLAudioElement]) {
    if (!Media) continue;
    define(Media.prototype, "textTracks", mediaList("textTracks", TextTrackList));
    define(Media.prototype, "audioTracks", mediaList("audioTracks", AudioTrackList));
    define(Media.prototype, "videoTracks", mediaList("videoTracks", VideoTrackList));
    define(Media.prototype, "buffered", mediaList("buffered", TimeRanges));
    define(Media.prototype, "played", mediaList("played", TimeRanges));
    define(Media.prototype, "seekable", mediaList("seekable", TimeRanges));
  }

  // `item(rang)` d'un style : le nom de la propriété à ce rang, sinon "".
  if (global.CSSStyleDeclaration) {
    define(global.CSSStyleDeclaration.prototype, "item", {
      value: function item(rank) { return this[rank >>> 0] ?? ""; },
      writable: true, enumerable: true, configurable: true,
    });
  }

  // ---- Élément sous un point ------------------------------------------------------------------------------
  // LIMIT: in the document of a frame, the last element whose box contains the
  // point, whatever is painted above it.
  function elementsAt(doc, x, y, all) {
    const [px, py] = [Number(x), Number(y)];
    if (!Number.isFinite(px) || !Number.isFinite(py)) {
      throw new TypeError("elementFromPoint: two finite coordinates are expected");
    }
    if (px < 0 || py < 0 || px > global.innerWidth || py > global.innerHeight) return [];
    if (doc === global.document) {
      const found = new Set();
      for (let element of elementsUnder(px, py, all)) {
        // What a shadow tree holds is seen as its host.
        for (let root; (root = element.getRootNode()) !== doc && root.host;) element = root.host;
        found.add(element);
      }
      const root = doc.documentElement;
      if (root) found.add(root);
      return [...found];
    }
    const found = [];
    for (const element of doc.querySelectorAll("*")) {
      const box = element.getBoundingClientRect();
      if (box.width > 0 && box.height > 0 && px >= box.left && px < box.right
        && py >= box.top && py < box.bottom) found.push(element);
    }
    return found.reverse();
  }
  for (const [name, all] of [["elementFromPoint", false], ["elementsFromPoint", true]]) {
    if (typeof global.Document.prototype[name] !== "function") {
      define(global.Document.prototype, name, {
        value: { [name](x, y) {
          const list = elementsAt(this, x, y, all);
          return all ? list : list[0] ?? null;
        } }[name],
        writable: true, enumerable: true, configurable: true,
      });
    }
  }

  // ---- template.content ------------------------------------------------------------------------------------
  // Le contenu d'un gabarit vit dans un fragment à part : il n'est ni
  // affiché ni trouvé par les recherches dans le document.
  // Le fragment appartient à un document sans fenêtre, propre au document
  // du gabarit : ce qu'on y crée ou insère n'est pas mis à niveau.
  const contents = new WeakMap();
  const inertDocuments = new WeakMap();
  const inertDocument = (owner) => {
    if (owner.defaultView === null) return owner;
    let inert = inertDocuments.get(owner);
    if (inert === undefined) {
      inert = owner.implementation.createHTMLDocument("");
      inert.documentElement.remove();
      inertDocuments.set(owner, inert);
    }
    return inert;
  };
  const HTML = "http://www.w3.org/1999/xhtml";
  // Vrai si `element` attend encore sous son `<template>`.
  const insideTemplate = (element) => {
    for (let node = element.parentNode; node !== null; node = node.parentNode) {
      if (node.localName === "template" && node.namespaceURI === HTML) return true;
    }
    return false;
  };
  define(global.HTMLTemplateElement.prototype, "content", {
    get() {
      let fragment = contents.get(this);
      if (fragment === undefined) {
        fragment = inertDocument(this.ownerDocument).createDocumentFragment();
        contents.set(this, fragment);
        setTemplateContent(this, fragment);
      }
      // Des enfants posés depuis (analyseur, `innerHTML`) remplacent le contenu.
      if (this.firstChild !== null) {
        fragment.replaceChildren(...Array.from(this.childNodes));
      }
      return fragment;
    },
    enumerable: true,
    configurable: true,
  });

  // ---- DOMParser ---------------------------------------------------------------------------------------------
  const XML_TYPES = ["text/xml", "application/xml", "application/xhtml+xml", "image/svg+xml"];
  const PARSER_ERROR = "http://www.mozilla.org/newlayout/xml/parsererror.xml";
  // Document XML analysé depuis `source` ; un texte mal formé rend un document
  // d'erreur, à la manière des autres navigateurs.
  const parseXml = (source, type) => {
    const doc = parseXmlDocument(source, type);
    if (typeof doc !== "string") return doc;
    const report = parseXmlDocument("<parsererror xmlns=\"" + PARSER_ERROR + "\"/>", type);
    // Comme un élément créé par `createElementNS` : sans attribut `xmlns`.
    report.documentElement.removeAttribute("xmlns");
    report.documentElement.textContent = "XML parsing error: " + doc;
    return report;
  };
  class DOMParser {
    parseFromString(text, type) {
      if (arguments.length < 2) {
        throw new TypeError("DOMParser.parseFromString: two arguments are required");
      }
      const source = String(text);
      if (type === "text/html") return parseHtmlDocument(source);
      if (!XML_TYPES.includes(type)) {
        throw new TypeError("DOMParser.parseFromString: type ' " + type + " ' is not supported");
      }
      return parseXml(source, type);
    }
  }
  define(DOMParser.prototype, Symbol.toStringTag, { value: "DOMParser", configurable: true });
  expose("DOMParser", DOMParser);

  // ---- Éléments personnalisés ------------------------------------------------------------------------------
  const NativeHTMLElement = global.HTMLElement;
  const rawCreateElement = global.Document.prototype.createElement;
  const definitions = new Map();   // nom -> définition
  const byConstructor = new Map(); // constructeur -> définition
  const waiting = new Map();       // nom -> { promise, resolve }
  const upgraded = new WeakSet();
  // Élément en cours de mise à niveau : c'est lui que rend `super()`.
  let upgrading = null;

  // `HTMLElement` devient constructible : une classe peut l'étendre.
  function HTMLElement() {
    if (new.target === undefined || new.target === HTMLElement) {
      throw new TypeError("illegal constructor");
    }
    const definition = byConstructor.get(new.target);
    if (definition === undefined) throw new TypeError("illegal constructor: element not defined");
    let element = upgrading;
    upgrading = null;
    if (element === null) {
      element = rawCreateElement.call(document, definition.name);
      upgraded.add(element);
      markCustomElement(element);
    }
    Object.setPrototypeOf(element, new.target.prototype);
    return element;
  }
  HTMLElement.prototype = NativeHTMLElement.prototype;
  Object.setPrototypeOf(HTMLElement, Object.getPrototypeOf(NativeHTMLElement));
  define(NativeHTMLElement.prototype, "constructor", {
    value: HTMLElement, writable: true, enumerable: false, configurable: true,
  });
  expose("HTMLElement", HTMLElement);

  const VALID = /^[a-z][.0-9_a-z]*-[\-.0-9_a-z·À-￿]*$/;
  const RESERVED = new Set(["annotation-xml", "color-profile", "font-face", "font-face-src",
    "font-face-uri", "font-face-format", "font-face-name", "missing-glyph"]);
  const report = (error) => global.reportError(error);
  function react(element, callback, args) {
    const method = element[callback];
    if (typeof method !== "function") return;
    try {
      method.apply(element, args);
    } catch (error) {
      report(error);
    }
  }
  function upgrade(element, definition) {
    if (upgraded.has(element)) return;
    upgraded.add(element);
    markCustomElement(element);
    upgrading = element;
    try {
      const made = new definition.constructor();
      if (made !== element) throw new TypeError("the constructor of <" + definition.name + "> returned another object");
    } catch (error) {
      upgrading = null;
      report(error);
      return;
    }
    for (const attribute of Array.from(element.attributes)) {
      if (definition.observed.has(attribute.name)) {
        react(element, "attributeChangedCallback", [attribute.name, null, attribute.value, attribute.namespaceURI]);
      }
    }
    if (element.isConnected) react(element, "connectedCallback", []);
  }
  const definitionOf = (node) => (node.nodeType === 1 && node.namespaceURI === "http://www.w3.org/1999/xhtml"
    ? definitions.get(node.localName) : undefined);
  const withDescendants = (node) => {
    if (node.nodeType !== 1 && node.nodeType !== 11 && node.nodeType !== 9) return [];
    const all = node.nodeType === 1 ? [node] : [];
    if (definitions.size > 0) all.push(...node.querySelectorAll("*"));
    // Les arbres fantômes des éléments trouvés suivent leur hôte.
    if (shadowRoots.length > 0) {
      for (let i = 0; i < all.length; i++) {
        const root = shadowRootOf(all[i]);
        if (root !== null) all.push(...root.querySelectorAll("*"));
      }
    }
    return all;
  };
  // `customElements.upgrade(racine)` : met à niveau ce qui peut l'être.
  function upgradeTree(node) {
    for (const element of withDescendants(node)) {
      const definition = definitionOf(element);
      if (definition !== undefined && !upgraded.has(element) && !insideTemplate(element)) {
        upgrade(element, definition);
      }
    }
  }
  // Réactions que le document a mises en file : le moteur les remet ici
  // une à une, à la fin de l'opération qui les a causées.
  setReactionHandler((element, kind, a, b, c, d) => {
    if (kind === "upgrade") {
      const definition = definitionOf(element);
      if (definition !== undefined) upgrade(element, definition);
      return;
    }
    if (!upgraded.has(element)) return;
    switch (kind) {
      case "connected": react(element, "connectedCallback", []); break;
      case "disconnected": react(element, "disconnectedCallback", []); break;
      case "moved":
        // À défaut de `connectedMoveCallback` : sortie puis entrée.
        if (typeof element.connectedMoveCallback === "function") {
          react(element, "connectedMoveCallback", []);
        } else {
          react(element, "disconnectedCallback", []);
          react(element, "connectedCallback", []);
        }
        break;
      case "adopted": react(element, "adoptedCallback", [a, b]); break;
      case "attribute": react(element, "attributeChangedCallback", [a, b, c, d]); break;
    }
  });
  // Racines fantômes connues.
  const shadowRoots = [];

  // ---- Shadow DOM -------------------------------------------------------------------------------------------
  // L'arbre fantôme lui-même est tenu par le moteur ; ici, ses interfaces.
  const SHADOW_HOSTS = new Set(["article", "aside", "blockquote", "body", "div", "footer", "h1", "h2",
    "h3", "h4", "h5", "h6", "header", "main", "nav", "p", "section", "span"]);
  const shadowInit = new WeakMap();
  const ShadowRoot = illegal("ShadowRoot");
  ShadowRoot.prototype = Object.create(global.DocumentFragment.prototype, {
    constructor: { value: ShadowRoot, writable: true, configurable: true },
  });
  Object.setPrototypeOf(ShadowRoot, global.DocumentFragment);
  tag(ShadowRoot, "ShadowRoot");
  expose("ShadowRoot", ShadowRoot);
  // Les arbres fantômes que l'analyseur a posés (`<template
  // shadowrootmode>`) n'ont pas encore leurs interfaces : elles leur sont
  // données à la première occasion.
  let knownRoots = 0;
  function discover() {
    const list = shadowRootList();
    if (list.length / 2 === knownRoots) return;
    knownRoots = list.length / 2;
    for (let i = 0; i < list.length; i += 2) {
      const root = list[i];
      if (shadowInit.has(root)) continue;
      setInterface(root, ShadowRoot.prototype);
      shadowInit.set(root, {
        mode: list[i + 1] ? "open" : "closed", delegatesFocus: false, slotAssignment: "named",
        clonable: false, serializable: false,
      });
      shadowRoots.push(root);
      watchSlots(root);
    }
  }
  const initOf = (root) => {
    if (root !== null && typeof root === "object" && !shadowInit.has(root)) discover();
    return shadowInit.get(root);
  };
  const shadowGetter = (name, get, set) => {
    define(ShadowRoot.prototype, name, { get, set, enumerable: true, configurable: true });
  };
  shadowGetter("host", function () { return shadowHostOf(this); });
  for (const name of ["mode", "delegatesFocus", "slotAssignment", "clonable", "serializable"]) {
    shadowGetter(name, function () { return initOf(this)?.[name]; });
  }
  const setShadowHtml = function (html) {
    const holder = document.createElement("div");
    holder.innerHTML = String(html);
    this.replaceChildren(...Array.from(holder.childNodes));
  };
  shadowGetter("innerHTML", function () {
    const holder = document.createElement("div");
    for (const child of Array.from(this.childNodes)) holder.appendChild(child.cloneNode(true));
    return holder.innerHTML;
  }, setShadowHtml);
  // L'élément qui a le focus, vu de cet arbre : lui-même s'il y est,
  // sinon l'hôte de l'arbre fantôme imbriqué qui le contient.
  shadowGetter("activeElement", function () {
    let node = deepFocused();
    while (node !== null) {
      const tree = node.getRootNode();
      if (tree === this) return node;
      node = shadowHostOf(tree);
    }
    return null;
  });
  for (const [name, value] of [
    ["setHTMLUnsafe", function setHTMLUnsafe(html) { setShadowHtml.call(this, html); }],
    ["getElementById", function getElementById(id) {
      const wanted = String(id);
      for (const element of this.querySelectorAll("*")) if (element.id === wanted) return element;
      return null;
    }],
  ]) {
    define(ShadowRoot.prototype, name, { value, writable: true, enumerable: true, configurable: true });
  }

  // `slotchange` : après un changement des enfants d'un hôte ou des
  // emplacements d'un arbre fantôme, chaque emplacement dont la
  // distribution a changé le signale.
  const slotSnapshots = new WeakMap();
  const sameNodes = (a, b) => a.length === b.length && a.every((node, i) => node === b[i]);
  function signalSlots(root) {
    for (const slot of root.querySelectorAll("slot")) {
      const now = assignedNodesOf(slot);
      const before = slotSnapshots.get(slot) ?? [];
      slotSnapshots.set(slot, now);
      if (!sameNodes(before, now)) slot.dispatchEvent(new Event("slotchange", { bubbles: true }));
    }
  }
  const SLOT_OBSERVED = { childList: true, subtree: true, attributes: true, attributeFilter: ["slot", "name"] };
  let slotObserver = null;
  function watchSlots(root) {
    if (slotObserver === null) {
      slotObserver = new MutationObserver((records) => {
        const roots = new Set();
        // Emplacements sans nœud distribué dont le contenu de repli change.
        const fallbacks = new Set();
        for (const record of records) {
          const target = record.target;
          if (record.type === "childList" && target.nodeType === 1 && target.localName === "slot"
            && shadowHostOf(target.getRootNode()) !== null && assignedNodesOf(target).length === 0) {
            fallbacks.add(target);
          }
          // Enfant d'un hôte ajouté, retiré, ou qui demande un autre emplacement.
          const parent = record.type === "attributes" ? target.parentNode : target;
          const own = parent !== null && parent.nodeType === 1 ? shadowRootOf(parent) : null;
          if (own !== null) roots.add(own);
          // Emplacement ajouté, retiré ou renommé dans un arbre fantôme.
          const tree = target.getRootNode();
          if (shadowHostOf(tree) !== null) roots.add(tree);
        }
        for (const root of roots) signalSlots(root);
        for (const slot of fallbacks) slot.dispatchEvent(new Event("slotchange", { bubbles: true }));
      });
      slotObserver.observe(document, SLOT_OBSERVED);
    }
    slotObserver.observe(root, SLOT_OBSERVED);
  }

  define(global.Element.prototype, "attachShadow", {
    value: function attachShadow(init) {
      if (init === null || typeof init !== "object") {
        throw new TypeError("attachShadow: a { mode } dictionary is expected");
      }
      const mode = String(init.mode);
      if (mode !== "open" && mode !== "closed") {
        throw new TypeError("attachShadow: mode ' " + mode + " ' is unknown (open or closed)");
      }
      const name = this.localName;
      const allowed = this.namespaceURI === "http://www.w3.org/1999/xhtml"
        && (SHADOW_HOSTS.has(name) || (VALID.test(name) && !RESERVED.has(name)));
      if (!allowed) {
        throw new DOMException("<" + name + "> cannot host a shadow tree", "NotSupportedError");
      }
      const root = attachShadowRoot(this, mode === "open");
      if (root === null) {
        throw new DOMException("this element already hosts a shadow tree", "NotSupportedError");
      }
      setInterface(root, ShadowRoot.prototype);
      shadowInit.set(root, {
        mode,
        delegatesFocus: Boolean(init.delegatesFocus),
        slotAssignment: init.slotAssignment === "manual" ? "manual" : "named",
        clonable: Boolean(init.clonable),
        serializable: Boolean(init.serializable),
      });
      shadowRoots.push(root);
      knownRoots += 1;
      watchSlots(root);
      return root;
    },
    writable: true, enumerable: true, configurable: true,
  });
  const readShadowRoot = elementShadowGetter(function () {
    const root = shadowRootOf(this);
    return root !== null && initOf(root)?.mode === "open" ? root : null;
  });
  define(readShadowRoot, "name", { value: "get shadowRoot", configurable: true });
  define(global.Element.prototype, "shadowRoot", {
    get: readShadowRoot, enumerable: true, configurable: true,
  });
  // L'emplacement où un nœud est distribué, si son arbre fantôme est ouvert.
  for (const Interface of [global.Element, global.Text]) {
    define(Interface.prototype, "assignedSlot", {
      get() {
        const slot = assignedSlotOf(this);
        return slot !== null && initOf(slot.getRootNode())?.mode === "open" ? slot : null;
      },
      enumerable: true, configurable: true,
    });
  }
  // Nœuds distribués, emplacements imbriqués et contenu de repli développés.
  const inShadowTree = (node) => shadowHostOf(node.getRootNode()) !== null;
  function flattened(slot) {
    let nodes = assignedNodesOf(slot);
    if (nodes.length === 0 && inShadowTree(slot)) {
      nodes = Array.from(slot.childNodes).filter((node) => node.nodeType === 1 || node.nodeType === 3);
    }
    const out = [];
    for (const node of nodes) {
      if (node.nodeType === 1 && node.localName === "slot" && inShadowTree(node)) out.push(...flattened(node));
      else out.push(node);
    }
    return out;
  }
  const slotMembers = {
    assignedNodes(options) { return options?.flatten ? flattened(this) : assignedNodesOf(this); },
    assignedElements(options) {
      return slotMembers.assignedNodes.call(this, options).filter((node) => node.nodeType === 1);
    },
  };
  for (const [name, value] of Object.entries(slotMembers)) {
    define(global.HTMLSlotElement.prototype, name, { value, writable: true, enumerable: true, configurable: true });
  }

  class CustomElementRegistry {
    define(name, constructor, options) {
      const text = String(name);
      if (typeof constructor !== "function" || constructor.prototype === undefined) {
        throw new TypeError("customElements.define: a constructor is expected");
      }
      if (!VALID.test(text) || RESERVED.has(text)) {
        throw new DOMException("'" + text + " ' is not a valid custom element name", "SyntaxError");
      }
      if (definitions.has(text)) {
        throw new DOMException("the element <" + text + "> is already defined", "NotSupportedError");
      }
      if (byConstructor.has(constructor)) {
        throw new DOMException("this constructor already defines another element", "NotSupportedError");
      }
      if (options?.extends !== undefined) {
        throw new DOMException("customized built-in elements are not supported", "NotSupportedError");
      }
      const observed = new Set(Array.from(constructor.observedAttributes ?? [], String));
      const definition = { name: text, constructor, observed };
      definitions.set(text, definition);
      byConstructor.set(constructor, definition);
      // Les rappels sont relevés à la définition, comme le veut le standard.
      const callbacks = ["connectedCallback", "disconnectedCallback", "connectedMoveCallback",
        "adoptedCallback", "attributeChangedCallback"]
        .filter((name) => typeof constructor.prototype[name] === "function");
      defineCustomElement(text, Array.from(observed), callbacks);
      discover();
      // Les éléments déjà dans le document sont mis à niveau, dans l'ordre.
      // Par nom d'élément, pas par sélecteur : un nom peut porter un point.
      for (const element of Array.from(document.getElementsByTagName(text))) {
        if (!insideTemplate(element)) upgrade(element, definition);
      }
      for (const root of shadowRoots) {
        for (const element of root.querySelectorAll("*")) {
          if (element.localName === text) upgrade(element, definition);
        }
      }
      const pending = waiting.get(text);
      if (pending !== undefined) {
        waiting.delete(text);
        pending.resolve(constructor);
      }
    }
    get(name) {
      return definitions.get(String(name))?.constructor;
    }
    getName(constructor) {
      return byConstructor.get(constructor)?.name ?? null;
    }
    whenDefined(name) {
      const text = String(name);
      if (!VALID.test(text) || RESERVED.has(text)) {
        return Promise.reject(new DOMException("invalid custom element name: " + text, "SyntaxError"));
      }
      const known = definitions.get(text);
      if (known !== undefined) return Promise.resolve(known.constructor);
      let pending = waiting.get(text);
      if (pending === undefined) {
        pending = {};
        pending.promise = new Promise((resolve) => { pending.resolve = resolve; });
        waiting.set(text, pending);
      }
      return pending.promise;
    }
    upgrade(root) {
      upgradeTree(root);
    }
  }
  define(CustomElementRegistry.prototype, Symbol.toStringTag, { value: "CustomElementRegistry", configurable: true });
  expose("CustomElementRegistry", CustomElementRegistry);
  expose("customElements", new CustomElementRegistry());

  // ---- ElementInternals ----------------------------------------------------------------------
  // `attachInternals()` of a custom element. Design systems call it in
  // their constructors, so its absence broke every such component.
  //
  // LIMITS: the form value set here is kept but not submitted with the
  // form, validity is stored but never blocks a submission, the ARIA
  // properties are stored without effect, and `:state()` does not match
  // the custom states.
  const internalsOf = new WeakMap();
  const internalsToken = Symbol("internals");
  class CustomStateSet extends Set {}
  define(CustomStateSet.prototype, Symbol.toStringTag, { value: "CustomStateSet", configurable: true });
  class ElementInternals {
    #target; #value = null; #state = null; #flags = {}; #message = "";
    constructor(token, target) {
      if (token !== internalsToken) throw new TypeError("Illegal constructor");
      this.#target = target;
      this.states = new CustomStateSet();
      define(this, "behaviors", { value: Object.freeze([]), enumerable: true });
    }
    get shadowRoot() { return shadowRootOf(this.#target); }
    get form() { return this.#target.closest("form"); }
    get labels() {
      const id = this.#target.id;
      const root = this.#target.getRootNode();
      const found = id && root.querySelectorAll
        ? Array.from(root.querySelectorAll("label")).filter((label) => label.htmlFor === id)
        : [];
      const inside = this.#target.closest("label");
      if (inside !== null && !found.includes(inside)) found.push(inside);
      return found;
    }
    setFormValue(value, state = value) {
      this.#value = value ?? null;
      this.#state = state ?? null;
    }
    setValidity(flags = {}, message = "") {
      this.#flags = {};
      for (const [name, on] of Object.entries(flags ?? {})) this.#flags[name] = Boolean(on);
      const invalid = Object.values(this.#flags).some(Boolean);
      if (invalid && String(message ?? "") === "") {
        throw new TypeError("setValidity: a message is expected with a flag");
      }
      this.#message = invalid ? String(message) : "";
    }
    get willValidate() { return !this.#target.hasAttribute("disabled"); }
    get validationMessage() { return this.#message; }
    get validity() {
      const flags = this.#flags;
      const names = ["valueMissing", "typeMismatch", "patternMismatch", "tooLong", "tooShort",
        "rangeUnderflow", "rangeOverflow", "stepMismatch", "badInput", "customError"];
      const out = Object.fromEntries(names.map((name) => [name, Boolean(flags[name])]));
      out.valid = !names.some((name) => out[name]);
      return Object.freeze(out);
    }
    checkValidity() {
      if (this.validity.valid) return true;
      this.#target.dispatchEvent(new Event("invalid", { cancelable: true }));
      return false;
    }
    reportValidity() { return this.checkValidity(); }
  }
  for (const name of ["role", "ariaAtomic", "ariaAutoComplete", "ariaBusy", "ariaChecked",
    "ariaColCount", "ariaColIndex", "ariaColSpan", "ariaCurrent", "ariaDescription", "ariaDisabled",
    "ariaExpanded", "ariaHasPopup", "ariaHidden", "ariaInvalid", "ariaKeyShortcuts", "ariaLabel",
    "ariaLevel", "ariaLive", "ariaModal", "ariaMultiLine", "ariaMultiSelectable", "ariaOrientation",
    "ariaPlaceholder", "ariaPosInSet", "ariaPressed", "ariaReadOnly", "ariaRequired",
    "ariaRoleDescription", "ariaRowCount", "ariaRowIndex", "ariaRowSpan", "ariaSelected",
    "ariaSetSize", "ariaSort", "ariaValueMax", "ariaValueMin", "ariaValueNow", "ariaValueText"]) {
    define(ElementInternals.prototype, name, { value: null, writable: true, enumerable: true, configurable: true });
  }
  define(ElementInternals.prototype, Symbol.toStringTag, { value: "ElementInternals", configurable: true });
  expose("ElementInternals", ElementInternals);
  expose("CustomStateSet", CustomStateSet);
  define(global.HTMLElement.prototype, "attachInternals", {
    value: function attachInternals(options = undefined) {
      // No element behavior exists here (a tentative proposal), so nothing
      // listed under `behaviors` can be one.
      if (Array.from(options?.behaviors ?? []).length > 0) {
        throw new TypeError("attachInternals: unknown element behavior");
      }
      const definition = definitions.get(this.localName);
      if (definition === undefined || !this.localName.includes("-")) {
        throw new DOMException("attachInternals: the element is not a custom element", "NotSupportedError");
      }
      if (definition.constructor.disabledFeatures?.includes?.("internals")) {
        throw new DOMException("attachInternals: the definition disables internals", "NotSupportedError");
      }
      if (internalsOf.has(this)) {
        throw new DOMException("attachInternals: internals are already attached", "NotSupportedError");
      }
      const internals = new ElementInternals(internalsToken, this);
      internalsOf.set(this, internals);
      return internals;
    },
    writable: true, enumerable: true, configurable: true,
  });

  // ---- Members that scripts call without checking ---------------------------------------------
  const member = (target, name, value) => {
    if (!target || name in target) return;
    define(target, name, { value, writable: true, enumerable: true, configurable: true });
  };
  const getter = (target, name, get) => {
    if (!target || name in target) return;
    define(target, name, { get, enumerable: true, configurable: true });
  };
  const elementProto = global.Element.prototype;
  // Pointer capture. LIMIT: the capture is remembered, but pointer events
  // are not redirected to the capturing element.
  const captures = new Map();
  member(elementProto, "setPointerCapture", function setPointerCapture(id) {
    if (!this.isConnected) throw new DOMException("the element is not in a document", "InvalidStateError");
    captures.set(Number(id), new WeakRef(this));
  });
  member(elementProto, "releasePointerCapture", function releasePointerCapture(id) {
    if (captures.get(Number(id))?.deref() === this) captures.delete(Number(id));
  });
  member(elementProto, "hasPointerCapture", function hasPointerCapture(id) {
    return captures.get(Number(id))?.deref() === this;
  });
  // `checkVisibility()`: no box when the element or an ancestor has
  // `display: none`; the options add `visibility` and `opacity`.
  member(elementProto, "checkVisibility", function checkVisibility(options = {}) {
    if (!this.isConnected) return false;
    const view = this.ownerDocument?.defaultView ?? global;
    const style = view.getComputedStyle(this);
    if (options?.visibilityProperty || options?.checkVisibilityCSS) {
      if (style.visibility === "hidden" || style.visibility === "collapse") return false;
    }
    for (let node = this; node !== null && node.nodeType === 1; node = node.parentElement ?? node.getRootNode().host ?? null) {
      const own = node === this ? style : view.getComputedStyle(node);
      if (own.display === "none") return false;
      // In the closed part of a `<details>`.
      const around = node.parentElement;
      if (around?.localName === "details" && !around.hasAttribute("open")
        && !node.matches("summary:first-of-type")) return false;
      if ((options?.opacityProperty || options?.checkOpacity) && Number(own.opacity) === 0) return false;
    }
    return true;
  });
  // Full screen is not offered: asking for it is refused, as the standard
  // says when it is not allowed.
  member(elementProto, "requestFullscreen", function requestFullscreen() {
    return Promise.reject(new TypeError("fullscreen is not supported"));
  });
  const documentProto = global.Document.prototype;
  getter(documentProto, "fullscreenEnabled", () => false);
  getter(documentProto, "fullscreenElement", () => null);
  getter(documentProto, "pictureInPictureElement", () => null);
  getter(documentProto, "pictureInPictureEnabled", () => false);
  getter(documentProto, "pointerLockElement", () => null);
  member(documentProto, "exitFullscreen", function exitFullscreen() { return Promise.resolve(); });
  // `document.all`. Pages that never use it still compare with it: without it,
  // `value === document.all` was true of every missing value.
  const HTMLAllCollection = illegal("HTMLAllCollection");
  const allProto = HTMLAllCollection.prototype;
  const namedItem = global.HTMLCollection.prototype.namedItem;
  define(allProto, "constructor", { value: HTMLAllCollection, writable: true, configurable: true });
  define(allProto, Symbol.iterator, {
    value: Array.prototype[Symbol.iterator], writable: true, configurable: true,
  });
  member(allProto, "namedItem", function (name) { return Reflect.apply(namedItem, this, [name]); });
  member(allProto, "item", function item(nameOrIndex) {
    if (nameOrIndex === undefined) return null;
    const key = String(nameOrIndex);
    return /^(0|[1-9]\d*)$/.test(key) ? this[key] ?? null : this.namedItem(key);
  });
  tag(HTMLAllCollection, "HTMLAllCollection");
  expose("HTMLAllCollection", HTMLAllCollection);
  getter(documentProto, "all", function () {
    const all = documentAll(this);
    if (Object.getPrototypeOf(all) !== allProto) setInterface(all, allProto);
    return all;
  });
  // Editing commands: none is supported, and each says so.
  member(documentProto, "execCommand", function execCommand() { return false; });
  member(documentProto, "queryCommandSupported", function queryCommandSupported() { return false; });
  member(documentProto, "queryCommandEnabled", function queryCommandEnabled() { return false; });
  member(documentProto, "queryCommandState", function queryCommandState() { return false; });
  member(documentProto, "queryCommandValue", function queryCommandValue() { return ""; });
  // Storage access: a document always has access to its own storage here.
  member(documentProto, "hasStorageAccess", function hasStorageAccess() { return Promise.resolve(true); });
  member(documentProto, "requestStorageAccess", function requestStorageAccess() { return Promise.resolve(); });
  // Notifications are not shown: permission is denied, and says so.
  if (!("Notification" in global)) {
    class Notification extends EventTarget {
      constructor(title) {
        if (arguments.length === 0) throw new TypeError("Notification: a title is expected");
        super();
        this.title = String(title);
        this.onclick = null;
        this.onclose = null;
        this.onerror = null;
        this.onshow = null;
        // A notification that may not be shown fires `error`.
        Promise.resolve().then(() => this.dispatchEvent(new Event("error")));
      }
      static get permission() { return "denied"; }
      static get maxActions() { return 0; }
      static requestPermission(callback) {
        if (typeof callback === "function") callback("denied");
        return Promise.resolve("denied");
      }
      close() {}
    }
    define(Notification.prototype, Symbol.toStringTag, { value: "Notification", configurable: true });
    expose("Notification", Notification);
  }

  // `createElement` d'un nom défini rend un élément déjà mis à niveau.
  define(global.Document.prototype, "createElement", {
    value: function createElement(name, options) {
      const element = rawCreateElement.call(this, name, options);
      const definition = definitions.size > 0 && this === document ? definitionOf(element) : undefined;
      if (definition !== undefined) upgrade(element, definition);
      return element;
    },
    writable: true, enumerable: true, configurable: true,
  });
  // ---- document.write(), writeln(), open(), close() ----------------------------------------------------
  // Éléments qui ont leur place dans `<head>`.
  const METADATA = new Set(["base", "link", "meta", "noscript", "script", "style", "template", "title"]);
  // Point d'insertion du script en cours : après le dernier nœud qu'il a écrit.
  let cursor = null;
  // Texte écrit dans un document rouvert, par document.
  const reopened = new WeakMap();
  const inHead = (node) => {
    for (let at = node; at !== null; at = at.parentNode) {
      if (at.nodeType === 1 && at.localName === "head") return true;
    }
    return false;
  };
  // Insère `node` par `insert` comme l'analyseur : un élément entre dans le
  // document avant ses enfants, pour que `connectedCallback` le voie vide.
  function place(node, insert) {
    if (definitions.size === 0 || node.nodeType !== 1 || node.firstChild === null
        || node.localName === "template") {
      insert(node);
      return;
    }
    const children = Array.from(node.childNodes);
    node.replaceChildren();
    insert(node);
    for (const child of children) place(child, (c) => node.appendChild(c));
  }
  const { selectNodeContents, createContextualFragment } = Range.prototype;
  // Écrit `text` à la suite du script `script`, comme le ferait l'analyseur.
  function writeAfterScript(doc, script, text) {
    if (cursor === null || cursor.script !== script) {
      cursor = { script, last: script, body: null };
    }
    const holder = rawCreateElement.call(doc, "div");
    // The scripts written run, unlike those that `innerHTML` reads.
    const range = new Range();
    selectNodeContents.call(range, holder);
    for (const node of Array.from(createContextualFragment.call(range, text).childNodes)) {
      // Dans `<head>`, seules les métadonnées restent ; le reste ouvre le corps.
      const metadata = node.nodeType === 8 || (node.nodeType === 3 && node.data.trim() === "")
        || (node.nodeType === 1 && METADATA.has(node.localName));
      if (inHead(cursor.script) && !metadata && doc.body !== null) {
        if (cursor.body === null || cursor.body.parentNode !== doc.body) {
          place(node, (n) => doc.body.insertBefore(n, doc.body.firstChild));
        } else {
          const after = cursor.body;
          place(node, (n) => after.after(n));
        }
        cursor.body = node;
      } else if (cursor.last.parentNode !== null) {
        const after = cursor.last;
        place(node, (n) => after.after(n));
        cursor.last = node;
      }
    }
  }
  // Remplace le contenu de `doc` par l'analyse de `text`.
  function rewrite(doc, text) {
    const parsed = parseHtmlDocument(text);
    doc.replaceChildren();
    for (const node of Array.from(parsed.childNodes)) doc.appendChild(doc.adoptNode(node));
  }
  function write(doc, pieces, ending) {
    const text = pieces.map(String).join("") + ending;
    const script = doc === document ? doc.currentScript : null;
    if (script !== null && script.isConnected && !reopened.has(doc)) {
      writeAfterScript(doc, script, text);
      return;
    }
    // Hors de l'analyse : le document est rouvert, et reçoit ce texte.
    if (!reopened.has(doc)) reopened.set(doc, "");
    const whole = reopened.get(doc) + text;
    reopened.set(doc, whole);
    rewrite(doc, whole);
  }
  const documentMethod = (name, value) => define(global.Document.prototype, name, {
    value, writable: true, enumerable: true, configurable: true,
  });
  documentMethod("write", function write_(...pieces) { write(this, pieces, ""); });
  documentMethod("writeln", function writeln(...pieces) { write(this, pieces, "\n"); });
  documentMethod("open", function open() {
    // `open(adresse, nom, options)` ouvre une fenêtre : c'est `window.open`.
    if (arguments.length >= 3) return global.open?.(...arguments) ?? null;
    // Pendant qu'un script du document s'exécute, l'analyse est en cours : sans effet.
    if (this === document && this.currentScript !== null && !reopened.has(this)) return this;
    reopened.set(this, "");
    this.replaceChildren();
    return this;
  });
  documentMethod("close", function close() {
    reopened.delete(this);
  });

  // `attributes` et les déclarations de style se parcourent par `for…of`
  // comme toute collection indexée.
  for (const name of ["NamedNodeMap", "CSSStyleDeclaration"]) {
    const proto = global[name]?.prototype;
    if (proto !== undefined && !(Symbol.iterator in proto)) {
      define(proto, Symbol.iterator, {
        value: Array.prototype[Symbol.iterator], writable: true, configurable: true,
      });
    }
  }

  // ---- Feuilles de style construites (CSSOM §6.1) et `adoptedStyleSheets` ------------------------------
  // Une feuille construite garde son texte, découpé en règles de premier
  // niveau. Adoptée par un document ou un arbre fantôme, elle y est rendue
  // par un élément `<style data-rutilium-adopted>` ajouté en fin d'arbre, que le
  // moteur de style traite comme tout autre.
  // LIMITES : ces éléments `<style>` sont visibles de la page (`querySelector`,
  // `childNodes`) ; `cssRules` ne donne que `cssText`, `type` et
  // `selectorText` ; `media` est retenu sans effet.
  const splitRules = (text) => {
    const rules = [];
    const keep = (from, to) => {
      const rule = text.slice(from, to).trim();
      if (rule !== "") rules.push(rule);
    };
    let depth = 0, start = 0, quote = null;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quote !== null) {
        if (c === "\\") i++;
        else if (c === quote) quote = null;
      } else if (c === '"' || c === "'") {
        quote = c;
      } else if (c === "/" && text[i + 1] === "*") {
        const end = text.indexOf("*/", i + 2);
        i = end < 0 ? text.length : end + 1;
      } else if (c === "{") {
        depth++;
      } else if (c === "}") {
        if (depth > 0 && --depth === 0) { keep(start, i + 1); start = i + 1; }
      } else if (c === ";" && depth === 0) {
        keep(start, i + 1); start = i + 1;
      }
    }
    keep(start, text.length);
    return rules;
  };
  class CSSRule {
    #text;
    constructor(key, text) {
      if (key !== splitRules) throw new TypeError("illegal constructor");
      this.#text = text;
    }
    get cssText() { return this.#text; }
    get type() {
      const at = /^@([a-z-]+)/i.exec(this.#text)?.[1].toLowerCase();
      if (at === undefined) return 1;
      return { charset: 2, import: 3, media: 4, "font-face": 5, page: 6, keyframes: 7,
        "-webkit-keyframes": 7, namespace: 10, supports: 12 }[at] ?? 0;
    }
    // Le sélecteur d'une règle de style : ce qui précède son bloc.
    get selectorText() {
      const brace = this.#text.indexOf("{");
      return this.type === 1 && brace >= 0 ? this.#text.slice(0, brace).trim() : undefined;
    }
  }
  for (const [name, value] of [["STYLE_RULE", 1], ["CHARSET_RULE", 2], ["IMPORT_RULE", 3],
    ["MEDIA_RULE", 4], ["FONT_FACE_RULE", 5], ["PAGE_RULE", 6], ["KEYFRAMES_RULE", 7],
    ["NAMESPACE_RULE", 10], ["SUPPORTS_RULE", 12]]) {
    define(CSSRule, name, { value, enumerable: true });
    define(CSSRule.prototype, name, { value, enumerable: true });
  }
  tag(CSSRule, "CSSRule");
  expose("CSSRule", CSSRule);
  // Éléments `<style>` qui rendent chaque feuille adoptée.
  const rendered = new WeakMap();
  // Propriétaire de la feuille en cours de création par `sheetOf`, et pour
  // un `<link>`, vrai : ses règles ne sont pas lisibles des scripts.
  let pendingOwner = null;
  class CSSStyleSheet {
    #rules = []; #disabled; #media; #owner = null; #opaque = false;
    constructor(options = undefined) {
      if (pendingOwner !== null) {
        const { element, source } = pendingOwner;
        pendingOwner = null;
        this.#owner = element;
        this.#opaque = source === null;
        this.#rules = source === null ? [] : splitRules(source);
        this.#disabled = false;
        this.#media = element.getAttribute("media") ?? "";
        return;
      }
      this.#disabled = Boolean(options?.disabled);
      this.#media = String(options?.media ?? "");
    }
    get type() { return "text/css"; }
    get href() { return this.#opaque ? this.#owner.href : null; }
    get ownerNode() { return this.#owner; }
    get parentStyleSheet() { return null; }
    get title() { return null; }
    get media() { return { mediaText: this.#media, length: this.#media === "" ? 0 : 1 }; }
    get disabled() { return this.#disabled; }
    set disabled(value) { this.#disabled = Boolean(value); this.#refresh(); }
    get cssRules() {
      this.#readable();
      const rules = this.#rules.map((text) => new CSSRule(splitRules, text));
      define(rules, "item", { value: (index) => rules[index] ?? null });
      return Object.freeze(rules);
    }
    // Les règles d'une feuille chargée par `<link>` ne sont pas tenues côté
    // scripts : elle répond comme une feuille d'une autre origine.
    #readable() {
      if (this.#opaque) throw new DOMException("the rules of this sheet cannot be read", "SecurityError");
    }
    get rules() { return this.cssRules; }
    get cssText() { return this.#disabled ? "" : this.#rules.join("\n"); }
    #refresh() {
      for (const element of rendered.get(this) ?? []) element.textContent = this.cssText;
      // La feuille d'un élément `<style>` : le style lit ces règles à la
      // place du texte de l'élément, que le CSSOM ne change pas.
      if (this.#owner === null) return;
      // The sheet of a `<link>` is either on or off.
      if (this.#opaque) setSheetText(this.#owner, this.#disabled ? "off" : null);
      else setSheetText(this.#owner, this.cssText);
    }
    replaceSync(text) {
      // Les règles `@import` d'une feuille construite sont ignorées.
      this.#rules = splitRules(String(text)).filter((rule) => !/^@import\b/i.test(rule));
      this.#refresh();
    }
    replace(text) {
      try {
        this.replaceSync(text);
      } catch (error) {
        return Promise.reject(error);
      }
      return Promise.resolve(this);
    }
    insertRule(rule, index = 0) {
      this.#readable();
      const at = Number(index) >>> 0;
      if (at > this.#rules.length) throw new DOMException("insertRule: index out of the sheet", "IndexSizeError");
      const parsed = splitRules(String(rule));
      if (parsed.length !== 1) throw new DOMException("insertRule: one rule and only one", "SyntaxError");
      this.#rules.splice(at, 0, parsed[0]);
      this.#refresh();
      return at;
    }
    deleteRule(index) {
      this.#readable();
      const at = Number(index) >>> 0;
      if (at >= this.#rules.length) throw new DOMException("deleteRule: index out of the sheet", "IndexSizeError");
      this.#rules.splice(at, 1);
      this.#refresh();
    }
    addRule(selector = "undefined", style = "undefined", index = undefined) {
      this.insertRule(`${selector} { ${style} }`, index === undefined ? this.#rules.length : index);
      return -1;
    }
    removeRule(index = 0) { this.deleteRule(index); }
  }
  tag(CSSStyleSheet, "CSSStyleSheet");
  expose("CSSStyleSheet", CSSStyleSheet);
  expose("StyleSheet", CSSStyleSheet);

  // ---- Feuilles des éléments (`sheet`) et `styleSheets` (CSSOM §6.2) ---------------------------------
  // La feuille d'un élément `<style>` naît de son texte ; modifiée par le
  // CSSOM, elle est rendue par `setSheetText`. Elle est refaite si le texte
  // de l'élément change. Celle d'un `<link rel=stylesheet>` existe mais ses
  // règles ne sont pas lisibles.
  // LIMITES : la feuille d'un `<link>` existe avant la fin de son
  // chargement ; `media` et `title` de l'élément sont repris sans effet.
  const elementSheets = new WeakMap(); // élément -> { sheet, source, number }
  const isSheetLink = (element) => element.localName === "link"
    && /(^|\s)stylesheet(\s|$)/i.test(element.getAttribute("rel") ?? "")
    && element.hasAttribute("href");
  function sheetOf(element) {
    if (!element.isConnected || element.hasAttribute("data-rutilium-adopted")) return null;
    // What a template holds stays under it until a script reads `content`.
    if (element.closest("template") !== null) return null;
    const link = element.localName === "link";
    if (link && (!isSheetLink(element) || element.hasAttribute("disabled"))) {
      return null;
    }
    const source = link ? element.getAttribute("href") : element.textContent;
    const known = elementSheets.get(element);
    const number = sheetNumber(element);
    if (known !== undefined && known.source === source && known.number === number) return known.sheet;
    pendingOwner = { element, source: link ? null : source };
    const sheet = new CSSStyleSheet();
    elementSheets.set(element, { sheet, source, number });
    return sheet;
  }
  define(global.HTMLStyleElement.prototype, "sheet", {
    get() { return sheetOf(this); }, enumerable: true, configurable: true,
  });
  define(global.HTMLStyleElement.prototype, "disabled", {
    get() { return sheetOf(this)?.disabled ?? false; },
    set(value) {
      const sheet = sheetOf(this);
      if (sheet !== null) sheet.disabled = value;
    }, enumerable: true, configurable: true,
  });
  define(global.HTMLLinkElement.prototype, "sheet", {
    get() { return sheetOf(this); }, enumerable: true, configurable: true,
  });
  class StyleSheetList {
    constructor(key, sheets) {
      if (key !== splitRules) throw new TypeError("illegal constructor");
      sheets.forEach((sheet, index) => { this[index] = sheet; });
      define(this, "length", { value: sheets.length });
    }
    item(index) { return this[index] ?? null; }
    [Symbol.iterator]() { return Array.prototype.values.call(this); }
  }
  tag(StyleSheetList, "StyleSheetList");
  expose("StyleSheetList", StyleSheetList);
  const sheetsIn = (tree) => {
    const sheets = [];
    for (const element of tree.querySelectorAll("style, link")) {
      const sheet = sheetOf(element);
      if (sheet !== null) sheets.push(sheet);
    }
    return new StyleSheetList(splitRules, sheets);
  };
  for (const owner of [global.Document.prototype, ShadowRoot.prototype]) {
    define(owner, "styleSheets", {
      get() { return sheetsIn(this); }, enumerable: true, configurable: true,
    });
  }

  // Feuilles adoptées par arbre : la liste, et les éléments qui la rendent.
  const adopted = new WeakMap();
  function adopt(tree, sheets) {
    const state = adopted.get(tree) ?? { sheets: [], elements: [] };
    adopted.set(tree, state);
    state.elements.forEach((element, i) => {
      rendered.get(state.sheets[i])?.delete(element);
      element.remove();
    });
    state.sheets = sheets;
    const owner = tree.ownerDocument ?? tree;
    const container = tree.nodeType === 9 ? (tree.head ?? tree.documentElement) : tree;
    state.elements = container === null ? [] : sheets.map((sheet) => {
      const element = rawCreateElement.call(owner, "style");
      element.setAttribute("data-rutilium-adopted", "");
      element.textContent = sheet.cssText;
      container.appendChild(element);
      if (!rendered.has(sheet)) rendered.set(sheet, new Set());
      rendered.get(sheet).add(element);
      return element;
    });
  }
  const checkedSheets = (value) => {
    const sheets = Array.from(value);
    for (const sheet of sheets) {
      if (!(sheet instanceof CSSStyleSheet)) throw new TypeError("adoptedStyleSheets: a CSSStyleSheet is expected");
    }
    return sheets;
  };
  for (const owner of [global.Document.prototype, ShadowRoot.prototype]) {
    define(owner, "adoptedStyleSheets", {
      // Le tableau rendu est observé : `push`, `splice` ou une affectation par
      // indice refont l'adoption.
      get() {
        const tree = this;
        const sheets = (adopted.get(tree)?.sheets ?? []).slice();
        const again = () => adopt(tree, checkedSheets(sheets));
        return new Proxy(sheets, {
          set(target, key, value) {
            target[key] = value;
            // `push` écrit l'élément puis `length` : une seule adoption suffit.
            if (key !== "length" || value !== (adopted.get(tree)?.sheets.length ?? 0)) again();
            return true;
          },
          deleteProperty(target, key) {
            delete target[key];
            return true;
          },
        });
      },
      set(value) { adopt(this, checkedSheets(value)); },
      enumerable: true, configurable: true,
    });
  }

  // ---- Node attributes as prototype accessors --------------------------------------------------------------
  // The host serves a node's attributes on the object itself. Libraries
  // take them through their descriptor as soon as they load
  // (`Object.getOwnPropertyDescriptor(Node.prototype, "firstChild").get`,
  // Svelte 5): each prototype therefore carries the accessor of its
  // attributes. Only attributes the host really serves are installed, so
  // that a `"x" in Element.prototype` test does not lie; a capitalized name
  // is a read-only attribute.
  // KNOWN LIMIT: `[PutForwards]` (`classList`, `style`) and `[Replaceable]`
  // are not told apart from an ordinary attribute.
  const attributes = {
    Node: "NodeType NodeName BaseURI IsConnected OwnerDocument ParentNode ParentElement ChildNodes "
      + "FirstChild LastChild PreviousSibling NextSibling nodeValue textContent",
    Element: "NamespaceURI Prefix LocalName TagName id className classList slot Attributes ShadowRoot "
      + "innerHTML outerHTML scrollTop scrollLeft ScrollWidth ScrollHeight ClientTop ClientLeft "
      + "ClientWidth ClientHeight Children FirstElementChild LastElementChild ChildElementCount "
      + "PreviousElementSibling NextElementSibling AssignedSlot",
    CharacterData: "data Length PreviousElementSibling NextElementSibling",
    Text: "WholeText AssignedSlot",
    HTMLElement: "title lang translate dir hidden inert accessKey AccessKeyLabel draggable spellcheck "
      + "innerText outerText style Dataset nonce autofocus tabIndex OffsetParent OffsetTop OffsetLeft "
      + "OffsetWidth OffsetHeight contentEditable IsContentEditable",
    SVGElement: "style Dataset nonce autofocus tabIndex",
    Document: "URL DocumentURI CompatMode CharacterSet Charset InputEncoding ContentType Doctype "
      + "DocumentElement Implementation domain Referrer cookie ReadyState title dir body Head Images "
      + "Embeds Plugins Links Forms Scripts CurrentScript DefaultView designMode Hidden VisibilityState "
      + "ActiveElement Children FirstElementChild LastElementChild ChildElementCount",
    DocumentType: "Name PublicId SystemId",
    DocumentFragment: "Children FirstElementChild LastElementChild ChildElementCount",
    Attr: "NamespaceURI Prefix LocalName Name value OwnerElement Specified",
  };
  const probes = {
    Node: () => [global.document.createElement("div"), global.document.createTextNode("")],
    Element: () => [global.document.createElement("div")],
    CharacterData: () => [global.document.createTextNode("")],
    Text: () => [global.document.createTextNode("")],
    HTMLElement: () => [global.document.createElement("div")],
    SVGElement: () => [global.document.createElementNS(SVG_NS, "g")],
    Document: () => [global.document],
    DocumentType: () => [global.document.implementation.createDocumentType("html", "", "")],
    DocumentFragment: () => [global.document.createDocumentFragment()],
    Attr: () => [global.document.createAttribute("a")],
  };
  // The probes need a document: installation waits for the window's first
  // task, when `document` exists (see `install_accessors`).
  return () => {
  for (const [interfaceName, names] of Object.entries(attributes)) {
    const Interface = global[interfaceName];
    if (typeof Interface !== "function") continue;
    let samples;
    try { samples = probes[interfaceName](); } catch { continue; }
    for (const listed of names.split(" ")) {
      const readOnly = listed[0] !== listed[0].toLowerCase() && listed !== "URL";
      const name = listed === "URL" ? listed : listed[0].toLowerCase() + listed.slice(1);
      if (Object.prototype.hasOwnProperty.call(Interface.prototype, name)) continue;
      if (!samples.some((sample) => hostServes(sample, name))) continue;
      const accessor = {
        get [name]() { return hostGet(this, name); },
        set [name](value) {
          if (hostSet(this, name, value)) return;
          // The host does not keep this write: as before, the value becomes
          // a property of the object.
          define(this, name, { value, writable: true, enumerable: true, configurable: true });
        },
      };
      const descriptor = Object.getOwnPropertyDescriptor(accessor, name);
      if (readOnly || name === "URL") descriptor.set = undefined;
      define(Interface.prototype, name, descriptor);
    }
  }
  };
})
